use crate::config::{
    now_ts, CollectionConfig, EngineType, EnhancementSet, InstanceConfig, ManualNode,
    ProfileMeta, ProfileType, RuleProviderItem, StoreData, SubscriptionExtra,
};
use crate::js_engine::run_script;
use crate::mihomo::{
    default_minimal_config, inject_managed_settings, reload_or_restart_instance,
};
use crate::rules_engine::{
    detect_group_cycle, extract_proxy_candidates, extract_proxy_groups,
    inject_custom_groups_scoped, inject_rule_providers, insert_append_smart, is_match_rule,
    normalize_rule, parse_rule_parts, AnnotatedRule, NodeCandidate,
};
use crate::singbox_compiler::compile_clash_to_singbox_with_tunings;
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

pub fn build_collection_yaml_with_candidates(
    cfg: &CollectionConfig,
    source_profiles: &[(ProfileMeta, String)],
    manual_nodes: &[ManualNode],
) -> Result<(YamlValue, Vec<NodeCandidate>)> {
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
    let mut candidates: Vec<NodeCandidate> = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();

    let mut push_unique = |mut node: YamlValue, prefix: Option<&str>, source_id: &str, source_name: &str| {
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
        let protocol = map
            .get(YamlValue::String("type".to_string()))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        used_names.insert(final_name.clone());
        map.insert(
            YamlValue::String("name".to_string()),
            YamlValue::String(final_name.clone()),
        );
        candidates.push(NodeCandidate {
            name: final_name,
            protocol,
            source_id: source_id.to_string(),
            source_name: source_name.to_string(),
        });
        proxies.push(node);
    };

    if cfg.include_manual_nodes {
        for mn in manual_nodes {
            if !mn.enabled {
                continue;
            }
            if let Ok((_, _, _, _, node)) = parse_manual_node_fields(&mn.raw_yaml) {
                push_unique(node, None, "manual", "自建节点");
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
                push_unique(item.clone(), prefix, &meta.id, &meta.name);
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
        120
    } else {
        cfg.test_interval.max(30)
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
            if cfg.test_timeout > 0 {
                g.insert(
                    YamlValue::String("timeout".to_string()),
                    YamlValue::Number(cfg.test_timeout.into()),
                );
            }
            if cfg.test_max_failed_times > 0 {
                g.insert(
                    YamlValue::String("max-failed-times".to_string()),
                    YamlValue::Number(cfg.test_max_failed_times.into()),
                );
            }
            let exp = cfg.test_expected_status.trim();
            if !exp.is_empty() {
                g.insert(
                    YamlValue::String("expected-status".to_string()),
                    YamlValue::String(exp.to_string()),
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
    Ok((YamlValue::Mapping(root), candidates))
}

pub async fn compose_profile_yaml(state: &AppState, profile_id: &str) -> Result<(YamlValue, usize)> {
    compose_profile_yaml_for_instance(state, profile_id, None).await
}

pub async fn collect_profile_candidates(
    state: &AppState,
    profile_id: &str,
) -> (Vec<NodeCandidate>, Vec<String>) {
    let (meta, manual_nodes, source_pairs) = {
        let store = state.store.read().await;
        let Some(meta) = store.profiles.iter().find(|p| p.id == profile_id).cloned() else {
            return (Vec::new(), Vec::new());
        };
        let pairs: Vec<(ProfileMeta, String)> = match (&meta.profile_type, &meta.collection) {
            (ProfileType::Collection, Some(cfg)) => cfg
                .sources
                .iter()
                .filter_map(|sid| {
                    store.profiles.iter().find(|p| p.id == *sid).cloned().map(|sm| {
                        let y = state.paths.read_profile_yaml(&sm.id);
                        (sm, y)
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        (meta, store.manual_nodes.clone(), pairs)
    };
    let candidates = match meta.profile_type {
        ProfileType::Collection => {
            let cfg = meta.collection.clone().unwrap_or_default();
            build_collection_yaml_with_candidates(&cfg, &source_pairs, &manual_nodes)
                .map(|(_, c)| c)
                .unwrap_or_default()
        }
        _ => {
            let raw = state.paths.read_profile_yaml(&meta.id);
            serde_yaml::from_str::<YamlValue>(&raw)
                .map(|doc| {
                    extract_proxy_candidates(&doc)
                        .into_iter()
                        .map(|mut c| {
                            c.source_id = meta.id.clone();
                            c.source_name = meta.name.clone();
                            c
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    };
    let groups = compose_profile_yaml(state, profile_id)
        .await
        .map(|(doc, _)| extract_proxy_groups(&doc))
        .unwrap_or_default();
    (candidates, groups)
}

pub async fn compose_profile_yaml_for_instance(
    state: &AppState,
    profile_id: &str,
    instance_id: Option<&str>,
) -> Result<(YamlValue, usize)> {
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

    let (base_doc, candidates) = match meta.profile_type {
        ProfileType::Collection => {
            let cfg = meta.collection.clone().unwrap_or_default();
            build_collection_yaml_with_candidates(&cfg, &source_pairs, &manual_nodes)?
        }
        _ => {
            let raw = state.paths.read_profile_yaml(&meta.id);
            let doc = if raw.trim().is_empty() {
                default_minimal_config()
            } else {
                serde_yaml::from_str(&raw).context("failed to parse base profile YAML")?
            };
            let mut cands = extract_proxy_candidates(&doc);
            for c in &mut cands {
                c.source_id = meta.id.clone();
                c.source_name = meta.name.clone();
            }
            (doc, cands)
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

    let mut final_doc = inject_managed_settings(enhanced, &settings);
    let (rp_list, cg_list, takeover) = {
        let store = state.store.read().await;
        (
            store.rule_providers.clone(),
            store.custom_groups.clone(),
            store.settings.groups_takeover,
        )
    };
    let effective_takeover = takeover && !cg_list.is_empty() && detect_group_cycle(&cg_list).is_none();
    inject_custom_groups_scoped(
        &mut final_doc,
        &cg_list,
        &candidates,
        instance_id,
        Some(profile_id),
        effective_takeover,
    );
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

pub fn ensure_default_instance(store: &mut StoreData) {
    let default_kid = store
        .kernels
        .iter()
        .find(|k| k.engine == EngineType::Mihomo)
        .map(|k| k.id.clone());

    if let Some(inst) = store.instances.iter_mut().find(|i| i.id == "default") {
        if inst.controller_secret.is_empty() {
            inst.controller_secret = store.settings.controller_secret.clone();
        }
        if inst.kernel_id.is_none() {
            inst.kernel_id = default_kid;
        }
        // Keep legacy active_profile_id synced
        if inst.active_profile_id.is_none() && store.active_profile_id.is_some() {
            inst.active_profile_id = store.active_profile_id.clone();
        }
        return;
    }

    let inst = InstanceConfig {
        id: "default".to_string(),
        name: "主实例".to_string(),
        engine: EngineType::Mihomo,
        kernel_id: default_kid,
        active_profile_id: store.active_profile_id.clone(),
        controller_port: store.settings.controller_port,
        controller_secret: store.settings.controller_secret.clone(),
        mixed_port: store.settings.mixed_port,
        socks_port: store.settings.socks_port,
        socks_enabled: store.settings.socks_enabled,
        http_port: store.settings.http_port,
        http_enabled: store.settings.http_enabled,
        redir_port: store.settings.redir_port,
        redir_enabled: store.settings.redir_enabled,
        allow_lan: store.settings.allow_lan,
        auto_start: true,
        port_bindings: Vec::new(),
        tun: store.settings.tun.clone(),
        proxy_auth_enabled: store.settings.proxy_auth_enabled,
        proxy_auth_username: store.settings.proxy_auth_username.clone(),
        proxy_auth_password: store.settings.proxy_auth_password.clone(),
        lan_allowed_ips: store.settings.lan_allowed_ips.clone(),
        lan_disallowed_ips: store.settings.lan_disallowed_ips.clone(),
        dns_split_cn: true,
        fake_ip_enabled: false,
        last_warnings: Vec::new(),
    };
    store.instances.insert(0, inst);
}

pub fn check_port_conflicts(store: &StoreData, candidate: &InstanceConfig) -> Vec<String> {
    use std::collections::HashMap;
    let mut used: HashMap<u16, String> = HashMap::new();
    let mut conflicts = Vec::new();

    used.insert(store.settings.web_port, "Web 控制台".to_string());

    let mut reg = |port: u16, label: String| {
        if port == 0 {
            return;
        }
        if let Some(prev) = used.get(&port) {
            conflicts.push(format!("端口 {} 冲突：{} 与 {}", port, prev, label));
        } else {
            used.insert(port, label);
        }
    };

    for inst in &store.instances {
        if inst.id == candidate.id {
            continue;
        }
        reg(inst.controller_port, format!("实例「{}」控制端口", inst.name));
        reg(inst.mixed_port, format!("实例「{}」Mixed 端口", inst.name));
        if inst.socks_enabled {
            reg(inst.socks_port, format!("实例「{}」SOCKS 端口", inst.name));
        }
        if inst.http_enabled {
            reg(inst.http_port, format!("实例「{}」HTTP 端口", inst.name));
        }
        if inst.redir_enabled {
            reg(inst.redir_port, format!("实例「{}」Redir 端口", inst.name));
        }
        for pb in &inst.port_bindings {
            if pb.enabled && pb.port > 0 {
                reg(
                    pb.port,
                    format!(
                        "实例「{}」多端口绑定({})",
                        inst.name,
                        if pb.name.is_empty() {
                            pb.target.as_str()
                        } else {
                            pb.name.as_str()
                        }
                    ),
                );
            }
        }
    }

    reg(
        candidate.controller_port,
        format!("实例「{}」控制端口", candidate.name),
    );
    reg(
        candidate.mixed_port,
        format!("实例「{}」Mixed 端口", candidate.name),
    );
    if candidate.socks_enabled {
        reg(
            candidate.socks_port,
            format!("实例「{}」SOCKS 端口", candidate.name),
        );
    }
    if candidate.http_enabled {
        reg(
            candidate.http_port,
            format!("实例「{}」HTTP 端口", candidate.name),
        );
    }
    if candidate.redir_enabled {
        reg(
            candidate.redir_port,
            format!("实例「{}」Redir 端口", candidate.name),
        );
    }
    for pb in &candidate.port_bindings {
        if pb.enabled && pb.port > 0 {
            reg(
                pb.port,
                format!(
                    "实例「{}」多端口绑定({})",
                    candidate.name,
                    if pb.name.is_empty() {
                        pb.target.as_str()
                    } else {
                        pb.name.as_str()
                    }
                ),
            );
        }
    }

    conflicts
}

pub fn inject_mihomo_listeners(doc: &mut YamlValue, inst: &InstanceConfig) {
    let active_bindings: Vec<_> = inst
        .port_bindings
        .iter()
        .filter(|pb| pb.enabled && pb.port > 0 && !pb.target.trim().is_empty())
        .collect();
    if active_bindings.is_empty() {
        return;
    }
    if !doc.is_mapping() {
        *doc = YamlValue::Mapping(Mapping::new());
    }
    let map = doc.as_mapping_mut().unwrap();
    let listen_addr = if inst.allow_lan { "0.0.0.0" } else { "127.0.0.1" };

    let mut listeners = map
        .get(YamlValue::String("listeners".to_string()))
        .and_then(|v| v.as_sequence().cloned())
        .unwrap_or_default();
    let mut sub_rules = map
        .get(YamlValue::String("sub-rules".to_string()))
        .and_then(|v| v.as_mapping().cloned())
        .unwrap_or_default();

    for pb in active_bindings {
        let lname = format!("port-{}", pb.port);
        let ltype = match pb.protocol.as_str() {
            "http" => "http",
            "socks" | "socks5" => "socks",
            _ => "mixed",
        };
        let mut lm = Mapping::new();
        lm.insert(YamlValue::String("name".to_string()), YamlValue::String(lname.clone()));
        lm.insert(YamlValue::String("type".to_string()), YamlValue::String(ltype.to_string()));
        lm.insert(YamlValue::String("port".to_string()), YamlValue::Number(pb.port.into()));
        lm.insert(
            YamlValue::String("listen".to_string()),
            YamlValue::String(listen_addr.to_string()),
        );
        if !pb.username.trim().is_empty() && !pb.password.trim().is_empty() {
            let mut u = Mapping::new();
            u.insert(
                YamlValue::String("username".to_string()),
                YamlValue::String(pb.username.trim().to_string()),
            );
            u.insert(
                YamlValue::String("password".to_string()),
                YamlValue::String(pb.password.trim().to_string()),
            );
            lm.insert(
                YamlValue::String("users".to_string()),
                YamlValue::Sequence(vec![YamlValue::Mapping(u)]),
            );
        }

        if pb.mode == "strict" {
            // Native Mihomo listener proxy binding: 100% of traffic routes directly to target
            lm.insert(
                YamlValue::String("proxy".to_string()),
                YamlValue::String(pb.target.trim().to_string()),
            );
        } else {
            // keep_direct: isolate LAN/CN direct routing via sub-rules so main port is untouched
            let rule_name = format!("{}-rule", lname);
            lm.insert(
                YamlValue::String("rule".to_string()),
                YamlValue::String(rule_name.clone()),
            );
            let sr = vec![
                YamlValue::String("IP-CIDR,127.0.0.0/8,DIRECT,no-resolve".to_string()),
                YamlValue::String("IP-CIDR,192.168.0.0/16,DIRECT,no-resolve".to_string()),
                YamlValue::String("IP-CIDR,10.0.0.0/8,DIRECT,no-resolve".to_string()),
                YamlValue::String("IP-CIDR,172.16.0.0/12,DIRECT,no-resolve".to_string()),
                YamlValue::String("GEOSITE,CN,DIRECT".to_string()),
                YamlValue::String("GEOIP,CN,DIRECT,no-resolve".to_string()),
                YamlValue::String(format!("MATCH,{}", pb.target.trim())),
            ];
            sub_rules.insert(YamlValue::String(rule_name), YamlValue::Sequence(sr));
        }

        // Remove any existing listener with same name
        listeners.retain(|item| {
            item.as_mapping()
                .and_then(|m| m.get(YamlValue::String("name".to_string())))
                .and_then(|v| v.as_str())
                != Some(lname.as_str())
        });
        listeners.push(YamlValue::Mapping(lm));
    }

    map.insert(
        YamlValue::String("listeners".to_string()),
        YamlValue::Sequence(listeners),
    );
    if !sub_rules.is_empty() {
        map.insert(
            YamlValue::String("sub-rules".to_string()),
            YamlValue::Mapping(sub_rules),
        );
    }
}

pub fn apply_instance_settings_to_app(
    base: &crate::config::AppSettings,
    inst: &InstanceConfig,
) -> crate::config::AppSettings {
    let mut s = base.clone();
    s.controller_port = inst.controller_port;
    s.controller_secret = inst.controller_secret.clone();
    s.mixed_port = inst.mixed_port;
    s.socks_port = inst.socks_port;
    s.socks_enabled = inst.socks_enabled;
    s.http_port = inst.http_port;
    s.http_enabled = inst.http_enabled;
    s.redir_port = inst.redir_port;
    s.redir_enabled = inst.redir_enabled;
    s.allow_lan = inst.allow_lan;
    s.tun = inst.tun.clone();
    s.proxy_auth_enabled = inst.proxy_auth_enabled;
    s.proxy_auth_username = inst.proxy_auth_username.clone();
    s.proxy_auth_password = inst.proxy_auth_password.clone();
    s.lan_allowed_ips = inst.lan_allowed_ips.clone();
    s.lan_disallowed_ips = inst.lan_disallowed_ips.clone();
    s
}

pub async fn compose_instance_config(
    state: &AppState,
    instance_id: &str,
) -> Result<(Vec<u8>, usize, Vec<String>)> {
    let (inst, settings) = {
        let store = state.store.read().await;
        let inst = store
            .instances
            .iter()
            .find(|i| i.id == instance_id)
            .cloned()
            .ok_or_else(|| anyhow!("instance not found: {}", instance_id))?;
        (inst, store.settings.clone())
    };

    let (mut doc, node_count) = match inst.active_profile_id.as_deref() {
        Some(pid) if !pid.is_empty() => match compose_profile_yaml_for_instance(state, pid, Some(instance_id)).await {
            Ok(pair) => pair,
            Err(e) => {
                tracing::warn!(
                    "instance {} profile {} compose failed ({}), using minimal config",
                    instance_id,
                    pid,
                    e
                );
                (default_minimal_config(), 0)
            }
        },
        _ => (default_minimal_config(), 0),
    };

    match inst.engine {
        EngineType::Mihomo => {
            let eff_settings = apply_instance_settings_to_app(&settings, &inst);
            doc = inject_managed_settings(doc, &eff_settings);
            inject_mihomo_listeners(&mut doc, &inst);
            let yaml = serde_yaml::to_string(&doc)?;
            Ok((yaml.into_bytes(), node_count, Vec::new()))
        }
        EngineType::SingBox => {
            let (rule_providers, group_tunings) = {
                let store = state.store.read().await;
                let mut tunings = std::collections::HashMap::new();
                if let Some(pid) = inst.active_profile_id.as_deref() {
                    if let Some(p) = store.profiles.iter().find(|p| p.id == pid) {
                        if let Some(cc) = &p.collection {
                            let col_t = crate::config::GroupTuning {
                                interrupt_exist_connections: cc.test_interrupt_exist_connections,
                                idle_timeout: cc.test_idle_timeout,
                            };
                            for gname in ["自动选择", "负载均衡", "故障转移"] {
                                tunings.insert(gname.to_string(), col_t.clone());
                            }
                        }
                    }
                }
                for cg in &store.custom_groups {
                    if cg.enabled && !cg.name.trim().is_empty() {
                        tunings.insert(
                            cg.name.clone(),
                            crate::config::GroupTuning {
                                interrupt_exist_connections: cg.interrupt_exist_connections,
                                idle_timeout: cg.idle_timeout,
                            },
                        );
                    }
                }
                (store.rule_providers.clone(), tunings)
            };
            let mut compiled = compile_clash_to_singbox_with_tunings(
                &doc,
                &inst,
                &settings,
                &rule_providers,
                &group_tunings,
            );
            let cache_dir = state.paths.root.join("singbox-rulesets");
            let local_proxy = crate::config::build_local_reqwest_proxy(&settings);
            crate::singbox_compiler::localize_singbox_rulesets(
                &mut compiled,
                &cache_dir,
                &state.http_client,
                local_proxy,
            )
            .await;
            let json_bytes = serde_json::to_vec_pretty(&compiled.json)?;
            Ok((json_bytes, compiled.node_count, compiled.warnings))
        }
    }
}

pub async fn apply_instance(state: &AppState, instance_id: &str) -> Result<usize> {
    let (config_bytes, node_count, warnings) = compose_instance_config(state, instance_id).await?;
    reload_or_restart_instance(state, instance_id, &config_bytes, warnings).await?;
    Ok(node_count)
}

pub async fn reapply_all_running_instances(state: &AppState) {
    let running_ids: Vec<String> = {
        let map = state.instances.lock().await;
        map.iter()
            .filter(|(_, p)| p.child.is_some())
            .map(|(id, _)| id.clone())
            .collect()
    };
    for id in running_ids {
        if let Err(e) = apply_instance(state, &id).await {
            tracing::warn!("Failed to reapply instance {}: {}", id, e);
        }
    }
}

pub async fn reapply_running_instances_for_profile(state: &AppState, profile_id: &str) {
    let target_ids: Vec<String> = {
        let store = state.store.read().await;
        let map = state.instances.lock().await;
        store
            .instances
            .iter()
            .filter(|i| {
                i.active_profile_id.as_deref() == Some(profile_id)
                    && map.get(&i.id).map(|p| p.child.is_some()).unwrap_or(false)
            })
            .map(|i| i.id.clone())
            .collect()
    };
    for id in target_ids {
        if let Err(e) = apply_instance(state, &id).await {
            tracing::warn!(
                "Failed to reapply instance {} for profile {}: {}",
                id,
                profile_id,
                e
            );
        }
    }
}

pub async fn activate_profile(state: &AppState, profile_id: &str) -> Result<usize> {
    {
        let mut store = state.store.write().await;
        store.active_profile_id = Some(profile_id.to_string());
        if let Some(def) = store.instances.iter_mut().find(|i| i.id == "default") {
            def.active_profile_id = Some(profile_id.to_string());
        }
        state.paths.save_store(&store)?;
    }

    let node_count = apply_instance(state, "default").await?;

    let mut store = state.store.write().await;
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
        let mut store = state.store.write().await;
        if let Some(def) = store.instances.iter_mut().find(|i| i.id == "default") {
            def.active_profile_id = Some(id);
        }
        let _ = state.paths.save_store(&store);
    }
    let _ = apply_instance(state, "default").await?;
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
        crate::config::local_proxy_url(&settings)
    } else if let Some(cp) = meta.custom_proxy.as_ref().filter(|s| !s.trim().is_empty()) {
        Some(cp.trim().to_string())
    } else {
        None
    };

    let resp = match build_client(primary_proxy.clone())?.get(url).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => return Err(anyhow!("HTTP {}", r.status())),
        Err(first_err) => {
            // If direct failed and we didn't try proxy yet, fallback through our own mixed port (with auth if enabled)
            if primary_proxy.is_none() {
                if let Some(local_url) = crate::config::local_proxy_url(&settings) {
                    let fallback = build_client(Some(local_url))?;
                    match fallback.get(url).send().await {
                        Ok(r) if r.status().is_success() => r,
                        _ => return Err(anyhow!("fetch failed: {}", first_err)),
                    }
                } else {
                    return Err(anyhow!("fetch failed: {}", first_err));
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
            let (_, node_count) = compose_profile_yaml(state, &meta.id).await?;
            if is_active {
                let _ = apply_instance(state, "default").await?;
            }
            reapply_running_instances_for_profile(state, &meta.id).await;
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
            let (_, node_count) = compose_profile_yaml(state, &meta.id).await?;
            if is_active {
                let _ = apply_instance(state, "default").await?;
            }
            reapply_running_instances_for_profile(state, &meta.id).await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PortBinding;

    #[test]
    fn test_check_port_conflicts_cross_and_internal() {
        let mut store = StoreData::default();
        store.settings.web_port = 18088;
        ensure_default_instance(&mut store);

        let mut cand = InstanceConfig {
            id: "inst-2".to_string(),
            name: "测试副实例".to_string(),
            controller_port: 19097, // conflicts with default controller
            mixed_port: 18088,      // conflicts with web_port
            port_bindings: vec![PortBinding {
                id: "b1".to_string(),
                enabled: true,
                port: 18088, // internal duplicate
                target: "DIRECT".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let conflicts = check_port_conflicts(&store, &cand);
        assert!(conflicts.len() >= 3, "expected >=3 conflicts, got {:?}", conflicts);

        cand.controller_port = 19098;
        cand.mixed_port = 17900;
        cand.port_bindings[0].port = 17901;
        assert!(check_port_conflicts(&store, &cand).is_empty());
    }

    #[test]
    fn test_inject_mihomo_listeners_strict_and_keep_direct() {
        let mut doc = default_minimal_config();
        let inst = InstanceConfig {
            id: "default".to_string(),
            allow_lan: true,
            port_bindings: vec![
                PortBinding {
                    id: "s".to_string(),
                    enabled: true,
                    protocol: "mixed".to_string(),
                    port: 17891,
                    target: "节点选择".to_string(),
                    mode: "strict".to_string(),
                    username: "u".to_string(),
                    password: "p".to_string(),
                    ..Default::default()
                },
                PortBinding {
                    id: "k".to_string(),
                    enabled: true,
                    protocol: "http".to_string(),
                    port: 17892,
                    target: "节点选择".to_string(),
                    mode: "keep_direct".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        inject_mihomo_listeners(&mut doc, &inst);
        let listeners = doc["listeners"].as_sequence().unwrap();
        assert_eq!(listeners.len(), 2);
        assert_eq!(listeners[0]["proxy"].as_str(), Some("节点选择"));
        assert!(listeners[0]["users"].as_sequence().is_some());
        assert_eq!(listeners[1]["rule"].as_str(), Some("port-17892-rule"));
        assert!(doc["sub-rules"]["port-17892-rule"].as_sequence().is_some());
    }
}
