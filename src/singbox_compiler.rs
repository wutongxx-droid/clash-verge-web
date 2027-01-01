use crate::config::{AppSettings, InstanceConfig, RuleProviderItem};
use crate::rules_engine::parse_rule_parts;
use serde_json::{json, Map, Value as JsonValue};
use serde_yaml::Value as YamlValue;
use std::collections::{HashMap, HashSet};

const SING_GEOSITE_BASE: &str =
    "https://testingcf.jsdelivr.net/gh/SagerNet/sing-geosite@rule-set";
const SING_GEOIP_BASE: &str = "https://testingcf.jsdelivr.net/gh/SagerNet/sing-geoip@rule-set";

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
        "ssh" => {
            out.insert("type".to_string(), json!("ssh"));
            if let Some(u) = ys(m, "username").or_else(|| ys(m, "user")) {
                out.insert("user".to_string(), json!(u));
            }
            if let Some(p) = ys(m, "password") {
                out.insert("password".to_string(), json!(p));
            }
            if let Some(pk) = ys(m, "private-key") {
                out.insert("private_key".to_string(), json!(pk));
            }
            if let Some(pp) = ys(m, "private-key-passphrase") {
                out.insert("private_key_passphrase".to_string(), json!(pp));
            }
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

fn ensure_ip_cidr(ip: &str) -> String {
    let s = ip.trim();
    if s.contains('/') {
        s.to_string()
    } else if s.contains(':') {
        format!("{}/128", s)
    } else {
        format!("{}/32", s)
    }
}

fn convert_wireguard_endpoint(m: &serde_yaml::Mapping) -> Result<JsonValue, String> {
    let name = ys(m, "name").ok_or("缺少 name")?;
    let server = ys(m, "server").ok_or("缺少 server")?;
    let port = yu16(m, "port").ok_or("缺少 port")?;
    let private_key = ys(m, "private-key").ok_or("WireGuard 缺少 private-key")?;
    let public_key = ys(m, "public-key").ok_or("WireGuard 缺少 public-key")?;

    let mut addresses: Vec<JsonValue> = Vec::new();
    if let Some(ip) = ys(m, "ip") {
        if !ip.trim().is_empty() {
            addresses.push(json!(ensure_ip_cidr(&ip)));
        }
    }
    if let Some(ipv6) = ys(m, "ipv6") {
        if !ipv6.trim().is_empty() {
            addresses.push(json!(ensure_ip_cidr(&ipv6)));
        }
    }

    let mut peer = Map::new();
    peer.insert("address".to_string(), json!(server));
    peer.insert("port".to_string(), json!(port));
    peer.insert("public_key".to_string(), json!(public_key));
    if let Some(psk) = ys(m, "pre-shared-key").or_else(|| ys(m, "preshared-key")) {
        if !psk.is_empty() {
            peer.insert("pre_shared_key".to_string(), json!(psk));
        }
    }
    peer.insert("allowed_ips".to_string(), json!(["0.0.0.0/0", "::/0"]));

    let mut ep = Map::new();
    ep.insert("type".to_string(), json!("wireguard"));
    ep.insert("tag".to_string(), json!(name));
    ep.insert("address".to_string(), JsonValue::Array(addresses));
    ep.insert("private_key".to_string(), json!(private_key));
    ep.insert("peers".to_string(), json!([JsonValue::Object(peer)]));
    if let Some(mtu) = m
        .get(YamlValue::String("mtu".to_string()))
        .and_then(|v| v.as_u64())
    {
        ep.insert("mtu".to_string(), json!(mtu));
    }

    Ok(JsonValue::Object(ep))
}

fn sanitize_ruleset_tag(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '!' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn map_common_ruleset_name(name: &str) -> Option<(String, String)> {
    let key = name.trim().to_ascii_lowercase();
    let (tag, is_geoip) = match key.as_str() {
        "adblock" => ("geosite-category-ads-all", false),
        "openai" => ("geosite-openai", false),
        "ai" => ("geosite-category-ai-!cn", false),
        "youtube" => ("geosite-youtube", false),
        "github" => ("geosite-github", false),
        "telegram-ip" => ("geoip-telegram", true),
        "cn-domain" => ("geosite-cn", false),
        "cn-ip" => ("geoip-cn", true),
        _ => return None,
    };
    let base = if is_geoip {
        SING_GEOIP_BASE
    } else {
        SING_GEOSITE_BASE
    };
    Some((tag.to_string(), format!("{}/{}.srs", base, tag)))
}

fn map_meta_mrs_url_to_srs(url: &str) -> Option<(String, String)> {
    let clean = url.trim().split('?').next().unwrap_or(url);
    let lower = clean.to_ascii_lowercase();
    if !lower.contains("meta-rules-dat") || !lower.ends_with(".mrs") {
        return None;
    }
    if let Some(pos) = lower.rfind("/geosite/") {
        let file = &clean[pos + "/geosite/".len()..];
        let slug = file.strip_suffix(".mrs").or_else(|| file.strip_suffix(".MRS"))?;
        let slug = slug.to_ascii_lowercase();
        let tag = format!("geosite-{}", slug);
        return Some((tag.clone(), format!("{}/{}.srs", SING_GEOSITE_BASE, tag)));
    }
    if let Some(pos) = lower.rfind("/geoip/") {
        let file = &clean[pos + "/geoip/".len()..];
        let slug = file.strip_suffix(".mrs").or_else(|| file.strip_suffix(".MRS"))?;
        let slug = slug.to_ascii_lowercase();
        let tag = format!("geoip-{}", slug);
        return Some((tag.clone(), format!("{}/{}.srs", SING_GEOIP_BASE, tag)));
    }
    None
}

fn resolve_ruleset_mapping(
    name: &str,
    rule_providers: &[RuleProviderItem],
) -> Option<(String, String)> {
    let provider = rule_providers
        .iter()
        .find(|rp| rp.name.eq_ignore_ascii_case(name));
    if let Some(rp) = provider {
        if !rp.enabled {
            return None;
        }
        let url = rp.url.trim();
        let clean = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
        if clean.ends_with(".srs") {
            let tag = format!("ruleset-{}", sanitize_ruleset_tag(name));
            return Some((tag, url.to_string()));
        }
        if let Some(mapped) = map_meta_mrs_url_to_srs(url) {
            return Some(mapped);
        }
    }
    map_common_ruleset_name(name)
}

fn glob_to_domain_regex(pattern: &str) -> String {
    let mut re = String::from("^");
    for ch in pattern.chars() {
        match ch {
            '*' => re.push_str(".*"),
            '.' => re.push_str("\\."),
            '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' | '|' | '\\' => {
                re.push('\\');
                re.push(ch);
            }
            c => re.push(c),
        }
    }
    re.push('$');
    re
}

fn build_fake_ip_filter_rule(filters: &[String]) -> Option<JsonValue> {
    let mut domains: Vec<String> = Vec::new();
    let mut suffixes: Vec<String> = Vec::new();
    let mut regexes: Vec<String> = Vec::new();

    for raw in filters {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(rest) = s.strip_prefix("*.").or_else(|| s.strip_prefix("+.")) {
            let rest = rest.trim();
            if rest.is_empty() {
                continue;
            }
            if rest.contains('*') {
                regexes.push(glob_to_domain_regex(rest));
            } else {
                suffixes.push(rest.to_string());
            }
        } else if s.contains('*') {
            regexes.push(glob_to_domain_regex(s));
        } else {
            domains.push(s.to_string());
        }
    }

    if domains.is_empty() && suffixes.is_empty() && regexes.is_empty() {
        return None;
    }

    let mut rule = Map::new();
    if !domains.is_empty() {
        rule.insert("domain".to_string(), json!(domains));
    }
    if !suffixes.is_empty() {
        rule.insert("domain_suffix".to_string(), json!(suffixes));
    }
    if !regexes.is_empty() {
        rule.insert("domain_regex".to_string(), json!(regexes));
    }
    rule.insert("server".to_string(), json!("local-dns"));
    Some(JsonValue::Object(rule))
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
    compile_clash_to_singbox_with_providers(doc, inst, settings, &[])
}

pub fn compile_clash_to_singbox_with_providers(
    doc: &YamlValue,
    inst: &InstanceConfig,
    settings: &AppSettings,
    rule_providers: &[RuleProviderItem],
) -> CompileResult {
    let empty = HashMap::new();
    compile_clash_to_singbox_with_tunings(doc, inst, settings, rule_providers, &empty)
}

pub fn compile_clash_to_singbox_with_tunings(
    doc: &YamlValue,
    inst: &InstanceConfig,
    settings: &AppSettings,
    rule_providers: &[RuleProviderItem],
    group_tunings: &HashMap<String, crate::config::GroupTuning>,
) -> CompileResult {
    let mut warnings = Vec::new();
    let mut outbounds: Vec<JsonValue> = vec![json!({ "type": "direct", "tag": "direct" })];
    let mut endpoints: Vec<JsonValue> = Vec::new();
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
                let ptype = ys(m, "type").unwrap_or_default().to_ascii_lowercase();
                if ptype == "wireguard" {
                    match convert_wireguard_endpoint(m) {
                        Ok(ep) => {
                            let tag = ep["tag"].as_str().unwrap_or("unknown").to_string();
                            valid_tags.insert(tag.clone());
                            warnings.push(format!(
                                "[INFO] 节点 {} (wireguard) 已转换为 sing-box wireguard endpoint",
                                tag
                            ));
                            endpoints.push(ep);
                            node_count += 1;
                        }
                        Err(e) => {
                            let name = ys(m, "name").unwrap_or_else(|| "unknown".to_string());
                            if warnings.len() < 15 {
                                warnings.push(format!("[WARN] 跳过节点 {}: {}", name, e));
                            }
                        }
                    }
                    continue;
                }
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
                            warnings.push(format!("[WARN] 跳过节点 {}: {}", name, e));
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
            warnings.push(format!("[WARN] 策略组 {} 无可用 sing-box 成员，已跳过", name));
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
                    .unwrap_or(120);
                let tol = gm
                    .get(YamlValue::String("tolerance".to_string()))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(30);
                let mut ob = json!({
                    "type": "urltest",
                    "tag": name,
                    "outbounds": members,
                    "url": url,
                    "interval": format!("{}s", interval.max(30)),
                    "tolerance": tol,
                });
                if let Some(t) = group_tunings.get(&name) {
                    if t.interrupt_exist_connections {
                        ob["interrupt_exist_connections"] = json!(true);
                    }
                    if t.idle_timeout > 0 {
                        ob["idle_timeout"] = json!(format!("{}s", t.idle_timeout.max(30)));
                    }
                }
                outbounds.push(ob);
            }
            "fallback" | "load-balance" => {
                warnings.push(format!(
                    "[INFO] 策略组 {} ({}) 在 sing-box 中自动映射为 urltest",
                    name, gtype
                ));
                let url = ys(gm, "url")
                    .unwrap_or_else(|| "https://www.gstatic.com/generate_204".to_string());
                let interval = gm
                    .get(YamlValue::String("interval".to_string()))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(120);
                let tol = gm
                    .get(YamlValue::String("tolerance".to_string()))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(30);
                let mut ob = json!({
                    "type": "urltest",
                    "tag": name,
                    "outbounds": members,
                    "url": url,
                    "interval": format!("{}s", interval.max(30)),
                    "tolerance": tol,
                });
                if let Some(t) = group_tunings.get(&name) {
                    if t.interrupt_exist_connections {
                        ob["interrupt_exist_connections"] = json!(true);
                    }
                    if t.idle_timeout > 0 {
                        ob["idle_timeout"] = json!(format!("{}s", t.idle_timeout.max(30)));
                    }
                }
                outbounds.push(ob);
            }
            _ => {}
        }
    }

    // Prune any dangling references to groups that were skipped (fixed-point cleanup)
    let endpoint_tags: HashSet<String> = endpoints
        .iter()
        .filter_map(|e| e["tag"].as_str().map(|s| s.to_string()))
        .collect();
    loop {
        let mut existing_tags: HashSet<String> = outbounds
            .iter()
            .filter_map(|o| o["tag"].as_str().map(|s| s.to_string()))
            .collect();
        existing_tags.extend(endpoint_tags.iter().cloned());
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
    let mut existing_outbound_tags: HashSet<String> = outbounds
        .iter()
        .filter_map(|o| o["tag"].as_str().map(|s| s.to_string()))
        .collect();
    existing_outbound_tags.extend(endpoint_tags.iter().cloned());
    valid_tags.retain(|t| t == "reject" || existing_outbound_tags.contains(t));
    group_tags.retain(|t| existing_outbound_tags.contains(t));

    // Build inbounds (main mixed + optional socks/http + port_bindings)
    let listen_addr = if inst.allow_lan { "0.0.0.0" } else { "127.0.0.1" };
    let main_auth = if inst.proxy_auth_enabled
        && !inst.proxy_auth_username.trim().is_empty()
        && !inst.proxy_auth_password.is_empty()
    {
        Some(json!([{
            "username": inst.proxy_auth_username.trim(),
            "password": inst.proxy_auth_password,
        }]))
    } else {
        None
    };

    let build_main_inbound = |ib_type: &str, tag: &str, port: u16| -> JsonValue {
        let mut ib = Map::new();
        ib.insert("type".to_string(), json!(ib_type));
        ib.insert("tag".to_string(), json!(tag));
        ib.insert("listen".to_string(), json!(listen_addr));
        ib.insert("listen_port".to_string(), json!(port));
        if let Some(ref users) = main_auth {
            ib.insert("users".to_string(), users.clone());
        }
        JsonValue::Object(ib)
    };

    let mut inbounds: Vec<JsonValue> = vec![build_main_inbound("mixed", "mixed-in", inst.mixed_port)];
    if inst.socks_enabled && inst.socks_port > 0 {
        inbounds.push(build_main_inbound("socks", "socks-in", inst.socks_port));
    }
    if inst.http_enabled && inst.http_port > 0 {
        inbounds.push(build_main_inbound("http", "http-in", inst.http_port));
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

    let disallowed: Vec<String> = inst
        .lan_disallowed_ips
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !disallowed.is_empty() {
        rules.push(json!({ "source_ip_cidr": disallowed, "action": "reject" }));
    }
    let allowed: Vec<String> = inst
        .lan_allowed_ips
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !allowed.is_empty() {
        rules.push(json!({ "source_ip_cidr": allowed, "invert": true, "action": "reject" }));
    }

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
    let mut warned_rs: HashSet<String> = HashSet::new();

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
                    let url = format!("{}/geosite-{}.srs", SING_GEOSITE_BASE, slug);
                    ensure_rs(&tag, &url);
                    let mut m = Map::new();
                    m.insert("rule_set".to_string(), json!([tag]));
                    Some(attach_action(m))
                }
                "GEOIP" => {
                    let slug = pl.to_ascii_lowercase();
                    let tag = format!("geoip-{}", slug);
                    let url = format!("{}/geoip-{}.srs", SING_GEOIP_BASE, slug);
                    ensure_rs(&tag, &url);
                    let mut m = Map::new();
                    m.insert("rule_set".to_string(), json!([tag]));
                    Some(attach_action(m))
                }
                "RULE-SET" => {
                    if let Some((tag, url)) = resolve_ruleset_mapping(&pl, rule_providers) {
                        ensure_rs(&tag, &url);
                        let mut m = Map::new();
                        m.insert("rule_set".to_string(), json!([tag]));
                        Some(attach_action(m))
                    } else {
                        if warned_rs.insert(pl.to_ascii_lowercase()) {
                            warnings.push(format!(
                                "[WARN] 规则集 {} 暂无对应 sing-box .srs 映射，已跳过",
                                pl
                            ));
                        }
                        None
                    }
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

    // Build modern sing-box v1.12–v1.14 DNS config (type/tag/server, no legacy address)
    let mut dns_servers: Vec<JsonValue> = vec![json!({
        "type": "udp",
        "tag": "local-dns",
        "server": "223.5.5.5",
    })];
    let mut dns_rules: Vec<JsonValue> = Vec::new();
    let split_active = inst.dns_split_cn && final_outbound != "direct";
    if split_active {
        dns_servers.push(json!({
            "type": "https",
            "tag": "remote-dns",
            "server": "1.1.1.1",
            "detour": final_outbound,
        }));
    }
    if split_active || inst.fake_ip_enabled {
        let cn_url = format!("{}/geosite-cn.srs", SING_GEOSITE_BASE);
        ensure_rs("geosite-cn", &cn_url);
        dns_rules.push(json!({
            "rule_set": ["geosite-cn"],
            "server": "local-dns",
        }));
    }
    if inst.fake_ip_enabled {
        dns_servers.push(json!({
            "type": "fakeip",
            "tag": "fakeip-dns",
            "inet4_range": "198.18.0.0/15",
        }));
        if let Some(filter_rule) = build_fake_ip_filter_rule(&settings.dns.fake_ip_filter) {
            dns_rules.push(filter_rule);
        }
        dns_rules.push(json!({
            "query_type": ["A"],
            "server": "fakeip-dns",
        }));
    }
    let dns_final = if split_active {
        "remote-dns"
    } else {
        "local-dns"
    };
    let mut dns_obj = Map::new();
    dns_obj.insert("servers".to_string(), JsonValue::Array(dns_servers));
    if !dns_rules.is_empty() {
        dns_obj.insert("rules".to_string(), JsonValue::Array(dns_rules));
    }
    dns_obj.insert("final".to_string(), json!(dns_final));

    let mut cfg_map = Map::new();
    cfg_map.insert(
        "log".to_string(),
        json!({
            "level": settings.log_level,
            "timestamp": true,
        }),
    );
    cfg_map.insert("dns".to_string(), JsonValue::Object(dns_obj));
    cfg_map.insert("inbounds".to_string(), JsonValue::Array(inbounds));
    cfg_map.insert("outbounds".to_string(), JsonValue::Array(outbounds));
    if !endpoints.is_empty() {
        cfg_map.insert("endpoints".to_string(), JsonValue::Array(endpoints));
    }
    cfg_map.insert(
        "route".to_string(),
        json!({
            "rules": rules,
            "rule_set": rule_sets,
            "default_domain_resolver": "local-dns",
            "final": final_outbound,
            "auto_detect_interface": true,
        }),
    );
    cfg_map.insert(
        "experimental".to_string(),
        json!({
            "cache_file": {
                "enabled": true,
            },
            "clash_api": {
                "external_controller": format!("127.0.0.1:{}", inst.controller_port),
                "secret": inst.controller_secret,
                "default_mode": settings.mode,
            }
        }),
    );

    let cfg = JsonValue::Object(cfg_map);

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
    local_proxy: Option<reqwest::Proxy>,
) {
    if compiled.remote_rulesets.is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(cache_dir);
    let proxy_client = local_proxy.and_then(|p| {
        reqwest::Client::builder()
            .proxy(p)
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .ok()
    });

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
                compiled.warnings.push(format!(
                    "[WARN] 未能缓存规则集 {}，已跳过对应规则以避免启动超时",
                    tag
                ));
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
    if !missing_tags.is_empty() {
        if let Some(dns_rules) = compiled
            .json
            .get_mut("dns")
            .and_then(|v| v.get_mut("rules"))
            .and_then(|v| v.as_array_mut())
        {
            dns_rules.retain(|r| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PortBinding;

    fn base_inst() -> InstanceConfig {
        let mut inst = InstanceConfig::default();
        inst.mixed_port = 17900;
        inst.socks_enabled = true;
        inst.socks_port = 17901;
        inst.http_enabled = true;
        inst.http_port = 17902;
        inst.controller_port = 19098;
        inst.controller_secret = "test-secret".to_string();
        inst.dns_split_cn = false;
        inst.fake_ip_enabled = false;
        inst
    }

    fn parse_yaml(s: &str) -> YamlValue {
        serde_yaml::from_str(s).expect("valid yaml")
    }

    #[test]
    fn converts_all_supported_protocols_and_wireguard_endpoint() {
        let doc = parse_yaml(
            r#"
proxies:
  - name: ss-node
    type: ss
    server: 1.1.1.1
    port: 8388
    cipher: aes-256-gcm
    password: secret
  - name: vmess-node
    type: vmess
    server: 2.2.2.2
    port: 443
    uuid: 11111111-1111-1111-1111-111111111111
    cipher: auto
    alterId: 0
    tls: true
    network: ws
    ws-opts:
      path: /ws
      headers:
        Host: example.com
  - name: vless-reality
    type: vless
    server: 3.3.3.3
    port: 443
    uuid: 22222222-2222-2222-2222-222222222222
    flow: xtls-rprx-vision
    tls: true
    servername: www.cloudflare.com
    client-fingerprint: chrome
    reality-opts:
      public-key: pubkey123
      short-id: abcd
  - name: trojan-node
    type: trojan
    server: 4.4.4.4
    port: 443
    password: tpass
    sni: trojan.example.com
  - name: hy2-node
    type: hysteria2
    server: 5.5.5.5
    port: 443
    password: hpass
    skip-cert-verify: true
  - name: tuic-node
    type: tuic
    server: 6.6.6.6
    port: 443
    uuid: 33333333-3333-3333-3333-333333333333
    password: upass
    congestion-controller: bbr
  - name: anytls-node
    type: anytls
    server: 7.7.7.7
    port: 443
    password: apass
  - name: ssh-node
    type: ssh
    server: 8.8.8.8
    port: 22
    username: root
    password: spass
    private-key: "-----BEGIN KEY-----"
    private-key-passphrase: kpass
  - name: wg-node
    type: wireguard
    server: 9.9.9.9
    port: 51820
    ip: 172.16.0.2
    ipv6: 2606:4700:110:8a00::1
    private-key: wgpriv
    public-key: wgpub
    pre-shared-key: wgpsk
    mtu: 1280
proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - ss-node
      - wg-node
rules:
  - MATCH,Proxy
"#,
        );

        let res = compile_clash_to_singbox(&doc, &base_inst(), &AppSettings::default());
        assert_eq!(res.node_count, 9);

        let obs = res.json["outbounds"].as_array().unwrap();
        let find_ob = |tag: &str| obs.iter().find(|o| o["tag"] == tag).unwrap();

        assert_eq!(find_ob("ss-node")["type"], "shadowsocks");
        assert_eq!(find_ob("vmess-node")["type"], "vmess");
        assert_eq!(find_ob("vmess-node")["transport"]["type"], "ws");
        let vless = find_ob("vless-reality");
        assert_eq!(vless["type"], "vless");
        assert_eq!(vless["flow"], "xtls-rprx-vision");
        assert_eq!(vless["tls"]["reality"]["enabled"], true);
        assert_eq!(vless["tls"]["reality"]["public_key"], "pubkey123");
        assert_eq!(vless["tls"]["reality"]["short_id"], "abcd");
        assert_eq!(find_ob("trojan-node")["type"], "trojan");
        assert_eq!(find_ob("hy2-node")["type"], "hysteria2");
        assert_eq!(find_ob("hy2-node")["tls"]["insecure"], true);
        assert_eq!(find_ob("tuic-node")["type"], "tuic");
        assert_eq!(find_ob("tuic-node")["congestion_control"], "bbr");
        assert_eq!(find_ob("anytls-node")["type"], "anytls");

        let ssh = find_ob("ssh-node");
        assert_eq!(ssh["type"], "ssh");
        assert_eq!(ssh["user"], "root");
        assert_eq!(ssh["password"], "spass");
        assert_eq!(ssh["private_key"], "-----BEGIN KEY-----");
        assert_eq!(ssh["private_key_passphrase"], "kpass");

        let eps = res.json["endpoints"].as_array().expect("endpoints present");
        assert_eq!(eps.len(), 1);
        let wg = &eps[0];
        assert_eq!(wg["type"], "wireguard");
        assert_eq!(wg["tag"], "wg-node");
        assert_eq!(wg["private_key"], "wgpriv");
        assert_eq!(wg["mtu"], 1280);
        assert_eq!(wg["address"], json!(["172.16.0.2/32", "2606:4700:110:8a00::1/128"]));
        assert_eq!(wg["peers"][0]["address"], "9.9.9.9");
        assert_eq!(wg["peers"][0]["port"], 51820);
        assert_eq!(wg["peers"][0]["public_key"], "wgpub");
        assert_eq!(wg["peers"][0]["pre_shared_key"], "wgpsk");
        assert_eq!(wg["peers"][0]["allowed_ips"], json!(["0.0.0.0/0", "::/0"]));

        // WireGuard tag must survive inside selector group
        let group_members = find_ob("Proxy")["outbounds"].as_array().unwrap();
        assert!(group_members.iter().any(|v| v == "wg-node"));
        assert!(res
            .warnings
            .iter()
            .any(|w| w.starts_with("[INFO] ") && w.contains("wg-node") && w.contains("wireguard")));
    }

    #[test]
    fn maps_fallback_and_load_balance_to_urltest_with_info_prefix() {
        let doc = parse_yaml(
            r#"
proxies:
  - name: n1
    type: ss
    server: 1.1.1.1
    port: 8388
    cipher: aes-256-gcm
    password: pw
proxy-groups:
  - name: FB
    type: fallback
    proxies: [n1]
    interval: 120
  - name: LB
    type: load-balance
    proxies: [n1]
rules:
  - MATCH,FB
"#,
        );
        let res = compile_clash_to_singbox(&doc, &base_inst(), &AppSettings::default());
        assert!(res.json.get("endpoints").is_none());
        let obs = res.json["outbounds"].as_array().unwrap();
        assert_eq!(obs.iter().find(|o| o["tag"] == "FB").unwrap()["type"], "urltest");
        assert_eq!(obs.iter().find(|o| o["tag"] == "LB").unwrap()["type"], "urltest");
        assert!(res
            .warnings
            .iter()
            .any(|w| w.starts_with("[INFO] ") && w.contains("FB") && w.contains("fallback")));
        assert!(res
            .warnings
            .iter()
            .any(|w| w.starts_with("[INFO] ") && w.contains("LB") && w.contains("load-balance")));
    }

    #[test]
    fn prunes_empty_groups_fixed_point() {
        let doc = parse_yaml(
            r#"
proxies:
  - name: bad-node
    type: unknownproto
    server: 1.1.1.1
    port: 1234
proxy-groups:
  - name: LeafEmpty
    type: select
    proxies: [bad-node]
  - name: ParentOfEmpty
    type: select
    proxies: [LeafEmpty]
  - name: GrandParent
    type: select
    proxies: [ParentOfEmpty]
rules:
  - MATCH,GrandParent
"#,
        );
        let res = compile_clash_to_singbox(&doc, &base_inst(), &AppSettings::default());
        let obs = res.json["outbounds"].as_array().unwrap();
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0]["tag"], "direct");
        assert_eq!(res.json["route"]["final"], "direct");
        assert!(res.warnings.iter().any(|w| w.starts_with("[WARN] ")));
    }

    #[test]
    fn attaches_main_inbound_auth_and_lan_cidr_rules() {
        let mut inst = base_inst();
        inst.proxy_auth_enabled = true;
        inst.proxy_auth_username = "alice".to_string();
        inst.proxy_auth_password = "secret".to_string();
        inst.lan_disallowed_ips = vec!["10.0.0.5/32".to_string(), "  ".to_string()];
        inst.lan_allowed_ips = vec!["192.168.1.0/24".to_string()];

        let doc = parse_yaml("rules:\n  - MATCH,DIRECT\n");
        let res = compile_clash_to_singbox(&doc, &inst, &AppSettings::default());
        let inbounds = res.json["inbounds"].as_array().unwrap();
        for tag in ["mixed-in", "socks-in", "http-in"] {
            let ib = inbounds.iter().find(|i| i["tag"] == tag).unwrap();
            assert_eq!(
                ib["users"],
                json!([{ "username": "alice", "password": "secret" }])
            );
        }

        let rules = res.json["route"]["rules"].as_array().unwrap();
        assert_eq!(rules[0], json!({ "action": "sniff" }));
        assert_eq!(rules[1], json!({ "protocol": "dns", "action": "hijack-dns" }));
        assert_eq!(
            rules[2],
            json!({ "source_ip_cidr": ["10.0.0.5/32"], "action": "reject" })
        );
        assert_eq!(
            rules[3],
            json!({ "source_ip_cidr": ["192.168.1.0/24"], "invert": true, "action": "reject" })
        );
    }

    #[test]
    fn builds_modern_dns_split_and_fake_ip_without_legacy_fields() {
        let mut inst = base_inst();
        inst.dns_split_cn = true;
        inst.fake_ip_enabled = true;
        let mut settings = AppSettings::default();
        settings.dns.fake_ip_filter = vec![
            "*.lan".to_string(),
            "+.market.xiaomi.com".to_string(),
            "time.*.com".to_string(),
            "www.msftconnecttest.com".to_string(),
        ];

        let doc = parse_yaml(
            r#"
proxies:
  - name: n1
    type: ss
    server: 1.1.1.1
    port: 8388
    cipher: aes-256-gcm
    password: pw
proxy-groups:
  - name: Proxy
    type: select
    proxies: [n1]
rules:
  - MATCH,Proxy
"#,
        );
        let res = compile_clash_to_singbox(&doc, &inst, &settings);
        let dns = &res.json["dns"];
        let servers = dns["servers"].as_array().unwrap();
        for s in servers {
            assert!(s.get("address").is_none(), "must not emit legacy address field");
            assert!(s.get("type").is_some());
        }
        assert!(servers.iter().any(|s| s["tag"] == "local-dns" && s["type"] == "udp" && s["server"] == "223.5.5.5"));
        assert!(servers.iter().any(|s| s["tag"] == "remote-dns" && s["type"] == "https" && s["detour"] == "Proxy"));
        assert!(servers.iter().any(|s| s["tag"] == "fakeip-dns" && s["type"] == "fakeip" && s["inet4_range"] == "198.18.0.0/15"));
        assert_eq!(dns["final"], "remote-dns");

        let drules = dns["rules"].as_array().unwrap();
        assert_eq!(drules.len(), 3);
        assert_eq!(drules[0], json!({ "rule_set": ["geosite-cn"], "server": "local-dns" }));
        assert_eq!(drules[1]["server"], "local-dns");
        assert_eq!(drules[1]["domain_suffix"], json!(["lan", "market.xiaomi.com"]));
        assert_eq!(drules[1]["domain"], json!(["www.msftconnecttest.com"]));
        assert_eq!(drules[1]["domain_regex"], json!(["^time\\..*\\.com$"]));
        assert_eq!(drules[2], json!({ "query_type": ["A"], "server": "fakeip-dns" }));

        let rs = res.json["route"]["rule_set"].as_array().unwrap();
        assert!(rs.iter().any(|r| r["tag"] == "geosite-cn"));
        assert_eq!(res.json["route"]["default_domain_resolver"], "local-dns");
        assert_eq!(res.json["experimental"]["cache_file"], json!({ "enabled": true }));
        assert!(res.json["experimental"]["cache_file"].get("store_selected").is_none());
    }

    #[test]
    fn maps_rule_sets_and_warns_on_unmapped() {
        let providers = vec![
            RuleProviderItem {
                name: "CustomSRS".to_string(),
                enabled: true,
                url: "https://example.com/rules/custom.srs".to_string(),
                ..Default::default()
            },
            RuleProviderItem {
                name: "MetaGoogle".to_string(),
                enabled: true,
                url: "https://testingcf.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@meta/geo/geosite/google.mrs".to_string(),
                ..Default::default()
            },
            RuleProviderItem {
                name: "DisabledSet".to_string(),
                enabled: false,
                url: "https://example.com/rules/disabled.srs".to_string(),
                ..Default::default()
            },
        ];
        let doc = parse_yaml(
            r#"
proxies:
  - name: n1
    type: ss
    server: 1.1.1.1
    port: 8388
    cipher: aes-256-gcm
    password: pw
proxy-groups:
  - name: Proxy
    type: select
    proxies: [n1]
rules:
  - RULE-SET,AdBlock,REJECT
  - RULE-SET,OpenAI,Proxy
  - RULE-SET,Telegram-IP,Proxy,no-resolve
  - RULE-SET,CN-Domain,DIRECT
  - RULE-SET,CN-IP,DIRECT,no-resolve
  - RULE-SET,CustomSRS,Proxy
  - RULE-SET,MetaGoogle,Proxy
  - RULE-SET,DisabledSet,Proxy
  - RULE-SET,UnknownRuleSet,Proxy
  - MATCH,Proxy
"#,
        );
        let res = compile_clash_to_singbox_with_providers(
            &doc,
            &base_inst(),
            &AppSettings::default(),
            &providers,
        );
        let rs_tags: Vec<&str> = res.json["route"]["rule_set"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["tag"].as_str())
            .collect();
        for expected in [
            "geosite-category-ads-all",
            "geosite-openai",
            "geoip-telegram",
            "geosite-cn",
            "geoip-cn",
            "ruleset-customsrs",
            "geosite-google",
        ] {
            assert!(
                rs_tags.contains(&expected),
                "missing rule_set tag {} in {:?}",
                expected,
                rs_tags
            );
        }
        assert!(res
            .warnings
            .iter()
            .any(|w| w.starts_with("[WARN] ") && w.contains("DisabledSet")));
        assert!(res
            .warnings
            .iter()
            .any(|w| w.starts_with("[WARN] ") && w.contains("UnknownRuleSet")));
    }

    #[test]
    fn orders_strict_and_keep_direct_port_bindings_correctly() {
        let mut inst = base_inst();
        inst.port_bindings = vec![
            PortBinding {
                id: "1".to_string(),
                name: "strict-p".to_string(),
                enabled: true,
                protocol: "socks".to_string(),
                port: 18001,
                target: "Proxy".to_string(),
                mode: "strict".to_string(),
                username: String::new(),
                password: String::new(),
            },
            PortBinding {
                id: "2".to_string(),
                name: "keep-p".to_string(),
                enabled: true,
                protocol: "http".to_string(),
                port: 18002,
                target: "Proxy".to_string(),
                mode: "keep_direct".to_string(),
                username: String::new(),
                password: String::new(),
            },
        ];

        let doc = parse_yaml(
            r#"
proxies:
  - name: n1
    type: ss
    server: 1.1.1.1
    port: 8388
    cipher: aes-256-gcm
    password: pw
proxy-groups:
  - name: Proxy
    type: select
    proxies: [n1]
rules:
  - DOMAIN-SUFFIX,cn,DIRECT
  - DOMAIN-SUFFIX,example.com,Proxy
  - MATCH,Proxy
"#,
        );
        let res = compile_clash_to_singbox(&doc, &inst, &AppSettings::default());
        let rules = res.json["route"]["rules"].as_array().unwrap();
        let idx_strict = rules
            .iter()
            .position(|r| r["inbound"] == json!(["port-18001"]))
            .unwrap();
        let idx_direct = rules
            .iter()
            .position(|r| r["domain_suffix"] == json!(["cn"]))
            .unwrap();
        let idx_keep = rules
            .iter()
            .position(|r| r["inbound"] == json!(["port-18002"]))
            .unwrap();
        let idx_other = rules
            .iter()
            .position(|r| r["domain_suffix"] == json!(["example.com"]))
            .unwrap();

        assert!(idx_strict < idx_direct, "strict must precede direct rules");
        assert!(idx_direct < idx_keep, "keep_direct must follow direct rules");
        assert!(idx_keep < idx_other, "keep_direct must precede other proxy rules");
    }

    #[test]
    fn applies_group_tunings_to_urltest_and_fallback() {
        let doc: YamlValue = serde_yaml::from_str(
            r#"
proxies:
  - name: n1
    type: ss
    server: 1.2.3.4
    port: 443
    cipher: aes-128-gcm
    password: pass
proxy-groups:
  - name: Auto
    type: url-test
    proxies: [n1]
    url: https://cp.cloudflare.com/generate_204
    interval: 60
    tolerance: 20
  - name: FB
    type: fallback
    proxies: [n1]
    interval: 45
    tolerance: 15
"#,
        )
        .unwrap();
        let mut tunings = HashMap::new();
        tunings.insert(
            "Auto".to_string(),
            crate::config::GroupTuning {
                interrupt_exist_connections: true,
                idle_timeout: 600,
            },
        );
        tunings.insert(
            "FB".to_string(),
            crate::config::GroupTuning {
                interrupt_exist_connections: true,
                idle_timeout: 0,
            },
        );
        let res = compile_clash_to_singbox_with_tunings(
            &doc,
            &base_inst(),
            &AppSettings::default(),
            &[],
            &tunings,
        );
        let obs = res.json["outbounds"].as_array().unwrap();
        let auto = obs.iter().find(|o| o["tag"] == "Auto").unwrap();
        assert_eq!(auto["interval"], "60s");
        assert_eq!(auto["tolerance"], 20);
        assert_eq!(auto["interrupt_exist_connections"], true);
        assert_eq!(auto["idle_timeout"], "600s");

        let fb = obs.iter().find(|o| o["tag"] == "FB").unwrap();
        assert_eq!(fb["interval"], "45s");
        assert_eq!(fb["tolerance"], 15);
        assert_eq!(fb["interrupt_exist_connections"], true);
        assert!(fb.get("idle_timeout").is_none());
    }
}
