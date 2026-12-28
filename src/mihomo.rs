use crate::config::{atomic_write, now_ts, AppSettings};
use crate::state::AppState;
use anyhow::{anyhow, Context, Result};
use flate2::read::GzDecoder;
use serde::Serialize;
use serde_yaml::{Mapping, Value as YamlValue};
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct CoreStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    pub version: Option<String>,
    pub binary_path: String,
    pub binary_exists: bool,
    pub has_rollback: bool,
    pub last_error: Option<String>,
    pub controller_port: u16,
    pub mixed_port: u16,
}

pub fn probe_version(bin: &Path) -> Option<String> {
    if !bin.exists() {
        return None;
    }
    let out = std::process::Command::new(bin).arg("-v").output().ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let first = txt.lines().next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

pub fn inject_managed_settings(mut doc: YamlValue, settings: &AppSettings) -> YamlValue {
    if !doc.is_mapping() {
        doc = YamlValue::Mapping(Mapping::new());
    }
    let map = doc.as_mapping_mut().unwrap();

    let set_kv = |m: &mut Mapping, k: &str, v: YamlValue| {
        m.insert(YamlValue::String(k.to_string()), v);
    };

    // Always bind external-controller ONLY on loopback; Rust backend proxies it same-origin
    set_kv(
        map,
        "external-controller",
        YamlValue::String(format!("127.0.0.1:{}", settings.controller_port)),
    );
    set_kv(
        map,
        "secret",
        YamlValue::String(settings.controller_secret.clone()),
    );
    map.remove(YamlValue::String("external-controller-unix".to_string()));
    map.remove(YamlValue::String("external-ui".to_string()));

    // Managed listener ports (remove conflicting ones first)
    for k in ["mixed-port", "socks-port", "port", "redir-port", "tproxy-port"] {
        map.remove(YamlValue::String(k.to_string()));
    }
    set_kv(map, "mixed-port", YamlValue::Number(settings.mixed_port.into()));
    if settings.socks_enabled {
        set_kv(map, "socks-port", YamlValue::Number(settings.socks_port.into()));
    }
    if settings.http_enabled {
        set_kv(map, "port", YamlValue::Number(settings.http_port.into()));
    }
    if settings.redir_enabled {
        set_kv(map, "redir-port", YamlValue::Number(settings.redir_port.into()));
    }
    if settings.tproxy_enabled {
        set_kv(map, "tproxy-port", YamlValue::Number(settings.tproxy_port.into()));
    }

    set_kv(map, "allow-lan", YamlValue::Bool(settings.allow_lan));
    set_kv(
        map,
        "bind-address",
        YamlValue::String(if settings.allow_lan {
            settings.bind_address.clone()
        } else {
            "127.0.0.1".to_string()
        }),
    );
    set_kv(map, "mode", YamlValue::String(settings.mode.clone()));
    set_kv(
        map,
        "log-level",
        YamlValue::String(settings.log_level.clone()),
    );
    set_kv(map, "ipv6", YamlValue::Bool(settings.ipv6));
    set_kv(
        map,
        "unified-delay",
        YamlValue::Bool(settings.unified_delay),
    );
    set_kv(
        map,
        "tcp-concurrent",
        YamlValue::Bool(settings.tcp_concurrent),
    );
    set_kv(
        map,
        "geodata-mode",
        YamlValue::Bool(settings.geodata_mode),
    );

    // Profile store-selected
    let mut prof_map = map
        .get(YamlValue::String("profile".to_string()))
        .and_then(|v| v.as_mapping().cloned())
        .unwrap_or_default();
    set_kv(
        &mut prof_map,
        "store-selected",
        YamlValue::Bool(settings.store_selected),
    );
    set_kv(map, "profile", YamlValue::Mapping(prof_map));

    // TUN settings
    let mut tun_map = Mapping::new();
    set_kv(&mut tun_map, "enable", YamlValue::Bool(settings.tun.enable));
    set_kv(
        &mut tun_map,
        "stack",
        YamlValue::String(settings.tun.stack.clone()),
    );
    set_kv(
        &mut tun_map,
        "device",
        YamlValue::String(settings.tun.device.clone()),
    );
    set_kv(
        &mut tun_map,
        "auto-route",
        YamlValue::Bool(settings.tun.auto_route),
    );
    set_kv(
        &mut tun_map,
        "strict-route",
        YamlValue::Bool(settings.tun.strict_route),
    );
    set_kv(
        &mut tun_map,
        "auto-detect-interface",
        YamlValue::Bool(settings.tun.auto_detect_interface),
    );
    set_kv(
        &mut tun_map,
        "dns-hijack",
        YamlValue::Sequence(
            settings
                .tun
                .dns_hijack
                .iter()
                .map(|s| YamlValue::String(s.clone()))
                .collect(),
        ),
    );
    set_kv(&mut tun_map, "mtu", YamlValue::Number(settings.tun.mtu.into()));
    set_kv(map, "tun", YamlValue::Mapping(tun_map));

    // DNS override (optional)
    if settings.dns.override_enabled {
        let mut dns_map = Mapping::new();
        set_kv(&mut dns_map, "enable", YamlValue::Bool(settings.dns.enable));
        set_kv(&mut dns_map, "ipv6", YamlValue::Bool(settings.dns.ipv6));
        set_kv(
            &mut dns_map,
            "enhanced-mode",
            YamlValue::String(settings.dns.enhanced_mode.clone()),
        );
        set_kv(
            &mut dns_map,
            "fake-ip-range",
            YamlValue::String(settings.dns.fake_ip_range.clone()),
        );
        set_kv(
            &mut dns_map,
            "respect-rules",
            YamlValue::Bool(settings.dns.respect_rules),
        );
        set_kv(
            &mut dns_map,
            "use-hosts",
            YamlValue::Bool(settings.dns.use_hosts),
        );
        let to_seq = |items: &[String]| {
            YamlValue::Sequence(
                items.iter().map(|s| YamlValue::String(s.clone())).collect(),
            )
        };
        set_kv(
            &mut dns_map,
            "default-nameserver",
            to_seq(&settings.dns.default_nameserver),
        );
        set_kv(&mut dns_map, "nameserver", to_seq(&settings.dns.nameserver));
        if !settings.dns.proxy_server_nameserver.is_empty() {
            set_kv(
                &mut dns_map,
                "proxy-server-nameserver",
                to_seq(&settings.dns.proxy_server_nameserver),
            );
        }
        set_kv(
            &mut dns_map,
            "fake-ip-filter",
            to_seq(&settings.dns.fake_ip_filter),
        );
        set_kv(map, "dns", YamlValue::Mapping(dns_map));
    }

    doc
}

pub fn default_minimal_config() -> YamlValue {
    let raw = r#"
proxies: []
proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - DIRECT
rules:
  - IP-CIDR,127.0.0.0/8,DIRECT,no-resolve
  - IP-CIDR,192.168.0.0/16,DIRECT,no-resolve
  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve
  - IP-CIDR,172.16.0.0/12,DIRECT,no-resolve
  - MATCH,节点选择
"#;
    serde_yaml::from_str(raw).unwrap()
}

pub async fn validate_config(state: &AppState, yaml_bytes: &[u8]) -> Result<()> {
    let settings = state.store.read().await.settings.clone();
    let bin = PathBuf::from(&settings.mihomo_bin);
    if !bin.exists() {
        // Basic YAML syntax validation if binary isn't installed yet
        let _: YamlValue = serde_yaml::from_slice(yaml_bytes)
            .context("invalid YAML syntax (mihomo binary not found for deep validation)")?;
        return Ok(());
    }
    let home = state.paths.mihomo_home();
    let tmp_cfg = home.join(format!("validate-{}.yaml", uuid::Uuid::new_v4()));
    atomic_write(&tmp_cfg, yaml_bytes)?;
    let out = Command::new(&bin)
        .arg("-t")
        .arg("-d")
        .arg(&home)
        .arg("-f")
        .arg(&tmp_cfg)
        .output()
        .await;
    let _ = fs::remove_file(&tmp_cfg);
    let out = out.context("failed to execute mihomo -t")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        return Err(anyhow!(
            "mihomo validation failed: {}{}",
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

pub async fn ensure_bootstrap_binary(bin_path: &Path) -> Result<()> {
    if bin_path.exists() {
        return Ok(());
    }
    if let Some(parent) = bin_path.parent() {
        fs::create_dir_all(parent)?;
    }
    for candidate in ["/usr/bin/verge-mihomo", "/usr/local/bin/mihomo", "/usr/bin/mihomo"] {
        let src = Path::new(candidate);
        if src.exists() {
            fs::copy(src, bin_path)
                .with_context(|| format!("copy {} -> {:?}", candidate, bin_path))?;
            fs::set_permissions(bin_path, fs::Permissions::from_mode(0o755))?;
            tracing::info!("Copied mihomo binary from {} to {:?}", candidate, bin_path);
            return Ok(());
        }
    }
    tracing::warn!("No system mihomo binary found to bootstrap {:?}", bin_path);
    Ok(())
}

pub fn copy_geo_assets_if_missing(mihomo_home: &Path) {
    let mut dirs = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/io.github.clash-verge-rev.clash-verge-rev"));
    }
    for file in ["Country.mmdb", "geoip.dat", "geosite.dat", "ASN.mmdb"] {
        let dst = mihomo_home.join(file);
        if dst.exists() {
            continue;
        }
        for d in &dirs {
            let src = d.join(file);
            if src.exists() {
                if fs::copy(&src, &dst).is_ok() {
                    tracing::info!("Bootstrapped {} from {:?}", file, src);
                }
                break;
            }
        }
    }
}

pub async fn core_status(state: &AppState) -> CoreStatus {
    let settings = state.store.read().await.settings.clone();
    let bin = PathBuf::from(&settings.mihomo_bin);
    let rollback = bin.with_extension("bak");
    let mut proc = state.mihomo.lock().await;
    let mut running = false;
    if let Some(child) = proc.child.as_mut() {
        match child.try_wait() {
            Ok(None) => running = true,
            Ok(Some(status)) => {
                proc.last_error = Some(format!("mihomo exited with {}", status));
                proc.child = None;
                proc.pid = None;
            }
            Err(e) => {
                proc.last_error = Some(e.to_string());
            }
        }
    }
    if proc.version.is_none() && bin.exists() {
        proc.version = probe_version(&bin);
    }
    CoreStatus {
        running,
        pid: proc.pid,
        started_at: proc.started_at,
        version: proc.version.clone(),
        binary_path: settings.mihomo_bin,
        binary_exists: bin.exists(),
        has_rollback: rollback.exists(),
        last_error: proc.last_error.clone(),
        controller_port: settings.controller_port,
        mixed_port: settings.mixed_port,
    }
}

pub async fn stop_core(state: &AppState) -> Result<()> {
    let mut proc = state.mihomo.lock().await;
    if let Some(mut child) = proc.child.take() {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    proc.pid = None;
    proc.started_at = None;
    Ok(())
}

pub async fn start_core(state: &AppState) -> Result<CoreStatus> {
    let settings = state.store.read().await.settings.clone();
    let bin = PathBuf::from(&settings.mihomo_bin);
    if !bin.exists() {
        let mut proc = state.mihomo.lock().await;
        proc.last_error = Some(format!("mihomo binary not found: {}", settings.mihomo_bin));
        return Err(anyhow!("mihomo binary not found: {}", settings.mihomo_bin));
    }

    let cfg = state.paths.active_config();
    if !cfg.exists() {
        let minimal = inject_managed_settings(default_minimal_config(), &settings);
        let bytes = serde_yaml::to_string(&minimal)?.into_bytes();
        atomic_write(&cfg, &bytes)?;
    }

    stop_core(state).await?;

    let home = state.paths.mihomo_home();
    let log_file = home.join("mihomo-process.log");
    let stdout_f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)?;
    let stderr_f = stdout_f.try_clone()?;

    let child = Command::new(&bin)
        .arg("-d")
        .arg(&home)
        .arg("-f")
        .arg(&cfg)
        .stdout(Stdio::from(stdout_f))
        .stderr(Stdio::from(stderr_f))
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("failed to spawn {:?}", bin))?;

    let pid = child.id();
    let version = probe_version(&bin);
    {
        let mut proc = state.mihomo.lock().await;
        proc.child = Some(child);
        proc.pid = pid;
        proc.started_at = Some(now_ts());
        proc.version = version;
        proc.last_error = None;
    }

    // Brief health wait
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    Ok(core_status(state).await)
}

pub async fn reload_or_restart_core(state: &AppState, yaml_bytes: &[u8]) -> Result<()> {
    validate_config(state, yaml_bytes).await?;
    let cfg_path = state.paths.active_config();
    atomic_write(&cfg_path, yaml_bytes)?;

    let status = core_status(state).await;
    if status.running {
        let settings = state.store.read().await.settings.clone();
        let url = format!(
            "http://127.0.0.1:{}/configs?force=true",
            settings.controller_port
        );
        let res = state
            .http_client
            .put(&url)
            .bearer_auth(&settings.controller_secret)
            .json(&serde_json::json!({
                "path": cfg_path.to_string_lossy()
            }))
            .send()
            .await;
        match res {
            Ok(r) if r.status().is_success() => return Ok(()),
            Ok(r) => {
                tracing::warn!("hot reload returned {}, restarting core", r.status());
            }
            Err(e) => {
                tracing::warn!("hot reload failed ({}), restarting core", e);
            }
        }
    }
    start_core(state).await?;
    Ok(())
}

pub async fn check_latest_mihomo_release(state: &AppState) -> Result<serde_json::Value> {
    let settings = state.store.read().await.settings.clone();
    let client = if settings.mixed_port > 0 {
        reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!(
                "http://127.0.0.1:{}",
                settings.mixed_port
            ))?)
            .timeout(std::time::Duration::from_secs(15))
            .user_agent("clash-verge-web/0.1")
            .build()
            .unwrap_or_else(|_| state.http_client.clone())
    } else {
        state.http_client.clone()
    };

    let resp = client
        .get("https://api.github.com/repos/MetaCubeX/mihomo/releases/latest")
        .send()
        .await;
    let resp = match resp {
        Ok(r) if r.status().is_success() => r,
        _ => {
            state
                .http_client
                .get("https://api.github.com/repos/MetaCubeX/mihomo/releases/latest")
                .header("User-Agent", "clash-verge-web/0.1")
                .send()
                .await?
        }
    };
    let json: serde_json::Value = resp.json().await?;
    let tag = json["tag_name"].as_str().unwrap_or("").to_string();
    let arch = std::env::consts::ARCH;
    let expected_arch = match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    let asset = json["assets"].as_array().and_then(|arr| {
        arr.iter().find(|a| {
            let name = a["name"].as_str().unwrap_or("");
            name.contains(&format!("mihomo-linux-{}-", expected_arch))
                && name.ends_with(".gz")
                && !name.contains("compatible")
                && !name.contains("go120")
                && !name.contains("go121")
                && !name.contains("go122")
                && !name.contains("go123")
                && !name.contains("v1")
                && !name.contains("v2")
                && !name.contains("v3")
        })
        .or_else(|| {
            arr.iter().find(|a| {
                let name = a["name"].as_str().unwrap_or("");
                name.contains(&format!("mihomo-linux-{}-", expected_arch))
                    && name.ends_with(".gz")
                    && !name.contains("compatible")
            })
        })
    });
    Ok(serde_json::json!({
        "latest_tag": tag,
        "published_at": json["published_at"],
        "asset_name": asset.and_then(|a| a["name"].as_str()),
        "download_url": asset.and_then(|a| a["browser_download_url"].as_str()),
        "html_url": json["html_url"],
    }))
}

pub async fn update_mihomo_binary(state: &AppState, download_url: &str) -> Result<CoreStatus> {
    let settings = state.store.read().await.settings.clone();
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!(
            "http://127.0.0.1:{}",
            settings.mixed_port
        ))?)
        .timeout(std::time::Duration::from_secs(120))
        .user_agent("clash-verge-web/0.1")
        .build()
        .unwrap_or_else(|_| state.http_client.clone());

    let bytes = match client.get(download_url).send().await {
        Ok(r) if r.status().is_success() => r.bytes().await?,
        _ => state
            .http_client
            .get(download_url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?,
    };

    let mut decoder = GzDecoder::new(&bytes[..]);
    let mut bin_bytes = Vec::new();
    decoder.read_to_end(&mut bin_bytes)?;
    if bin_bytes.len() < 1_000_000 {
        return Err(anyhow!("downloaded binary seems too small ({} bytes)", bin_bytes.len()));
    }

    let bin = PathBuf::from(&settings.mihomo_bin);
    let tmp = bin.with_extension("new");
    atomic_write(&tmp, &bin_bytes)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    if probe_version(&tmp).is_none() {
        let _ = fs::remove_file(&tmp);
        return Err(anyhow!("downloaded binary failed -v sanity check"));
    }

    let bak = bin.with_extension("bak");
    if bin.exists() {
        let _ = fs::copy(&bin, &bak);
    }
    fs::rename(&tmp, &bin)?;
    {
        let mut proc = state.mihomo.lock().await;
        proc.version = probe_version(&bin);
    }
    start_core(state).await
}

pub async fn rollback_mihomo_binary(state: &AppState) -> Result<CoreStatus> {
    let settings = state.store.read().await.settings.clone();
    let bin = PathBuf::from(&settings.mihomo_bin);
    let bak = bin.with_extension("bak");
    if !bak.exists() {
        return Err(anyhow!("no rollback binary found"));
    }
    let tmp = bin.with_extension("rb");
    fs::copy(&bak, &tmp)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    fs::rename(&tmp, &bin)?;
    {
        let mut proc = state.mihomo.lock().await;
        proc.version = probe_version(&bin);
    }
    start_core(state).await
}
