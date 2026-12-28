use crate::config::RuleProviderItem;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value as YamlValue};
use std::collections::HashSet;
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
