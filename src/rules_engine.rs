use crate::config::{CustomGroupConfig, RuleProviderItem};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value as YamlValue};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotatedRule {
    pub index: usize,
    pub rule: String,
    pub rule_type: String,
    pub payload: String,
    pub proxy: String,
    pub no_resolve: bool,
    pub source: String, // global_prepend | profile_prepend | base | profile_append | global_append | match
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleTestResult {
    pub matched: bool,
    pub rule: Option<AnnotatedRule>,
    pub final_proxy: Option<String>,
    pub confidence: String, // exact | best_effort | none
    pub notes: Vec<String>,
}

pub fn normalize_rule(rule: &str) -> String {
    rule.split(',')
        .map(|s| s.trim())
        .collect::<Vec<_>>()
        .join(",")
}

pub fn parse_rule_parts(rule: &str) -> (String, String, String, bool) {
    let parts: Vec<&str> = rule.split(',').map(|s| s.trim()).collect();
    if parts.is_empty() {
        return (String::new(), String::new(), String::new(), false);
    }
    let rtype = parts[0].to_ascii_uppercase();
    if rtype == "MATCH" {
        let proxy = parts.get(1).copied().unwrap_or("").to_string();
        return (rtype, String::new(), proxy, false);
    }
    let payload = parts.get(1).copied().unwrap_or("").to_string();
    let proxy = parts.get(2).copied().unwrap_or("").to_string();
    let no_resolve = parts
        .iter()
        .skip(3)
        .any(|p| p.eq_ignore_ascii_case("no-resolve"));
    (rtype, payload, proxy, no_resolve)
}

pub fn is_match_rule(rule: &str) -> bool {
    rule.trim().to_ascii_uppercase().starts_with("MATCH,")
}

/// Smart insertion: non-MATCH append rules go right BEFORE the final MATCH rule so they can actually trigger.
pub fn insert_append_smart(seq: &mut Vec<YamlValue>, append_items: Vec<YamlValue>) {
    if append_items.is_empty() {
        return;
    }
    let mut non_match = Vec::new();
    let mut match_items = Vec::new();
    for item in append_items {
        if item.as_str().map(is_match_rule).unwrap_or(false) {
            match_items.push(item);
        } else {
            non_match.push(item);
        }
    }

    if !non_match.is_empty() {
        if let Some(match_pos) = seq
            .iter()
            .position(|v| v.as_str().map(is_match_rule).unwrap_or(false))
        {
            let tail = seq.split_off(match_pos);
            seq.extend(non_match);
            seq.extend(tail);
        } else {
            seq.extend(non_match);
        }
    }

    if !match_items.is_empty() {
        // Replace existing final MATCH if user explicitly appends a MATCH rule
        seq.retain(|v| !v.as_str().map(is_match_rule).unwrap_or(false));
        seq.extend(match_items);
    }
}

pub fn extract_proxy_groups(doc: &YamlValue) -> Vec<String> {
    let mut out = vec![
        "DIRECT".to_string(),
        "REJECT".to_string(),
        "REJECT-DROP".to_string(),
    ];
    if let Some(seq) = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("proxy-groups".to_string())))
        .and_then(|v| v.as_sequence())
    {
        for item in seq {
            if let Some(name) = item
                .as_mapping()
                .and_then(|m| m.get(YamlValue::String("name".to_string())))
                .and_then(|v| v.as_str())
            {
                if !out.iter().any(|x| x == name) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

pub fn inject_rule_providers(doc: &mut YamlValue, providers: &[RuleProviderItem]) {
    if providers.is_empty() {
        return;
    }
    // Collect names explicitly referenced by RULE-SET rules
    let mut referenced = HashSet::new();
    if let Some(rules) = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("rules".to_string())))
        .and_then(|v| v.as_sequence())
    {
        for r in rules {
            if let Some(s) = r.as_str() {
                let (rt, payload, _, _) = parse_rule_parts(s);
                if rt == "RULE-SET" && !payload.is_empty() {
                    referenced.insert(payload);
                }
            }
        }
    }

    if !doc.is_mapping() {
        *doc = YamlValue::Mapping(Mapping::new());
    }
    let map = doc.as_mapping_mut().unwrap();
    let mut rp_map = map
        .get(YamlValue::String("rule-providers".to_string()))
        .and_then(|v| v.as_mapping().cloned())
        .unwrap_or_default();

    for rp in providers {
        if !rp.enabled && !referenced.contains(&rp.name) {
            continue;
        }
        if rp.name.trim().is_empty() || rp.url.trim().is_empty() {
            continue;
        }
        let ext = match rp.format.as_str() {
            "mrs" => "mrs",
            "text" => "list",
            _ => "yaml",
        };
        let mut entry = Mapping::new();
        entry.insert(
            YamlValue::String("type".to_string()),
            YamlValue::String("http".to_string()),
        );
        entry.insert(
            YamlValue::String("behavior".to_string()),
            YamlValue::String(rp.behavior.clone()),
        );
        entry.insert(
            YamlValue::String("format".to_string()),
            YamlValue::String(rp.format.clone()),
        );
        entry.insert(
            YamlValue::String("url".to_string()),
            YamlValue::String(rp.url.clone()),
        );
        entry.insert(
            YamlValue::String("path".to_string()),
            YamlValue::String(format!("./rule_provider/{}.{}", rp.name, ext)),
        );
        entry.insert(
            YamlValue::String("interval".to_string()),
            YamlValue::Number(rp.interval.max(300).into()),
        );
        rp_map.insert(
            YamlValue::String(rp.name.clone()),
            YamlValue::Mapping(entry),
        );
    }

    if !rp_map.is_empty() {
        map.insert(
            YamlValue::String("rule-providers".to_string()),
            YamlValue::Mapping(rp_map),
        );
    }
}

pub fn builtin_rule_provider_presets() -> Vec<RuleProviderItem> {
    vec![
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "AdBlock".to_string(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/category-ads-all.mrs".to_string(),
            interval: 86400,
            desc: "MetaCubeX 广告域名拦截规则集".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "OpenAI".to_string(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/openai.mrs".to_string(),
            interval: 86400,
            desc: "OpenAI / ChatGPT 域名规则集".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "AI".to_string(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/category-ai-!cn.mrs".to_string(),
            interval: 86400,
            desc: "海外 AI 服务综合规则集（Claude/Gemini/OpenAI 等）".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "YouTube".to_string(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/youtube.mrs".to_string(),
            interval: 86400,
            desc: "YouTube 域名规则集".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "Telegram-IP".to_string(),
            enabled: true,
            behavior: "ipcidr".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geoip/telegram.mrs".to_string(),
            interval: 86400,
            desc: "Telegram IP 段规则集".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "CN-Domain".to_string(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/cn.mrs".to_string(),
            interval: 86400,
            desc: "中国大陆常用域名直连规则集".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "CN-IP".to_string(),
            enabled: true,
            behavior: "ipcidr".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geoip/cn.mrs".to_string(),
            interval: 86400,
            desc: "中国大陆 IP 段直连规则集".to_string(),
        },
        RuleProviderItem {
            id: Uuid::new_v4().to_string(),
            name: "GitHub".to_string(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/github.mrs".to_string(),
            interval: 86400,
            desc: "GitHub 域名规则集".to_string(),
        },
    ]
}

fn ipv4_in_cidr(ip: std::net::Ipv4Addr, cidr: &str) -> bool {
    let Some((net_s, prefix_s)) = cidr.split_once('/') else {
        return cidr.parse::<std::net::Ipv4Addr>().ok() == Some(ip);
    };
    let (Ok(net), Ok(prefix)) = (net_s.parse::<std::net::Ipv4Addr>(), prefix_s.parse::<u32>()) else {
        return false;
    };
    if prefix > 32 {
        return false;
    }
    let mask = if prefix == 0 {
        0u32
    } else {
        !0u32 << (32 - prefix)
    };
    (u32::from(ip) & mask) == (u32::from(net) & mask)
}

fn ipv6_in_cidr(ip: std::net::Ipv6Addr, cidr: &str) -> bool {
    let Some((net_s, prefix_s)) = cidr.split_once('/') else {
        return cidr.parse::<std::net::Ipv6Addr>().ok() == Some(ip);
    };
    let (Ok(net), Ok(prefix)) = (net_s.parse::<std::net::Ipv6Addr>(), prefix_s.parse::<u32>()) else {
        return false;
    };
    if prefix > 128 {
        return false;
    }
    let mask = if prefix == 0 {
        0u128
    } else {
        !0u128 << (128 - prefix)
    };
    (u128::from(ip) & mask) == (u128::from(net) & mask)
}

fn match_ip_cidr(ip: Option<IpAddr>, cidr: &str) -> bool {
    match ip {
        Some(IpAddr::V4(v4)) => ipv4_in_cidr(v4, cidr),
        Some(IpAddr::V6(v6)) => ipv6_in_cidr(v6, cidr),
        None => false,
    }
}

fn match_port_expr(port: Option<u16>, expr: &str) -> bool {
    let Some(p) = port else { return false };
    for part in expr.split('/') {
        let part = part.trim();
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(lo), Ok(hi)) = (a.parse::<u16>(), b.parse::<u16>()) {
                if p >= lo && p <= hi {
                    return true;
                }
            }
        } else if part.parse::<u16>().ok() == Some(p) {
            return true;
        }
    }
    false
}

fn match_domain_entry(domain: &str, entry: &str) -> bool {
    let e = entry.trim().to_ascii_lowercase();
    if e.is_empty() {
        return false;
    }
    if let Some(rest) = e.strip_prefix("+.") {
        return domain == rest || domain.ends_with(&format!(".{}", rest));
    }
    if let Some(rest) = e.strip_prefix(".") {
        return domain.ends_with(&format!(".{}", rest));
    }
    domain == e
}

fn check_cached_rule_set(
    mihomo_home: &Path,
    name: &str,
    domain: Option<&str>,
    ip: Option<IpAddr>,
    port: Option<u16>,
    process: Option<&str>,
) -> Option<(bool, String)> {
    // Check yaml or list cached files
    let rp_dir = mihomo_home.join("rule_provider");
    for ext in ["yaml", "yml", "list", "txt"] {
        let p = rp_dir.join(format!("{}.{}", name, ext));
        if !p.exists() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&p) else {
            continue;
        };
        let entries: Vec<String> = if ext == "yaml" || ext == "yml" {
            serde_yaml::from_str::<YamlValue>(&content)
                .ok()
                .and_then(|v| {
                    v.as_mapping()
                        .and_then(|m| m.get(YamlValue::String("payload".to_string())))
                        .and_then(|s| s.as_sequence())
                        .map(|seq| {
                            seq.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                })
                .unwrap_or_default()
        } else {
            content
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| l.to_string())
                .collect()
        };

        for entry in entries {
            if entry.contains(',') {
                let (rt, pl, _, _) = parse_rule_parts(&entry);
                if match_single_simple(&rt, &pl, domain, ip, port, process) {
                    return Some((true, format!("命中缓存规则集 {} 中的 {}", name, entry)));
                }
            } else if let Some(d) = domain {
                if match_domain_entry(d, &entry) {
                    return Some((true, format!("命中缓存规则集 {} 中的 {}", name, entry)));
                }
            } else if match_ip_cidr(ip, &entry) {
                return Some((true, format!("命中缓存规则集 {} 中的 {}", name, entry)));
            }
        }
        return Some((false, format!("已检查缓存规则集 {}（未命中）", name)));
    }
    None
}

fn match_single_simple(
    rtype: &str,
    payload: &str,
    domain: Option<&str>,
    ip: Option<IpAddr>,
    port: Option<u16>,
    process: Option<&str>,
) -> bool {
    match rtype {
        "DOMAIN" => domain
            .map(|d| d.eq_ignore_ascii_case(payload))
            .unwrap_or(false),
        "DOMAIN-SUFFIX" => domain
            .map(|d| {
                let pl = payload.to_ascii_lowercase();
                d == pl || d.ends_with(&format!(".{}", pl))
            })
            .unwrap_or(false),
        "DOMAIN-KEYWORD" => domain
            .map(|d| d.contains(&payload.to_ascii_lowercase()))
            .unwrap_or(false),
        "DOMAIN-REGEX" => domain
            .and_then(|d| Regex::new(payload).ok().map(|re| re.is_match(d)))
            .unwrap_or(false),
        "IP-CIDR" | "IP-CIDR6" => match_ip_cidr(ip, payload),
        "SRC-IP-CIDR" => match_ip_cidr(ip, payload),
        "DST-PORT" | "SRC-PORT" => match_port_expr(port, payload),
        "PROCESS-NAME" => process
            .map(|p| p.eq_ignore_ascii_case(payload))
            .unwrap_or(false),
        "PROCESS-NAME-REGEX" => process
            .and_then(|p| Regex::new(payload).ok().map(|re| re.is_match(p)))
            .unwrap_or(false),
        _ => false,
    }
}

pub fn simulate_rules(
    rules: &[AnnotatedRule],
    target: &str,
    port: Option<u16>,
    process: Option<&str>,
    mihomo_home: &Path,
) -> RuleTestResult {
    let target_trim = target.trim();
    let parsed_ip = target_trim.parse::<IpAddr>().ok();
    let domain_lower = if parsed_ip.is_none() && !target_trim.is_empty() {
        Some(target_trim.to_ascii_lowercase())
    } else {
        None
    };

    let mut notes = Vec::new();
    let mut best_effort = false;

    for r in rules {
        let rt = r.rule_type.as_str();
        let pl = r.payload.as_str();
        match rt {
            "MATCH" => {
                return RuleTestResult {
                    matched: true,
                    final_proxy: Some(r.proxy.clone()),
                    rule: Some(r.clone()),
                    confidence: if best_effort {
                        "best_effort".to_string()
                    } else {
                        "exact".to_string()
                    },
                    notes,
                };
            }
            "GEOSITE" | "GEOIP" => {
                best_effort = true;
                if notes.len() < 6 {
                    notes.push(format!(
                        "跳过 #{} {}（{}）：二进制 Geo 库需由 Mihomo 内核查表",
                        r.index + 1,
                        rt,
                        pl
                    ));
                }
            }
            "RULE-SET" => {
                if let Some((hit, msg)) = check_cached_rule_set(
                    mihomo_home,
                    pl,
                    domain_lower.as_deref(),
                    parsed_ip,
                    port,
                    process,
                ) {
                    if hit {
                        notes.push(msg);
                        return RuleTestResult {
                            matched: true,
                            final_proxy: Some(r.proxy.clone()),
                            rule: Some(r.clone()),
                            confidence: "best_effort".to_string(),
                            notes,
                        };
                    }
                } else {
                    best_effort = true;
                    if notes.len() < 6 {
                        notes.push(format!(
                            "跳过 #{} RULE-SET（{}）：仅支持本地 yaml/list 缓存查表（mrs 需内核匹配）",
                            r.index + 1,
                            pl
                        ));
                    }
                }
            }
            _ => {
                if match_single_simple(
                    rt,
                    pl,
                    domain_lower.as_deref(),
                    parsed_ip,
                    port,
                    process,
                ) {
                    if r.no_resolve && parsed_ip.is_none() {
                        notes.push("该规则带 no-resolve".to_string());
                    }
                    return RuleTestResult {
                        matched: true,
                        final_proxy: Some(r.proxy.clone()),
                        rule: Some(r.clone()),
                        confidence: if best_effort {
                            "best_effort".to_string()
                        } else {
                            "exact".to_string()
                        },
                        notes,
                    };
                }
            }
        }
    }

    RuleTestResult {
        matched: false,
        rule: None,
        final_proxy: None,
        confidence: "none".to_string(),
        notes,
    }
}

// --- Custom / Region Auto-Select Proxy Groups ---

pub fn builtin_custom_group_presets() -> Vec<CustomGroupConfig> {
    let mk = |name: &str, pattern: &str| CustomGroupConfig {
        name: name.to_string(),
        pattern: pattern.to_string(),
        exclude: "(?i)(剩余流量|套餐到期|官网|失联|防丢|过期|到期|流量|重置|地址|群组|通知|客服)".to_string(),
        ..CustomGroupConfig::default()
    };
    vec![
        mk("🇭🇰 香港自动", "香港, HK, Hong Kong, HongKong, 🇭🇰"),
        mk("🇸🇬 新加坡自动", "新加坡, SG, Singapore, 狮城, 🇸🇬"),
        mk("🇯🇵 日本自动", "日本, JP, Japan, 东京, 大阪, 🇯🇵"),
        mk("🇹🇼 台湾自动", "台湾, TW, Taiwan, 台北, 🇹🇼"),
        mk("🇺🇸 美国自动", "美国, US, USA, United States, 🇺🇸"),
        mk("🇰🇷 韩国自动", "韩国, KR, Korea, 首尔, 🇰🇷"),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeCandidate {
    pub name: String,
    pub protocol: String,
    pub source_id: String,
    pub source_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedGroupMembers {
    pub ordered: Vec<String>,
    pub included_groups: Vec<String>,
    pub manual_nodes: Vec<String>,
    pub dynamic_nodes: Vec<String>,
}

fn build_pattern_matcher(pattern: &str, is_regex: bool) -> Result<Option<Regex>, String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if is_regex {
        let re_str = if trimmed.starts_with("(?") {
            trimmed.to_string()
        } else {
            format!("(?i){}", trimmed)
        };
        Regex::new(&re_str)
            .map(Some)
            .map_err(|e| format!("正则语法错误: {}", e))
    } else {
        let parts: Vec<String> = trimmed
            .split(|c| c == ',' || c == '，' || c == '|' || c == '\n')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(regex::escape)
            .collect();
        if parts.is_empty() {
            return Ok(None);
        }
        let expr = format!("(?i)({})", parts.join("|"));
        Regex::new(&expr)
            .map(Some)
            .map_err(|e| format!("关键词编译失败: {}", e))
    }
}

pub fn extract_proxy_names(doc: &YamlValue) -> Vec<String> {
    extract_proxy_candidates(doc)
        .into_iter()
        .map(|c| c.name)
        .collect()
}

pub fn extract_proxy_candidates(doc: &YamlValue) -> Vec<NodeCandidate> {
    let mut out = Vec::new();
    if let Some(seq) = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("proxies".to_string())))
        .and_then(|v| v.as_sequence())
    {
        for item in seq {
            if let Some(m) = item.as_mapping() {
                if let Some(name) = m
                    .get(YamlValue::String("name".to_string()))
                    .and_then(|v| v.as_str())
                {
                    let proto = m
                        .get(YamlValue::String("type".to_string()))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    out.push(NodeCandidate {
                        name: name.to_string(),
                        protocol: proto,
                        source_id: String::new(),
                        source_name: String::new(),
                    });
                }
            }
        }
    }
    out
}

pub fn match_nodes_for_group(
    group: &CustomGroupConfig,
    all_nodes: &[String],
) -> Result<Vec<String>, String> {
    let candidates: Vec<NodeCandidate> = all_nodes
        .iter()
        .map(|n| NodeCandidate {
            name: n.clone(),
            protocol: String::new(),
            source_id: String::new(),
            source_name: String::new(),
        })
        .collect();
    let res = resolve_group_members(group, &candidates, &HashSet::new())?;
    Ok(res.dynamic_nodes)
}

pub fn resolve_group_members(
    group: &CustomGroupConfig,
    candidates: &[NodeCandidate],
    available_groups: &HashSet<String>,
) -> Result<ResolvedGroupMembers, String> {
    let include_re = build_pattern_matcher(&group.pattern, group.is_regex)?;
    let exclude_is_regex = group.is_regex || group.exclude.trim().starts_with("(?");
    let exclude_re = build_pattern_matcher(&group.exclude, exclude_is_regex)?;

    let builtins: HashSet<&str> = ["DIRECT", "REJECT", "REJECT-DROP", "PASS"].into_iter().collect();
    let mut included_groups = Vec::new();
    for gname in &group.include_groups {
        let g = gname.trim();
        if g.is_empty() || g == group.name.trim() {
            continue;
        }
        if builtins.contains(g)
            || available_groups.is_empty()
            || available_groups.contains(g)
        {
            if !included_groups.iter().any(|x: &String| x == g) {
                included_groups.push(g.to_string());
            }
        }
    }

    let node_name_set: HashSet<&str> = candidates.iter().map(|c| c.name.as_str()).collect();
    let mut manual_nodes = Vec::new();
    for n in &group.manual_nodes {
        let nm = n.trim();
        if nm.is_empty() {
            continue;
        }
        if (candidates.is_empty() || node_name_set.contains(nm))
            && !manual_nodes.iter().any(|x: &String| x == nm)
        {
            manual_nodes.push(nm.to_string());
        }
    }

    let has_explicit_members = !group.include_groups.is_empty() || !group.manual_nodes.is_empty();
    let has_filter_criteria = group.include_all
        || include_re.is_some()
        || !group.source_ids.is_empty()
        || !group.protocols.is_empty();

    let source_filter: HashSet<&str> = group
        .source_ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let proto_filter: HashSet<String> = group
        .protocols
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut dynamic_nodes = Vec::new();
    if has_filter_criteria || !has_explicit_members {
        for cand in candidates {
            if !source_filter.is_empty() && !source_filter.contains(cand.source_id.as_str()) {
                continue;
            }
            if !proto_filter.is_empty()
                && !proto_filter.contains(&cand.protocol.to_ascii_lowercase())
            {
                continue;
            }
            if let Some(re) = &include_re {
                if !re.is_match(&cand.name) {
                    continue;
                }
            }
            if let Some(re) = &exclude_re {
                if re.is_match(&cand.name) {
                    continue;
                }
            }
            if !dynamic_nodes.iter().any(|x: &String| x == &cand.name) {
                dynamic_nodes.push(cand.name.clone());
            }
        }
    }

    // Build deduplicated pool preserving priority: member_order -> included_groups -> manual_nodes -> dynamic_nodes
    let mut pool: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in included_groups
        .iter()
        .chain(manual_nodes.iter())
        .chain(dynamic_nodes.iter())
    {
        if seen.insert(item.clone()) {
            pool.push(item.clone());
        }
    }

    let pool_set: HashSet<String> = pool.iter().cloned().collect();
    let mut ordered: Vec<String> = Vec::new();
    let mut placed: HashSet<String> = HashSet::new();
    for pref in &group.member_order {
        if pool_set.contains(pref) && placed.insert(pref.clone()) {
            ordered.push(pref.clone());
        }
    }
    for item in pool {
        if placed.insert(item.clone()) {
            ordered.push(item);
        }
    }

    Ok(ResolvedGroupMembers {
        ordered,
        included_groups,
        manual_nodes,
        dynamic_nodes,
    })
}

/// Detects circular references among enabled groups (returns human-readable cycle path).
pub fn detect_group_cycle(groups: &[CustomGroupConfig]) -> Option<String> {
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for g in groups {
        if !g.enabled || g.name.trim().is_empty() {
            continue;
        }
        adj.insert(
            g.name.trim(),
            g.include_groups
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect(),
        );
    }

    // Also include inject_targets edges (target -> child) since target embeds child
    for g in groups {
        if !g.enabled || g.name.trim().is_empty() {
            continue;
        }
        for t in &g.inject_targets {
            let tt = t.trim();
            if tt.is_empty() || tt == g.name.trim() {
                continue;
            }
            if let Some(list) = adj.get_mut(tt) {
                if !list.contains(&g.name.trim()) {
                    list.push(g.name.trim());
                }
            }
        }
    }

    let mut state: HashMap<&str, u8> = HashMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<&str> = Vec::new();

    fn dfs<'a>(
        node: &'a str,
        adj: &HashMap<&'a str, Vec<&'a str>>,
        state: &mut HashMap<&'a str, u8>,
        stack: &mut Vec<&'a str>,
    ) -> Option<String> {
        state.insert(node, 1);
        stack.push(node);
        if let Some(neighbors) = adj.get(node) {
            for &nxt in neighbors {
                if !adj.contains_key(nxt) {
                    continue;
                }
                match state.get(nxt).copied().unwrap_or(0) {
                    1 => {
                        let start = stack.iter().position(|&x| x == nxt).unwrap_or(0);
                        let mut cycle: Vec<&str> = stack[start..].to_vec();
                        cycle.push(nxt);
                        return Some(format!("检测到策略组循环引用: {}", cycle.join(" → ")));
                    }
                    0 => {
                        if let Some(msg) = dfs(nxt, adj, state, stack) {
                            return Some(msg);
                        }
                    }
                    _ => {}
                }
            }
        }
        stack.pop();
        state.insert(node, 2);
        None
    }

    for g in groups {
        if !g.enabled || g.name.trim().is_empty() {
            continue;
        }
        let n = g.name.trim();
        if state.get(n).copied().unwrap_or(0) == 0 {
            if let Some(msg) = dfs(n, &adj, &mut state, &mut stack) {
                return Some(msg);
            }
        }
    }
    None
}

fn group_in_scope(g: &CustomGroupConfig, instance_id: Option<&str>, profile_id: Option<&str>) -> bool {
    if !g.scope_instance_ids.is_empty() {
        let Some(iid) = instance_id else {
            return true;
        };
        if !g.scope_instance_ids.iter().any(|x| x == iid) {
            return false;
        }
    }
    if !g.scope_profile_ids.is_empty() {
        let Some(pid) = profile_id else {
            return true;
        };
        if !g.scope_profile_ids.iter().any(|x| x == pid) {
            return false;
        }
    }
    true
}

pub fn inject_custom_groups_scoped(
    doc: &mut YamlValue,
    custom_groups: &[CustomGroupConfig],
    candidates: &[NodeCandidate],
    instance_id: Option<&str>,
    profile_id: Option<&str>,
    groups_takeover: bool,
) {
    if custom_groups.is_empty() {
        return;
    }
    let has_nodes = !candidates.is_empty() || !extract_proxy_names(doc).is_empty();
    if !has_nodes {
        return;
    }
    if !doc.is_mapping() {
        *doc = YamlValue::Mapping(Mapping::new());
    }
    let map = doc.as_mapping_mut().unwrap();
    let mut groups_seq = if groups_takeover {
        Vec::new()
    } else {
        map.get(YamlValue::String("proxy-groups".to_string()))
            .and_then(|v| v.as_sequence().cloned())
            .unwrap_or_default()
    };

    let mut active_groups: Vec<&CustomGroupConfig> = custom_groups
        .iter()
        .filter(|g| g.enabled && !g.name.trim().is_empty() && group_in_scope(g, instance_id, profile_id))
        .collect();
    active_groups.sort_by_key(|g| g.sort_order);
    if active_groups.is_empty() {
        return;
    }

    let mut available_groups: HashSet<String> = HashSet::new();
    for g in &groups_seq {
        if let Some(n) = g
            .as_mapping()
            .and_then(|m| m.get(YamlValue::String("name".to_string())))
            .and_then(|v| v.as_str())
        {
            available_groups.insert(n.to_string());
        }
    }
    for cg in &active_groups {
        available_groups.insert(cg.name.trim().to_string());
    }

    // Track created groups + their inject targets + match override
    let mut inject_pairs: Vec<(String, Vec<String>)> = Vec::new();
    let mut created_groups: Vec<YamlValue> = Vec::new();
    let mut created_names: HashSet<String> = HashSet::new();
    let mut default_match_override: Option<String> = None;

    for cg in &active_groups {
        let Ok(resolved) = resolve_group_members(cg, candidates, &available_groups) else {
            continue;
        };
        if resolved.ordered.is_empty() {
            continue;
        }
        let gname = cg.name.trim().to_string();
        if !groups_takeover {
            groups_seq.retain(|g| {
                g.as_mapping()
                    .and_then(|m| m.get(YamlValue::String("name".to_string())))
                    .and_then(|v| v.as_str())
                    != Some(gname.as_str())
            });
        }

        let gtype = match cg.group_type.as_str() {
            "url-test" | "fallback" | "load-balance" | "select" => cg.group_type.as_str(),
            _ => "url-test",
        };
        let mut g = Mapping::new();
        g.insert(
            YamlValue::String("name".to_string()),
            YamlValue::String(gname.clone()),
        );
        g.insert(
            YamlValue::String("type".to_string()),
            YamlValue::String(gtype.to_string()),
        );
        g.insert(
            YamlValue::String("proxies".to_string()),
            YamlValue::Sequence(resolved.ordered.into_iter().map(YamlValue::String).collect()),
        );
        if cg.hidden {
            g.insert(YamlValue::String("hidden".to_string()), YamlValue::Bool(true));
        }
        if gtype == "load-balance" && !cg.strategy.trim().is_empty() {
            g.insert(
                YamlValue::String("strategy".to_string()),
                YamlValue::String(cg.strategy.trim().to_string()),
            );
        }
        if gtype != "select" {
            let url = if cg.url.trim().is_empty() {
                "https://www.gstatic.com/generate_204"
            } else {
                cg.url.trim()
            };
            g.insert(
                YamlValue::String("url".to_string()),
                YamlValue::String(url.to_string()),
            );
            g.insert(
                YamlValue::String("interval".to_string()),
                YamlValue::Number(cg.interval.max(30).into()),
            );
            g.insert(
                YamlValue::String("lazy".to_string()),
                YamlValue::Bool(cg.lazy),
            );
            if gtype == "url-test" && cg.tolerance > 0 {
                g.insert(
                    YamlValue::String("tolerance".to_string()),
                    YamlValue::Number(cg.tolerance.into()),
                );
            }
            if cg.timeout > 0 {
                g.insert(
                    YamlValue::String("timeout".to_string()),
                    YamlValue::Number(cg.timeout.into()),
                );
            }
            if cg.max_failed_times > 0 {
                g.insert(
                    YamlValue::String("max-failed-times".to_string()),
                    YamlValue::Number(cg.max_failed_times.into()),
                );
            }
            let exp = cg.expected_status.trim();
            if !exp.is_empty() {
                g.insert(
                    YamlValue::String("expected-status".to_string()),
                    YamlValue::String(exp.to_string()),
                );
            }
        }
        created_groups.push(YamlValue::Mapping(g));
        created_names.insert(gname.clone());

        if cg.is_default_match {
            default_match_override = Some(gname.clone());
        }

        let targets: Vec<String> = if !cg.inject_targets.is_empty() {
            cg.inject_targets
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && s != &gname)
                .collect()
        } else if cg.inject_into_select && !groups_takeover {
            vec!["手动选择".to_string()]
        } else {
            Vec::new()
        };
        if !targets.is_empty() {
            inject_pairs.push((gname, targets));
        }
    }

    if created_groups.is_empty() {
        return;
    }

    // Prune any dangling group refs (e.g. skipped empty groups)
    let mut all_valid_targets: HashSet<String> = candidates.iter().map(|c| c.name.clone()).collect();
    for g in &groups_seq {
        if let Some(n) = g
            .as_mapping()
            .and_then(|m| m.get(YamlValue::String("name".to_string())))
            .and_then(|v| v.as_str())
        {
            all_valid_targets.insert(n.to_string());
        }
    }
    all_valid_targets.extend(created_names.iter().cloned());
    for bi in ["DIRECT", "REJECT", "REJECT-DROP", "PASS"] {
        all_valid_targets.insert(bi.to_string());
    }
    for g in &mut created_groups {
        if let Some(gm) = g.as_mapping_mut() {
            if let Some(YamlValue::Sequence(plist)) = gm.get_mut(YamlValue::String("proxies".to_string())) {
                plist.retain(|v| v.as_str().map(|s| all_valid_targets.contains(s)).unwrap_or(false));
                if plist.is_empty() {
                    plist.push(YamlValue::String("DIRECT".to_string()));
                }
            }
        }
    }

    if groups_takeover {
        groups_seq = created_groups;
    } else {
        let insert_at = groups_seq
            .iter()
            .position(|g| {
                g.as_mapping()
                    .and_then(|m| m.get(YamlValue::String("name".to_string())))
                    .and_then(|v| v.as_str())
                    == Some("手动选择")
            })
            .map(|i| i + 1)
            .unwrap_or(groups_seq.len());
        let tail = groups_seq.split_off(insert_at);
        groups_seq.extend(created_groups);
        groups_seq.extend(tail);
    }

    // Inject child group names into target select groups
    for (child_name, targets) in &inject_pairs {
        for target in targets {
            if target == child_name {
                continue;
            }
            let target_idx = groups_seq.iter().position(|g| {
                g.as_mapping()
                    .and_then(|m| m.get(YamlValue::String("name".to_string())))
                    .and_then(|v| v.as_str())
                    == Some(target.as_str())
            });
            let idx = target_idx.or_else(|| {
                if target == "手动选择" {
                    groups_seq.iter().position(|g| {
                        g.as_mapping()
                            .and_then(|m| m.get(YamlValue::String("type".to_string())))
                            .and_then(|v| v.as_str())
                            == Some("select")
                    })
                } else {
                    None
                }
            });
            if let Some(i) = idx {
                if let Some(sel_map) = groups_seq[i].as_mapping_mut() {
                    let mut plist = sel_map
                        .get(YamlValue::String("proxies".to_string()))
                        .and_then(|v| v.as_sequence().cloned())
                        .unwrap_or_default();
                    if !plist.iter().any(|v| v.as_str() == Some(child_name.as_str())) {
                        let insert_pos = plist
                            .iter()
                            .position(|v| v.as_str() == Some("DIRECT"))
                            .unwrap_or(0);
                        plist.insert(insert_pos, YamlValue::String(child_name.clone()));
                        sel_map.insert(
                            YamlValue::String("proxies".to_string()),
                            YamlValue::Sequence(plist),
                        );
                    }
                }
            }
        }
    }

    // Update MATCH rule target if a group requested is_default_match
    if let Some(match_target) = default_match_override {
        if let Some(YamlValue::Sequence(rules)) = map.get_mut(YamlValue::String("rules".to_string())) {
            let mut replaced = false;
            for r in rules.iter_mut() {
                if let Some(s) = r.as_str() {
                    if is_match_rule(s) {
                        *r = YamlValue::String(format!("MATCH,{}", match_target));
                        replaced = true;
                        break;
                    }
                }
            }
            if !replaced {
                rules.push(YamlValue::String(format!("MATCH,{}", match_target)));
            }
        }
    }

    map.insert(
        YamlValue::String("proxy-groups".to_string()),
        YamlValue::Sequence(groups_seq),
    );
}

#[cfg(test)]
mod group_tests {
    use super::*;

    fn sample_candidates() -> Vec<NodeCandidate> {
        vec![
            NodeCandidate {
                name: "[A] SG-1".to_string(),
                protocol: "vless".to_string(),
                source_id: "src-a".to_string(),
                source_name: "A".to_string(),
            },
            NodeCandidate {
                name: "[A] JP-1".to_string(),
                protocol: "anytls".to_string(),
                source_id: "src-a".to_string(),
                source_name: "A".to_string(),
            },
            NodeCandidate {
                name: "[B] SG-2".to_string(),
                protocol: "ss".to_string(),
                source_id: "src-b".to_string(),
                source_name: "B".to_string(),
            },
        ]
    }

    #[test]
    fn resolves_source_protocol_nested_groups_and_order() {
        let mut avail = HashSet::new();
        avail.insert("🇸🇬 SG自动".to_string());
        let g = CustomGroupConfig {
            name: "AI出口".to_string(),
            group_type: "fallback".to_string(),
            source_ids: vec!["src-a".to_string()],
            protocols: vec!["vless".to_string()],
            include_groups: vec!["🇸🇬 SG自动".to_string(), "DIRECT".to_string()],
            manual_nodes: vec!["[B] SG-2".to_string()],
            member_order: vec!["[B] SG-2".to_string(), "🇸🇬 SG自动".to_string()],
            ..Default::default()
        };
        let r = resolve_group_members(&g, &sample_candidates(), &avail).unwrap();
        assert_eq!(r.dynamic_nodes, vec!["[A] SG-1"]);
        assert_eq!(
            r.ordered,
            vec!["[B] SG-2", "🇸🇬 SG自动", "DIRECT", "[A] SG-1"]
        );
    }

    #[test]
    fn detects_group_reference_cycle() {
        let a = CustomGroupConfig {
            name: "A".to_string(),
            enabled: true,
            include_groups: vec!["B".to_string()],
            ..Default::default()
        };
        let b = CustomGroupConfig {
            name: "B".to_string(),
            enabled: true,
            include_groups: vec!["A".to_string()],
            ..Default::default()
        };
        let msg = detect_group_cycle(&[a, b]).expect("expected cycle");
        assert!(msg.contains("A → B → A") || msg.contains("B → A → B"));
    }

    #[test]
    fn takeover_replaces_builtin_groups_and_sets_match_and_strategy() {
        let mut doc: YamlValue = serde_yaml::from_str(
            r#"
proxies:
  - name: "[A] SG-1"
    type: vless
  - name: "[A] JP-1"
    type: anytls
proxy-groups:
  - name: 手动选择
    type: select
    proxies: [DIRECT]
rules:
  - MATCH,手动选择
"#,
        )
        .unwrap();
        let lb = CustomGroupConfig {
            name: "LB".to_string(),
            group_type: "load-balance".to_string(),
            strategy: "consistent-hashing".to_string(),
            hidden: true,
            include_all: true,
            sort_order: 1,
            ..Default::default()
        };
        let main_sel = CustomGroupConfig {
            name: "主出口".to_string(),
            group_type: "select".to_string(),
            include_groups: vec!["LB".to_string(), "DIRECT".to_string()],
            is_default_match: true,
            sort_order: 0,
            ..Default::default()
        };
        inject_custom_groups_scoped(
            &mut doc,
            &[lb, main_sel],
            &sample_candidates()[..2],
            Some("default"),
            None,
            true,
        );
        let pgs = doc["proxy-groups"].as_sequence().unwrap();
        assert_eq!(pgs.len(), 2);
        assert_eq!(pgs[0]["name"], "主出口");
        assert_eq!(pgs[1]["name"], "LB");
        assert_eq!(pgs[1]["strategy"], "consistent-hashing");
        assert_eq!(pgs[1]["hidden"], true);
        assert_eq!(doc["rules"][0], "MATCH,主出口");
    }
}
