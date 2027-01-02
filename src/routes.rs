use crate::auth::{
    clear_session_cookie, create_session, extract_session_token, hash_password, hash_token,
    make_session_cookie, require_auth, verify_password,
};
use crate::backup::{
    create_auto_backup, delete_auto_backup, export_full_backup, import_clash_verge_dir,
    import_clash_verge_zip, import_full_backup, list_auto_backups,
};
use crate::config::{
    validate_cidr_list, AppSettings, CollectionConfig, CustomGroupConfig, EngineType,
    EnhancementSet, InstanceConfig, ManualNode, McpTokenRecord, ProfileMeta, ProfileType,
    RuleProviderItem,
};
use crate::mcp::{
    build_mcp_service, hash_mcp_token, mcp_auth_middleware, sanitize_json_secrets,
    sanitize_yaml_secrets,
};
use crate::kernels::{
    delete_kernel, detect_engine_from_binary, download_and_install_kernel, fetch_available_releases,
    install_kernel_bytes,
};
use crate::mihomo::{
    check_latest_mihomo_release, instance_status, rollback_mihomo_binary, start_instance_process,
    stop_instance, update_mihomo_binary,
};
use crate::profiles::{
    activate_profile, apply_instance, apply_rule_template, check_port_conflicts,
    collect_profile_candidates, compose_instance_config, compose_profile_yaml, count_proxies,
    get_rules_detail, parse_manual_node_fields, reapply_active_profile,
    reapply_all_running_instances, reapply_running_instances_for_profile, refresh_profile,
    set_profile_match_group,
};
use crate::rules_engine::{
    builtin_custom_group_presets, builtin_rule_provider_presets, detect_group_cycle,
    extract_proxy_names, match_nodes_for_group, resolve_group_members, simulate_rules,
};
use crate::proxy_api::{proxy_http, proxy_ws};
use crate::state::AppState;
use axum::{
    extract::{Multipart, Path, State},
    http::{header, HeaderMap, StatusCode, Uri},
    middleware,
    response::{IntoResponse, Response},
    routing::{any, delete, get, patch, post, put},
    Json, Router,
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_yaml::Value as YamlValue;
use std::path::PathBuf;
use tower_http::compression::CompressionLayer;
use uuid::Uuid;

#[derive(RustEmbed)]
#[folder = "web/dist"]
struct StaticAssets;

fn err_resp(status: StatusCode, msg: impl ToString) -> Response {
    (status, Json(serde_json::json!({ "error": msg.to_string() }))).into_response()
}

pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        // Auth
        .route("/auth/status", get(auth_status))
        .route("/auth/login", post(auth_login))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/password", post(auth_change_password))
        .route("/auth/sessions", get(auth_list_sessions))
        .route("/auth/sessions/:id", delete(auth_revoke_session))
        // Core (supports ?instance=<id>)
        .route("/core/status", get(get_core_status))
        .route("/core/start", post(post_core_start))
        .route("/core/stop", post(post_core_stop))
        .route("/core/restart", post(post_core_restart))
        .route("/core/check-update", get(get_core_check_update))
        .route("/core/update", post(post_core_update))
        .route("/core/rollback", post(post_core_rollback))
        // Kernel library
        .route("/kernels", get(list_kernels))
        .route("/kernels/releases", get(get_kernel_releases))
        .route("/kernels/download", post(post_kernel_download))
        .route("/kernels/upload", post(post_kernel_upload))
        .route("/kernels/:id", delete(delete_kernel_route))
        // Multi-instance runtime & port bindings
        .route("/instances", get(list_instances).post(create_instance))
        .route("/instances/check-ports", post(post_check_instance_ports))
        .route(
            "/instances/:id",
            put(update_instance).delete(delete_instance_route),
        )
        .route("/instances/:id/start", post(post_instance_start))
        .route("/instances/:id/stop", post(post_instance_stop))
        .route("/instances/:id/restart", post(post_instance_restart))
        .route("/instances/:id/preview", get(get_instance_preview))
        // Settings
        .route("/settings", get(get_settings).put(put_settings))
        // Profiles
        .route("/profiles", get(list_profiles).post(create_profile))
        .route(
            "/profiles/:id",
            get(get_profile).put(update_profile).delete(delete_profile),
        )
        .route("/profiles/:id/activate", post(post_activate_profile))
        .route("/profiles/:id/refresh", post(post_refresh_profile))
        .route("/profiles/:id/preview", get(get_profile_preview))
        .route(
            "/profiles/:id/enhancements",
            get(get_profile_enhancements).put(put_profile_enhancements),
        )
        .route("/profiles/:id/rules-detail", get(get_profile_rules_detail))
        .route("/profiles/:id/match-group", put(put_profile_match_group))
        .route(
            "/profiles/:id/apply-rule-template",
            post(post_apply_rule_template),
        )
        .route("/profiles/:id/rules-test", post(post_test_profile_rules))
        .route(
            "/enhancements/global",
            get(get_global_enhancements).put(put_global_enhancements),
        )
        // Rule providers (global library)
        .route(
            "/rule-providers",
            get(list_rule_providers).post(create_rule_provider),
        )
        .route(
            "/rule-providers/presets",
            get(list_rule_provider_presets).post(add_rule_provider_preset),
        )
        .route(
            "/rule-providers/:id",
            put(update_rule_provider).delete(delete_rule_provider),
        )
        // Custom proxy groups (Strategy Group Center)
        .route(
            "/custom-groups",
            get(list_custom_groups).post(create_custom_group),
        )
        .route("/custom-groups/candidates", get(get_custom_group_candidates))
        .route(
            "/custom-groups/presets",
            get(list_custom_group_presets).post(add_custom_group_preset),
        )
        .route("/custom-groups/preview", post(preview_custom_group))
        .route("/custom-groups/reorder", post(reorder_custom_groups))
        .route("/custom-groups/takeover", post(toggle_groups_takeover))
        .route("/custom-groups/batch-preset", post(batch_apply_group_preset))
        .route(
            "/custom-groups/:id",
            put(update_custom_group).delete(delete_custom_group),
        )
        // Manual nodes
        .route("/manual-nodes", get(list_manual_nodes).post(create_manual_node))
        .route(
            "/manual-nodes/:id",
            put(update_manual_node).delete(delete_manual_node),
        )
        // Backup & Import
        .route("/backup/export", get(get_backup_export))
        .route("/backup/import", post(post_backup_import))
        .route("/backup/auto", get(get_auto_backups))
        .route("/backup/auto/run", post(post_run_auto_backup))
        .route("/backup/auto/download/:name", get(get_auto_backup_download))
        .route("/backup/auto/:name", delete(delete_auto_backup_route))
        .route("/import/clash-verge-zip", post(post_import_cv_zip))
        .route("/import/clash-verge-dir", post(post_import_cv_dir))
        // Telemetry & Logs history
        .route("/telemetry/traffic", get(get_telemetry_traffic))
        .route("/telemetry/summary", get(get_telemetry_summary))
        .route("/telemetry/db-info", get(get_telemetry_db_info))
        .route("/telemetry/compact", post(post_telemetry_compact))
        .route("/logs/history", get(get_logs_history))
        .route("/logs/clear", delete(delete_logs_clear))
        .route("/logs/download", get(get_logs_download))
        // MCP management (protected by Web admin session)
        .route("/mcp/tokens", get(list_mcp_tokens).post(create_mcp_token))
        .route(
            "/mcp/tokens/:id",
            patch(update_mcp_token).delete(delete_mcp_token),
        )
        .route(
            "/mcp/audit",
            get(get_mcp_audit).delete(delete_mcp_audit),
        )
        // Same-origin Mihomo controller proxy (REST + WebSocket)
        .route("/clash-ws/*path", get(proxy_ws))
        .route("/clash/*path", any(proxy_http))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    let mcp_router = Router::new()
        .nest_service("/mcp", build_mcp_service(state.clone()))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            mcp_auth_middleware,
        ));

    Router::new()
        .nest("/api", api)
        .merge(mcp_router)
        .fallback(serve_spa)
        .layer(CompressionLayer::new())
        .with_state(state)
}

async fn serve_spa(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };

    if let Some(file) = StaticAssets::get(target) {
        let mime = mime_guess::from_path(target).first_or_octet_stream();
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime.as_ref())
            .body(axum::body::Body::from(file.data))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    // SPA fallback to index.html for client-side routes
    if !path.starts_with("api/") {
        if let Some(index) = StaticAssets::get("index.html") {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-cache")
                .body(axum::body::Body::from(index.data))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }

    (StatusCode::NOT_FOUND, "not found").into_response()
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "app": "clash-verge-web" }))
}

// --- Auth ---

async fn auth_status(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let username = state.auth.read().await.username.clone();
    let authenticated = if let Some(tok) = extract_session_token(&headers) {
        crate::auth::validate_token(&state, &tok).await.is_some()
    } else {
        false
    };
    Json(serde_json::json!({
        "authenticated": authenticated,
        "username": if authenticated { Some(username) } else { None },
    }))
}

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    password: String,
}

async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LoginReq>,
) -> Response {
    let (ok, uname) = {
        let auth = state.auth.read().await;
        (
            req.username == auth.username && verify_password(&req.password, &auth.password_hash),
            auth.username.clone(),
        )
    };
    if !ok {
        return err_resp(StatusCode::UNAUTHORIZED, "用户名或密码错误");
    }
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown")
        .to_string();
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("lan")
        .to_string();
    match create_session(&state, ua, ip).await {
        Ok((tok, _)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::SET_COOKIE, make_session_cookie(&tok))
            .header(header::CONTENT_TYPE, "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({ "ok": true, "username": uname }).to_string(),
            ))
            .unwrap(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(tok) = extract_session_token(&headers) {
        let th = hash_token(&tok);
        let mut auth = state.auth.write().await;
        auth.sessions.retain(|s| s.token_hash != th);
        let _ = state.paths.save_auth(&auth);
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::SET_COOKIE, clear_session_cookie())
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(r#"{"ok":true}"#))
        .unwrap()
}

#[derive(Deserialize)]
struct ChangePasswordReq {
    current_password: String,
    new_username: Option<String>,
    new_password: String,
}

async fn auth_change_password(
    State(state): State<AppState>,
    Json(req): Json<ChangePasswordReq>,
) -> Response {
    if req.new_password.len() < 6 {
        return err_resp(StatusCode::BAD_REQUEST, "新密码至少 6 位");
    }
    let mut auth = state.auth.write().await;
    if !verify_password(&req.current_password, &auth.password_hash) {
        return err_resp(StatusCode::UNAUTHORIZED, "当前密码不正确");
    }
    if let Some(nu) = req.new_username.filter(|s| !s.trim().is_empty()) {
        auth.username = nu.trim().to_string();
    }
    match hash_password(&req.new_password) {
        Ok(h) => auth.password_hash = h,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    if let Err(e) = state.paths.save_auth(&auth) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(serde_json::json!({ "ok": true, "username": auth.username })).into_response()
}

async fn auth_list_sessions(
    State(state): State<AppState>,
    axum::extract::Extension(current_sid): axum::extract::Extension<String>,
) -> impl IntoResponse {
    let auth = state.auth.read().await;
    let list: Vec<_> = auth
        .sessions
        .iter()
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "created_at": s.created_at,
                "expires_at": s.expires_at,
                "last_seen_at": s.last_seen_at,
                "user_agent": s.user_agent,
                "remote_ip": s.remote_ip,
                "current": s.id == current_sid,
            })
        })
        .collect();
    Json(serde_json::json!({ "username": auth.username, "sessions": list }))
}

async fn auth_revoke_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let mut auth = state.auth.write().await;
    auth.sessions.retain(|s| s.id != id);
    if let Err(e) = state.paths.save_auth(&auth) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

// --- Core (instance-aware) ---

#[derive(Deserialize)]
struct InstanceQuery {
    instance: Option<String>,
}

fn norm_inst(opt: Option<String>) -> String {
    opt.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string())
}

async fn get_core_status(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<InstanceQuery>,
) -> impl IntoResponse {
    Json(instance_status(&state, &norm_inst(q.instance)).await)
}

async fn post_core_start(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<InstanceQuery>,
) -> Response {
    let iid = norm_inst(q.instance);
    match apply_instance(&state, &iid).await {
        Ok(_) => Json(instance_status(&state, &iid).await).into_response(),
        Err(_) => match start_instance_process(&state, &iid).await {
            Ok(st) => Json(st).into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
    }
}

async fn post_core_stop(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<InstanceQuery>,
) -> Response {
    let iid = norm_inst(q.instance);
    match stop_instance(&state, &iid).await {
        Ok(_) => Json(instance_status(&state, &iid).await).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_core_restart(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<InstanceQuery>,
) -> Response {
    let iid = norm_inst(q.instance);
    match apply_instance(&state, &iid).await {
        Ok(_) => Json(instance_status(&state, &iid).await).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// --- Kernel Library ---

async fn list_kernels(State(state): State<AppState>) -> impl IntoResponse {
    let store = state.store.read().await;
    let items: Vec<_> = store
        .kernels
        .iter()
        .map(|k| {
            let used_by: Vec<_> = store
                .instances
                .iter()
                .filter(|i| i.kernel_id.as_deref() == Some(k.id.as_str()))
                .map(|i| i.name.clone())
                .collect();
            serde_json::json!({
                "id": k.id,
                "name": k.name,
                "engine": k.engine,
                "version": k.version,
                "source": k.source,
                "size_bytes": k.size_bytes,
                "created_at": k.created_at,
                "used_by": used_by,
            })
        })
        .collect();
    Json(items)
}

#[derive(Deserialize)]
struct ReleasesQuery {
    engine: String,
}

async fn get_kernel_releases(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<ReleasesQuery>,
) -> Response {
    let engine = match q.engine.as_str() {
        "sing-box" | "singbox" => EngineType::SingBox,
        _ => EngineType::Mihomo,
    };
    match fetch_available_releases(&state, &engine).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("获取版本列表失败: {}", e)),
    }
}

#[derive(Deserialize)]
struct DownloadKernelReq {
    engine: EngineType,
    name: Option<String>,
    download_url: String,
}

async fn post_kernel_download(
    State(state): State<AppState>,
    Json(req): Json<DownloadKernelReq>,
) -> Response {
    if req.download_url.trim().is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "download_url 不能为空");
    }
    match download_and_install_kernel(
        &state,
        req.engine,
        req.name.unwrap_or_default(),
        req.download_url.trim(),
    )
    .await
    {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("下载安装失败: {}", e)),
    }
}

async fn post_kernel_upload(State(state): State<AppState>, mut mp: Multipart) -> Response {
    let mut name = String::new();
    let mut engine_override: Option<EngineType> = None;
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Ok(Some(field)) = mp.next_field().await {
        let fname = field.name().unwrap_or("").to_string();
        match fname.as_str() {
            "name" => {
                if let Ok(t) = field.text().await {
                    name = t;
                }
            }
            "engine" => {
                if let Ok(t) = field.text().await {
                    engine_override = match t.trim() {
                        "mihomo" => Some(EngineType::Mihomo),
                        "sing-box" | "singbox" => Some(EngineType::SingBox),
                        _ => None,
                    };
                }
            }
            "file" => {
                if let Ok(b) = field.bytes().await {
                    file_bytes = Some(b.to_vec());
                }
            }
            _ => {}
        }
    }

    let Some(bytes) = file_bytes else {
        return err_resp(StatusCode::BAD_REQUEST, "请上传内核二进制文件");
    };
    let engine = if let Some(e) = engine_override {
        e
    } else {
        // Auto-detect engine using a temporary file
        let tmp = state
            .paths
            .root
            .join(format!("probe-{}", Uuid::new_v4().simple()));
        if std::fs::write(&tmp, &bytes).is_err() {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "写入临时文件失败");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        }
        let detected = detect_engine_from_binary(&tmp);
        let _ = std::fs::remove_file(&tmp);
        match detected {
            Some((e, _)) => e,
            None => {
                return err_resp(
                    StatusCode::BAD_REQUEST,
                    "无法识别内核类型，请手动选择 mihomo 或 sing-box",
                )
            }
        }
    };

    match install_kernel_bytes(&state, engine, name, "upload", &bytes).await {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_kernel_route(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match delete_kernel(&state, &id).await {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

// --- Multi-Instance Management ---

fn instance_public_json(
    inst: &InstanceConfig,
    status: &crate::mihomo::CoreStatus,
    profile_name: Option<String>,
    kernel_name: Option<String>,
) -> serde_json::Value {
    let mut v = serde_json::to_value(inst).unwrap_or_default();
    if let Some(m) = v.as_object_mut() {
        m.remove("controller_secret");
        m.remove("proxy_auth_password");
        m.insert("status".to_string(), serde_json::to_value(status).unwrap_or_default());
        m.insert("profile_name".to_string(), serde_json::json!(profile_name));
        m.insert("kernel_name".to_string(), serde_json::json!(kernel_name));
    }
    v
}

async fn list_instances(State(state): State<AppState>) -> impl IntoResponse {
    let (instances, profiles, kernels) = {
        let s = state.store.read().await;
        (s.instances.clone(), s.profiles.clone(), s.kernels.clone())
    };
    let mut out = Vec::with_capacity(instances.len());
    for inst in instances {
        let status = instance_status(&state, &inst.id).await;
        let pname = inst
            .active_profile_id
            .as_deref()
            .and_then(|pid| profiles.iter().find(|p| p.id == pid).map(|p| p.name.clone()));
        let kname = inst
            .kernel_id
            .as_deref()
            .and_then(|kid| kernels.iter().find(|k| k.id == kid).map(|k| k.name.clone()));
        out.push(instance_public_json(&inst, &status, pname, kname));
    }
    Json(out)
}

async fn post_check_instance_ports(
    State(state): State<AppState>,
    Json(candidate): Json<InstanceConfig>,
) -> impl IntoResponse {
    let store = state.store.read().await;
    let conflicts = check_port_conflicts(&store, &candidate);
    Json(serde_json::json!({
        "ok": conflicts.is_empty(),
        "conflicts": conflicts,
    }))
}

async fn create_instance(
    State(state): State<AppState>,
    Json(mut req): Json<InstanceConfig>,
) -> Response {
    req.name = req.name.trim().to_string();
    if req.name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "实例名称不能为空");
    }
    req.id = format!("inst-{}", &Uuid::new_v4().simple().to_string()[..8]);
    if req.controller_secret.is_empty() {
        req.controller_secret =
            format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    }
    if req.controller_port == 0 || req.mixed_port == 0 {
        return err_resp(StatusCode::BAD_REQUEST, "控制端口和主 Mixed 端口不能为 0");
    }
    if let Err(e) = validate_cidr_list(&req.lan_allowed_ips) {
        return err_resp(StatusCode::BAD_REQUEST, format!("白名单 CIDR 错误: {}", e));
    }
    if let Err(e) = validate_cidr_list(&req.lan_disallowed_ips) {
        return err_resp(StatusCode::BAD_REQUEST, format!("黑名单 CIDR 错误: {}", e));
    }
    req.lan_allowed_ips.retain(|s| !s.trim().is_empty());
    req.lan_disallowed_ips.retain(|s| !s.trim().is_empty());

    let auto_start = req.auto_start;
    {
        let mut store = state.store.write().await;
        let conflicts = check_port_conflicts(&store, &req);
        if !conflicts.is_empty() {
            return err_resp(StatusCode::BAD_REQUEST, conflicts.join("；"));
        }
        store.instances.push(req.clone());
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }

    let mut start_err = None;
    if auto_start {
        if let Err(e) = apply_instance(&state, &req.id).await {
            start_err = Some(e.to_string());
        }
    }
    let status = instance_status(&state, &req.id).await;
    let mut v = instance_public_json(&req, &status, None, None);
    if let Some(err) = start_err {
        v["start_error"] = serde_json::json!(err);
    }
    Json(v).into_response()
}

async fn update_instance(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut incoming): Json<InstanceConfig>,
) -> Response {
    incoming.id = id.clone();
    incoming.name = incoming.name.trim().to_string();
    if incoming.name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "实例名称不能为空");
    }
    if let Err(e) = validate_cidr_list(&incoming.lan_allowed_ips) {
        return err_resp(StatusCode::BAD_REQUEST, format!("白名单 CIDR 错误: {}", e));
    }
    if let Err(e) = validate_cidr_list(&incoming.lan_disallowed_ips) {
        return err_resp(StatusCode::BAD_REQUEST, format!("黑名单 CIDR 错误: {}", e));
    }
    incoming.lan_allowed_ips.retain(|s| !s.trim().is_empty());
    incoming.lan_disallowed_ips.retain(|s| !s.trim().is_empty());

    let was_running = instance_status(&state, &id).await.running;
    {
        let mut store = state.store.write().await;
        let Some(idx) = store.instances.iter().position(|i| i.id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "instance not found");
        };
        incoming.controller_secret = store.instances[idx].controller_secret.clone();
        incoming.last_warnings = store.instances[idx].last_warnings.clone();
        if incoming.proxy_auth_enabled && incoming.proxy_auth_password.is_empty() {
            incoming.proxy_auth_password = store.instances[idx].proxy_auth_password.clone();
        }
        let conflicts = check_port_conflicts(&store, &incoming);
        if !conflicts.is_empty() {
            return err_resp(StatusCode::BAD_REQUEST, conflicts.join("；"));
        }
        store.instances[idx] = incoming.clone();
        if id == "default" {
            store.settings.controller_port = incoming.controller_port;
            store.settings.mixed_port = incoming.mixed_port;
            store.settings.socks_port = incoming.socks_port;
            store.settings.socks_enabled = incoming.socks_enabled;
            store.settings.http_port = incoming.http_port;
            store.settings.http_enabled = incoming.http_enabled;
            store.settings.redir_port = incoming.redir_port;
            store.settings.redir_enabled = incoming.redir_enabled;
            store.settings.allow_lan = incoming.allow_lan;
            store.settings.tun = incoming.tun.clone();
            store.settings.proxy_auth_enabled = incoming.proxy_auth_enabled;
            store.settings.proxy_auth_username = incoming.proxy_auth_username.clone();
            store.settings.proxy_auth_password = incoming.proxy_auth_password.clone();
            store.settings.lan_allowed_ips = incoming.lan_allowed_ips.clone();
            store.settings.lan_disallowed_ips = incoming.lan_disallowed_ips.clone();
            if incoming.active_profile_id.is_some() {
                store.active_profile_id = incoming.active_profile_id.clone();
            }
        }
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }

    if was_running {
        if let Err(e) = apply_instance(&state, &id).await {
            return err_resp(StatusCode::BAD_REQUEST, format!("配置校验/应用失败: {}", e));
        }
    }
    let status = instance_status(&state, &id).await;
    Json(instance_public_json(&incoming, &status, None, None)).into_response()
}

async fn delete_instance_route(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if id == "default" {
        return err_resp(StatusCode::BAD_REQUEST, "不能删除主实例 default");
    }
    let _ = stop_instance(&state, &id).await;
    state.instances.lock().await.remove(&id);
    {
        let mut store = state.store.write().await;
        store.instances.retain(|i| i.id != id);
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = std::fs::remove_dir_all(state.paths.instance_home(&id));
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn post_instance_start(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match apply_instance(&state, &id).await {
        Ok(_) => Json(instance_status(&state, &id).await).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn post_instance_stop(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match stop_instance(&state, &id).await {
        Ok(_) => Json(instance_status(&state, &id).await).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_instance_restart(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let _ = stop_instance(&state, &id).await;
    match apply_instance(&state, &id).await {
        Ok(_) => Json(instance_status(&state, &id).await).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_instance_preview(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let engine = {
        let store = state.store.read().await;
        match store.instances.iter().find(|i| i.id == id) {
            Some(i) => i.engine.clone(),
            None => return err_resp(StatusCode::NOT_FOUND, "instance not found"),
        }
    };
    match compose_instance_config(&state, &id).await {
        Ok((bytes, node_count, warnings)) => {
            let (fmt, content) = match engine {
                EngineType::Mihomo => {
                    let sanitized = match serde_yaml::from_slice::<YamlValue>(&bytes) {
                        Ok(mut y) => {
                            sanitize_yaml_secrets(&mut y);
                            serde_yaml::to_string(&y).unwrap_or_default()
                        }
                        Err(_) => String::from_utf8_lossy(&bytes).to_string(),
                    };
                    ("yaml", sanitized)
                }
                EngineType::SingBox => {
                    let sanitized = match serde_json::from_slice::<serde_json::Value>(&bytes) {
                        Ok(mut j) => {
                            sanitize_json_secrets(&mut j);
                            serde_json::to_string_pretty(&j).unwrap_or_default()
                        }
                        Err(_) => String::from_utf8_lossy(&bytes).to_string(),
                    };
                    ("json", sanitized)
                }
            };
            Json(serde_json::json!({
                "instance_id": id,
                "engine": engine,
                "format": fmt,
                "content": content,
                "node_count": node_count,
                "warnings": warnings,
            }))
            .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_core_check_update(State(state): State<AppState>) -> Response {
    match check_latest_mihomo_release(&state).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Deserialize)]
struct CoreUpdateReq {
    download_url: String,
}

async fn post_core_update(
    State(state): State<AppState>,
    Json(req): Json<CoreUpdateReq>,
) -> Response {
    match update_mihomo_binary(&state, &req.download_url).await {
        Ok(st) => Json(st).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_core_rollback(State(state): State<AppState>) -> Response {
    match rollback_mihomo_binary(&state).await {
        Ok(st) => Json(st).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// --- Settings ---

fn settings_public_json(s: &AppSettings) -> serde_json::Value {
    let mut v = serde_json::to_value(s).unwrap_or_default();
    if let Some(m) = v.as_object_mut() {
        m.remove("controller_secret");
        m.remove("proxy_auth_password");
    }
    v
}

async fn get_settings(State(state): State<AppState>) -> impl IntoResponse {
    let s = state.store.read().await.settings.clone();
    Json(settings_public_json(&s))
}

async fn put_settings(
    State(state): State<AppState>,
    Json(mut incoming): Json<AppSettings>,
) -> Response {
    if let Err(e) = validate_cidr_list(&incoming.lan_allowed_ips) {
        return err_resp(StatusCode::BAD_REQUEST, format!("白名单 CIDR 错误: {}", e));
    }
    if let Err(e) = validate_cidr_list(&incoming.lan_disallowed_ips) {
        return err_resp(StatusCode::BAD_REQUEST, format!("黑名单 CIDR 错误: {}", e));
    }
    incoming.lan_allowed_ips.retain(|s| !s.trim().is_empty());
    incoming.lan_disallowed_ips.retain(|s| !s.trim().is_empty());

    let needs_reapply = {
        let mut store = state.store.write().await;
        // Keep internal secret & web bind/port stable unless intentionally changed via config
        incoming.controller_secret = store.settings.controller_secret.clone();
        incoming.web_bind = store.settings.web_bind.clone();
        incoming.web_port = store.settings.web_port;
        if incoming.proxy_auth_enabled && incoming.proxy_auth_password.is_empty() {
            incoming.proxy_auth_password = store.settings.proxy_auth_password.clone();
        }
        // Mirror core settings to default instance
        if let Some(def) = store.instances.iter_mut().find(|i| i.id == "default") {
            def.controller_port = incoming.controller_port;
            def.mixed_port = incoming.mixed_port;
            def.socks_port = incoming.socks_port;
            def.socks_enabled = incoming.socks_enabled;
            def.http_port = incoming.http_port;
            def.http_enabled = incoming.http_enabled;
            def.redir_port = incoming.redir_port;
            def.redir_enabled = incoming.redir_enabled;
            def.allow_lan = incoming.allow_lan;
            def.tun = incoming.tun.clone();
            def.proxy_auth_enabled = incoming.proxy_auth_enabled;
            def.proxy_auth_username = incoming.proxy_auth_username.clone();
            def.proxy_auth_password = incoming.proxy_auth_password.clone();
            def.lan_allowed_ips = incoming.lan_allowed_ips.clone();
            def.lan_disallowed_ips = incoming.lan_disallowed_ips.clone();
        }
        store.settings = incoming;
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        true
    };
    if needs_reapply {
        if let Err(e) = reapply_active_profile(&state).await {
            return err_resp(StatusCode::BAD_REQUEST, format!("配置校验/应用失败: {}", e));
        }
    }
    let s = state.store.read().await.settings.clone();
    Json(settings_public_json(&s)).into_response()
}

// --- Profiles ---

async fn list_profiles(State(state): State<AppState>) -> impl IntoResponse {
    let store = state.store.read().await;
    let active_id = store.active_profile_id.clone();
    Json(serde_json::json!({
        "active_profile_id": active_id,
        "profiles": store.profiles,
    }))
}

#[derive(Deserialize)]
struct CreateProfileReq {
    name: String,
    #[serde(rename = "type")]
    profile_type: ProfileType,
    url: Option<String>,
    home: Option<String>,
    desc: Option<String>,
    user_agent: Option<String>,
    update_interval_minutes: Option<u64>,
    allow_auto_update: Option<bool>,
    self_proxy: Option<bool>,
    custom_proxy: Option<String>,
    content: Option<String>,
    collection: Option<CollectionConfig>,
    enable_global_enhancements: Option<bool>,
    activate: Option<bool>,
}

async fn create_profile(
    State(state): State<AppState>,
    Json(req): Json<CreateProfileReq>,
) -> Response {
    let id = Uuid::new_v4().to_string();
    let mut meta = ProfileMeta {
        id: id.clone(),
        name: req.name.trim().to_string(),
        profile_type: req.profile_type.clone(),
        url: req.url.filter(|s| !s.trim().is_empty()),
        home: req.home.filter(|s| !s.trim().is_empty()),
        desc: req.desc.unwrap_or_default(),
        user_agent: req
            .user_agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "clash-verge/v2.6.0".to_string()),
        update_interval_minutes: req.update_interval_minutes.unwrap_or(1440),
        allow_auto_update: req.allow_auto_update.unwrap_or(true),
        self_proxy: req.self_proxy.unwrap_or(false),
        custom_proxy: req.custom_proxy.filter(|s| !s.trim().is_empty()),
        collection: if req.profile_type == ProfileType::Collection {
            Some(req.collection.unwrap_or_default())
        } else {
            None
        },
        enable_global_enhancements: req.enable_global_enhancements.unwrap_or(true),
        ..Default::default()
    };

    if meta.name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "名称不能为空");
    }

    if let Some(content) = req.content {
        if let Ok(doc) = serde_yaml::from_str::<YamlValue>(&content) {
            meta.node_count = count_proxies(&doc);
        }
        if let Err(e) = state.paths.write_profile_yaml(&id, &content) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }

    if let Err(e) = state
        .paths
        .write_enhancement_set(&id, &EnhancementSet::with_defaults())
    {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    {
        let mut store = state.store.write().await;
        store.profiles.push(meta.clone());
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }

    // For remote profiles, immediately attempt initial download;
    // for collections, compose immediately from existing cached sources (instant!).
    if meta.profile_type == ProfileType::Remote && meta.url.is_some() {
        if let Ok(updated) = refresh_profile(&state, &id).await {
            meta = updated;
        }
    } else if meta.profile_type == ProfileType::Collection {
        if let Ok((_, count)) = compose_profile_yaml(&state, &id).await {
            let mut store = state.store.write().await;
            if let Some(p) = store.profiles.iter_mut().find(|p| p.id == id) {
                p.node_count = count;
                p.updated_at = Some(crate::config::now_ts());
                meta = p.clone();
            }
            let _ = state.paths.save_store(&store);
        }
    }

    if req.activate.unwrap_or(false) {
        let _ = activate_profile(&state, &id).await;
    }

    Json(meta).into_response()
}

async fn get_profile(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let store = state.store.read().await;
    let Some(meta) = store.profiles.iter().find(|p| p.id == id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "profile not found");
    };
    let content = state.paths.read_profile_yaml(&id);
    Json(serde_json::json!({ "meta": meta, "content": content })).into_response()
}

#[derive(Deserialize)]
struct UpdateProfileReq {
    name: Option<String>,
    url: Option<String>,
    home: Option<String>,
    desc: Option<String>,
    user_agent: Option<String>,
    update_interval_minutes: Option<u64>,
    allow_auto_update: Option<bool>,
    self_proxy: Option<bool>,
    custom_proxy: Option<String>,
    content: Option<String>,
    collection: Option<CollectionConfig>,
    enable_global_enhancements: Option<bool>,
}

async fn update_profile(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateProfileReq>,
) -> Response {
    let (updated, is_active) = {
        let mut store = state.store.write().await;
        let is_active = store.active_profile_id.as_deref() == Some(id.as_str());
        let Some(p) = store.profiles.iter_mut().find(|p| p.id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "profile not found");
        };
        if let Some(v) = req.name {
            p.name = v;
        }
        if let Some(v) = req.url {
            p.url = if v.trim().is_empty() { None } else { Some(v) };
        }
        if let Some(v) = req.home {
            p.home = if v.trim().is_empty() { None } else { Some(v) };
        }
        if let Some(v) = req.desc {
            p.desc = v;
        }
        if let Some(v) = req.user_agent {
            p.user_agent = v;
        }
        if let Some(v) = req.update_interval_minutes {
            p.update_interval_minutes = v;
        }
        if let Some(v) = req.allow_auto_update {
            p.allow_auto_update = v;
        }
        if let Some(v) = req.self_proxy {
            p.self_proxy = v;
        }
        if let Some(v) = req.custom_proxy {
            p.custom_proxy = if v.trim().is_empty() { None } else { Some(v) };
        }
        if let Some(v) = req.collection {
            p.collection = Some(v);
        }
        if let Some(v) = req.enable_global_enhancements {
            p.enable_global_enhancements = v;
        }
        if let Some(content) = req.content {
            if let Ok(doc) = serde_yaml::from_str::<YamlValue>(&content) {
                p.node_count = count_proxies(&doc);
            }
            if let Err(e) = state.paths.write_profile_yaml(&id, &content) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
        }
        let cloned = p.clone();
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        (cloned, is_active)
    };

    if is_active {
        if let Err(e) = activate_profile(&state, &id).await {
            return err_resp(StatusCode::BAD_REQUEST, format!("应用失败: {}", e));
        }
    }
    reapply_running_instances_for_profile(&state, &id).await;
    Json(updated).into_response()
}

async fn delete_profile(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let mut store = state.store.write().await;
    if store.active_profile_id.as_deref() == Some(id.as_str()) {
        return err_resp(StatusCode::BAD_REQUEST, "不能删除当前激活的配置，请先切换到其他配置");
    }
    store.profiles.retain(|p| p.id != id);
    state.paths.delete_profile_files(&id);
    if let Err(e) = state.paths.save_store(&store) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn post_activate_profile(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match activate_profile(&state, &id).await {
        Ok(node_count) => Json(serde_json::json!({ "ok": true, "node_count": node_count })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn post_refresh_profile(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match refresh_profile(&state, &id).await {
        Ok(meta) => Json(meta).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn get_profile_preview(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match compose_profile_yaml(&state, &id).await {
        Ok((doc, node_count)) => {
            let yaml = serde_yaml::to_string(&doc).unwrap_or_default();
            Json(serde_json::json!({ "node_count": node_count, "yaml": yaml })).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_profile_enhancements(State(state): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    Json(state.paths.read_enhancement_set(&id))
}

async fn put_profile_enhancements(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(set): Json<EnhancementSet>,
) -> Response {
    let prev = state.paths.read_enhancement_set(&id);
    if let Err(e) = state.paths.write_enhancement_set(&id, &set) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let is_active = state.store.read().await.active_profile_id.as_deref() == Some(id.as_str());
    if is_active {
        if let Err(e) = activate_profile(&state, &id).await {
            let _ = state.paths.write_enhancement_set(&id, &prev);
            return err_resp(StatusCode::BAD_REQUEST, format!("覆写校验失败，已回滚: {}", e));
        }
    }
    reapply_running_instances_for_profile(&state, &id).await;
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn get_global_enhancements(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.store.read().await.global_enhancements.clone())
}

async fn put_global_enhancements(
    State(state): State<AppState>,
    Json(set): Json<EnhancementSet>,
) -> Response {
    let prev = {
        let mut store = state.store.write().await;
        let prev = store.global_enhancements.clone();
        store.global_enhancements = set;
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        prev
    };
    if let Err(e) = reapply_active_profile(&state).await {
        let mut store = state.store.write().await;
        store.global_enhancements = prev;
        let _ = state.paths.save_store(&store);
        return err_resp(StatusCode::BAD_REQUEST, format!("全局覆写校验失败，已回滚: {}", e));
    }
    reapply_all_running_instances(&state).await;
    Json(serde_json::json!({ "ok": true })).into_response()
}

// --- Rules detail / MATCH / Templates / Simulator ---

async fn get_profile_rules_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match get_rules_detail(&state, &id).await {
        Ok(detail) => Json(detail).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct MatchGroupReq {
    group: String,
}

async fn put_profile_match_group(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MatchGroupReq>,
) -> Response {
    match set_profile_match_group(&state, &id, &req.group).await {
        Ok(_) => Json(serde_json::json!({ "ok": true, "group": req.group })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct ApplyTemplateReq {
    template: String,
}

async fn post_apply_rule_template(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ApplyTemplateReq>,
) -> Response {
    match apply_rule_template(&state, &id, &req.template).await {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct RuleTestReq {
    target: String,
    port: Option<u16>,
    process: Option<String>,
}

async fn post_test_profile_rules(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RuleTestReq>,
) -> Response {
    match get_rules_detail(&state, &id).await {
        Ok(detail) => {
            let res = simulate_rules(
                &detail.rules,
                &req.target,
                req.port,
                req.process.as_deref(),
                &state.paths.mihomo_home(),
            );
            Json(res).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

// --- Rule Providers (global library) ---

async fn list_rule_providers(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.store.read().await.rule_providers.clone())
}

async fn list_rule_provider_presets() -> impl IntoResponse {
    Json(builtin_rule_provider_presets())
}

#[derive(Deserialize)]
struct AddPresetReq {
    name: String,
}

async fn add_rule_provider_preset(
    State(state): State<AppState>,
    Json(req): Json<AddPresetReq>,
) -> Response {
    let presets = builtin_rule_provider_presets();
    let Some(preset) = presets.into_iter().find(|p| p.name == req.name) else {
        return err_resp(StatusCode::NOT_FOUND, "preset not found");
    };
    let created = {
        let mut store = state.store.write().await;
        if let Some(existing) = store.rule_providers.iter().find(|p| p.name == preset.name) {
            return Json(existing.clone()).into_response();
        }
        store.rule_providers.push(preset.clone());
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        preset
    };
    let _ = reapply_active_profile(&state).await;
    Json(created).into_response()
}

async fn create_rule_provider(
    State(state): State<AppState>,
    Json(mut item): Json<RuleProviderItem>,
) -> Response {
    item.name = item.name.trim().to_string();
    item.url = item.url.trim().to_string();
    if item.name.is_empty() || item.url.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "名称和 URL 不能为空");
    }
    item.id = Uuid::new_v4().to_string();
    {
        let mut store = state.store.write().await;
        if store.rule_providers.iter().any(|p| p.name == item.name) {
            return err_resp(StatusCode::BAD_REQUEST, "同名规则集已存在");
        }
        store.rule_providers.push(item.clone());
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(item).into_response()
}

async fn update_rule_provider(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(incoming): Json<RuleProviderItem>,
) -> Response {
    let updated = {
        let mut store = state.store.write().await;
        let Some(rp) = store.rule_providers.iter_mut().find(|p| p.id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "rule provider not found");
        };
        rp.name = incoming.name.trim().to_string();
        rp.enabled = incoming.enabled;
        rp.behavior = incoming.behavior;
        rp.format = incoming.format;
        rp.url = incoming.url.trim().to_string();
        rp.interval = incoming.interval.max(300);
        rp.desc = incoming.desc;
        let cloned = rp.clone();
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        cloned
    };
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(updated).into_response()
}

async fn delete_rule_provider(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    {
        let mut store = state.store.write().await;
        store.rule_providers.retain(|p| p.id != id);
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(serde_json::json!({ "ok": true })).into_response()
}

// --- Custom Proxy Groups (region / keyword auto-select) ---

async fn active_base_proxy_names(state: &AppState) -> Vec<String> {
    let active_id = state.store.read().await.active_profile_id.clone();
    let Some(aid) = active_id else {
        return Vec::new();
    };
    let Ok((doc, _)) = compose_profile_yaml(state, &aid).await else {
        return Vec::new();
    };
    extract_proxy_names(&doc)
}

async fn list_custom_groups(State(state): State<AppState>) -> impl IntoResponse {
    let (mut groups, active_id, takeover) = {
        let s = state.store.read().await;
        (
            s.custom_groups.clone(),
            s.active_profile_id.clone(),
            s.settings.groups_takeover,
        )
    };
    groups.sort_by_key(|g| g.sort_order);
    let (candidates, existing_groups) = match active_id.as_deref() {
        Some(aid) => collect_profile_candidates(&state, aid).await,
        None => (Vec::new(), Vec::new()),
    };
    let mut avail: std::collections::HashSet<String> = existing_groups.into_iter().collect();
    for g in &groups {
        avail.insert(g.name.trim().to_string());
    }
    let _ = takeover;
    let list: Vec<_> = groups
        .into_iter()
        .map(|g| {
            let res = resolve_group_members(&g, &candidates, &avail);
            match res {
                Ok(r) => serde_json::json!({
                    "group": g,
                    "match_count": r.ordered.len(),
                    "matched_nodes": r.ordered,
                    "included_groups_count": r.included_groups.len(),
                    "manual_nodes_count": r.manual_nodes.len(),
                    "dynamic_nodes_count": r.dynamic_nodes.len(),
                    "skipped_empty": r.ordered.is_empty(),
                    "match_error": null,
                }),
                Err(e) => serde_json::json!({
                    "group": g,
                    "match_count": 0,
                    "matched_nodes": [],
                    "included_groups_count": 0,
                    "manual_nodes_count": 0,
                    "dynamic_nodes_count": 0,
                    "skipped_empty": true,
                    "match_error": e,
                }),
            }
        })
        .collect();
    Json(list)
}

async fn get_custom_group_candidates(State(state): State<AppState>) -> impl IntoResponse {
    let (active_id, sources, instances, profiles, custom_group_names, takeover) = {
        let s = state.store.read().await;
        let srcs: Vec<_> = s
            .profiles
            .iter()
            .filter(|p| !matches!(p.profile_type, crate::config::ProfileType::Collection))
            .map(|p| serde_json::json!({ "id": p.id, "name": p.name }))
            .collect();
        let insts: Vec<_> = s
            .instances
            .iter()
            .map(|i| serde_json::json!({ "id": i.id, "name": i.name, "engine": i.engine }))
            .collect();
        let profs: Vec<_> = s
            .profiles
            .iter()
            .map(|p| serde_json::json!({ "id": p.id, "name": p.name, "type": p.profile_type }))
            .collect();
        let cgn: Vec<String> = s.custom_groups.iter().map(|g| g.name.clone()).collect();
        (
            s.active_profile_id.clone(),
            srcs,
            insts,
            profs,
            cgn,
            s.settings.groups_takeover,
        )
    };
    let (nodes, mut existing_groups) = match active_id.as_deref() {
        Some(aid) => collect_profile_candidates(&state, aid).await,
        None => (Vec::new(), Vec::new()),
    };
    for name in custom_group_names {
        if !existing_groups.iter().any(|x| x == &name) {
            existing_groups.push(name);
        }
    }
    Json(serde_json::json!({
        "nodes": nodes,
        "sources": sources,
        "existing_groups": existing_groups,
        "instances": instances,
        "profiles": profiles,
        "groups_takeover": takeover,
    }))
}

async fn list_custom_group_presets(State(state): State<AppState>) -> impl IntoResponse {
    let presets = builtin_custom_group_presets();
    let all_nodes = active_base_proxy_names(&state).await;
    let list: Vec<_> = presets
        .into_iter()
        .map(|p| {
            let count = match_nodes_for_group(&p, &all_nodes)
                .map(|v| v.len())
                .unwrap_or(0);
            serde_json::json!({
                "preset": p,
                "match_count": count,
            })
        })
        .collect();
    Json(list)
}

#[derive(Deserialize)]
struct AddGroupPresetReq {
    name: String,
}

async fn add_custom_group_preset(
    State(state): State<AppState>,
    Json(req): Json<AddGroupPresetReq>,
) -> Response {
    let presets = builtin_custom_group_presets();
    let Some(mut preset) = presets.into_iter().find(|p| p.name == req.name) else {
        return err_resp(StatusCode::NOT_FOUND, "preset not found");
    };
    let created = {
        let mut store = state.store.write().await;
        if let Some(existing) = store.custom_groups.iter().find(|g| g.name == preset.name) {
            return Json(existing.clone()).into_response();
        }
        let next_order = store.custom_groups.iter().map(|g| g.sort_order).max().unwrap_or(-1) + 1;
        preset.sort_order = next_order;
        store.custom_groups.push(preset.clone());
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        preset
    };
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(created).into_response()
}

async fn preview_custom_group(
    State(state): State<AppState>,
    Json(group): Json<CustomGroupConfig>,
) -> Response {
    let (active_id, custom_names) = {
        let s = state.store.read().await;
        (
            s.active_profile_id.clone(),
            s.custom_groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>(),
        )
    };
    let (candidates, existing_groups) = match active_id.as_deref() {
        Some(aid) => collect_profile_candidates(&state, aid).await,
        None => (Vec::new(), Vec::new()),
    };
    let mut avail: std::collections::HashSet<String> = existing_groups.into_iter().collect();
    avail.extend(custom_names);
    match resolve_group_members(&group, &candidates, &avail) {
        Ok(resolved) => Json(serde_json::json!({
            "match_count": resolved.ordered.len(),
            "matched_nodes": resolved.ordered,
            "included_groups": resolved.included_groups,
            "manual_nodes": resolved.manual_nodes,
            "dynamic_nodes": resolved.dynamic_nodes,
            "skipped_empty": resolved.ordered.is_empty(),
            "total_nodes": candidates.len(),
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct ReorderGroupsReq {
    ids: Vec<String>,
}

async fn reorder_custom_groups(
    State(state): State<AppState>,
    Json(req): Json<ReorderGroupsReq>,
) -> Response {
    {
        let mut store = state.store.write().await;
        let order_map: std::collections::HashMap<&str, i32> = req
            .ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i as i32))
            .collect();
        let mut tail = req.ids.len() as i32;
        for g in &mut store.custom_groups {
            if let Some(&pos) = order_map.get(g.id.as_str()) {
                g.sort_order = pos;
            } else {
                g.sort_order = tail;
                tail += 1;
            }
        }
        store.custom_groups.sort_by_key(|g| g.sort_order);
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct TakeoverReq {
    enable: bool,
}

async fn toggle_groups_takeover(
    State(state): State<AppState>,
    Json(req): Json<TakeoverReq>,
) -> Response {
    {
        let mut store = state.store.write().await;
        if req.enable && !store.settings.groups_takeover {
            // Materialize the 4 built-in groups if missing so takeover is seamless
            let cc = store
                .active_profile_id
                .as_deref()
                .and_then(|aid| store.profiles.iter().find(|p| p.id == aid))
                .and_then(|p| p.collection.clone())
                .unwrap_or_default();
            let existing_custom_names: Vec<String> = store
                .custom_groups
                .iter()
                .filter(|g| g.enabled)
                .map(|g| g.name.clone())
                .collect();
            let base_interval = if cc.test_interval == 0 { 120 } else { cc.test_interval.max(30) };
            let base_url = if cc.test_url.trim().is_empty() {
                "https://www.gstatic.com/generate_204".to_string()
            } else {
                cc.test_url.clone()
            };
            let match_target = match cc.default_match_group.as_str() {
                "自动选择" | "负载均衡" | "故障转移" | "手动选择" => cc.default_match_group.as_str(),
                _ => "手动选择",
            };
            let mk_builtin = |name: &str, gtype: &str, sort: i32| {
                let mut inc = Vec::new();
                if name == "手动选择" {
                    inc.push("自动选择".to_string());
                    inc.push("负载均衡".to_string());
                    inc.push("故障转移".to_string());
                    for cn in &existing_custom_names {
                        if !["手动选择", "自动选择", "负载均衡", "故障转移"].contains(&cn.as_str()) {
                            inc.push(cn.clone());
                        }
                    }
                    inc.push("DIRECT".to_string());
                }
                CustomGroupConfig {
                    id: Uuid::new_v4().to_string(),
                    name: name.to_string(),
                    enabled: true,
                    group_type: gtype.to_string(),
                    include_all: true,
                    include_groups: inc,
                    url: base_url.clone(),
                    interval: base_interval,
                    tolerance: cc.test_tolerance,
                    lazy: cc.test_lazy,
                    timeout: cc.test_timeout,
                    max_failed_times: cc.test_max_failed_times,
                    expected_status: cc.test_expected_status.clone(),
                    interrupt_exist_connections: cc.test_interrupt_exist_connections,
                    idle_timeout: cc.test_idle_timeout,
                    inject_into_select: false,
                    is_default_match: name == match_target,
                    sort_order: sort,
                    ..Default::default()
                }
            };
            let builtins = vec![
                mk_builtin("手动选择", "select", 0),
                mk_builtin("自动选择", "url-test", 1),
                mk_builtin("负载均衡", "load-balance", 2),
                mk_builtin("故障转移", "fallback", 3),
            ];
            let mut next_order = 4;
            for g in &mut store.custom_groups {
                if !["手动选择", "自动选择", "负载均衡", "故障转移"].contains(&g.name.as_str()) {
                    g.sort_order = next_order;
                    g.inject_into_select = false;
                    next_order += 1;
                }
            }
            for b in builtins {
                if !store.custom_groups.iter().any(|g| g.name == b.name) {
                    store.custom_groups.push(b);
                }
            }
            store.custom_groups.sort_by_key(|g| g.sort_order);
        }
        store.settings.groups_takeover = req.enable;
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(serde_json::json!({ "ok": true, "groups_takeover": req.enable })).into_response()
}

#[derive(Deserialize)]
struct BatchPresetReq {
    preset: String, // sensitive | balanced | stable
}

async fn batch_apply_group_preset(
    State(state): State<AppState>,
    Json(req): Json<BatchPresetReq>,
) -> Response {
    let (interval, tolerance, timeout, max_failed, lazy, interrupt) = match req.preset.as_str() {
        "sensitive" => (60, 20, 3000, 2, false, true),
        "balanced" => (120, 30, 3000, 2, true, false),
        "stable" => (300, 80, 5000, 5, true, false),
        _ => return err_resp(StatusCode::BAD_REQUEST, "unknown preset"),
    };
    let updated = {
        let mut store = state.store.write().await;
        let mut count = 0usize;
        for g in &mut store.custom_groups {
            if g.group_type != "select" {
                g.interval = interval;
                g.tolerance = tolerance;
                g.timeout = timeout;
                g.max_failed_times = max_failed;
                g.expected_status = "204".to_string();
                g.lazy = lazy;
                g.interrupt_exist_connections = interrupt;
                count += 1;
            }
        }
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        count
    };
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(serde_json::json!({ "ok": true, "updated": updated })).into_response()
}

async fn create_custom_group(
    State(state): State<AppState>,
    Json(mut group): Json<CustomGroupConfig>,
) -> Response {
    group.name = group.name.trim().to_string();
    if group.name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "策略组名称不能为空");
    }
    if let Err(e) = match_nodes_for_group(&group, &[]) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    group.id = Uuid::new_v4().to_string();
    group.expected_status = group.expected_status.trim().to_string();
    if group.group_type != "select" {
        group.interval = group.interval.max(30);
    }
    {
        let mut store = state.store.write().await;
        if store.custom_groups.iter().any(|g| g.name == group.name) {
            return err_resp(StatusCode::BAD_REQUEST, "同名策略组已存在");
        }
        let next_order = store.custom_groups.iter().map(|g| g.sort_order).max().unwrap_or(-1) + 1;
        group.sort_order = next_order;
        let mut candidate_list = store.custom_groups.clone();
        if group.is_default_match {
            for g in &mut candidate_list {
                g.is_default_match = false;
            }
        }
        candidate_list.push(group.clone());
        if let Some(cycle) = detect_group_cycle(&candidate_list) {
            return err_resp(StatusCode::BAD_REQUEST, cycle);
        }
        store.custom_groups = candidate_list;
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    if let Err(e) = reapply_active_profile(&state).await {
        return err_resp(StatusCode::BAD_REQUEST, format!("应用失败: {}", e));
    }
    reapply_all_running_instances(&state).await;
    Json(group).into_response()
}

async fn update_custom_group(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(incoming): Json<CustomGroupConfig>,
) -> Response {
    if incoming.name.trim().is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "策略组名称不能为空");
    }
    if let Err(e) = match_nodes_for_group(&incoming, &[]) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    let updated = {
        let mut store = state.store.write().await;
        if !store.custom_groups.iter().any(|g| g.id == id) {
            return err_resp(StatusCode::NOT_FOUND, "custom group not found");
        }
        let mut candidate_list = store.custom_groups.clone();
        if incoming.is_default_match {
            for g in &mut candidate_list {
                if g.id != id {
                    g.is_default_match = false;
                }
            }
        }
        let new_name = incoming.name.trim().to_string();
        if candidate_list.iter().any(|x| x.id != id && x.name == new_name) {
            return err_resp(StatusCode::BAD_REQUEST, "同名策略组已存在");
        }
        let g = candidate_list.iter_mut().find(|g| g.id == id).unwrap();
        g.name = new_name;
        g.enabled = incoming.enabled;
        g.group_type = incoming.group_type;
        g.pattern = incoming.pattern;
        g.exclude = incoming.exclude;
        g.is_regex = incoming.is_regex;
        g.url = incoming.url;
        g.interval = incoming.interval.max(30);
        g.tolerance = incoming.tolerance;
        g.lazy = incoming.lazy;
        g.timeout = incoming.timeout;
        g.max_failed_times = incoming.max_failed_times;
        g.expected_status = incoming.expected_status.trim().to_string();
        g.interrupt_exist_connections = incoming.interrupt_exist_connections;
        g.idle_timeout = incoming.idle_timeout;
        g.inject_into_select = incoming.inject_into_select;
        g.include_all = incoming.include_all;
        g.source_ids = incoming.source_ids;
        g.protocols = incoming.protocols;
        g.include_groups = incoming.include_groups;
        g.manual_nodes = incoming.manual_nodes;
        g.member_order = incoming.member_order;
        g.strategy = incoming.strategy;
        g.hidden = incoming.hidden;
        g.inject_targets = incoming.inject_targets;
        g.is_default_match = incoming.is_default_match;
        g.scope_instance_ids = incoming.scope_instance_ids;
        g.scope_profile_ids = incoming.scope_profile_ids;
        let cloned = g.clone();
        if let Some(cycle) = detect_group_cycle(&candidate_list) {
            return err_resp(StatusCode::BAD_REQUEST, cycle);
        }
        store.custom_groups = candidate_list;
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        cloned
    };
    if let Err(e) = reapply_active_profile(&state).await {
        return err_resp(StatusCode::BAD_REQUEST, format!("应用失败: {}", e));
    }
    reapply_all_running_instances(&state).await;
    Json(updated).into_response()
}

async fn delete_custom_group(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    {
        let mut store = state.store.write().await;
        store.custom_groups.retain(|g| g.id != id);
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = reapply_active_profile(&state).await;
    reapply_all_running_instances(&state).await;
    Json(serde_json::json!({ "ok": true })).into_response()
}

// --- Manual Nodes ---

async fn list_manual_nodes(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.store.read().await.manual_nodes.clone())
}

#[derive(Deserialize)]
struct ManualNodeReq {
    raw_yaml: String,
    enabled: Option<bool>,
}

async fn create_manual_node(
    State(state): State<AppState>,
    Json(req): Json<ManualNodeReq>,
) -> Response {
    // Support pasting multiple nodes as YAML list ("proxies:" or "- name: ...")
    let parsed_val: YamlValue = match serde_yaml::from_str(&req.raw_yaml) {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, format!("YAML 解析失败: {}", e)),
    };

    let items: Vec<YamlValue> = if let Some(seq) = parsed_val.as_sequence() {
        seq.clone()
    } else if let Some(seq) = parsed_val
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("proxies".to_string())))
        .and_then(|v| v.as_sequence())
    {
        seq.clone()
    } else {
        vec![parsed_val]
    };

    let mut created = Vec::new();
    let mut store = state.store.write().await;
    for item in items {
        let raw = match serde_yaml::to_string(&item) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let Ok((name, protocol, server, port, _)) = parse_manual_node_fields(&raw) else {
            continue;
        };
        let node = ManualNode {
            id: Uuid::new_v4().to_string(),
            name,
            enabled: req.enabled.unwrap_or(true),
            protocol,
            server,
            port,
            raw_yaml: raw,
        };
        created.push(node.clone());
        store.manual_nodes.push(node);
    }
    if created.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "未识别到有效的节点配置（需要包含 name/type/server/port）");
    }
    if let Err(e) = state.paths.save_store(&store) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    drop(store);

    // Reapply if active profile is a collection using manual nodes
    let should_reapply = {
        let store = state.store.read().await;
        store
            .active_profile_id
            .as_ref()
            .and_then(|aid| store.profiles.iter().find(|p| p.id == *aid))
            .map(|p| {
                p.profile_type == ProfileType::Collection
                    && p.collection
                        .as_ref()
                        .map(|c| c.include_manual_nodes)
                        .unwrap_or(false)
            })
            .unwrap_or(false)
    };
    if should_reapply {
        let _ = reapply_active_profile(&state).await;
    }

    Json(created).into_response()
}

async fn update_manual_node(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ManualNodeReq>,
) -> Response {
    let (name, protocol, server, port, _) = match parse_manual_node_fields(&req.raw_yaml) {
        Ok(t) => t,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    let updated = {
        let mut store = state.store.write().await;
        let Some(n) = store.manual_nodes.iter_mut().find(|n| n.id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "node not found");
        };
        n.name = name;
        n.protocol = protocol;
        n.server = server;
        n.port = port;
        n.raw_yaml = req.raw_yaml;
        if let Some(en) = req.enabled {
            n.enabled = en;
        }
        let cloned = n.clone();
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        cloned
    };
    let _ = reapply_active_profile(&state).await;
    Json(updated).into_response()
}

async fn delete_manual_node(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    {
        let mut store = state.store.write().await;
        store.manual_nodes.retain(|n| n.id != id);
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    let _ = reapply_active_profile(&state).await;
    Json(serde_json::json!({ "ok": true })).into_response()
}

// --- Backup & Import ---

async fn get_backup_export(State(state): State<AppState>) -> Response {
    let store = state.store.read().await;
    match export_full_backup(&store, &state.paths) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/zip")
            .header(
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"clash-verge-web-backup-{}.zip\"",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                ),
            )
            .body(axum::body::Body::from(bytes))
            .unwrap(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_backup_import(State(state): State<AppState>, mut mp: Multipart) -> Response {
    while let Ok(Some(field)) = mp.next_field().await {
        if let Ok(bytes) = field.bytes().await {
            match import_full_backup(&state, &bytes).await {
                Ok(v) => {
                    let _ = reapply_active_profile(&state).await;
                    return Json(v).into_response();
                }
                Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
            }
        }
    }
    err_resp(StatusCode::BAD_REQUEST, "请上传备份 zip 文件")
}

async fn post_import_cv_zip(State(state): State<AppState>, mut mp: Multipart) -> Response {
    while let Ok(Some(field)) = mp.next_field().await {
        if let Ok(bytes) = field.bytes().await {
            match import_clash_verge_zip(&state, &bytes).await {
                Ok(v) => return Json(v).into_response(),
                Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
            }
        }
    }
    err_resp(StatusCode::BAD_REQUEST, "请上传 Clash Verge Rev 备份 zip 文件")
}

#[derive(Deserialize)]
struct ImportDirReq {
    path: String,
    skip_stale_days: Option<i64>,
}

async fn post_import_cv_dir(
    State(state): State<AppState>,
    Json(req): Json<ImportDirReq>,
) -> Response {
    let path = PathBuf::from(req.path.trim());
    match import_clash_verge_dir(&state, &path, req.skip_stale_days).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_auto_backups(State(state): State<AppState>) -> impl IntoResponse {
    Json(list_auto_backups(&state.paths))
}

async fn post_run_auto_backup(State(state): State<AppState>) -> Response {
    let store = state.store.read().await;
    let keep = store.settings.auto_backup_keep.max(1);
    match create_auto_backup(&store, &state.paths, keep) {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_auto_backup_download(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Response {
    if !name.starts_with("auto-")
        || !name.ends_with(".zip")
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return err_resp(StatusCode::BAD_REQUEST, "非法备份文件名");
    }
    let p = state.paths.backups_dir().join(&name);
    match std::fs::read(&p) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/zip")
            .header(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", name),
            )
            .body(axum::body::Body::from(bytes))
            .unwrap(),
        Err(_) => err_resp(StatusCode::NOT_FOUND, "backup not found"),
    }
}

async fn delete_auto_backup_route(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Response {
    match delete_auto_backup(&state.paths, &name) {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

fn telemetry_db_info_json(state: &AppState) -> serde_json::Value {
    let (db_bytes, wal_bytes, shm_bytes) = state.telemetry.db_file_sizes();
    serde_json::json!({
        "db_bytes": db_bytes,
        "wal_bytes": wal_bytes,
        "shm_bytes": shm_bytes,
        "total_bytes": db_bytes + wal_bytes + shm_bytes,
    })
}

async fn get_telemetry_db_info(State(state): State<AppState>) -> impl IntoResponse {
    Json(telemetry_db_info_json(&state))
}

async fn post_telemetry_compact(State(state): State<AppState>) -> impl IntoResponse {
    state.telemetry.request_compact();
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    Json(serde_json::json!({
        "ok": true,
        "info": telemetry_db_info_json(&state),
    }))
}

// --- MCP Management ---

fn mcp_token_public_json(t: &McpTokenRecord) -> serde_json::Value {
    serde_json::json!({
        "id": t.id,
        "name": t.name,
        "token_prefix": t.token_prefix,
        "enabled": t.enabled,
        "created_at": t.created_at,
        "last_used_at": t.last_used_at,
    })
}

async fn list_mcp_tokens(State(state): State<AppState>) -> impl IntoResponse {
    let store = state.store.read().await;
    let items: Vec<_> = store.mcp_tokens.iter().map(mcp_token_public_json).collect();
    Json(items)
}

#[derive(Deserialize)]
struct CreateMcpTokenReq {
    name: String,
}

async fn create_mcp_token(
    State(state): State<AppState>,
    Json(req): Json<CreateMcpTokenReq>,
) -> Response {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Token 名称不能为空");
    }
    let raw_token = format!(
        "cvw_{}{}",
        Uuid::new_v4().simple(),
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let prefix = raw_token.chars().take(12).collect::<String>();
    let record = McpTokenRecord {
        id: format!("mcp-{}", &Uuid::new_v4().simple().to_string()[..8]),
        name,
        token_prefix: prefix,
        token_hash: hash_mcp_token(&raw_token),
        enabled: true,
        created_at: crate::config::now_ts(),
        last_used_at: None,
    };
    {
        let mut store = state.store.write().await;
        store.mcp_tokens.push(record.clone());
        if let Err(e) = state.paths.save_store(&store) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }
    Json(serde_json::json!({
        "token": raw_token,
        "record": mcp_token_public_json(&record),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct UpdateMcpTokenReq {
    name: Option<String>,
    enabled: Option<bool>,
}

async fn update_mcp_token(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateMcpTokenReq>,
) -> Response {
    let mut store = state.store.write().await;
    let Some(tk) = store.mcp_tokens.iter_mut().find(|t| t.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "MCP token not found");
    };
    if let Some(n) = req.name.filter(|s| !s.trim().is_empty()) {
        tk.name = n.trim().to_string();
    }
    if let Some(en) = req.enabled {
        tk.enabled = en;
    }
    let out = mcp_token_public_json(tk);
    if let Err(e) = state.paths.save_store(&store) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(out).into_response()
}

async fn delete_mcp_token(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let mut store = state.store.write().await;
    store.mcp_tokens.retain(|t| t.id != id);
    if let Err(e) = state.paths.save_store(&store) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct McpAuditQuery {
    limit: Option<usize>,
}

async fn get_mcp_audit(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<McpAuditQuery>,
) -> impl IntoResponse {
    let limit = q.limit.unwrap_or(100).min(500);
    let tel = state.telemetry.clone();
    let rows = tokio::task::spawn_blocking(move || tel.query_mcp_audit(limit))
        .await
        .unwrap_or_default();
    Json(rows)
}

async fn delete_mcp_audit(State(state): State<AppState>) -> impl IntoResponse {
    state.telemetry.clear_mcp_audit();
    Json(serde_json::json!({ "ok": true }))
}

// --- Telemetry & Logs History (instance-aware) ---

#[derive(Deserialize)]
struct TrafficQuery {
    window: Option<String>,
    instance: Option<String>,
}

async fn get_telemetry_traffic(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<TrafficQuery>,
) -> impl IntoResponse {
    let win = q.window.unwrap_or_else(|| "5m".to_string());
    let iid = norm_inst(q.instance);
    let now = crate::config::now_ts();
    let ws_connected = state.telemetry.get_live(&iid).await.ws_connected;
    let tel = state.telemetry.clone();
    let w_clone = win.clone();
    let iid_clone = iid.clone();
    let points =
        tokio::task::spawn_blocking(move || tel.query_traffic(&iid_clone, &w_clone, now))
            .await
            .unwrap_or_default();

    let peak_up = points.iter().map(|p| p.up).max().unwrap_or(0);
    let peak_down = points.iter().map(|p| p.down).max().unwrap_or(0);
    let avg_up = if points.is_empty() {
        0
    } else {
        points.iter().map(|p| p.up).sum::<u64>() / (points.len() as u64)
    };
    let avg_down = if points.is_empty() {
        0
    } else {
        points.iter().map(|p| p.down).sum::<u64>() / (points.len() as u64)
    };
    Json(serde_json::json!({
        "instance_id": iid,
        "window": win,
        "points": points,
        "peak_up": peak_up,
        "peak_down": peak_down,
        "avg_up": avg_up,
        "avg_down": avg_down,
        "ws_connected": ws_connected,
    }))
}

async fn get_telemetry_summary(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<InstanceQuery>,
) -> impl IntoResponse {
    let iid = norm_inst(q.instance);
    let today_key = chrono::Local::now().format("%Y-%m-%d").to_string();
    let tel = state.telemetry.clone();
    let iid_clone = iid.clone();
    let daily = tokio::task::spawn_blocking(move || tel.query_daily(&iid_clone))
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
    let live = state.telemetry.get_live(&iid).await;
    Json(serde_json::json!({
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
}

#[derive(Deserialize)]
struct LogsQuery {
    source: Option<String>,
    level: Option<String>,
    q: Option<String>,
    limit: Option<usize>,
    instance: Option<String>,
}

fn read_process_log_tail(path: &std::path::Path, limit: usize) -> Vec<crate::telemetry::LogRecord> {
    let Ok(txt) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let lines: Vec<&str> = txt.lines().rev().take(limit).collect();
    let mut out = Vec::new();
    for (i, line) in lines.into_iter().rev().enumerate() {
        let low = line.to_ascii_lowercase();
        let level = if low.contains("level=error") || low.contains("error") {
            "error"
        } else if low.contains("level=warning") || low.contains("warn") {
            "warning"
        } else if low.contains("level=debug") {
            "debug"
        } else {
            "info"
        };
        out.push(crate::telemetry::LogRecord {
            id: (i + 1) as u64,
            ts: crate::config::now_ts(),
            level: level.to_string(),
            payload: line.to_string(),
        });
    }
    out
}

async fn instance_process_log_path(state: &AppState, iid: &str) -> std::path::PathBuf {
    let engine = state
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
    state.paths.instance_home(iid).join(fname)
}

async fn get_logs_history(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<LogsQuery>,
) -> impl IntoResponse {
    let source = q.source.unwrap_or_else(|| "mihomo".to_string());
    let iid = norm_inst(q.instance);
    let limit = q.limit.unwrap_or(500).min(2000);
    let level_filter = q.level.unwrap_or_else(|| "all".to_string());
    let keyword = q.q.unwrap_or_default();

    if source == "process" {
        let lp = instance_process_log_path(&state, &iid).await;
        let records = read_process_log_tail(&lp, 2000);
        let mut counts = serde_json::json!({
            "debug": 0,
            "info": 0,
            "warning": 0,
            "error": 0,
            "total": records.len(),
        });
        for r in &records {
            if let Some(c) = counts.get_mut(&r.level).and_then(|v| v.as_u64()) {
                counts[&r.level] = serde_json::json!(c + 1);
            }
        }
        let kw_low = keyword.to_ascii_lowercase();
        let filtered: Vec<_> = records
            .into_iter()
            .filter(|r| level_filter == "all" || r.level == level_filter)
            .filter(|r| kw_low.is_empty() || r.payload.to_ascii_lowercase().contains(&kw_low))
            .rev()
            .take(limit)
            .collect();
        return Json(serde_json::json!({
            "instance_id": iid,
            "source": source,
            "counts": counts,
            "logs": filtered,
        }));
    }

    let tel = state.telemetry.clone();
    let iid_clone = iid.clone();
    let (counts, logs) = tokio::task::spawn_blocking(move || {
        tel.query_logs(&iid_clone, &level_filter, &keyword, limit)
    })
    .await
    .unwrap_or_else(|_| {
        (
            crate::telemetry::LogCounts {
                debug: 0,
                info: 0,
                warning: 0,
                error: 0,
                total: 0,
            },
            Vec::new(),
        )
    });

    Json(serde_json::json!({
        "instance_id": iid,
        "source": source,
        "counts": counts,
        "logs": logs,
    }))
}

#[derive(Deserialize)]
struct LogSourceQuery {
    source: Option<String>,
    instance: Option<String>,
}

async fn delete_logs_clear(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<LogSourceQuery>,
) -> impl IntoResponse {
    let source = q.source.unwrap_or_else(|| "mihomo".to_string());
    let iid = norm_inst(q.instance);
    if source == "process" {
        let p = instance_process_log_path(&state, &iid).await;
        let _ = std::fs::write(p, b"");
    } else {
        state.telemetry.clear_logs(&iid);
    }
    Json(serde_json::json!({ "ok": true }))
}

async fn get_logs_download(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<LogSourceQuery>,
) -> Response {
    let source = q.source.unwrap_or_else(|| "mihomo".to_string());
    let iid = norm_inst(q.instance);
    let text = if source == "process" {
        let p = instance_process_log_path(&state, &iid).await;
        std::fs::read_to_string(p).unwrap_or_default()
    } else {
        let tel = state.telemetry.clone();
        let iid_clone = iid.clone();
        tokio::task::spawn_blocking(move || tel.export_logs_text(&iid_clone))
            .await
            .unwrap_or_default()
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"clash-verge-web-{}-{}.log\"", iid, source),
        )
        .body(axum::body::Body::from(text))
        .unwrap()
}
