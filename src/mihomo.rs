use crate::config::{atomic_write, now_ts, AppSettings, EngineType, InstanceConfig};
use crate::kernels::{probe_kernel_version, resolve_kernel_path, validate_instance_config};
use crate::state::{AppState, InstanceProcess};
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
    pub instance_id: String,
    pub engine: EngineType,
    pub running: bool,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    pub version: Option<String>,
    pub binary_path: String,
    pub binary_exists: bool,
    pub has_rollback: bool,
    pub last_error: Option<String>,
    pub last_warnings: Vec<String>,
    pub controller_port: u16,
    pub mixed_port: u16,
}

pub fn probe_version(bin: &Path) -> Option<String> {
    probe_kernel_version(&EngineType::Mihomo, bin)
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
    if settings.socks_enabled && settings.socks_port > 0 {
        set_kv(map, "socks-port", YamlValue::Number(settings.socks_port.into()));
    }
    if settings.http_enabled && settings.http_port > 0 {
        set_kv(map, "port", YamlValue::Number(settings.http_port.into()));
    }
    if settings.redir_enabled && settings.redir_port > 0 {
        set_kv(map, "redir-port", YamlValue::Number(settings.redir_port.into()));
    }
    if settings.tproxy_enabled && settings.tproxy_port > 0 {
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

    // Proxy authentication
    let auth_user = settings.proxy_auth_username.trim();
    if settings.proxy_auth_enabled
        && !auth_user.is_empty()
        && !settings.proxy_auth_password.is_empty()
    {
        set_kv(
            map,
            "authentication",
            YamlValue::Sequence(vec![YamlValue::String(format!(
                "{}:{}",
                auth_user, settings.proxy_auth_password
            ))]),
        );
    } else {
        map.remove(YamlValue::String("authentication".to_string()));
    }

    // LAN IP allow/disallow lists
    let allowed_ips: Vec<YamlValue> = settings
        .lan_allowed_ips
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| YamlValue::String(s.to_string()))
        .collect();
    if !allowed_ips.is_empty() {
        set_kv(map, "lan-allowed-ips", YamlValue::Sequence(allowed_ips));
    } else {
        map.remove(YamlValue::String("lan-allowed-ips".to_string()));
    }

    let disallowed_ips: Vec<YamlValue> = settings
        .lan_disallowed_ips
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| YamlValue::String(s.to_string()))
        .collect();
    if !disallowed_ips.is_empty() {
        set_kv(
            map,
            "lan-disallowed-ips",
            YamlValue::Sequence(disallowed_ips),
        );
    } else {
        map.remove(YamlValue::String("lan-disallowed-ips".to_string()));
    }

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

pub fn copy_geo_assets_if_missing(target_home: &Path) {
    let _ = fs::create_dir_all(target_home);
    let mut dirs = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/io.github.clash-verge-rev.clash-verge-rev"));
    }
    for file in ["Country.mmdb", "geoip.dat", "geosite.dat", "ASN.mmdb"] {
        let dst = target_home.join(file);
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

pub fn copy_geo_assets_from_default(default_home: &Path, target_home: &Path) {
    if default_home == target_home {
        return;
    }
    let _ = fs::create_dir_all(target_home);
    for file in ["Country.mmdb", "geoip.dat", "geosite.dat", "ASN.mmdb"] {
        let dst = target_home.join(file);
        let src = default_home.join(file);
        if !dst.exists() && src.exists() {
            let _ = fs::copy(&src, &dst);
        }
    }
}

async fn get_instance_config(state: &AppState, instance_id: &str) -> Result<(InstanceConfig, Option<PathBuf>)> {
    let store = state.store.read().await;
    let inst = store
        .instances
        .iter()
        .find(|i| i.id == instance_id)
        .cloned()
        .ok_or_else(|| anyhow!("instance not found: {}", instance_id))?;
    let bin = resolve_kernel_path(&store, &inst.engine, inst.kernel_id.as_deref());
    Ok((inst, bin))
}

pub async fn instance_status(state: &AppState, instance_id: &str) -> CoreStatus {
    let store = state.store.read().await;
    let inst_opt = store.instances.iter().find(|i| i.id == instance_id).cloned();
    let (engine, bin_opt, controller_port, mixed_port, stored_warnings) = match inst_opt {
        Some(inst) => {
            let bin = resolve_kernel_path(&store, &inst.engine, inst.kernel_id.as_deref());
            (
                inst.engine,
                bin,
                inst.controller_port,
                inst.mixed_port,
                inst.last_warnings,
            )
        }
        None => {
            let bin = PathBuf::from(&store.settings.mihomo_bin);
            (
                EngineType::Mihomo,
                if bin.exists() { Some(bin) } else { None },
                store.settings.controller_port,
                store.settings.mixed_port,
                Vec::new(),
            )
        }
    };
    let bin_str = bin_opt
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let bin_exists = bin_opt.as_ref().map(|p| p.exists()).unwrap_or(false);
    let rollback = bin_opt
        .as_ref()
        .map(|p| p.with_extension("bak").exists())
        .unwrap_or(false);
    drop(store);

    let mut map = state.instances.lock().await;
    let proc = map.entry(instance_id.to_string()).or_insert_with(|| InstanceProcess {
        engine: engine.clone(),
        ..Default::default()
    });
    let mut running = false;
    if let Some(child) = proc.child.as_mut() {
        match child.try_wait() {
            Ok(None) => running = true,
            Ok(Some(status)) => {
                proc.last_error = Some(format!("{:?} exited with {}", engine, status));
                proc.child = None;
                proc.pid = None;
            }
            Err(e) => {
                proc.last_error = Some(e.to_string());
            }
        }
    }
    if proc.version.is_none() {
        if let Some(ref b) = bin_opt {
            proc.version = probe_kernel_version(&engine, b);
        }
    }
    let warnings = if proc.last_warnings.is_empty() {
        stored_warnings
    } else {
        proc.last_warnings.clone()
    };

    CoreStatus {
        instance_id: instance_id.to_string(),
        engine,
        running,
        pid: proc.pid,
        started_at: proc.started_at,
        version: proc.version.clone(),
        binary_path: bin_str,
        binary_exists: bin_exists,
        has_rollback: rollback,
        last_error: proc.last_error.clone(),
        last_warnings: warnings,
        controller_port,
        mixed_port,
    }
}

pub async fn stop_instance(state: &AppState, instance_id: &str) -> Result<()> {
    crate::telemetry::stop_instance_collectors(state, instance_id).await;
    let mut map = state.instances.lock().await;
    if let Some(proc) = map.get_mut(instance_id) {
        if let Some(mut child) = proc.child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        proc.pid = None;
        proc.started_at = None;
    }
    Ok(())
}

pub async fn stop_all_instances(state: &AppState) {
    let ids: Vec<String> = state.instances.lock().await.keys().cloned().collect();
    for id in ids {
        let _ = stop_instance(state, &id).await;
    }
}

fn tail_log_lines(path: &Path, count: usize) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    let start = bytes.len().saturating_sub(64 * 1024);
    let text = String::from_utf8_lossy(&bytes[start..]);
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(count);
    lines[skip..].join("\n")
}

pub async fn start_instance_process(state: &AppState, instance_id: &str) -> Result<CoreStatus> {
    let (inst, bin_opt) = get_instance_config(state, instance_id).await?;
    let bin = bin_opt.ok_or_else(|| {
        anyhow!(
            "未找到可用的 {:?} 内核，请先在「内核库」中下载或上传",
            inst.engine
        )
    })?;
    if !bin.exists() {
        return Err(anyhow!("内核文件不存在: {:?}", bin));
    }

    let home = state.paths.instance_home(instance_id);
    fs::create_dir_all(&home)?;
    if inst.engine == EngineType::Mihomo {
        copy_geo_assets_if_missing(&home);
        copy_geo_assets_from_default(&state.paths.mihomo_home(), &home);
    }

    let cfg = state.paths.instance_config_path(instance_id, &inst.engine);
    if !cfg.exists() {
        return Err(anyhow!("实例配置文件尚未生成: {:?}", cfg));
    }

    // Stop previous child for this instance (without racing)
    {
        let mut map = state.instances.lock().await;
        if let Some(proc) = map.get_mut(instance_id) {
            if let Some(mut child) = proc.child.take() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
            proc.pid = None;
        }
    }

    let log_name = match inst.engine {
        EngineType::Mihomo => "mihomo-process.log",
        EngineType::SingBox => "singbox-process.log",
    };
    let log_file = home.join(log_name);
    let stdout_f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)?;
    let stderr_f = stdout_f.try_clone()?;

    let mut cmd = Command::new(&bin);
    match inst.engine {
        EngineType::Mihomo => {
            cmd.arg("-d").arg(&home).arg("-f").arg(&cfg);
        }
        EngineType::SingBox => {
            cmd.arg("run").arg("-c").arg(&cfg).current_dir(&home);
        }
    }
    let child = cmd
        .stdout(Stdio::from(stdout_f))
        .stderr(Stdio::from(stderr_f))
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("failed to spawn {:?}", bin))?;

    let pid = child.id();
    let version = probe_kernel_version(&inst.engine, &bin);
    {
        let mut map = state.instances.lock().await;
        let proc = map
            .entry(instance_id.to_string())
            .or_insert_with(InstanceProcess::default);
        proc.child = Some(child);
        proc.pid = pid;
        proc.started_at = Some(now_ts());
        proc.version = version;
        proc.engine = inst.engine.clone();
        proc.last_error = None;
    }

    // Readiness probe: poll /version every 150ms for up to 5 seconds (~33 attempts)
    let probe_url = format!("http://127.0.0.1:{}/version", inst.controller_port);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut ready = false;
    let mut attempts = 0u32;
    while std::time::Instant::now() < deadline && attempts < 34 {
        attempts += 1;
        let early_exit_err = {
            let mut map = state.instances.lock().await;
            if let Some(proc) = map.get_mut(instance_id) {
                if let Some(child) = proc.child.as_mut() {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            let tail = tail_log_lines(&log_file, 8);
                            let msg = if tail.trim().is_empty() {
                                format!("{:?} exited early with {}", inst.engine, status)
                            } else {
                                format!(
                                    "{:?} exited early with {}:\n{}",
                                    inst.engine, status, tail
                                )
                            };
                            proc.last_error = Some(msg.clone());
                            proc.child = None;
                            proc.pid = None;
                            proc.started_at = None;
                            Some(msg)
                        }
                        Ok(None) => None,
                        Err(e) => {
                            let msg = format!("failed to poll {:?} process: {}", inst.engine, e);
                            proc.last_error = Some(msg.clone());
                            Some(msg)
                        }
                    }
                } else {
                    Some(format!("{:?} process handle missing", inst.engine))
                }
            } else {
                Some(format!("instance {} not tracked", instance_id))
            }
        };
        if let Some(err_msg) = early_exit_err {
            return Err(anyhow!("{}", err_msg));
        }

        let probe_res = state
            .http_client
            .get(&probe_url)
            .bearer_auth(&inst.controller_secret)
            .timeout(std::time::Duration::from_millis(400))
            .send()
            .await;
        if let Ok(resp) = probe_res {
            if resp.status().is_success() {
                ready = true;
                break;
            }
        }

        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    if !ready {
        tracing::warn!(
            "instance {} ({:?}) did not answer /version within 5s ({} attempts); proceeding while running",
            instance_id,
            inst.engine,
            attempts
        );
    }

    let st = instance_status(state, instance_id).await;
    if st.running {
        crate::telemetry::spawn_instance_collectors(state.clone(), instance_id.to_string()).await;
    }
    Ok(st)
}

pub async fn reload_or_restart_instance(
    state: &AppState,
    instance_id: &str,
    config_bytes: &[u8],
    warnings: Vec<String>,
) -> Result<()> {
    let (inst, bin_opt) = get_instance_config(state, instance_id).await?;
    let bin = bin_opt.ok_or_else(|| {
        anyhow!(
            "未找到可用的 {:?} 内核，请先在「内核库」中下载或上传",
            inst.engine
        )
    })?;
    let home = state.paths.instance_home(instance_id);
    fs::create_dir_all(&home)?;
    if inst.engine == EngineType::Mihomo {
        copy_geo_assets_if_missing(&home);
        copy_geo_assets_from_default(&state.paths.mihomo_home(), &home);
    }

    validate_instance_config(&inst.engine, &bin, &home, config_bytes).await?;

    let cfg_path = state.paths.instance_config_path(instance_id, &inst.engine);
    atomic_write(&cfg_path, config_bytes)?;

    {
        let mut store = state.store.write().await;
        if let Some(i) = store.instances.iter_mut().find(|i| i.id == instance_id) {
            i.last_warnings = warnings.clone();
        }
        let _ = state.paths.save_store(&store);
    }
    {
        let mut map = state.instances.lock().await;
        map.entry(instance_id.to_string())
            .or_default()
            .last_warnings = warnings;
    }

    let status = instance_status(state, instance_id).await;
    if status.running && inst.engine == EngineType::Mihomo {
        let url = format!("http://127.0.0.1:{}/configs?force=true", inst.controller_port);
        let res = state
            .http_client
            .put(&url)
            .bearer_auth(&inst.controller_secret)
            .json(&serde_json::json!({
                "path": cfg_path.to_string_lossy()
            }))
            .send()
            .await;
        match res {
            Ok(r) if r.status().is_success() => return Ok(()),
            Ok(r) => {
                tracing::warn!(
                    "instance {} hot reload returned {}, restarting",
                    instance_id,
                    r.status()
                );
            }
            Err(e) => {
                tracing::warn!(
                    "instance {} hot reload failed ({}), restarting",
                    instance_id,
                    e
                );
            }
        }
    }
    let st = start_instance_process(state, instance_id).await?;
    if !st.running {
        return Err(anyhow!(
            st.last_error
                .unwrap_or_else(|| "实例启动失败，请检查进程日志".to_string())
        ));
    }
    Ok(())
}

pub async fn start_core(state: &AppState) -> Result<CoreStatus> {
    start_instance_process(state, "default").await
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
            .user_agent("clash-verge-web/0.3")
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
                .header("User-Agent", "clash-verge-web/0.3")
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
        arr.iter()
            .find(|a| {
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
        .user_agent("clash-verge-web/0.3")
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
        return Err(anyhow!(
            "downloaded binary seems too small ({} bytes)",
            bin_bytes.len()
        ));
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
        let mut map = state.instances.lock().await;
        if let Some(proc) = map.get_mut("default") {
            proc.version = probe_version(&bin);
        }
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
        let mut map = state.instances.lock().await;
        if let Some(proc) = map.get_mut("default") {
            proc.version = probe_version(&bin);
        }
    }
    start_core(state).await
}
