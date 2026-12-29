use crate::config::{AppSettings, InstanceConfig};
use crate::rules_engine::parse_rule_parts;
use serde_json::{json, Map, Value as JsonValue};
use serde_yaml::Value as YamlValue;
use std::collections::HashSet;

pub struct CompileResult {
    pub json: JsonValue,
    pub warnings: Vec<String>,
    pub node_count: usize,
    pub remote_rulesets: Vec<(String, String)>, // (tag, url)
}

fn ys(m: &serde_yaml::Mapping, key: &str) -> Option<String> {
    m.get(YamlValue::String(key.to_string())).and_then(|v| {
        if let Some(s) = v.as_str() {
            Some(s.to_string())
        } else if let Some(n) = v.as_i64() {
            Some(n.to_string())
        } else if let Some(n) = v.as_u64() {
            Some(n.to_string())
        } else {
            None
        }
    })
}

fn yb(m: &serde_yaml::Mapping, key: &str) -> bool {
    m.get(YamlValue::String(key.to_string()))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn yu16(m: &serde_yaml::Mapping, key: &str) -> Option<u16> {
    m.get(YamlValue::String(key.to_string()))
        .and_then(|v| v.as_u64())
        .map(|n| n as u16)
}

fn build_tls_and_transport(m: &serde_yaml::Mapping, out: &mut Map<String, JsonValue>) {
    let tls_enabled = yb(m, "tls")
        || matches!(
            ys(m, "type").as_deref(),
            Some("trojan") | Some("hysteria2") | Some("tuic") | Some("anytls")
        );
    if tls_enabled {
        let mut tls = Map::new();
        tls.insert("enabled".to_string(), json!(true));
        if let Some(sni) = ys(m, "servername").or_else(|| ys(m, "sni")) {
            tls.insert("server_name".to_string(), json!(sni));
        }
        if yb(m, "skip-cert-verify") {
            tls.insert("insecure".to_string(), json!(true));
        }
        if let Some(alpn) = m
            .get(YamlValue::String("alpn".to_string()))
            .and_then(|v| v.as_sequence())
        {
            let arr: Vec<JsonValue> = alpn
                .iter()
                .filter_map(|x| x.as_str().map(|s| json!(s)))
                .collect();
            if !arr.is_empty() {
                tls.insert("alpn".to_string(), JsonValue::Array(arr));
            }
        }
        if let Some(fp) = ys(m, "client-fingerprint") {
            tls.insert(
                "utls".to_string(),
                json!({ "enabled": true, "fingerprint": fp }),
            );
        }
        if let Some(ro) = m
            .get(YamlValue::String("reality-opts".to_string()))
            .and_then(|v| v.as_mapping())
        {
            let mut reality = Map::new();
            reality.insert("enabled".to_string(), json!(true));
            if let Some(pk) = ys(ro, "public-key") {
                reality.insert("public_key".to_string(), json!(pk));
            }
            if let Some(sid) = ys(ro, "short-id") {
                reality.insert("short_id".to_string(), json!(sid));
            }
            tls.insert("reality".to_string(), JsonValue::Object(reality));
        }
        out.insert("tls".to_string(), JsonValue::Object(tls));
    }

    match ys(m, "network").as_deref() {
        Some("ws") => {
            let mut tr = Map::new();
            tr.insert("type".to_string(), json!("ws"));
            if let Some(ws) = m
                .get(YamlValue::String("ws-opts".to_string()))
                .and_then(|v| v.as_mapping())
            {
                if let Some(p) = ys(ws, "path") {
                    tr.insert("path".to_string(), json!(p));
                }
                if let Some(hdrs) = ws
                    .get(YamlValue::String("headers".to_string()))
                    .and_then(|v| v.as_mapping())
                {
                    let mut hm = Map::new();
                    for (k, v) in hdrs {
                        if let (Some(ks), Some(vs)) = (k.as_str(), v.as_str()) {
                            hm.insert(ks.to_string(), json!(vs));
                        }
                    }
                    if !hm.is_empty() {
                        tr.insert("headers".to_string(), JsonValue::Object(hm));
                    }
                }
            }
            out.insert("transport".to_string(), JsonValue::Object(tr));
        }
        Some("grpc") => {
            let mut tr = Map::new();
            tr.insert("type".to_string(), json!("grpc"));
            if let Some(go) = m
                .get(YamlValue::String("grpc-opts".to_string()))
                .and_then(|v| v.as_mapping())
            {
                if let Some(sn) = ys(go, "grpc-service-name") {
                    tr.insert("service_name".to_string(), json!(sn));
                }
            }
            out.insert("transport".to_string(), JsonValue::Object(tr));
        }
        _ => {}
    }
}

fn convert_proxy_to_outbound(m: &serde_yaml::Mapping) -> Result<JsonValue, String> {
    let name = ys(m, "name").ok_or("缺少 name")?;
    let ptype = ys(m, "type").ok_or("缺少 type")?.to_ascii_lowercase();
    let server = ys(m, "server").ok_or("缺少 server")?;
    let port = yu16(m, "port").ok_or("缺少 port")?;

    let mut out = Map::new();
    out.insert("tag".to_string(), json!(name));
    out.insert("server".to_string(), json!(server));
    out.insert("server_port".to_string(), json!(port));

    match ptype.as_str() {
        "ss" | "shadowsocks" => {
            out.insert("type".to_string(), json!("shadowsocks"));
            let method = ys(m, "cipher").ok_or("SS 缺少 cipher")?;
            let password = ys(m, "password").unwrap_or_default();
            out.insert("method".to_string(), json!(method));
            out.insert("password".to_string(), json!(password));
        }
        "vmess" => {
            out.insert("type".to_string(), json!("vmess"));
            out.insert("uuid".to_string(), json!(ys(m, "uuid").ok_or("VMess 缺少 uuid")?));
            out.insert(
                "security".to_string(),
                json!(ys(m, "cipher").unwrap_or_else(|| "auto".to_string())),
            );
            let alter_id = m
                .get(YamlValue::String("alterId".to_string()))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            out.insert("alter_id".to_string(), json!(alter_id));
            build_tls_and_transport(m, &mut out);
        }
        "vless" => {
            out.insert("type".to_string(), json!("vless"));
            out.insert("uuid".to_string(), json!(ys(m, "uuid").ok_or("VLESS 缺少 uuid")?));
            if let Some(flow) = ys(m, "flow") {
                if !flow.is_empty() {
                    out.insert("flow".to_string(), json!(flow));
                }
            }
            build_tls_and_transport(m, &mut out);
        }
        "trojan" => {
            out.insert("type".to_string(), json!("trojan"));
            out.insert("password".to_string(), json!(ys(m, "password").unwrap_or_default()));
            build_tls_and_transport(m, &mut out);
        }
        "hysteria2" => {
            out.insert("type".to_string(), json!("hysteria2"));
            out.insert("password".to_string(), json!(ys(m, "password").unwrap_or_default()));
            build_tls_and_transport(m, &mut out);
        }
        "anytls" => {
            out.insert("type".to_string(), json!("anytls"));
            out.insert(
                "password".to_string(),
                json!(ys(m, "password").unwrap_or_default()),
            );
            build_tls_and_transport(m, &mut out);
        }
        "tuic" => {
            out.insert("type".to_string(), json!("tuic"));
            out.insert("uuid".to_string(), json!(ys(m, "uuid").unwrap_or_default()));
            out.insert("password".to_string(), json!(ys(m, "password").unwrap_or_default()));
            if let Some(cc) = ys(m, "congestion-controller") {
                out.insert("congestion_control".to_string(), json!(cc));
            }
            build_tls_and_transport(m, &mut out);
        }
        "socks5" | "socks" => {
            out.insert("type".to_string(), json!("socks"));
            if let Some(u) = ys(m, "username") {
                out.insert("username".to_string(), json!(u));
            }
            if let Some(p) = ys(m, "password") {
                out.insert("password".to_string(), json!(p));
            }
        }
        "http" => {
            out.insert("type".to_string(), json!("http"));
            if let Some(u) = ys(m, "username") {
                out.insert("username".to_string(), json!(u));
            }
            if let Some(p) = ys(m, "password") {
                out.insert("password".to_string(), json!(p));
            }
            build_tls_and_transport(m, &mut out);
        }
        other => {
            return Err(format!("暂不支持转换协议 {}", other));
        }
    }

    Ok(JsonValue::Object(out))
}

fn map_target_tag(target: &str) -> String {
    match target {
        "DIRECT" => "direct".to_string(),
        "REJECT" | "REJECT-DROP" => "reject".to_string(),
        other => other.to_string(),
    }
}

pub fn compile_clash_to_singbox(
    doc: &YamlValue,
    inst: &InstanceConfig,
    settings: &AppSettings,
) -> CompileResult {
    let mut warnings = Vec::new();
    let mut outbounds: Vec<JsonValue> = vec![json!({ "type": "direct", "tag": "direct" })];
    let mut valid_tags: HashSet<String> = HashSet::new();
    valid_tags.insert("direct".to_string());
    valid_tags.insert("reject".to_string());

    let mut node_count = 0usize;
    if let Some(seq) = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("proxies".to_string())))
        .and_then(|v| v.as_sequence())
    {
        for item in seq {
            if let Some(m) = item.as_mapping() {
                match convert_proxy_to_outbound(m) {
                    Ok(ob) => {
                        if let Some(tag) = ob["tag"].as_str() {
                            valid_tags.insert(tag.to_string());
                        }
                        outbounds.push(ob);
                        node_count += 1;
                    }
                    Err(e) => {
                        let name = ys(m, "name").unwrap_or_else(|| "unknown".to_string());
                        if warnings.len() < 15 {
                            warnings.push(format!("跳过节点 {}: {}", name, e));
                        }
                    }
                }
            }
        }
    }

    // Collect valid group tags first so cross-group references survive filtering
    let raw_groups = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("proxy-groups".to_string())))
        .and_then(|v| v.as_sequence())
        .cloned()
        .unwrap_or_default();

    for g in &raw_groups {
        if let Some(gm) = g.as_mapping() {
            if let Some(n) = ys(gm, "name") {
                valid_tags.insert(n);
            }
        }
    }

    let mut group_tags: Vec<String> = Vec::new();
    for g in raw_groups {
        let Some(gm) = g.as_mapping() else { continue };
        let Some(name) = ys(gm, "name") else { continue };
        let gtype = ys(gm, "type").unwrap_or_else(|| "select".to_string());
        let members: Vec<String> = gm
            .get(YamlValue::String("proxies".to_string()))
            .and_then(|v| v.as_sequence())
            .map(|seq| {
                seq.iter()
                    .filter_map(|v| v.as_str().map(map_target_tag))
                    .filter(|t| t != "reject" && valid_tags.contains(t) && t != &name)
                    .collect()
            })
            .unwrap_or_default();

        if members.is_empty() {
            warnings.push(format!("策略组 {} 无可用 sing-box 成员，已跳过", name));
            continue;
        }

        group_tags.push(name.clone());
        match gtype.as_str() {
            "select" => {
                outbounds.push(json!({
                    "type": "selector",
                    "tag": name,
                    "outbounds": members,
                }));
            }
            "url-test" => {
                let url = ys(gm, "url")
                    .unwrap_or_else(|| "https://www.gstatic.com/generate_204".to_string());
                let interval = gm
                    .get(YamlValue::String("interval".to_string()))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(300);
                let tol = gm
                    .get(YamlValue::String("tolerance".to_string()))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(50);
                outbounds.push(json!({
                    "type": "urltest",
                    "tag": name,
                    "outbounds": members,
                    "url": url,
                    "interval": format!("{}s", interval.max(30)),
                    "tolerance": tol,
                }));
            }
            "fallback" | "load-balance" => {
                warnings.push(format!(
                    "策略组 {} ({}) 在 sing-box 中自动映射为 urltest",
                    name, gtype
                ));
                let url = ys(gm, "url")
                    .unwrap_or_else(|| "https://www.gstatic.com/generate_204".to_string());
                let interval = gm
                    .get(YamlValue::String("interval".to_string()))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(300);
                outbounds.push(json!({
                    "type": "urltest",
                    "tag": name,
                    "outbounds": members,
                    "url": url,
                    "interval": format!("{}s", interval.max(30)),
                    "tolerance": 50,
                }));
            }
            _ => {}
        }
    }

    // Prune any dangling references to groups that were skipped (fixed-point cleanup)
    loop {
        let existing_tags: HashSet<String> = outbounds
            .iter()
            .filter_map(|o| o["tag"].as_str().map(|s| s.to_string()))
            .collect();
        let before = outbounds.len();
        let mut new_outbounds = Vec::with_capacity(before);
        for mut o in outbounds.into_iter() {
            let is_group = matches!(o["type"].as_str(), Some("selector") | Some("urltest"));
            if is_group {
                if let Some(arr) = o.get_mut("outbounds").and_then(|v| v.as_array_mut()) {
                    arr.retain(|v| v.as_str().map(|t| existing_tags.contains(t)).unwrap_or(false));
                    if arr.is_empty() {
                        continue;
                    }
                }
            }
            new_outbounds.push(o);
        }
        outbounds = new_outbounds;
        if outbounds.len() == before {
            break;
        }
    }
    let existing_outbound_tags: HashSet<String> = outbounds
        .iter()
        .filter_map(|o| o["tag"].as_str().map(|s| s.to_string()))
        .collect();
    valid_tags.retain(|t| t == "reject" || existing_outbound_tags.contains(t));
    group_tags.retain(|t| existing_outbound_tags.contains(t));

    // Build inbounds (main mixed + optional socks/http + port_bindings)
    let listen_addr = if inst.allow_lan { "0.0.0.0" } else { "127.0.0.1" };
    let mut inbounds: Vec<JsonValue> = vec![json!({
        "type": "mixed",
        "tag": "mixed-in",
        "listen": listen_addr,
        "listen_port": inst.mixed_port,
    })];
    if inst.socks_enabled && inst.socks_port > 0 {
        inbounds.push(json!({
            "type": "socks",
            "tag": "socks-in",
            "listen": listen_addr,
            "listen_port": inst.socks_port,
        }));
    }
    if inst.http_enabled && inst.http_port > 0 {
        inbounds.push(json!({
            "type": "http",
            "tag": "http-in",
            "listen": listen_addr,
            "listen_port": inst.http_port,
        }));
    }

    let mut strict_rules: Vec<JsonValue> = Vec::new();
    let mut keep_direct_rules: Vec<JsonValue> = Vec::new();
    for pb in &inst.port_bindings {
        if !pb.enabled || pb.port == 0 || pb.target.trim().is_empty() {
            continue;
        }
        let ib_type = match pb.protocol.as_str() {
            "http" => "http",
            "socks" | "socks5" => "socks",
            _ => "mixed",
        };
        let ib_tag = format!("port-{}", pb.port);
        let mut ib = Map::new();
        ib.insert("type".to_string(), json!(ib_type));
        ib.insert("tag".to_string(), json!(ib_tag));
        ib.insert("listen".to_string(), json!(listen_addr));
        ib.insert("listen_port".to_string(), json!(pb.port));
        if !pb.username.is_empty() && !pb.password.is_empty() {
            ib.insert(
                "users".to_string(),
                json!([{ "username": pb.username, "password": pb.password }]),
            );
        }
        inbounds.push(JsonValue::Object(ib));

        let target = map_target_tag(&pb.target);
        let rule_obj = if target == "reject" {
            json!({ "inbound": [ib_tag], "action": "reject" })
        } else {
            json!({ "inbound": [ib_tag], "outbound": target })
        };
        if pb.mode == "strict" {
            strict_rules.push(rule_obj);
        } else {
            keep_direct_rules.push(rule_obj);
        }
    }

    // Build route rules from Clash rules
    let mut rules: Vec<JsonValue> = vec![
        json!({ "action": "sniff" }),
        json!({ "protocol": "dns", "action": "hijack-dns" }),
    ];
    rules.extend(strict_rules);

    let mut final_outbound = group_tags
        .first()
        .cloned()
        .unwrap_or_else(|| "direct".to_string());
    let mut direct_rules: Vec<JsonValue> = Vec::new();
    let mut other_rules: Vec<JsonValue> = Vec::new();
    let mut rule_sets: Vec<JsonValue> = Vec::new();
    let mut remote_rulesets: Vec<(String, String)> = Vec::new();
    let mut added_rs = HashSet::new();

    let mut ensure_rs = |tag: &str, url: &str| {
        if added_rs.insert(tag.to_string()) {
            remote_rulesets.push((tag.to_string(), url.to_string()));
            rule_sets.push(json!({
                "type": "remote",
                "tag": tag,
                "format": "binary",
                "url": url,
                "update_interval": "1d",
            }));
        }
    };

    if let Some(rseq) = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("rules".to_string())))
        .and_then(|v| v.as_sequence())
    {
        for rv in rseq {
            let Some(rs) = rv.as_str() else { continue };
            let (rt, pl, px, _) = parse_rule_parts(rs);
            let target = map_target_tag(&px);
            let is_direct = target == "direct";
            let is_reject = target == "reject";
            if !is_direct && !is_reject && !valid_tags.contains(&target) {
                continue;
            }
            let attach_action = |mut obj: Map<String, JsonValue>| -> JsonValue {
                if is_reject {
                    obj.insert("action".to_string(), json!("reject"));
                } else {
                    obj.insert("outbound".to_string(), json!(target));
                }
                JsonValue::Object(obj)
            };

            let maybe_rule = match rt.as_str() {
                "MATCH" => {
                    if !is_reject {
                        final_outbound = target;
                    }
                    None
                }
                "DOMAIN" => {
                    let mut m = Map::new();
                    m.insert("domain".to_string(), json!([pl]));
                    Some(attach_action(m))
                }
                "DOMAIN-SUFFIX" => {
                    let mut m = Map::new();
                    m.insert("domain_suffix".to_string(), json!([pl]));
                    Some(attach_action(m))
                }
                "DOMAIN-KEYWORD" => {
                    let mut m = Map::new();
                    m.insert("domain_keyword".to_string(), json!([pl]));
                    Some(attach_action(m))
                }
                "DOMAIN-REGEX" => {
                    let mut m = Map::new();
                    m.insert("domain_regex".to_string(), json!([pl]));
                    Some(attach_action(m))
                }
                "IP-CIDR" | "IP-CIDR6" => {
                    let mut m = Map::new();
                    m.insert("ip_cidr".to_string(), json!([pl]));
                    Some(attach_action(m))
                }
                "DST-PORT" => {
                    if let Ok(p) = pl.parse::<u16>() {
                        let mut m = Map::new();
                        m.insert("port".to_string(), json!([p]));
                        Some(attach_action(m))
                    } else {
                        None
                    }
                }
                "GEOSITE" => {
                    let slug = pl.to_ascii_lowercase();
                    let tag = format!("geosite-{}", slug);
                    let url = format!(
                        "https://testingcf.jsdelivr.net/gh/SagerNet/sing-geosite@rule-set/geosite-{}.srs",
                        slug
                    );
                    ensure_rs(&tag, &url);
                    let mut m = Map::new();
                    m.insert("rule_set".to_string(), json!([tag]));
                    Some(attach_action(m))
                }
                "GEOIP" => {
                    let slug = pl.to_ascii_lowercase();
                    let tag = format!("geoip-{}", slug);
                    let url = format!(
                        "https://testingcf.jsdelivr.net/gh/SagerNet/sing-geoip@rule-set/geoip-{}.srs",
                        slug
                    );
                    ensure_rs(&tag, &url);
                    let mut m = Map::new();
                    m.insert("rule_set".to_string(), json!([tag]));
                    Some(attach_action(m))
                }
                _ => None,
            };

            if let Some(rule_val) = maybe_rule {
                if is_direct {
                    direct_rules.push(rule_val);
                } else {
                    other_rules.push(rule_val);
                }
            }
        }
    }

    rules.extend(direct_rules);
    rules.extend(keep_direct_rules);
    rules.extend(other_rules);

    let cfg = json!({
        "log": {
            "level": settings.log_level,
            "timestamp": true,
        },
        "dns": {
            "servers": [
                {
                    "type": "udp",
                    "tag": "local-dns",
                    "server": "223.5.5.5",
                }
            ],
            "final": "local-dns",
        },
        "inbounds": inbounds,
        "outbounds": outbounds,
        "route": {
            "rules": rules,
            "rule_set": rule_sets,
            "default_domain_resolver": "local-dns",
            "final": final_outbound,
            "auto_detect_interface": true,
        },
        "experimental": {
            "cache_file": {
                "enabled": true,
            },
            "clash_api": {
                "external_controller": format!("127.0.0.1:{}", inst.controller_port),
                "secret": inst.controller_secret,
                "default_mode": settings.mode,
            }
        }
    });

    CompileResult {
        json: cfg,
        warnings,
        node_count,
        remote_rulesets,
    }
}

pub async fn localize_singbox_rulesets(
    compiled: &mut CompileResult,
    cache_dir: &std::path::Path,
    direct_client: &reqwest::Client,
    proxy_port: u16,
) {
    if compiled.remote_rulesets.is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(cache_dir);
    let proxy_client = if proxy_port > 0 {
        reqwest::Proxy::all(format!("http://127.0.0.1:{}", proxy_port))
            .ok()
            .and_then(|p| {
                reqwest::Client::builder()
                    .proxy(p)
                    .timeout(std::time::Duration::from_secs(20))
                    .build()
                    .ok()
            })
    } else {
        None
    };

    let mut local_paths: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut missing_tags: HashSet<String> = HashSet::new();

    for (tag, url) in &compiled.remote_rulesets {
        let path = cache_dir.join(format!("{}.srs", tag));
        let fresh = path
            .metadata()
            .and_then(|m| {
                let age = m.modified()?.elapsed().unwrap_or_default();
                Ok(m.len() > 32 && age.as_secs() < 86400)
            })
            .unwrap_or(false);
        if fresh {
            local_paths.insert(tag.clone(), path.to_string_lossy().to_string());
            continue;
        }
        // Try jsdelivr direct first, then proxy fallback, then raw.githubusercontent via proxy
        let mut ok = false;
        let candidates = {
            let mut v = vec![(direct_client, url.clone())];
            if let Some(ref pc) = proxy_client {
                v.push((pc, url.clone()));
                if let Some(slug) = tag.strip_prefix("geosite-") {
                    v.push((
                        pc,
                        format!(
                            "https://raw.githubusercontent.com/SagerNet/sing-geosite/rule-set/geosite-{}.srs",
                            slug
                        ),
                    ));
                } else if let Some(slug) = tag.strip_prefix("geoip-") {
                    v.push((
                        pc,
                        format!(
                            "https://raw.githubusercontent.com/SagerNet/sing-geoip/rule-set/geoip-{}.srs",
                            slug
                        ),
                    ));
                }
            }
            v
        };
        for (client, u) in candidates {
            if let Ok(resp) = client.get(&u).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        if bytes.len() > 32
                            && crate::config::atomic_write(&path, &bytes).is_ok()
                        {
                            local_paths.insert(tag.clone(), path.to_string_lossy().to_string());
                            ok = true;
                            break;
                        }
                    }
                }
            }
        }
        if !ok {
            if path.exists() && path.metadata().map(|m| m.len() > 32).unwrap_or(false) {
                local_paths.insert(tag.clone(), path.to_string_lossy().to_string());
            } else {
                missing_tags.insert(tag.clone());
                compiled
                    .warnings
                    .push(format!("未能缓存规则集 {}，已跳过对应规则以避免启动超时", tag));
            }
        }
    }

    if let Some(route) = compiled.json.get_mut("route").and_then(|v| v.as_object_mut()) {
        if let Some(rs_arr) = route.get_mut("rule_set").and_then(|v| v.as_array_mut()) {
            let mut updated = Vec::new();
            for item in rs_arr.drain(..) {
                let tag = item["tag"].as_str().unwrap_or("");
                if let Some(p) = local_paths.get(tag) {
                    updated.push(json!({
                        "type": "local",
                        "tag": tag,
                        "format": "binary",
                        "path": p,
                    }));
                }
            }
            *rs_arr = updated;
        }
        if !missing_tags.is_empty() {
            if let Some(rules_arr) = route.get_mut("rules").and_then(|v| v.as_array_mut()) {
                rules_arr.retain(|r| {
                    if let Some(rs_list) = r.get("rule_set").and_then(|v| v.as_array()) {
                        !rs_list
                            .iter()
                            .any(|t| t.as_str().map(|s| missing_tags.contains(s)).unwrap_or(false))
                    } else {
                        true
                    }
                });
            }
        }
    }
}
