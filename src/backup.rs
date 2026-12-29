use crate::config::{now_ts, EnhancementSet, ManualNode, ProfileMeta, ProfileType, SubscriptionExtra};
use crate::profiles::{count_proxies, parse_manual_node_fields};
use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_yaml::Value as YamlValue;
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use uuid::Uuid;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

#[derive(Debug, Clone, Serialize)]
pub struct BackupEntry {
    pub name: String,
    pub size_bytes: u64,
    pub created_at: i64,
}

pub fn create_auto_backup(
    store: &crate::config::StoreData,
    paths: &crate::config::DataPaths,
    keep: usize,
) -> Result<BackupEntry> {
    let dir = paths.backups_dir();
    fs::create_dir_all(&dir)?;

    let now_local = chrono::Local::now();
    let created_at = now_local.timestamp();
    let name = format!("auto-{}.zip", now_local.format("%Y%m%d-%H%M%S"));
    let zip_bytes = export_full_backup(store, paths)?;
    let size_bytes = zip_bytes.len() as u64;
    let target = dir.join(&name);
    crate::config::atomic_write(&target, &zip_bytes)?;

    let max_keep = keep.max(1);
    let existing = list_auto_backups(paths);
    if existing.len() > max_keep {
        for old in &existing[max_keep..] {
            let _ = fs::remove_file(dir.join(&old.name));
        }
    }

    Ok(BackupEntry {
        name,
        size_bytes,
        created_at,
    })
}

pub fn list_auto_backups(paths: &crate::config::DataPaths) -> Vec<BackupEntry> {
    let dir = paths.backups_dir();
    let Ok(read_dir) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.starts_with("auto-") || !name.ends_with(".zip") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let size_bytes = meta.len();
        let created_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        entries.push(BackupEntry {
            name: name.to_string(),
            size_bytes,
            created_at,
        });
    }
    entries.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.name.cmp(&a.name)));
    entries
}

pub fn delete_auto_backup(paths: &crate::config::DataPaths, name: &str) -> Result<()> {
    if !name.starts_with("auto-")
        || !name.ends_with(".zip")
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains('\0')
    {
        return Err(anyhow!("invalid backup filename"));
    }
    let target = paths.backups_dir().join(name);
    if !target.exists() {
        return Err(anyhow!("backup not found: {}", name));
    }
    fs::remove_file(&target).with_context(|| format!("failed to delete backup {:?}", target))?;
    Ok(())
}

pub fn spawn_backup_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(600));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let snapshot = {
                let store = state.store.read().await;
                if !store.settings.auto_backup_enabled {
                    None
                } else {
                    Some(store.clone())
                }
            };
            let Some(store_data) = snapshot else {
                continue;
            };
            let interval_secs = store_data.settings.auto_backup_interval_hours.max(1) as i64 * 3600;
            let keep = store_data.settings.auto_backup_keep;
            let backups = list_auto_backups(&state.paths);
            let now = now_ts();
            let should_backup = match backups.first() {
                None => true,
                Some(newest) => now.saturating_sub(newest.created_at) >= interval_secs,
            };
            if should_backup {
                match create_auto_backup(&store_data, &state.paths, keep) {
                    Ok(entry) => {
                        tracing::info!(
                            "auto backup created: {} ({} bytes)",
                            entry.name,
                            entry.size_bytes
                        );
                    }
                    Err(e) => {
                        tracing::warn!("auto backup failed: {}", e);
                    }
                }
            }
        }
    });
}

#[derive(Debug, Deserialize)]
struct CvProfilesYaml {
    current: Option<String>,
    items: Vec<CvProfileItem>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CvProfileItem {
    uid: String,
    #[serde(rename = "type")]
    item_type: String,
    name: Option<String>,
    file: Option<String>,
    desc: Option<String>,
    url: Option<String>,
    home: Option<String>,
    updated: Option<i64>,
    extra: Option<SubscriptionExtra>,
    selected: Option<Vec<CvSelected>>,
    option: Option<CvOption>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CvSelected {
    name: String,
    now: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct CvOption {
    user_agent: Option<String>,
    with_proxy: Option<bool>,
    self_proxy: Option<bool>,
    update_interval: Option<u64>,
    allow_auto_update: Option<bool>,
    merge: Option<String>,
    script: Option<String>,
    rules: Option<String>,
    proxies: Option<String>,
    groups: Option<String>,
}

pub fn export_full_backup(state_data: &crate::config::StoreData, paths: &crate::config::DataPaths) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    {
        let mut zip = ZipWriter::new(Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let store_json = serde_json::to_vec_pretty(state_data)?;
        zip.start_file("store.json", opts)?;
        zip.write_all(&store_json)?;

        for p in &state_data.profiles {
            let py = paths.read_profile_yaml(&p.id);
            if !py.is_empty() {
                zip.start_file(format!("profiles/{}.yaml", p.id), opts)?;
                zip.write_all(py.as_bytes())?;
            }
            let es = paths.read_enhancement_set(&p.id);
            for (kind, ext, content) in [
                ("merge", "yaml", es.merge),
                ("script", "js", es.script),
                ("rules", "yaml", es.rules),
                ("proxies", "yaml", es.proxies),
                ("groups", "yaml", es.groups),
            ] {
                zip.start_file(format!("enhancements/{}.{}.{}", p.id, kind, ext), opts)?;
                zip.write_all(content.as_bytes())?;
            }
        }
        zip.finish()?;
    }
    Ok(buf)
}

pub async fn import_full_backup(state: &AppState, zip_bytes: &[u8]) -> Result<serde_json::Value> {
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).context("invalid backup zip")?;
    let mut store_json = String::new();
    archive
        .by_name("store.json")
        .context("backup zip missing store.json")?
        .read_to_string(&mut store_json)?;
    let mut imported_store: crate::config::StoreData = serde_json::from_str(&store_json)?;

    // Preserve internal controller secret & port binding from current settings if missing
    let current_secret = state.store.read().await.settings.controller_secret.clone();
    if imported_store.settings.controller_secret.is_empty() {
        imported_store.settings.controller_secret = current_secret;
    }

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        if name.starts_with("profiles/") && name.ends_with(".yaml") {
            let id = name
                .trim_start_matches("profiles/")
                .trim_end_matches(".yaml");
            let mut txt = String::new();
            entry.read_to_string(&mut txt)?;
            state.paths.write_profile_yaml(id, &txt)?;
        } else if name.starts_with("enhancements/") {
            let fname = name.trim_start_matches("enhancements/");
            let parts: Vec<&str> = fname.split('.').collect();
            if parts.len() == 3 {
                let mut txt = String::new();
                entry.read_to_string(&mut txt)?;
                let _ = state.paths.write_enhancement_kind(parts[0], parts[1], &txt);
            }
        }
    }

    let profile_count = imported_store.profiles.len();
    let node_count = imported_store.manual_nodes.len();
    {
        let mut store = state.store.write().await;
        *store = imported_store;
        state.paths.save_store(&store)?;
    }

    Ok(serde_json::json!({
        "ok": true,
        "profiles": profile_count,
        "manual_nodes": node_count,
    }))
}

pub async fn import_clash_verge_from_files(
    state: &AppState,
    profiles_yaml_text: &str,
    files: &HashMap<String, String>,
    skip_stale_days: Option<i64>,
    extra_manual_config_yaml: Option<&str>,
) -> Result<serde_json::Value> {
    let cv: CvProfilesYaml =
        serde_yaml::from_str(profiles_yaml_text).context("invalid Clash Verge Rev profiles.yaml")?;

    let mut file_by_uid: HashMap<String, String> = HashMap::new();
    for item in &cv.items {
        if let Some(f) = &item.file {
            if let Some(content) = files.get(f) {
                file_by_uid.insert(item.uid.clone(), content.clone());
            }
        }
    }

    let mut imported_profiles = 0usize;
    let mut skipped_profiles = Vec::new();
    let mut uid_to_id: HashMap<String, String> = HashMap::new();
    let now = now_ts();

    let mut store = state.store.write().await;

    // Import global Merge / Script if non-default
    if let Some(gm) = file_by_uid.get("Merge") {
        if gm.trim().len() > 60 {
            store.global_enhancements.merge = gm.clone();
        }
    }
    if let Some(gs) = file_by_uid.get("Script") {
        if gs.trim().len() > 120 {
            store.global_enhancements.script = gs.clone();
        }
    }

    for item in &cv.items {
        if item.item_type != "remote" && item.item_type != "local" {
            continue;
        }
        let name = item
            .name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| item.uid.clone());

        if let Some(days) = skip_stale_days {
            if let Some(upd) = item.updated {
                if upd > 0 && (now - upd) > days * 86400 {
                    skipped_profiles.push(name);
                    continue;
                }
            }
        }

        // Deduplicate by URL (remote) or exact name (local)
        if item.item_type == "remote" {
            if let Some(u) = &item.url {
                if store.profiles.iter().any(|p| p.url.as_deref() == Some(u.as_str())) {
                    skipped_profiles.push(format!("{} (duplicate)", name));
                    continue;
                }
            }
        }

        let opt = item.option.clone().unwrap_or_default();
        let new_id = Uuid::new_v4().to_string();
        let raw_yaml = item
            .file
            .as_ref()
            .and_then(|f| files.get(f))
            .cloned()
            .unwrap_or_default();

        let node_count = serde_yaml::from_str::<YamlValue>(&raw_yaml)
            .map(|v| count_proxies(&v))
            .unwrap_or(0);

        let mut selected_map = HashMap::new();
        if let Some(sel) = &item.selected {
            for s in sel {
                selected_map.insert(s.name.clone(), s.now.clone());
            }
        }

        let meta = ProfileMeta {
            id: new_id.clone(),
            name,
            profile_type: if item.item_type == "remote" {
                ProfileType::Remote
            } else {
                ProfileType::Local
            },
            url: item.url.clone(),
            home: item.home.clone(),
            desc: item.desc.clone().unwrap_or_default(),
            user_agent: opt
                .user_agent
                .unwrap_or_else(|| "clash-verge/v2.6.0".to_string()),
            update_interval_minutes: opt.update_interval.unwrap_or(1440),
            allow_auto_update: opt.allow_auto_update.unwrap_or(true),
            self_proxy: opt.self_proxy.unwrap_or(false),
            custom_proxy: None,
            updated_at: item.updated,
            last_error: None,
            node_count,
            extra: item.extra.clone(),
            selected: selected_map,
            collection: None,
            enable_global_enhancements: true,
        };

        if !raw_yaml.is_empty() {
            state.paths.write_profile_yaml(&new_id, &raw_yaml)?;
        }

        let defaults = EnhancementSet::with_defaults();
        let get_enh = |uid_opt: &Option<String>, fallback: String| -> String {
            uid_opt
                .as_ref()
                .and_then(|u| file_by_uid.get(u))
                .cloned()
                .unwrap_or(fallback)
        };
        let enh = EnhancementSet {
            merge: get_enh(&opt.merge, defaults.merge),
            script: get_enh(&opt.script, defaults.script),
            rules: get_enh(&opt.rules, defaults.rules),
            proxies: get_enh(&opt.proxies, defaults.proxies),
            groups: get_enh(&opt.groups, defaults.groups),
        };
        state.paths.write_enhancement_set(&new_id, &enh)?;

        uid_to_id.insert(item.uid.clone(), new_id.clone());
        store.profiles.push(meta);
        imported_profiles += 1;
    }

    // Optional manual nodes from an old mihomo config.yaml
    let mut imported_manual_nodes = 0usize;
    if let Some(cfg_txt) = extra_manual_config_yaml {
        if let Ok(doc) = serde_yaml::from_str::<YamlValue>(cfg_txt) {
            if let Some(seq) = doc
                .as_mapping()
                .and_then(|m| m.get(YamlValue::String("proxies".to_string())))
                .and_then(|v| v.as_sequence())
            {
                for item in seq {
                    if let Ok(raw) = serde_yaml::to_string(item) {
                        if let Ok((name, protocol, server, port, _)) = parse_manual_node_fields(&raw) {
                            if !store.manual_nodes.iter().any(|n| n.name == name) {
                                store.manual_nodes.push(ManualNode {
                                    id: Uuid::new_v4().to_string(),
                                    name,
                                    enabled: true,
                                    protocol,
                                    server,
                                    port,
                                    raw_yaml: raw,
                                });
                                imported_manual_nodes += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    if store.active_profile_id.is_none() {
        if let Some(cur_uid) = cv.current {
            if let Some(mapped) = uid_to_id.get(&cur_uid) {
                store.active_profile_id = Some(mapped.clone());
            }
        }
        if store.active_profile_id.is_none() {
            store.active_profile_id = store.profiles.first().map(|p| p.id.clone());
        }
    }

    state.paths.save_store(&store)?;

    Ok(serde_json::json!({
        "ok": true,
        "imported_profiles": imported_profiles,
        "imported_manual_nodes": imported_manual_nodes,
        "skipped": skipped_profiles,
    }))
}

pub async fn import_clash_verge_zip(state: &AppState, zip_bytes: &[u8]) -> Result<serde_json::Value> {
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).context("invalid Clash Verge zip")?;
    let mut profiles_yaml = None;
    let mut files: HashMap<String, String> = HashMap::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().replace('\\', "/");
        if entry.is_dir() {
            continue;
        }
        if name.ends_with("profiles.yaml") && !name.contains("/profiles/") {
            let mut txt = String::new();
            entry.read_to_string(&mut txt)?;
            profiles_yaml = Some(txt);
        } else if let Some(idx) = name.find("profiles/") {
            let fname = &name[idx + "profiles/".len()..];
            if !fname.is_empty() && !fname.contains('/') {
                let mut txt = String::new();
                if entry.read_to_string(&mut txt).is_ok() {
                    files.insert(fname.to_string(), txt);
                }
            }
        }
    }

    let py = profiles_yaml.ok_or_else(|| anyhow!("profiles.yaml not found in zip"))?;
    import_clash_verge_from_files(state, &py, &files, None, None).await
}

pub async fn import_clash_verge_dir(
    state: &AppState,
    dir: &Path,
    skip_stale_days: Option<i64>,
) -> Result<serde_json::Value> {
    let profiles_yaml_path = dir.join("profiles.yaml");
    if !profiles_yaml_path.exists() {
        return Err(anyhow!("profiles.yaml not found in {:?}", dir));
    }
    let py = fs::read_to_string(&profiles_yaml_path)?;

    let mut files: HashMap<String, String> = HashMap::new();
    for pdir in [dir.join("profiles"), dir.join("clash-verge-profiles")] {
        if pdir.is_dir() {
            for entry in fs::read_dir(pdir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_file() {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        if let Ok(txt) = fs::read_to_string(&path) {
                            files.insert(fname.to_string(), txt);
                        }
                    }
                }
            }
        }
    }

    let old_mihomo_cfg = dir.join("mihomo-zashboard/config/config.yaml");
    let extra_cfg = if old_mihomo_cfg.exists() {
        fs::read_to_string(&old_mihomo_cfg).ok()
    } else {
        None
    };

    import_clash_verge_from_files(state, &py, &files, skip_stale_days, extra_cfg.as_deref()).await
}
