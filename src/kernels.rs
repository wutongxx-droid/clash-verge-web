use crate::config::{atomic_write, now_ts, EngineType, KernelEntry, StoreData};
use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use flate2::read::GzDecoder;
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub fn probe_kernel_version(engine: &EngineType, bin: &Path) -> Option<String> {
    if !bin.exists() {
        return None;
    }
    let arg = match engine {
        EngineType::Mihomo => "-v",
        EngineType::SingBox => "version",
    };
    let out = std::process::Command::new(bin).arg(arg).output().ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let err = String::from_utf8_lossy(&out.stderr);
    let combined = if txt.trim().is_empty() { err } else { txt };
    let first = combined.lines().next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

pub fn detect_engine_from_binary(bin: &Path) -> Option<(EngineType, String)> {
    if let Some(v) = probe_kernel_version(&EngineType::Mihomo, bin) {
        if v.to_ascii_lowercase().contains("mihomo") || v.to_ascii_lowercase().contains("clash") {
            return Some((EngineType::Mihomo, v));
        }
    }
    if let Some(v) = probe_kernel_version(&EngineType::SingBox, bin) {
        if v.to_ascii_lowercase().contains("sing-box") {
            return Some((EngineType::SingBox, v));
        }
    }
    None
}

pub fn ensure_default_kernel_registered(
    kernels_dir: &Path,
    store: &mut StoreData,
) -> Result<()> {
    fs::create_dir_all(kernels_dir)?;
    // Prune entries whose binary disappeared
    store.kernels.retain(|k| Path::new(&k.path).exists());

    if !store.kernels.iter().any(|k| k.engine == EngineType::Mihomo) {
        let existing_bin = PathBuf::from(&store.settings.mihomo_bin);
        if existing_bin.exists() {
            let id = "mihomo-default".to_string();
            let dst_dir = kernels_dir.join(&id);
            fs::create_dir_all(&dst_dir)?;
            let dst_bin = dst_dir.join("mihomo");
            if !dst_bin.exists() {
                fs::copy(&existing_bin, &dst_bin)?;
                fs::set_permissions(&dst_bin, fs::Permissions::from_mode(0o755))?;
            }
            let size = fs::metadata(&dst_bin).map(|m| m.len()).unwrap_or(0);
            let version = probe_kernel_version(&EngineType::Mihomo, &dst_bin)
                .unwrap_or_else(|| "mihomo (bootstrap)".to_string());
            store.kernels.push(KernelEntry {
                id,
                name: "Mihomo 默认内核".to_string(),
                engine: EngineType::Mihomo,
                version,
                source: "bootstrap".to_string(),
                path: dst_bin.to_string_lossy().to_string(),
                size_bytes: size,
                created_at: now_ts(),
            });
        }
    }
    Ok(())
}

pub fn resolve_kernel_path(
    store: &StoreData,
    engine: &EngineType,
    kernel_id: Option<&str>,
) -> Option<PathBuf> {
    if let Some(kid) = kernel_id {
        if let Some(k) = store.kernels.iter().find(|k| k.id == kid && &k.engine == engine) {
            let p = PathBuf::from(&k.path);
            if p.exists() {
                return Some(p);
            }
        }
    }
    if let Some(k) = store.kernels.iter().find(|k| &k.engine == engine) {
        let p = PathBuf::from(&k.path);
        if p.exists() {
            return Some(p);
        }
    }
    if *engine == EngineType::Mihomo {
        let p = PathBuf::from(&store.settings.mihomo_bin);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn build_proxy_client(state: &AppState) -> reqwest::Client {
    let port = {
        // Use try_read fallback or simple blocking-safe default; callers pass port directly when needed
        match state.store.try_read() {
            Ok(s) => s.settings.mixed_port,
            Err(_) => 0,
        }
    };
    if port > 0 {
        if let Ok(p) = reqwest::Proxy::all(format!("http://127.0.0.1:{}", port)) {
            if let Ok(c) = reqwest::Client::builder()
                .proxy(p)
                .timeout(std::time::Duration::from_secs(120))
                .user_agent("clash-verge-web/0.3")
                .build()
            {
                return c;
            }
        }
    }
    state.http_client.clone()
}

pub async fn fetch_available_releases(state: &AppState, engine: &EngineType) -> Result<serde_json::Value> {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    let (repo_url, is_singbox) = match engine {
        EngineType::Mihomo => (
            "https://api.github.com/repos/MetaCubeX/mihomo/releases?per_page=8",
            false,
        ),
        EngineType::SingBox => (
            "https://api.github.com/repos/SagerNet/sing-box/releases?per_page=8",
            true,
        ),
    };

    let client = build_proxy_client(state);
    let mut req = client.get(repo_url);
    if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
        if !tok.trim().is_empty() {
            req = req.bearer_auth(tok.trim());
        }
    }
    let resp = match req.send().await {
        Ok(r) if r.status().is_success() => r,
        _ => {
            let mut r2 = state
                .http_client
                .get(repo_url)
                .header("User-Agent", "clash-verge-web/0.3");
            if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
                if !tok.trim().is_empty() {
                    r2 = r2.bearer_auth(tok.trim());
                }
            }
            r2.send().await?.error_for_status()?
        }
    };
    let releases: Vec<serde_json::Value> = resp.json().await?;
    let mut items = Vec::new();
    for rel in releases {
        let tag = rel["tag_name"].as_str().unwrap_or("");
        let prerelease = rel["prerelease"].as_bool().unwrap_or(false);
        let published = rel["published_at"].as_str().unwrap_or("");
        let asset = rel["assets"].as_array().and_then(|arr| {
            if is_singbox {
                arr.iter().find(|a| {
                    let n = a["name"].as_str().unwrap_or("");
                    n.contains(&format!("linux-{}.tar.gz", arch))
                        && !n.contains("musl")
                        && !n.contains("android")
                })
            } else {
                arr.iter()
                    .find(|a| {
                        let n = a["name"].as_str().unwrap_or("");
                        n.contains(&format!("mihomo-linux-{}-", arch))
                            && n.ends_with(".gz")
                            && !n.contains("compatible")
                            && !n.contains("go120")
                            && !n.contains("go121")
                            && !n.contains("go122")
                            && !n.contains("go123")
                            && !n.contains("v1")
                            && !n.contains("v2")
                            && !n.contains("v3")
                    })
                    .or_else(|| {
                        arr.iter().find(|a| {
                            let n = a["name"].as_str().unwrap_or("");
                            n.contains(&format!("mihomo-linux-{}-", arch))
                                && n.ends_with(".gz")
                                && !n.contains("compatible")
                        })
                    })
            }
        });
        if let Some(a) = asset {
            items.push(serde_json::json!({
                "tag": tag,
                "prerelease": prerelease,
                "published_at": published,
                "asset_name": a["name"].as_str(),
                "download_url": a["browser_download_url"].as_str(),
                "size": a["size"].as_u64().unwrap_or(0),
            }));
        }
    }
    Ok(serde_json::json!({ "engine": engine, "releases": items }))
}

fn extract_singbox_from_targz(bytes: &[u8]) -> Result<Vec<u8>> {
    let gz = GzDecoder::new(bytes);
    let mut archive = tar::Archive::new(gz);
    for entry in archive.entries()? {
        let mut e = entry?;
        let p = e.path()?.to_string_lossy().to_string();
        if p.ends_with("/sing-box") || p == "sing-box" {
            let mut out = Vec::new();
            e.read_to_end(&mut out)?;
            return Ok(out);
        }
    }
    Err(anyhow!("tar.gz 中未找到 sing-box 可执行文件"))
}

pub async fn download_and_install_kernel(
    state: &AppState,
    engine: EngineType,
    name: String,
    download_url: &str,
) -> Result<KernelEntry> {
    let client = build_proxy_client(state);
    let bytes = match client.get(download_url).send().await {
        Ok(r) if r.status().is_success() => r.bytes().await?,
        _ => state
            .http_client
            .get(download_url)
            .header("User-Agent", "clash-verge-web/0.3")
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?,
    };

    let bin_bytes = if download_url.ends_with(".tar.gz") || download_url.ends_with(".tgz") {
        extract_singbox_from_targz(&bytes)?
    } else if download_url.ends_with(".gz") {
        let mut gz = GzDecoder::new(&bytes[..]);
        let mut out = Vec::new();
        gz.read_to_end(&mut out)?;
        out
    } else {
        bytes.to_vec()
    };

    install_kernel_bytes(state, engine, name, "github", &bin_bytes).await
}

pub async fn install_kernel_bytes(
    state: &AppState,
    engine: EngineType,
    name: String,
    source: &str,
    bin_bytes: &[u8],
) -> Result<KernelEntry> {
    if bin_bytes.len() < 500_000 {
        return Err(anyhow!("内核文件体积过小（{} 字节），可能不是有效二进制", bin_bytes.len()));
    }
    let id = format!(
        "{}-{}",
        match engine {
            EngineType::Mihomo => "mihomo",
            EngineType::SingBox => "sing-box",
        },
        &Uuid::new_v4().simple().to_string()[..8]
    );
    let fname = match engine {
        EngineType::Mihomo => "mihomo",
        EngineType::SingBox => "sing-box",
    };
    let dir = state.paths.kernels_dir().join(&id);
    fs::create_dir_all(&dir)?;
    let bin_path = dir.join(fname);
    atomic_write(&bin_path, bin_bytes)?;
    fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755))?;

    let version = probe_kernel_version(&engine, &bin_path).ok_or_else(|| {
        let _ = fs::remove_dir_all(&dir);
        anyhow!("内核校验失败：无法执行 {:?} 获取版本", engine)
    })?;

    let entry = KernelEntry {
        id,
        name: if name.trim().is_empty() {
            version.clone()
        } else {
            name.trim().to_string()
        },
        engine,
        version,
        source: source.to_string(),
        path: bin_path.to_string_lossy().to_string(),
        size_bytes: bin_bytes.len() as u64,
        created_at: now_ts(),
    };

    let mut store = state.store.write().await;
    store.kernels.push(entry.clone());
    state.paths.save_store(&store)?;
    Ok(entry)
}

pub async fn delete_kernel(state: &AppState, id: &str) -> Result<()> {
    let mut store = state.store.write().await;
    if store
        .instances
        .iter()
        .any(|i| i.kernel_id.as_deref() == Some(id))
    {
        return Err(anyhow!("该内核正被运行实例占用，请先切换实例内核后再删除"));
    }
    let Some(idx) = store.kernels.iter().position(|k| k.id == id) else {
        return Err(anyhow!("kernel not found"));
    };
    let entry = store.kernels.remove(idx);
    let _ = fs::remove_file(&entry.path);
    if let Some(parent) = Path::new(&entry.path).parent() {
        let _ = fs::remove_dir_all(parent);
    }
    state.paths.save_store(&store)?;
    Ok(())
}

pub async fn validate_instance_config(
    engine: &EngineType,
    bin: &Path,
    home: &Path,
    config_bytes: &[u8],
) -> Result<()> {
    fs::create_dir_all(home)?;
    let ext = match engine {
        EngineType::Mihomo => "yaml",
        EngineType::SingBox => "json",
    };
    let tmp = home.join(format!("validate-{}.{}", Uuid::new_v4(), ext));
    atomic_write(&tmp, config_bytes)?;
    let out = match engine {
        EngineType::Mihomo => tokio::process::Command::new(bin)
            .arg("-t")
            .arg("-d")
            .arg(home)
            .arg("-f")
            .arg(&tmp)
            .output()
            .await,
        EngineType::SingBox => tokio::process::Command::new(bin)
            .arg("check")
            .arg("-c")
            .arg(&tmp)
            .output()
            .await,
    };
    let _ = fs::remove_file(&tmp);
    let out = out.context("执行内核校验命令失败")?;
    if !out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!(
            "{:?} 配置校验失败: {}{}",
            engine,
            stdout.trim(),
            if stderr.trim().is_empty() {
                String::new()
            } else {
                format!(" | {}", stderr.trim())
            }
        ));
    }
    Ok(())
}
