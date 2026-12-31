use crate::config::{now_ts, EngineType, InstanceConfig};
use crate::mihomo::{instance_status, stop_instance};
use crate::profiles::{apply_instance, compose_instance_config, get_rules_detail, refresh_profile};
use crate::rules_engine::simulate_rules;
use crate::state::AppState;
use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    },
    ErrorData as McpError, RoleServer, ServerHandler,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};
use serde_yaml::Value as YamlValue;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct McpTokenMeta {
    pub id: String,
    pub name: String,
}

pub fn hash_mcp_token(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    hex::encode(h.finalize())
}

pub fn redact_subscription_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match url::Url::parse(trimmed) {
        Ok(u) => {
            let host = u.host_str().unwrap_or("unknown");
            format!("{}://{}/***", u.scheme(), host)
        }
        Err(_) => "***".to_string(),
    }
}

pub fn sanitize_json_secrets(val: &mut JsonValue) {
    match val {
        JsonValue::Object(map) => {
            for (k, v) in map.iter_mut() {
                if matches!(
                    k.as_str(),
                    "secret"
                        | "password"
                        | "pre_shared_key"
                        | "private_key"
                        | "private_key_passphrase"
                        | "uuid"
                        | "token"
                ) {
                    if !v.as_str().map(|s| s.is_empty()).unwrap_or(false) {
                        *v = json!("***");
                    }
                } else {
                    sanitize_json_secrets(v);
                }
            }
        }
        JsonValue::Array(arr) => {
            for item in arr.iter_mut() {
                sanitize_json_secrets(item);
            }
        }
        _ => {}
    }
}

pub fn sanitize_yaml_secrets(val: &mut YamlValue) {
    match val {
        YamlValue::Mapping(map) => {
            for (k, v) in map.iter_mut() {
                let key = k.as_str().unwrap_or("");
                if matches!(
                    key,
                    "secret"
                        | "password"
                        | "private-key"
                        | "psk"
                        | "auth-str"
                        | "uuid"
                        | "token"
                ) {
                    *v = YamlValue::String("***".to_string());
                } else if key == "authentication" {
                    if let YamlValue::Sequence(seq) = v {
                        for item in seq.iter_mut() {
                            if let Some(s) = item.as_str() {
                                let user = s.split_once(':').map(|(u, _)| u).unwrap_or("user");
                                *item = YamlValue::String(format!("{}:***", user));
                            }
                        }
                    }
                } else {
                    sanitize_yaml_secrets(v);
                }
            }
        }
        YamlValue::Sequence(seq) => {
            for item in seq.iter_mut() {
                sanitize_yaml_secrets(item);
            }
        }
        _ => {}
    }
}

pub async fn mcp_auth_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let (enabled, matched) = {
        let auth_hdr = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
            .map(|s| s.trim().to_string());

        let store = state.store.read().await;
        if !store.settings.mcp_enabled {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": "MCP service is disabled in Settings" })),
            )
                .into_response();
        }
        let found = auth_hdr.and_then(|raw| {
            let hash = hash_mcp_token(&raw);
            store
                .mcp_tokens
                .iter()
                .find(|t| t.enabled && t.token_hash == hash)
                .map(|t| McpTokenMeta {
                    id: t.id.clone(),
                    name: t.name.clone(),
                })
        });
        (true, found)
    };

    let _ = enabled;
    let Some(meta) = matched else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid or missing MCP Bearer token" })),
        )
            .into_response();
    };

    // Throttled update of last_used_at (at most once every 60s per token)
    let now = now_ts();
    let tid = meta.id.clone();
    let should_save = {
        let mut store = state.store.write().await;
        if let Some(tk) = store.mcp_tokens.iter_mut().find(|t| t.id == tid) {
            if now - tk.last_used_at.unwrap_or(0) >= 60 {
                tk.last_used_at = Some(now);
                let _ = state.paths.save_store(&store);
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    let _ = should_save;

    req.extensions_mut().insert(meta);
    next.run(req).await
}

pub fn build_mcp_service(
    state: AppState,
) -> StreamableHttpService<CvwMcpServer, LocalSessionManager> {
    let config = StreamableHttpServerConfig::default();
    StreamableHttpService::new(
        move || Ok(CvwMcpServer::new(state.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    )
}

fn norm_instance(opt: Option<String>) -> String {
    opt.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string())
}

fn token_meta_from_ctx(ctx: &RequestContext<RoleServer>) -> McpTokenMeta {
    ctx.extensions
        .get::<axum::http::request::Parts>()
        .and_then(|p| p.extensions.get::<McpTokenMeta>().cloned())
        .unwrap_or_else(|| McpTokenMeta {
            id: "unknown".to_string(),
            name: "unknown".to_string(),
        })
}

fn to_mcp_result(val: JsonValue) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string());
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn to_mcp_err(msg: impl Into<String>) -> McpError {
    McpError::internal_error(msg.into(), None)
}

async fn resolve_instance_controller(
    state: &AppState,
    instance_id: &str,
) -> Result<(u16, String), String> {
    let store = state.store.read().await;
    if let Some(inst) = store.instances.iter().find(|i| i.id == instance_id) {
        return Ok((inst.controller_port, inst.controller_secret.clone()));
    }
    if instance_id == "default" {
        return Ok((
            store.settings.controller_port,
            store.settings.controller_secret.clone(),
        ));
    }
    Err(format!("instance not found: {}", instance_id))
}

async fn clash_request(
    state: &AppState,
    instance_id: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<JsonValue>,
) -> Result<JsonValue, String> {
    let (port, secret) = resolve_instance_controller(state, instance_id).await?;
    let url = format!("http://127.0.0.1:{}/{}", port, path.trim_start_matches('/'));
    let mut req = state.http_client.request(method, &url).bearer_auth(secret);
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("controller unreachable ({}): {}", instance_id, e))?;
    let status = resp.status();
    let txt = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("controller HTTP {}: {}", status, txt));
    }
    if txt.trim().is_empty() {
        return Ok(json!({ "ok": true }));
    }
    serde_json::from_str(&txt).map_err(|e| format!("invalid JSON from controller: {}", e))
}

fn instance_summary_json(inst: &InstanceConfig, running: bool, pid: Option<u32>, version: Option<String>, warnings_count: usize) -> JsonValue {
    json!({
        "id": inst.id,
        "name": inst.name,
        "engine": inst.engine,
        "running": running,
        "pid": pid,
        "version": version,
        "mixed_port": inst.mixed_port,
        "allow_lan": inst.allow_lan,
        "proxy_auth_enabled": inst.proxy_auth_enabled,
        "active_profile_id": inst.active_profile_id,
        "port_bindings_count": inst.port_bindings.len(),
        "warnings_count": warnings_count,
    })
}

// --- Tool parameter schemas ---

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InstanceParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListProxiesParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Optional proxy group name filter
    pub group: Option<String>,
    /// Optional keyword filter on node/group names
    pub keyword: Option<String>,
    /// Max nodes returned per group (default 60)
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListRulesParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Optional profile ID (defaults to instance's active profile)
    pub profile_id: Option<String>,
    /// Optional keyword filter
    pub keyword: Option<String>,
    /// Optional source filter (base / global_prepend / profile_prepend / profile_append / global_append / match)
    pub source: Option<String>,
    /// Pagination limit (default 100, max 500)
    pub limit: Option<usize>,
    /// Pagination offset (default 0)
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SimulateRuleParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Target domain or IP address (e.g. "www.google.com" or "8.8.8.8")
    pub target: String,
    /// Optional destination port
    pub port: Option<u16>,
    /// Optional process name
    pub process: Option<String>,
    /// Optional profile ID (defaults to instance's active profile)
    pub profile_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListConnectionsParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Optional keyword filter (host / IP / rule / chain)
    pub keyword: Option<String>,
    /// Sort field: "download" | "upload" | "time"
    pub sort_by: Option<String>,
    /// Max connections returned (default 50, max 200)
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TrafficSeriesParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Time window: "1m" | "5m" | "15m" | "1h" | "6h" | "24h"
    pub window: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QueryLogsParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Log source: "mihomo" (SQLite kernel logs) | "process" (startup/stderr log)
    pub source: Option<String>,
    /// Level filter: "all" | "debug" | "info" | "warning" | "error"
    pub level: Option<String>,
    /// Optional keyword filter
    pub keyword: Option<String>,
    /// Max rows returned (default 100, max 500)
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SelectProxyParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Proxy group name (selector)
    pub group: String,
    /// Target node or sub-group name
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TestProxyDelayParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Node name to test
    pub name: String,
    /// Optional probe URL (defaults to gstatic generate_204)
    pub url: Option<String>,
    /// Timeout in milliseconds (default 5000)
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TestGroupDelayParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Proxy group name to test
    pub group: String,
    /// Optional probe URL (defaults to gstatic generate_204)
    pub url: Option<String>,
    /// Timeout in milliseconds (default 5000)
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RefreshProfileParam {
    /// Profile ID to refresh (omit to refresh active profile of default instance)
    pub profile_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SwitchModeParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Routing mode: "rule" | "global" | "direct"
    pub mode: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetNetworkModeParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Optional routing mode: "rule" | "global" | "direct"
    pub mode: Option<String>,
    /// Optional TUN enable toggle
    pub tun_enable: Option<bool>,
    /// Optional TUN stack: "mixed" | "gvisor" | "system"
    pub tun_stack: Option<String>,
    /// Optional allow_lan toggle
    pub allow_lan: Option<bool>,
    /// Optional IPv6 toggle
    pub ipv6: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ControlInstanceParam {
    /// Target instance ID (defaults to "default")
    pub instance: Option<String>,
    /// Action: "start" | "stop" | "restart"
    pub action: String,
}

#[derive(Clone)]
pub struct CvwMcpServer {
    state: AppState,
    tool_router: ToolRouter<Self>,
}

impl CvwMcpServer {
    pub fn new(state: AppState) -> Self {
        Self {
            state,
            tool_router: Self::tool_router(),
        }
    }

    async fn audit<F, Fut>(
        &self,
        ctx: &RequestContext<RoleServer>,
        tool_name: &str,
        instance_id: &str,
        f: F,
    ) -> Result<CallToolResult, McpError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<JsonValue, String>>,
    {
        let meta = token_meta_from_ctx(ctx);
        let t0 = Instant::now();
        let res = f().await;
        let elapsed = t0.elapsed().as_millis() as u64;
        match res {
            Ok(val) => {
                self.state.telemetry.log_mcp_audit(
                    meta.id,
                    meta.name,
                    tool_name.to_string(),
                    instance_id.to_string(),
                    true,
                    elapsed,
                    String::new(),
                );
                to_mcp_result(val)
            }
            Err(e) => {
                self.state.telemetry.log_mcp_audit(
                    meta.id,
                    meta.name,
                    tool_name.to_string(),
                    instance_id.to_string(),
                    false,
                    elapsed,
                    e.chars().take(300).collect(),
                );
                Err(to_mcp_err(e))
            }
        }
    }
}

#[tool_router]
impl CvwMcpServer {
    #[tool(description = "List all proxy instances (mihomo / sing-box) with status, ports, and warning counts")]
    async fn list_instances(&self, ctx: RequestContext<RoleServer>) -> Result<CallToolResult, McpError> {
        self.audit(&ctx, "list_instances", "all", || async {
            let instances = self.state.store.read().await.instances.clone();
            let mut out = Vec::with_capacity(instances.len());
            for inst in instances {
                let st = instance_status(&self.state, &inst.id).await;
                out.push(instance_summary_json(
                    &inst,
                    st.running,
                    st.pid,
                    st.version,
                    st.last_warnings.len(),
                ));
            }
            Ok(json!({ "instances": out }))
        })
        .await
    }

    #[tool(description = "Get detailed runtime status of an instance (PID, version, uptime, errors, warnings)")]
    async fn get_instance_status(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<InstanceParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "get_instance_status", &iid, || async {
            let st = instance_status(&self.state, &iid).await;
            Ok(serde_json::to_value(st).unwrap_or_default())
        })
        .await
    }

    #[tool(description = "Get current network and routing mode (mode, allow_lan, ipv6, TUN config, ports summary)")]
    async fn get_network_mode(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<InstanceParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "get_network_mode", &iid, || async {
            let (settings, inst) = {
                let s = self.state.store.read().await;
                let inst = s
                    .instances
                    .iter()
                    .find(|i| i.id == iid)
                    .cloned()
                    .ok_or_else(|| format!("instance not found: {}", iid))?;
                (s.settings.clone(), inst)
            };
            let bindings: Vec<JsonValue> = inst
                .port_bindings
                .iter()
                .map(|b| {
                    json!({
                        "name": b.name,
                        "enabled": b.enabled,
                        "protocol": b.protocol,
                        "port": b.port,
                        "target": b.target,
                        "mode": b.mode,
                        "auth_enabled": !b.username.is_empty() && !b.password.is_empty(),
                    })
                })
                .collect();
            Ok(json!({
                "instance_id": inst.id,
                "engine": inst.engine,
                "mode": settings.mode,
                "allow_lan": inst.allow_lan,
                "ipv6": settings.ipv6,
                "mixed_port": inst.mixed_port,
                "proxy_auth_enabled": inst.proxy_auth_enabled,
                "tun": inst.tun,
                "port_bindings": bindings,
            }))
        })
        .await
    }

    #[tool(description = "List proxy groups and nodes with current selection and last delay")]
    async fn list_proxies(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<ListProxiesParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "list_proxies", &iid, || async {
            let data = clash_request(&self.state, &iid, reqwest::Method::GET, "proxies", None).await?;
            let Some(map) = data.get("proxies").and_then(|v| v.as_object()) else {
                return Ok(json!({ "groups": [] }));
            };
            let kw = p.keyword.unwrap_or_default().to_ascii_lowercase();
            let grp_filter = p.group.unwrap_or_default();
            let max_nodes = p.limit.unwrap_or(60).min(300);

            let mut groups = Vec::new();
            for (name, obj) in map {
                let Some(all) = obj.get("all").and_then(|v| v.as_array()) else {
                    continue;
                };
                if !grp_filter.is_empty() && name != &grp_filter {
                    continue;
                }
                let nodes: Vec<JsonValue> = all
                    .iter()
                    .filter_map(|n| n.as_str())
                    .filter(|n| kw.is_empty() || n.to_ascii_lowercase().contains(&kw) || name.to_ascii_lowercase().contains(&kw))
                    .take(max_nodes)
                    .map(|n| {
                        let delay = map
                            .get(n)
                            .and_then(|no| no.get("history"))
                            .and_then(|h| h.as_array())
                            .and_then(|a| a.last())
                            .and_then(|e| e.get("delay"))
                            .and_then(|d| d.as_u64());
                        json!({ "name": n, "delay": delay })
                    })
                    .collect();
                groups.push(json!({
                    "name": name,
                    "type": obj.get("type"),
                    "now": obj.get("now"),
                    "total_nodes": all.len(),
                    "nodes": nodes,
                }));
            }
            Ok(json!({ "instance_id": iid, "groups": groups }))
        })
        .await
    }

    #[tool(description = "List subscription, local, and collection profiles (URLs redacted)")]
    async fn list_profiles(&self, ctx: RequestContext<RoleServer>) -> Result<CallToolResult, McpError> {
        self.audit(&ctx, "list_profiles", "all", || async {
            let store = self.state.store.read().await;
            let active_id = store.active_profile_id.clone();
            let list: Vec<JsonValue> = store
                .profiles
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "type": p.profile_type,
                        "active": active_id.as_deref() == Some(p.id.as_str()),
                        "url": p.url.as_deref().map(redact_subscription_url),
                        "node_count": p.node_count,
                        "update_interval_minutes": p.update_interval_minutes,
                        "allow_auto_update": p.allow_auto_update,
                        "updated_at": p.updated_at,
                        "last_error": p.last_error,
                    })
                })
                .collect();
            Ok(json!({ "active_profile_id": active_id, "profiles": list }))
        })
        .await
    }

    #[tool(description = "List effective rules with source labels, keyword filter, and pagination")]
    async fn list_rules(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<ListRulesParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "list_rules", &iid, || async {
            let pid = if let Some(explicit) = p.profile_id.filter(|s| !s.trim().is_empty()) {
                explicit
            } else {
                let s = self.state.store.read().await;
                s.instances
                    .iter()
                    .find(|i| i.id == iid)
                    .and_then(|i| i.active_profile_id.clone())
                    .or_else(|| s.active_profile_id.clone())
                    .ok_or_else(|| "no active profile found".to_string())?
            };
            let det = get_rules_detail(&self.state, &pid)
                .await
                .map_err(|e| e.to_string())?;
            let kw = p.keyword.unwrap_or_default().to_ascii_lowercase();
            let src = p.source.unwrap_or_default();
            let filtered: Vec<_> = det
                .rules
                .into_iter()
                .filter(|r| src.is_empty() || src == "all" || r.source == src)
                .filter(|r| kw.is_empty() || r.rule.to_ascii_lowercase().contains(&kw))
                .collect();
            let total = filtered.len();
            let offset = p.offset.unwrap_or(0);
            let limit = p.limit.unwrap_or(100).min(500);
            let page: Vec<_> = filtered.into_iter().skip(offset).take(limit).collect();
            Ok(json!({
                "profile_id": det.profile_id,
                "profile_name": det.profile_name,
                "match_group": det.match_group,
                "total": total,
                "offset": offset,
                "rules": page,
            }))
        })
        .await
    }

    #[tool(description = "Simulate which rule and outbound proxy group a domain/IP/port/process matches")]
    async fn simulate_rule(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<SimulateRuleParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "simulate_rule", &iid, || async {
            let pid = if let Some(explicit) = p.profile_id.filter(|s| !s.trim().is_empty()) {
                explicit
            } else {
                let s = self.state.store.read().await;
                s.instances
                    .iter()
                    .find(|i| i.id == iid)
                    .and_then(|i| i.active_profile_id.clone())
                    .or_else(|| s.active_profile_id.clone())
                    .ok_or_else(|| "no active profile found".to_string())?
            };
            let det = get_rules_detail(&self.state, &pid)
                .await
                .map_err(|e| e.to_string())?;
            let res = simulate_rules(
                &det.rules,
                &p.target,
                p.port,
                p.process.as_deref(),
                &self.state.paths.mihomo_home(),
            );
            Ok(serde_json::to_value(res).unwrap_or_default())
        })
        .await
    }

    #[tool(description = "List active connections on an instance with filter, sort, and limit")]
    async fn list_connections(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<ListConnectionsParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "list_connections", &iid, || async {
            let data = clash_request(&self.state, &iid, reqwest::Method::GET, "connections", None).await?;
            let kw = p.keyword.unwrap_or_default().to_ascii_lowercase();
            let sort_by = p.sort_by.unwrap_or_else(|| "download".to_string());
            let limit = p.limit.unwrap_or(50).min(200);
            let mut conns: Vec<JsonValue> = data
                .get("connections")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|c| {
                    if kw.is_empty() {
                        return true;
                    }
                    c.to_string().to_ascii_lowercase().contains(&kw)
                })
                .collect();
            conns.sort_by(|a, b| match sort_by.as_str() {
                "upload" => b["upload"].as_u64().cmp(&a["upload"].as_u64()),
                "time" => b["start"].as_str().cmp(&a["start"].as_str()),
                _ => b["download"].as_u64().cmp(&a["download"].as_u64()),
            });
            let total = conns.len();
            conns.truncate(limit);
            Ok(json!({
                "instance_id": iid,
                "total": total,
                "upload_total": data["uploadTotal"],
                "download_total": data["downloadTotal"],
                "connections": conns,
            }))
        })
        .await
    }

    #[tool(description = "Get telemetry summary (current speed, today/daily traffic, memory, top hosts/nodes/rules)")]
    async fn get_telemetry_summary(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<InstanceParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "get_telemetry_summary", &iid, || async {
            let today_key = chrono::Local::now().format("%Y-%m-%d").to_string();
            let tel = self.state.telemetry.clone();
            let iid_c = iid.clone();
            let daily = tokio::task::spawn_blocking(move || tel.query_daily(&iid_c))
                .await
                .unwrap_or_default();
            let today = daily
                .iter()
                .find(|d| d.date == today_key)
                .cloned()
                .unwrap_or(crate::telemetry::DailyTraffic {
                    date: today_key,
                    up: 0,
                    down: 0,
                });
            let live = self.state.telemetry.get_live(&iid).await;
            Ok(json!({
                "instance_id": iid,
                "current_up": live.current_up,
                "current_down": live.current_down,
                "today": today,
                "upload_total": live.upload_total,
                "download_total": live.download_total,
                "memory_inuse": live.memory_inuse,
                "conn_count": live.conn_count,
                "ws_connected": live.ws_connected,
                "daily": daily,
                "top_hosts": live.top_hosts,
                "top_nodes": live.top_nodes,
                "top_rules": live.top_rules,
            }))
        })
        .await
    }

    #[tool(description = "Query traffic time series from SQLite (window: 1m|5m|15m|1h|6h|24h)")]
    async fn get_traffic_series(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<TrafficSeriesParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "get_traffic_series", &iid, || async {
            let win = p.window.unwrap_or_else(|| "5m".to_string());
            let now = now_ts();
            let tel = self.state.telemetry.clone();
            let w_c = win.clone();
            let iid_c = iid.clone();
            let points = tokio::task::spawn_blocking(move || tel.query_traffic(&iid_c, &w_c, now))
                .await
                .unwrap_or_default();
            Ok(json!({ "instance_id": iid, "window": win, "points": points }))
        })
        .await
    }

    #[tool(description = "Query SQLite kernel logs or process startup logs")]
    async fn query_logs(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<QueryLogsParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "query_logs", &iid, || async {
            let source = p.source.unwrap_or_else(|| "mihomo".to_string());
            let level = p.level.unwrap_or_else(|| "all".to_string());
            let kw = p.keyword.unwrap_or_default();
            let limit = p.limit.unwrap_or(100).min(500);
            if source == "process" {
                let engine = self
                    .state
                    .store
                    .read()
                    .await
                    .instances
                    .iter()
                    .find(|i| i.id == iid)
                    .map(|i| i.engine.clone())
                    .unwrap_or(EngineType::Mihomo);
                let fname = match engine {
                    EngineType::Mihomo => "mihomo-process.log",
                    EngineType::SingBox => "singbox-process.log",
                };
                let lp = self.state.paths.instance_home(&iid).join(fname);
                let txt = std::fs::read_to_string(&lp).unwrap_or_default();
                let kw_low = kw.to_ascii_lowercase();
                let lines: Vec<String> = txt
                    .lines()
                    .rev()
                    .filter(|l| kw_low.is_empty() || l.to_ascii_lowercase().contains(&kw_low))
                    .take(limit)
                    .map(|s| s.to_string())
                    .collect();
                return Ok(json!({ "instance_id": iid, "source": "process", "lines": lines }));
            }
            let tel = self.state.telemetry.clone();
            let iid_c = iid.clone();
            let (counts, logs) =
                tokio::task::spawn_blocking(move || tel.query_logs(&iid_c, &level, &kw, limit))
                    .await
                    .map_err(|e| e.to_string())?;
            Ok(json!({ "instance_id": iid, "source": "mihomo", "counts": counts, "logs": logs }))
        })
        .await
    }

    #[tool(description = "Preview redacted compiled configuration for an instance (Mihomo YAML or sing-box JSON)")]
    async fn preview_instance_config(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<InstanceParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "preview_instance_config", &iid, || async {
            let engine = self
                .state
                .store
                .read()
                .await
                .instances
                .iter()
                .find(|i| i.id == iid)
                .map(|i| i.engine.clone())
                .ok_or_else(|| format!("instance not found: {}", iid))?;
            let (bytes, node_count, warnings) = compose_instance_config(&self.state, &iid)
                .await
                .map_err(|e| e.to_string())?;
            let (fmt, content) = match engine {
                EngineType::Mihomo => {
                    let s = match serde_yaml::from_slice::<YamlValue>(&bytes) {
                        Ok(mut y) => {
                            sanitize_yaml_secrets(&mut y);
                            serde_yaml::to_string(&y).unwrap_or_default()
                        }
                        Err(_) => String::from_utf8_lossy(&bytes).to_string(),
                    };
                    ("yaml", s)
                }
                EngineType::SingBox => {
                    let s = match serde_json::from_slice::<JsonValue>(&bytes) {
                        Ok(mut j) => {
                            sanitize_json_secrets(&mut j);
                            serde_json::to_string_pretty(&j).unwrap_or_default()
                        }
                        Err(_) => String::from_utf8_lossy(&bytes).to_string(),
                    };
                    ("json", s)
                }
            };
            Ok(json!({
                "instance_id": iid,
                "engine": engine,
                "format": fmt,
                "node_count": node_count,
                "warnings": warnings,
                "content": content,
            }))
        })
        .await
    }

    // --- Safe Control Tools ---

    #[tool(description = "Switch selected proxy node inside a selector proxy group")]
    async fn select_proxy(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<SelectProxyParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "select_proxy", &iid, || async {
            let path = format!("proxies/{}", urlencoding::encode(&p.group));
            clash_request(
                &self.state,
                &iid,
                reqwest::Method::PUT,
                &path,
                Some(json!({ "name": p.name })),
            )
            .await?;
            Ok(json!({ "ok": true, "instance_id": iid, "group": p.group, "selected": p.name }))
        })
        .await
    }

    #[tool(description = "Measure latency delay of a single proxy node")]
    async fn test_proxy_delay(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<TestProxyDelayParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "test_proxy_delay", &iid, || async {
            let url = p
                .url
                .unwrap_or_else(|| "https://www.gstatic.com/generate_204".to_string());
            let timeout = p.timeout_ms.unwrap_or(5000).clamp(500, 15000);
            let path = format!(
                "proxies/{}/delay?url={}&timeout={}",
                urlencoding::encode(&p.name),
                urlencoding::encode(&url),
                timeout
            );
            let res = clash_request(&self.state, &iid, reqwest::Method::GET, &path, None).await?;
            Ok(json!({ "instance_id": iid, "name": p.name, "delay": res["delay"] }))
        })
        .await
    }

    #[tool(description = "Measure latency delays for all nodes in a proxy group")]
    async fn test_group_delay(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<TestGroupDelayParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "test_group_delay", &iid, || async {
            let url = p
                .url
                .unwrap_or_else(|| "https://www.gstatic.com/generate_204".to_string());
            let timeout = p.timeout_ms.unwrap_or(5000).clamp(500, 15000);
            let path = format!(
                "group/{}/delay?url={}&timeout={}",
                urlencoding::encode(&p.group),
                urlencoding::encode(&url),
                timeout
            );
            let res = clash_request(&self.state, &iid, reqwest::Method::GET, &path, None).await?;
            Ok(json!({ "instance_id": iid, "group": p.group, "results": res }))
        })
        .await
    }

    #[tool(description = "Re-test all URLTest / Fallback auto-select groups on an instance")]
    async fn retest_all_auto_groups(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<InstanceParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "retest_all_auto_groups", &iid, || async {
            let data = clash_request(&self.state, &iid, reqwest::Method::GET, "proxies", None).await?;
            let mut auto_groups = Vec::new();
            if let Some(map) = data.get("proxies").and_then(|v| v.as_object()) {
                for (name, obj) in map {
                    let gtype = obj["type"].as_str().unwrap_or("").to_ascii_lowercase();
                    if matches!(gtype.as_str(), "urltest" | "url-test" | "fallback") {
                        auto_groups.push(name.clone());
                    }
                }
            }
            let mut ok_count = 0usize;
            let mut fail_count = 0usize;
            let mut details = Vec::new();
            for grp in &auto_groups {
                let path = format!(
                    "group/{}/delay?url={}&timeout=5000",
                    urlencoding::encode(grp),
                    urlencoding::encode("https://www.gstatic.com/generate_204")
                );
                match clash_request(&self.state, &iid, reqwest::Method::GET, &path, None).await {
                    Ok(_) => {
                        ok_count += 1;
                        details.push(json!({ "group": grp, "ok": true }));
                    }
                    Err(e) => {
                        fail_count += 1;
                        details.push(json!({ "group": grp, "ok": false, "error": e }));
                    }
                }
            }
            Ok(json!({
                "instance_id": iid,
                "tested": auto_groups.len(),
                "ok_count": ok_count,
                "fail_count": fail_count,
                "details": details,
            }))
        })
        .await
    }

    #[tool(description = "Refresh a remote subscription profile or rebuild a collection profile")]
    async fn refresh_profile(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<RefreshProfileParam>,
    ) -> Result<CallToolResult, McpError> {
        self.audit(&ctx, "refresh_profile", "default", || async {
            let pid = if let Some(explicit) = p.profile_id.filter(|s| !s.trim().is_empty()) {
                explicit
            } else {
                self.state
                    .store
                    .read()
                    .await
                    .active_profile_id
                    .clone()
                    .ok_or_else(|| "no active profile found".to_string())?
            };
            let meta = refresh_profile(&self.state, &pid)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "ok": true,
                "id": meta.id,
                "name": meta.name,
                "node_count": meta.node_count,
                "updated_at": meta.updated_at,
                "last_error": meta.last_error,
            }))
        })
        .await
    }

    #[tool(description = "Switch routing mode (rule | global | direct) on an instance")]
    async fn switch_proxy_mode(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<SwitchModeParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "switch_proxy_mode", &iid, || async {
            let mode = p.mode.trim().to_ascii_lowercase();
            if !matches!(mode.as_str(), "rule" | "global" | "direct") {
                return Err("mode must be one of: rule, global, direct".to_string());
            }
            clash_request(
                &self.state,
                &iid,
                reqwest::Method::PATCH,
                "configs",
                Some(json!({ "mode": mode })),
            )
            .await?;
            if iid == "default" {
                let mut store = self.state.store.write().await;
                store.settings.mode = mode.clone();
                let _ = self.state.paths.save_store(&store);
            }
            Ok(json!({ "ok": true, "instance_id": iid, "mode": mode }))
        })
        .await
    }

    #[tool(description = "Update network mode settings: routing mode (rule|global|direct), TUN enable/stack, allow_lan, and IPv6")]
    async fn set_network_mode(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<SetNetworkModeParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "set_network_mode", &iid, || async {
            if let Some(ref m) = p.mode {
                if !matches!(m.trim().to_ascii_lowercase().as_str(), "rule" | "global" | "direct") {
                    return Err("mode must be one of: rule, global, direct".to_string());
                }
            }
            if let Some(ref st) = p.tun_stack {
                if !matches!(st.trim().to_ascii_lowercase().as_str(), "mixed" | "gvisor" | "system") {
                    return Err("tun_stack must be one of: mixed, gvisor, system".to_string());
                }
            }

            let needs_reapply = p.tun_enable.is_some()
                || p.tun_stack.is_some()
                || p.allow_lan.is_some()
                || p.ipv6.is_some();

            let (new_mode, new_allow_lan, new_ipv6, new_tun) = {
                let mut store = self.state.store.write().await;
                if let Some(m) = p.mode.as_ref() {
                    store.settings.mode = m.trim().to_ascii_lowercase();
                }
                if let Some(v6) = p.ipv6 {
                    store.settings.ipv6 = v6;
                }
                let Some(inst) = store.instances.iter_mut().find(|i| i.id == iid) else {
                    return Err(format!("instance not found: {}", iid));
                };
                if let Some(al) = p.allow_lan {
                    inst.allow_lan = al;
                }
                if let Some(te) = p.tun_enable {
                    inst.tun.enable = te;
                }
                if let Some(ts) = p.tun_stack.as_ref() {
                    inst.tun.stack = ts.trim().to_ascii_lowercase();
                }
                let snap_allow = inst.allow_lan;
                let snap_tun = inst.tun.clone();
                if iid == "default" {
                    store.settings.allow_lan = snap_allow;
                    store.settings.tun = snap_tun.clone();
                }
                let snap_mode = store.settings.mode.clone();
                let snap_ipv6 = store.settings.ipv6;
                self.state
                    .paths
                    .save_store(&store)
                    .map_err(|e| e.to_string())?;
                (snap_mode, snap_allow, snap_ipv6, snap_tun)
            };

            if needs_reapply {
                apply_instance(&self.state, &iid)
                    .await
                    .map_err(|e| e.to_string())?;
            } else if p.mode.is_some() {
                let _ = clash_request(
                    &self.state,
                    &iid,
                    reqwest::Method::PATCH,
                    "configs",
                    Some(json!({ "mode": new_mode })),
                )
                .await;
            }

            Ok(json!({
                "ok": true,
                "instance_id": iid,
                "mode": new_mode,
                "allow_lan": new_allow_lan,
                "ipv6": new_ipv6,
                "tun": new_tun,
            }))
        })
        .await
    }

    #[tool(description = "Control instance lifecycle (action: start | stop | restart)")]
    async fn control_instance(
        &self,
        ctx: RequestContext<RoleServer>,
        Parameters(p): Parameters<ControlInstanceParam>,
    ) -> Result<CallToolResult, McpError> {
        let iid = norm_instance(p.instance);
        self.audit(&ctx, "control_instance", &iid, || async {
            match p.action.trim().to_ascii_lowercase().as_str() {
                "start" => {
                    apply_instance(&self.state, &iid)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                "stop" => {
                    stop_instance(&self.state, &iid)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                "restart" => {
                    let _ = stop_instance(&self.state, &iid).await;
                    apply_instance(&self.state, &iid)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                other => return Err(format!("invalid action '{}': expected start|stop|restart", other)),
            }
            let st = instance_status(&self.state, &iid).await;
            Ok(serde_json::to_value(st).unwrap_or_default())
        })
        .await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for CvwMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Clash Verge Web MCP server: inspect and safely control Mihomo / sing-box proxy instances, nodes, rules, traffic telemetry, logs, and network modes. All secrets and subscription tokens are redacted.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redact_subscription_url() {
        assert_eq!(
            redact_subscription_url("https://sub.example.com/api/v1/client/subscribe?token=secret123"),
            "https://sub.example.com/***"
        );
        assert_eq!(
            redact_subscription_url("http://panel.local:8080/s/abcd-efgh"),
            "http://panel.local/***"
        );
        assert_eq!(redact_subscription_url(""), "");
    }

    #[test]
    fn test_hash_mcp_token_deterministic() {
        let h1 = hash_mcp_token("cvw_test_token");
        let h2 = hash_mcp_token("cvw_test_token");
        let h3 = hash_mcp_token("cvw_other_token");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1.len(), 64);
    }
}
