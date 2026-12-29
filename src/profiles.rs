use crate::config::{
    now_ts, CollectionConfig, EnhancementSet, ManualNode, ProfileMeta, ProfileType,
    RuleProviderItem, SubscriptionExtra,
};
use crate::js_engine::run_script;
use crate::mihomo::{default_minimal_config, inject_managed_settings, reload_or_restart_core};
use crate::rules_engine::{
    extract_proxy_groups, inject_custom_groups, inject_rule_providers, insert_append_smart,
    is_match_rule, normalize_rule, parse_rule_parts, AnnotatedRule,
};
use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde::Deserialize;
use serde_yaml::{Mapping, Value as YamlValue};
use std::collections::HashSet;

pub fn parse_subscription_userinfo(header_val: &str) -> SubscriptionExtra {
    let mut extra = SubscriptionExtra::default();
    for part in header_val.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "upload" => extra.upload = val.parse().unwrap_or(0),
                "download" => extra.download = val.parse().unwrap_or(0),
                "total" => extra.total = val.parse().unwrap_or(0),
                "expire" => extra.expire = val.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    extra
}

pub fn count_proxies(doc: &YamlValue) -> usize {
    doc.as_mapping()
        .and_then(|m| m.get(YamlValue::String("proxies".to_string())))
        .and_then(|v| v.as_sequence())
        .map(|s| s.len())
        .unwrap_or(0)
}

pub fn deep_merge(base: &mut YamlValue, overlay: &YamlValue) {
    match (base, overlay) {
        (YamlValue::Mapping(bm), YamlValue::Mapping(om)) => {
            for (k, v) in om {
                if let Some(existing) = bm.get_mut(k) {
                    deep_merge(existing, v);
                } else {
                    bm.insert(k.clone(), v.clone());
                }
            }
        }
        (b, o) => {
            *b = o.clone();
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ListEnhancement {
    prepend: Vec<YamlValue>,
    append: Vec<YamlValue>,
    delete: Vec<YamlValue>,
}

fn item_name(v: &YamlValue) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    v.as_mapping()
        .and_then(|m| m.get(YamlValue::String("name".to_string())))
        .and_then(|n| n.as_str())
        .map(|s| s.to_string())
}

fn apply_list_enhancement(doc: &mut YamlValue, key: &str, yaml_text: &str) -> Result<()> {
    let trimmed = yaml_text.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let enh: ListEnhancement = match serde_yaml::from_str(trimmed) {
        Ok(e) => e,
        Err(e) => return Err(anyhow!("invalid {} enhancement YAML: {}", key, e)),
    };
    if enh.prepend.is_empty() && enh.append.is_empty() && enh.delete.is_empty() {
        return Ok(());
    }
    if !doc.is_mapping() {
        *doc = YamlValue::Mapping(Mapping::new());
    }
    let map = doc.as_mapping_mut().unwrap();
    let mut seq = map
        .get(YamlValue::String(key.to_string()))
        .and_then(|v| v.as_sequence().cloned())
        .unwrap_or_default();

    if !enh.delete.is_empty() {
        let del_keys: HashSet<String> = enh
            .delete
            .iter()
            .filter_map(item_name)
            .map(|s| if key == "rules" { normalize_rule(&s) } else { s })
            .collect();
        seq.retain(|item| match item_name(item) {
            Some(n) => {
                let cmp = if key == "rules" { normalize_rule(&n) } else { n };
                !del_keys.contains(&cmp)
            }
            None => true,
        });
    }

    if !enh.prepend.is_empty() {
        let mut combined = enh.prepend;
        combined.extend(seq);
        seq = combined;
    }

    if !enh.append.is_empty() {
        if key == "rules" {
            // Smart insertion: keep non-MATCH append rules right BEFORE the final MATCH rule
            insert_append_smart(&mut seq, enh.append);
        } else {
            seq.extend(enh.append);
        }
    }

    map.insert(YamlValue::String(key.to_string()), YamlValue::Sequence(seq));
    Ok(())
}

pub fn apply_enhancements(
    mut doc: YamlValue,
    profile_name: &str,
    global: Option<&EnhancementSet>,
    per_profile: &EnhancementSet,
) -> Result<YamlValue> {
    let sets: Vec<&EnhancementSet> = match global {
        Some(g) => vec![g, per_profile],
        None => vec![per_profile],
    };
    for s in sets {
        let mtxt = s.merge.trim();
        if !mtxt.is_empty() {
            let ov: YamlValue = serde_yaml::from_str(mtxt)
                .map_err(|e| anyhow!("invalid merge YAML: {}", e))?;
            if ov.is_mapping() {
                deep_merge(&mut doc, &ov);
            }
        }
        apply_list_enhancement(&mut doc, "rules", &s.rules)?;
        apply_list_enhancement(&mut doc, "proxies", &s.proxies)?;
        apply_list_enhancement(&mut doc, "proxy-groups", &s.groups)?;
        if !s.script.trim().is_empty() {
            doc = run_script(&s.script, &doc, profile_name)?;
        }
    }
    Ok(doc)
}

pub fn parse_manual_node_fields(raw_yaml: &str) -> Result<(String, String, String, u16, YamlValue)> {
    let mut val: YamlValue = serde_yaml::from_str(raw_yaml).context("invalid node YAML")?;
    // Allow users to paste a list item "- name: ..."
    if let YamlValue::Sequence(seq) = val {
        val = seq
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("node YAML list is empty"))?;
    }
    let map = val
        .as_mapping()
        .ok_or_else(|| anyhow!("node YAML must be a mapping"))?;
    let name = map
        .get(YamlValue::String("name".to_string()))
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("node YAML missing 'name'"))?
        .to_string();
    let protocol = map
        .get(YamlValue::String("type".to_string()))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let server = map
        .get(YamlValue::String("server".to_string()))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let port = map
        .get(YamlValue::String("port".to_string()))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u16;
    Ok((name, protocol, server, port, val))
}

pub fn build_collection_yaml(
    cfg: &CollectionConfig,
    source_profiles: &[(ProfileMeta, String)],
    manual_nodes: &[ManualNode],
) -> Result<YamlValue> {
    let filter_re = if cfg.filter_regex.trim().is_empty() {
        None
    } else {
        Some(Regex::new(&cfg.filter_regex).context("invalid filter regex")?)
    };
    let exclude_re = if cfg.exclude_regex.trim().is_empty() {
        None
    } else {
        Some(Regex::new(&cfg.exclude_regex).context("invalid exclude regex")?)
    };

    let mut proxies: Vec<YamlValue> = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();

    let mut push_unique = |mut node: YamlValue, prefix: Option<&str>| {
        let Some(map) = node.as_mapping_mut() else {
            return;
        };
        let Some(orig_name) = map
            .get(YamlValue::String("name".to_string()))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
        else {
            return;
        };
        if let Some(re) = &filter_re {
            if !re.is_match(&orig_name) {
                return;
            }
        }
        if let Some(re) = &exclude_re {
            if re.is_match(&orig_name) {
                return;
            }
        }
        let mut final_name = match prefix {
            Some(p) if !p.is_empty() => format!("[{}] {}", p, orig_name),
            _ => orig_name,
        };
        if used_names.contains(&final_name) {
            let mut idx = 2;
            loop {
                let candidate = format!("{} #{}", final_name, idx);
                if !used_names.contains(&candidate) {
                    final_name = candidate;
                    break;
                }
                idx += 1;
            }
        }
        used_names.insert(final_name.clone());
        map.insert(
            YamlValue::String("name".to_string()),
            YamlValue::String(final_name),
        );
        proxies.push(node);
    };

    if cfg.include_manual_nodes {
        for mn in manual_nodes {
            if !mn.enabled {
                continue;
            }
            if let Ok((_, _, _, _, node)) = parse_manual_node_fields(&mn.raw_yaml) {
                push_unique(node, None);
            }
        }
    }

    for (meta, yaml_text) in source_profiles {
        let Ok(doc) = serde_yaml::from_str::<YamlValue>(yaml_text) else {
            continue;
        };
        if let Some(seq) = doc
            .as_mapping()
            .and_then(|m| m.get(YamlValue::String("proxies".to_string())))
            .and_then(|v| v.as_sequence())
        {
            let prefix = if cfg.add_prefix {
                Some(meta.name.as_str())
            } else {
                None
            };
            for item in seq {
                push_unique(item.clone(), prefix);
            }
        }
    }

    let names: Vec<YamlValue> = proxies
        .iter()
        .filter_map(item_name)
        .map(YamlValue::String)
        .collect();

    let all_with_direct = {
        let mut v = vec![
            YamlValue::String("自动选择".to_string()),
            YamlValue::String("负载均衡".to_string()),
            YamlValue::String("故障转移".to_string()),
            YamlValue::String("DIRECT".to_string()),
        ];
        v.extend(names.clone());
        v
    };

    let test_url = if cfg.test_url.trim().is_empty() {
        "https://www.gstatic.com/generate_204".to_string()
    } else {
        cfg.test_url.clone()
    };
    let interval = if cfg.test_interval == 0 {
        300
    } else {
        cfg.test_interval
    };
    let node_list_or_direct = if names.is_empty() {
        vec![YamlValue::String("DIRECT".to_string())]
    } else {
        names
    };

    let mk_group = |name: &str, gtype: &str, list: Vec<YamlValue>, with_test: bool| {
        let mut g = Mapping::new();
        g.insert(
            YamlValue::String("name".to_string()),
            YamlValue::String(name.to_string()),
        );
        g.insert(
            YamlValue::String("type".to_string()),
            YamlValue::String(gtype.to_string()),
        );
        g.insert(
            YamlValue::String("proxies".to_string()),
            YamlValue::Sequence(list),
        );
        if with_test {
            g.insert(
                YamlValue::String("url".to_string()),
                YamlValue::String(test_url.clone()),
            );
            g.insert(
                YamlValue::String("interval".to_string()),
                YamlValue::Number(interval.into()),
            );
            g.insert(
                YamlValue::String("lazy".to_string()),
                YamlValue::Bool(cfg.test_lazy),
            );
            if gtype == "url-test" && cfg.test_tolerance > 0 {
                g.insert(
                    YamlValue::String("tolerance".to_string()),
                    YamlValue::Number(cfg.test_tolerance.into()),
                );
            }
        }
        YamlValue::Mapping(g)
    };

    let groups = vec![
        mk_group("手动选择", "select", all_with_direct, false),
        mk_group("自动选择", "url-test", node_list_or_direct.clone(), true),
        mk_group("负载均衡", "load-balance", node_list_or_direct.clone(), true),
        mk_group("故障转移", "fallback", node_list_or_direct, true),
    ];

    let match_target = match cfg.default_match_group.as_str() {
        "自动选择" | "负载均衡" | "故障转移" | "手动选择" => cfg.default_match_group.clone(),
        _ => "手动选择".to_string(),
    };

    let rules = vec![
        YamlValue::String("IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string()),
        YamlValue::String("IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string()),
        YamlValue::String("IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string()),
        YamlValue::String("IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string()),
        YamlValue::String("GEOSITE,CN,DIRECT".to_string()),
        YamlValue::String("GEOIP,CN,DIRECT,no-resolve".to_string()),
        YamlValue::String(format!("MATCH,{}", match_target)),
    ];

    let mut root = Mapping::new();
    root.insert(
        YamlValue::String("proxies".to_string()),
        YamlValue::Sequence(proxies),
    );
    root.insert(
        YamlValue::String("proxy-groups".to_string()),
        YamlValue::Sequence(groups),
    );
    root.insert(
        YamlValue::String("rules".to_string()),
        YamlValue::Sequence(rules),
    );
    Ok(YamlValue::Mapping(root))
}

pub async fn compose_profile_yaml(state: &AppState, profile_id: &str) -> Result<(YamlValue, usize)> {
    let (meta, settings, global_enh, manual_nodes, source_pairs) = {
        let store = state.store.read().await;
        let meta = store
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| anyhow!("profile not found: {}", profile_id))?;
        let pairs: Vec<(ProfileMeta, String)> = match (&meta.profile_type, &meta.collection) {
            (ProfileType::Collection, Some(cfg)) => cfg
                .sources
                .iter()
                .filter_map(|sid| {
                    store
                        .profiles
                        .iter()
                        .find(|p| p.id == *sid)
                        .cloned()
                        .map(|sm| {
                            let y = state.paths.read_profile_yaml(&sm.id);
                            (sm, y)
                        })
                })
                .collect(),
            _ => Vec::new(),
        };
        (
            meta,
            store.settings.clone(),
            store.global_enhancements.clone(),
            store.manual_nodes.clone(),
            pairs,
        )
    };

    let base_doc = match meta.profile_type {
        ProfileType::Collection => {
            let cfg = meta.collection.clone().unwrap_or_default();
            build_collection_yaml(&cfg, &source_pairs, &manual_nodes)?
        }
        _ => {
            let raw = state.paths.read_profile_yaml(&meta.id);
            if raw.trim().is_empty() {
                default_minimal_config()
            } else {
                serde_yaml::from_str(&raw).context("failed to parse base profile YAML")?
            }
        }
    };

    let node_count = count_proxies(&base_doc);
    let per_profile_enh = state.paths.read_enhancement_set(&meta.id);
    let enhanced = apply_enhancements(
        base_doc,
        &meta.name,
        if meta.enable_global_enhancements {
            Some(&global_enh)
        } else {
            None
        },
        &per_profile_enh,
    )?;

    let final_doc = inject_managed_settings(enhanced, &settings);
    let mut final_doc = final_doc;
    let (rp_list, cg_list) = {
        let store = state.store.read().await;
        (store.rule_providers.clone(), store.custom_groups.clone())
    };
    inject_custom_groups(&mut final_doc, &cg_list);
    inject_rule_providers(&mut final_doc, &rp_list);
    Ok((final_doc, node_count))
}

#[derive(serde::Serialize)]
pub struct RulesDetailResponse {
    pub profile_id: String,
    pub profile_name: String,
    pub profile_type: ProfileType,
    pub match_group: Option<String>,
    pub proxy_groups: Vec<String>,
    pub rules: Vec<AnnotatedRule>,
    pub rule_providers: Vec<RuleProviderItem>,
}

pub async fn get_rules_detail(state: &AppState, profile_id: &str) -> Result<RulesDetailResponse> {
    let (doc, _) = compose_profile_yaml(state, profile_id).await?;
    let (meta, global_enh, rp_list) = {
        let store = state.store.read().await;
        let meta = store
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| anyhow!("profile not found"))?;
        (
            meta,
            store.global_enhancements.clone(),
            store.rule_providers.clone(),
        )
    };
    let per_enh = state.paths.read_enhancement_set(profile_id);

    let parse_list = |txt: &str| -> (HashSet<String>, HashSet<String>) {
        let parsed: ListEnhancement = serde_yaml::from_str(txt.trim()).unwrap_or_default();
        let prep = parsed
            .prepend
            .iter()
            .filter_map(|v| v.as_str().map(normalize_rule))
            .collect();
        let app = parsed
            .append
            .iter()
            .filter_map(|v| v.as_str().map(normalize_rule))
            .collect();
        (prep, app)
    };

    let (g_prep, g_app) = if meta.enable_global_enhancements {
        parse_list(&global_enh.rules)
    } else {
        (HashSet::new(), HashSet::new())
    };
    let (p_prep, p_app) = parse_list(&per_enh.rules);

    let proxy_groups = extract_proxy_groups(&doc);
    let mut rules = Vec::new();
    let mut match_group = None;

    if let Some(seq) = doc
        .as_mapping()
        .and_then(|m| m.get(YamlValue::String("rules".to_string())))
        .and_then(|v| v.as_sequence())
    {
        for (idx, v) in seq.iter().enumerate() {
            let Some(raw) = v.as_str() else { continue };
            let norm = normalize_rule(raw);
            let (rt, payload, proxy, no_resolve) = parse_rule_parts(raw);
            let source = if rt == "MATCH" {
                match_group = Some(proxy.clone());
                "match"
            } else if p_prep.contains(&norm) {
                "profile_prepend"
            } else if g_prep.contains(&norm) {
                "global_prepend"
            } else if p_app.contains(&norm) {
                "profile_append"
            } else if g_app.contains(&norm) {
                "global_append"
            } else {
                "base"
            };
            rules.push(AnnotatedRule {
                index: idx,
                rule: raw.to_string(),
                rule_type: rt,
                payload,
                proxy,
                no_resolve,
                source: source.to_string(),
            });
        }
    }

    Ok(RulesDetailResponse {
        profile_id: meta.id,
        profile_name: meta.name,
        profile_type: meta.profile_type,
        match_group,
        proxy_groups,
        rules,
        rule_providers: rp_list,
    })
}

pub async fn set_profile_match_group(
    state: &AppState,
    profile_id: &str,
    group: &str,
) -> Result<()> {
    let target_group = group.trim();
    if target_group.is_empty() {
        return Err(anyhow!("策略组名称不能为空"));
    }

    let (ptype, is_active) = {
        let mut store = state.store.write().await;
        let is_active = store.active_profile_id.as_deref() == Some(profile_id);
        let p = store
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
            .ok_or_else(|| anyhow!("profile not found"))?;
        let ptype = p.profile_type.clone();
        if ptype == ProfileType::Collection {
            let mut col = p.collection.clone().unwrap_or_default();
            col.default_match_group = target_group.to_string();
            p.collection = Some(col);
            state.paths.save_store(&store)?;
        }
        (ptype, is_active)
    };

    if ptype != ProfileType::Collection {
        // For Remote / Local profiles, override final MATCH via profile's rules enhancement append list
        let mut enh = state.paths.read_enhancement_set(profile_id);
        let mut parsed: serde_yaml::Mapping = serde_yaml::from_str(enh.rules.trim())
            .unwrap_or_default();
        let mut append_seq = parsed
            .get(YamlValue::String("append".to_string()))
            .and_then(|v| v.as_sequence().cloned())
            .unwrap_or_default();
        append_seq.retain(|v| !v.as_str().map(is_match_rule).unwrap_or(false));
        append_seq.push(YamlValue::String(format!("MATCH,{}", target_group)));
        parsed.insert(
            YamlValue::String("append".to_string()),
            YamlValue::Sequence(append_seq),
        );
        enh.rules = serde_yaml::to_string(&YamlValue::Mapping(parsed))?;
        state.paths.write_enhancement_set(profile_id, &enh)?;
    }

    if is_active {
        activate_profile(state, profile_id).await?;
    }
    Ok(())
}

pub async fn apply_rule_template(
    state: &AppState,
    profile_id: &str,
    template: &str,
) -> Result<()> {
    let (doc, _) = compose_profile_yaml(state, profile_id).await?;
    let groups = extract_proxy_groups(&doc);
    let default_proxy = if groups.iter().any(|g| g == "手动选择") {
        "手动选择".to_string()
    } else {
        groups
            .iter()
            .find(|g| !matches!(g.as_str(), "DIRECT" | "REJECT" | "REJECT-DROP"))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string())
    };

    let (prepend_rules, needed_presets) = if template == "minimal" {
        (
            vec![
                "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string(),
                "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string(),
                "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string(),
                "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string(),
                "GEOSITE,CN,DIRECT".to_string(),
                "GEOIP,CN,DIRECT,no-resolve".to_string(),
            ],
            Vec::<&str>::new(),
        )
    } else if template == "daily_ai" {
        (
            vec![
                "IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string(),
                "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string(),
                "IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string(),
                "IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string(),
                "RULE-SET,AdBlock,REJECT".to_string(),
                format!("RULE-SET,OpenAI,{}", default_proxy),
                format!("RULE-SET,AI,{}", default_proxy),
                format!("RULE-SET,YouTube,{}", default_proxy),
                format!("RULE-SET,GitHub,{}", default_proxy),
                format!("RULE-SET,Telegram-IP,{},no-resolve", default_proxy),
                "RULE-SET,CN-Domain,DIRECT".to_string(),
                "RULE-SET,CN-IP,DIRECT,no-resolve".to_string(),
            ],
            vec![
                "AdBlock",
                "OpenAI",
                "AI",
                "YouTube",
                "GitHub",
                "Telegram-IP",
                "CN-Domain",
                "CN-IP",
            ],
        )
    } else if let Some(src_id) = template.strip_prefix("inherit:") {
        let src_raw = state.paths.read_profile_yaml(src_id);
        let src_doc: YamlValue =
            serde_yaml::from_str(&src_raw).context("源订阅 YAML 解析失败")?;
        let mut inherited = Vec::new();
        if let Some(seq) = src_doc
            .as_mapping()
            .and_then(|m| m.get(YamlValue::String("rules".to_string())))
            .and_then(|v| v.as_sequence())
        {
            for v in seq {
                if let Some(s) = v.as_str() {
                    let (rt, pl, px, nr) = parse_rule_parts(s);
                    if rt == "MATCH" {
                        continue;
                    }
                    // Map unknown proxy groups cleanly to current profile's default_proxy
                    let target = if groups.iter().any(|g| g == &px) {
                        px
                    } else {
                        default_proxy.clone()
                    };
                    let rebuilt = if nr {
                        format!("{},{},{},no-resolve", rt, pl, target)
                    } else {
                        format!("{},{},{}", rt, pl, target)
                    };
                    inherited.push(rebuilt);
                }
            }
        }
        if inherited.is_empty() {
            return Err(anyhow!("所选源订阅不包含可继承的规则"));
        }
        (inherited, Vec::new())
    } else {
        return Err(anyhow!("未知规则模板: {}", template));
    };

    // Ensure referenced presets exist in global rule_providers
    if !needed_presets.is_empty() {
        let builtins = crate::rules_engine::builtin_rule_provider_presets();
        let mut store = state.store.write().await;
        for name in needed_presets {
            if !store.rule_providers.iter().any(|rp| rp.name == name) {
                if let Some(preset) = builtins.iter().find(|b| b.name == name) {
                    store.rule_providers.push(preset.clone());
                }
            }
        }
        state.paths.save_store(&store)?;
    }

    let mut enh = state.paths.read_enhancement_set(profile_id);
    let mut parsed: serde_yaml::Mapping =
        serde_yaml::from_str(enh.rules.trim()).unwrap_or_default();
    parsed.insert(
        YamlValue::String("prepend".to_string()),
        YamlValue::Sequence(prepend_rules.into_iter().map(YamlValue::String).collect()),
    );
    if !parsed.contains_key(YamlValue::String("append".to_string())) {
        parsed.insert(
            YamlValue::String("append".to_string()),
            YamlValue::Sequence(Vec::new()),
        );
    }
    if !parsed.contains_key(YamlValue::String("delete".to_string())) {
        parsed.insert(
            YamlValue::String("delete".to_string()),
            YamlValue::Sequence(Vec::new()),
        );
    }
    enh.rules = serde_yaml::to_string(&YamlValue::Mapping(parsed))?;
    state.paths.write_enhancement_set(profile_id, &enh)?;

    let is_active = state.store.read().await.active_profile_id.as_deref() == Some(profile_id);
    if is_active {
        activate_profile(state, profile_id).await?;
    }
    Ok(())
}

pub async fn activate_profile(state: &AppState, profile_id: &str) -> Result<usize> {
    let (doc, node_count) = compose_profile_yaml(state, profile_id).await?;
    let yaml_str = serde_yaml::to_string(&doc)?;
    reload_or_restart_core(state, yaml_str.as_bytes()).await?;

    let mut store = state.store.write().await;
    store.active_profile_id = Some(profile_id.to_string());
    if let Some(p) = store.profiles.iter_mut().find(|p| p.id == profile_id) {
        p.node_count = node_count;
        p.last_error = None;
    }
    state.paths.save_store(&store)?;
    Ok(node_count)
}

pub async fn reapply_active_profile(state: &AppState) -> Result<()> {
    let active_id = state.store.read().await.active_profile_id.clone();
    if let Some(id) = active_id {
        activate_profile(state, &id).await?;
    } else {
        let settings = state.store.read().await.settings.clone();
        let doc = inject_managed_settings(default_minimal_config(), &settings);
        let yaml_str = serde_yaml::to_string(&doc)?;
        reload_or_restart_core(state, yaml_str.as_bytes()).await?;
    }
    Ok(())
}

pub async fn fetch_remote_profile(
    state: &AppState,
    meta: &ProfileMeta,
) -> Result<(String, Option<SubscriptionExtra>, usize)> {
    let url = meta
        .url
        .as_deref()
        .ok_or_else(|| anyhow!("profile has no URL"))?;
    let settings = state.store.read().await.settings.clone();
    let ua = if meta.user_agent.trim().is_empty() {
        "clash-verge/v2.6.0".to_string()
    } else {
        meta.user_agent.clone()
    };

    let build_client = |proxy_url: Option<String>| -> Result<reqwest::Client> {
        let mut b = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(25))
            .user_agent(&ua);
        if let Some(pu) = proxy_url {
            b = b.proxy(reqwest::Proxy::all(&pu)?);
        }
        Ok(b.build()?)
    };

    let primary_proxy = if meta.self_proxy {
        Some(format!("http://127.0.0.1:{}", settings.mixed_port))
    } else if let Some(cp) = meta.custom_proxy.as_ref().filter(|s| !s.trim().is_empty()) {
        Some(cp.trim().to_string())
    } else {
        None
    };

    let resp = match build_client(primary_proxy.clone())?.get(url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => return Err(anyhow!("HTTP {}", r.status())),
        Err(first_err) => {
            // If direct failed and we didn't try proxy yet, fallback through our own mixed port
            if primary_proxy.is_none() && settings.mixed_port > 0 {
                let fallback = build_client(Some(format!("http://127.0.0.1:{}", settings.mixed_port)))?;
                match fallback.get(url).send().await {
                    Ok(r) if r.status().is_success() => r,
                    _ => return Err(anyhow!("fetch failed: {}", first_err)),
                }
            } else {
                return Err(anyhow!("fetch failed: {}", first_err));
            }
        }
    };

    let extra = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|h| h.to_str().ok())
        .map(parse_subscription_userinfo);

    let body = resp.text().await?;
    let parsed: YamlValue =
        serde_yaml::from_str(&body).context("downloaded content is not valid Clash YAML")?;
    let node_count = count_proxies(&parsed);
    if !parsed.is_mapping() {
        return Err(anyhow!("downloaded YAML is not a Clash configuration object"));
    }
    Ok((body, extra, node_count))
}

pub async fn refresh_profile(state: &AppState, profile_id: &str) -> Result<ProfileMeta> {
    let (meta, is_active, collection_sources) = {
        let store = state.store.read().await;
        let meta = store
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| anyhow!("profile not found"))?;
        let is_active = store.active_profile_id.as_deref() == Some(profile_id);
        let sources = meta
            .collection
            .as_ref()
            .map(|c| c.sources.clone())
            .unwrap_or_default();
        (meta, is_active, sources)
    };

    match meta.profile_type {
        ProfileType::Remote => {
            let result = fetch_remote_profile(state, &meta).await;
            match result {
                Ok((yaml_body, extra, node_count)) => {
                    // Save candidate first to disk only if it composes & validates (for active profile)
                    let prev_yaml = state.paths.read_profile_yaml(&meta.id);
                    state.paths.write_profile_yaml(&meta.id, &yaml_body)?;

                    if is_active {
                        if let Err(e) = activate_profile(state, &meta.id).await {
                            // Restore previous YAML on validation failure
                            if !prev_yaml.is_empty() {
                                let _ = state.paths.write_profile_yaml(&meta.id, &prev_yaml);
                            }
                            let mut store = state.store.write().await;
                            if let Some(p) = store.profiles.iter_mut().find(|p| p.id == profile_id) {
                                p.last_error = Some(e.to_string());
                            }
                            state.paths.save_store(&store)?;
                            return Err(e);
                        }
                    }

                    let mut store = state.store.write().await;
                    let updated = store
                        .profiles
                        .iter_mut()
                        .find(|p| p.id == profile_id)
                        .unwrap();
                    updated.updated_at = Some(now_ts());
                    updated.last_error = None;
                    updated.node_count = node_count;
                    if extra.is_some() {
                        updated.extra = extra;
                    }
                    let out = updated.clone();
                    state.paths.save_store(&store)?;
                    Ok(out)
                }
                Err(e) => {
                    let mut store = state.store.write().await;
                    if let Some(p) = store.profiles.iter_mut().find(|p| p.id == profile_id) {
                        p.last_error = Some(e.to_string());
                    }
                    state.paths.save_store(&store)?;
                    Err(e)
                }
            }
        }
        ProfileType::Collection => {
            let mut last_err = None;
            for sid in collection_sources {
                let s_meta = state
                    .store
                    .read()
                    .await
                    .profiles
                    .iter()
                    .find(|p| p.id == sid)
                    .cloned();
                if let Some(sm) = s_meta {
                    if sm.profile_type == ProfileType::Remote {
                        if let Err(e) = Box::pin(refresh_profile(state, &sm.id)).await {
                            last_err = Some(format!("{}: {}", sm.name, e));
                        }
                    }
                }
            }
            let (doc, node_count) = compose_profile_yaml(state, &meta.id).await?;
            let yaml_str = serde_yaml::to_string(&doc)?;
            if is_active {
                reload_or_restart_core(state, yaml_str.as_bytes()).await?;
            }
            let mut store = state.store.write().await;
            let updated = store
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .unwrap();
            updated.updated_at = Some(now_ts());
            updated.node_count = node_count;
            updated.last_error = last_err;
            let out = updated.clone();
            state.paths.save_store(&store)?;
            Ok(out)
        }
        ProfileType::Local => {
            let (doc, node_count) = compose_profile_yaml(state, &meta.id).await?;
            let yaml_str = serde_yaml::to_string(&doc)?;
            if is_active {
                reload_or_restart_core(state, yaml_str.as_bytes()).await?;
            }
            let mut store = state.store.write().await;
            let updated = store
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .unwrap();
            updated.updated_at = Some(now_ts());
            updated.node_count = node_count;
            updated.last_error = None;
            let out = updated.clone();
            state.paths.save_store(&store)?;
            Ok(out)
        }
    }
}

pub fn spawn_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
        // Skip first immediate tick right at boot
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let now = now_ts();
            let candidates: Vec<(String, u64)> = {
                let store = state.store.read().await;
                store
                    .profiles
                    .iter()
                    .filter(|p| {
                        p.profile_type == ProfileType::Remote
                            && p.allow_auto_update
                            && p.update_interval_minutes > 0
                    })
                    .filter(|p| {
                        let interval_secs = (p.update_interval_minutes as i64) * 60;
                        let last = p.updated_at.unwrap_or(0);
                        now - last >= interval_secs
                    })
                    .map(|p| (p.id.clone(), p.update_interval_minutes * 60))
                    .collect()
            };

            for (id, interval_secs) in candidates {
                let should_skip = {
                    let bmap = state.backoff.lock().await;
                    bmap.get(&id).map(|b| now < b.next_retry_at).unwrap_or(false)
                };
                if should_skip {
                    continue;
                }
                tracing::info!("Auto-refreshing profile {}", id);
                match refresh_profile(&state, &id).await {
                    Ok(_) => {
                        state.backoff.lock().await.remove(&id);
                        // If active profile is a collection referencing this source, re-apply it
                        let active_col = {
                            let store = state.store.read().await;
                            store.active_profile_id.as_ref().and_then(|aid| {
                                store.profiles.iter().find(|p| p.id == *aid).and_then(|p| {
                                    if p.profile_type == ProfileType::Collection
                                        && p.collection
                                            .as_ref()
                                            .map(|c| c.sources.contains(&id))
                                            .unwrap_or(false)
                                    {
                                        Some(aid.clone())
                                    } else {
                                        None
                                    }
                                })
                            })
                        };
                        if let Some(aid) = active_col {
                            let _ = activate_profile(&state, &aid).await;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Auto-refresh failed for {}: {}", id, e);
                        let mut bmap = state.backoff.lock().await;
                        let entry = bmap.entry(id).or_default();
                        entry.failures += 1;
                        let delay = match entry.failures {
                            1 => 300,
                            2 => 900,
                            _ => 3600,
                        }
                        .min(interval_secs as i64);
                        entry.next_retry_at = now + delay;
                    }
                }
            }
        }
    });
}
