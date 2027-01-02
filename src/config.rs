use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    fs::write(&tmp, content).with_context(|| format!("write temp file {:?}", tmp))?;
    fs::rename(&tmp, path).with_context(|| format!("rename {:?} -> {:?}", tmp, path))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TunSettings {
    pub enable: bool,
    pub stack: String,
    pub device: String,
    pub auto_route: bool,
    pub strict_route: bool,
    pub auto_detect_interface: bool,
    pub dns_hijack: Vec<String>,
    pub mtu: u32,
}

impl Default for TunSettings {
    fn default() -> Self {
        Self {
            enable: false,
            stack: "mixed".to_string(),
            device: "MetaWeb".to_string(),
            auto_route: true,
            strict_route: false,
            auto_detect_interface: true,
            dns_hijack: vec!["any:53".to_string()],
            mtu: 1500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DnsSettings {
    pub override_enabled: bool,
    pub enable: bool,
    pub ipv6: bool,
    pub enhanced_mode: String,
    pub fake_ip_range: String,
    pub respect_rules: bool,
    pub use_hosts: bool,
    pub default_nameserver: Vec<String>,
    pub nameserver: Vec<String>,
    pub proxy_server_nameserver: Vec<String>,
    pub fake_ip_filter: Vec<String>,
}

impl Default for DnsSettings {
    fn default() -> Self {
        Self {
            override_enabled: true,
            enable: true,
            ipv6: false,
            enhanced_mode: "fake-ip".to_string(),
            fake_ip_range: "198.18.0.1/16".to_string(),
            respect_rules: false,
            use_hosts: false,
            default_nameserver: vec![
                "223.5.5.5".to_string(),
                "119.29.29.29".to_string(),
                "8.8.8.8".to_string(),
            ],
            nameserver: vec![
                "https://doh.pub/dns-query".to_string(),
                "https://dns.alidns.com/dns-query".to_string(),
            ],
            proxy_server_nameserver: vec![
                "https://doh.pub/dns-query".to_string(),
                "https://dns.alidns.com/dns-query".to_string(),
            ],
            fake_ip_filter: vec![
                "*.lan".to_string(),
                "*.local".to_string(),
                "*.arpa".to_string(),
                "time.*.com".to_string(),
                "ntp.*.com".to_string(),
                "+.market.xiaomi.com".to_string(),
                "localhost.ptlogin2.qq.com".to_string(),
                "*.msftncsi.com".to_string(),
                "www.msftconnecttest.com".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub web_bind: String,
    pub web_port: u16,
    pub controller_port: u16,
    pub controller_secret: String,
    pub mixed_port: u16,
    pub socks_port: u16,
    pub socks_enabled: bool,
    pub http_port: u16,
    pub http_enabled: bool,
    pub redir_port: u16,
    pub redir_enabled: bool,
    pub tproxy_port: u16,
    pub tproxy_enabled: bool,
    pub allow_lan: bool,
    pub bind_address: String,
    pub mode: String,
    pub log_level: String,
    pub ipv6: bool,
    pub unified_delay: bool,
    pub tcp_concurrent: bool,
    pub store_selected: bool,
    pub geodata_mode: bool,
    pub tun: TunSettings,
    pub dns: DnsSettings,
    pub theme: String,
    pub language: String,
    pub mihomo_bin: String,
    pub proxy_auth_enabled: bool,
    pub proxy_auth_username: String,
    pub proxy_auth_password: String,
    pub lan_allowed_ips: Vec<String>,
    pub lan_disallowed_ips: Vec<String>,
    pub auto_backup_enabled: bool,
    pub auto_backup_interval_hours: u64,
    pub auto_backup_keep: usize,
    pub mcp_enabled: bool,
    pub groups_takeover: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        Self {
            web_bind: "0.0.0.0".to_string(),
            web_port: 18088,
            controller_port: 19097,
            controller_secret: secret,
            mixed_port: 17890,
            socks_port: 17898,
            socks_enabled: false,
            http_port: 17899,
            http_enabled: false,
            redir_port: 17895,
            redir_enabled: false,
            tproxy_port: 17896,
            tproxy_enabled: false,
            allow_lan: true,
            bind_address: "*".to_string(),
            mode: "rule".to_string(),
            log_level: "info".to_string(),
            ipv6: true,
            unified_delay: true,
            tcp_concurrent: true,
            store_selected: true,
            geodata_mode: true,
            tun: TunSettings::default(),
            dns: DnsSettings::default(),
            theme: "system".to_string(),
            language: "zh".to_string(),
            mihomo_bin: "/opt/clash-verge-web/bin/mihomo".to_string(),
            proxy_auth_enabled: false,
            proxy_auth_username: String::new(),
            proxy_auth_password: String::new(),
            lan_allowed_ips: Vec::new(),
            lan_disallowed_ips: Vec::new(),
            auto_backup_enabled: false,
            auto_backup_interval_hours: 24,
            auto_backup_keep: 7,
            mcp_enabled: false,
            groups_takeover: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SubscriptionExtra {
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EnhancementSet {
    pub merge: String,
    pub script: String,
    pub rules: String,
    pub proxies: String,
    pub groups: String,
}

impl EnhancementSet {
    pub fn with_defaults() -> Self {
        Self {
            merge: "# YAML Merge overlay\n".to_string(),
            script: "// Define main function (script entry)\n\nfunction main(config, profileName) {\n  return config;\n}\n".to_string(),
            rules: "# Rules enhancement (prepend / append / delete)\nprepend: []\nappend: []\ndelete: []\n".to_string(),
            proxies: "# Proxies enhancement (prepend / append / delete)\nprepend: []\nappend: []\ndelete: []\n".to_string(),
            groups: "# Groups enhancement (prepend / append / delete)\nprepend: []\nappend: []\ndelete: []\n".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProfileType {
    Remote,
    Local,
    Collection,
}

impl Default for ProfileType {
    fn default() -> Self {
        ProfileType::Remote
    }
}

#[derive(Debug, Clone, Default)]
pub struct GroupTuning {
    pub interrupt_exist_connections: bool,
    pub idle_timeout: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CollectionConfig {
    pub sources: Vec<String>,
    pub include_manual_nodes: bool,
    pub add_prefix: bool,
    pub filter_regex: String,
    pub exclude_regex: String,
    pub test_url: String,
    pub test_interval: u64,
    pub test_tolerance: u64,
    pub test_lazy: bool,
    pub test_timeout: u64,
    pub test_max_failed_times: u32,
    pub test_expected_status: String,
    pub test_interrupt_exist_connections: bool,
    pub test_idle_timeout: u64,
    pub default_match_group: String,
}

impl Default for CollectionConfig {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            include_manual_nodes: true,
            add_prefix: true,
            filter_regex: String::new(),
            exclude_regex: "(?i)(剩余流量|套餐到期|官网|失联|防丢|过期|到期|流量|重置|地址|群组|通知|客服)".to_string(),
            test_url: "https://www.gstatic.com/generate_204".to_string(),
            test_interval: 120,
            test_tolerance: 30,
            test_lazy: true,
            test_timeout: 3000,
            test_max_failed_times: 2,
            test_expected_status: "204".to_string(),
            test_interrupt_exist_connections: false,
            test_idle_timeout: 0,
            default_match_group: "手动选择".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileMeta {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub profile_type: ProfileType,
    pub url: Option<String>,
    pub home: Option<String>,
    pub desc: String,
    pub user_agent: String,
    pub update_interval_minutes: u64,
    pub allow_auto_update: bool,
    pub self_proxy: bool,
    pub custom_proxy: Option<String>,
    pub updated_at: Option<i64>,
    pub last_error: Option<String>,
    pub node_count: usize,
    pub extra: Option<SubscriptionExtra>,
    pub selected: HashMap<String, String>,
    pub collection: Option<CollectionConfig>,
    pub enable_global_enhancements: bool,
}

impl Default for ProfileMeta {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: "Untitled".to_string(),
            profile_type: ProfileType::Remote,
            url: None,
            home: None,
            desc: String::new(),
            user_agent: "clash-verge/v2.6.0".to_string(),
            update_interval_minutes: 1440,
            allow_auto_update: true,
            self_proxy: false,
            custom_proxy: None,
            updated_at: None,
            last_error: None,
            node_count: 0,
            extra: None,
            selected: HashMap::new(),
            collection: None,
            enable_global_enhancements: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ManualNode {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub protocol: String,
    pub server: String,
    pub port: u16,
    pub raw_yaml: String,
}

impl Default for ManualNode {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            enabled: true,
            protocol: String::new(),
            server: String::new(),
            port: 0,
            raw_yaml: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleProviderItem {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub behavior: String, // domain | ipcidr | classical
    pub format: String,   // mrs | yaml | text
    pub url: String,
    pub interval: u64,
    pub desc: String,
}

impl Default for RuleProviderItem {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            enabled: true,
            behavior: "domain".to_string(),
            format: "mrs".to_string(),
            url: String::new(),
            interval: 86400,
            desc: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomGroupConfig {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub group_type: String, // url-test | fallback | load-balance | select
    pub pattern: String,
    pub exclude: String,
    pub is_regex: bool,
    pub url: String,
    pub interval: u64,
    pub tolerance: u64,
    pub lazy: bool,
    pub timeout: u64,
    pub max_failed_times: u32,
    pub expected_status: String,
    pub interrupt_exist_connections: bool,
    pub idle_timeout: u64,
    pub inject_into_select: bool,
    // v0.6.0 extended composition & scoping fields
    pub include_all: bool,
    pub source_ids: Vec<String>,
    pub protocols: Vec<String>,
    pub include_groups: Vec<String>,
    pub manual_nodes: Vec<String>,
    pub member_order: Vec<String>,
    pub strategy: String, // "" | round-robin | consistent-hashing | sticky-sessions
    pub hidden: bool,
    pub inject_targets: Vec<String>,
    pub is_default_match: bool,
    pub scope_instance_ids: Vec<String>,
    pub scope_profile_ids: Vec<String>,
    pub sort_order: i32,
}

impl Default for CustomGroupConfig {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            enabled: true,
            group_type: "url-test".to_string(),
            pattern: String::new(),
            exclude: String::new(),
            is_regex: false,
            url: "https://www.gstatic.com/generate_204".to_string(),
            interval: 120,
            tolerance: 30,
            lazy: true,
            timeout: 3000,
            max_failed_times: 2,
            expected_status: "204".to_string(),
            interrupt_exist_connections: false,
            idle_timeout: 0,
            inject_into_select: true,
            include_all: false,
            source_ids: Vec::new(),
            protocols: Vec::new(),
            include_groups: Vec::new(),
            manual_nodes: Vec::new(),
            member_order: Vec::new(),
            strategy: String::new(),
            hidden: false,
            inject_targets: Vec::new(),
            is_default_match: false,
            scope_instance_ids: Vec::new(),
            scope_profile_ids: Vec::new(),
            sort_order: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum EngineType {
    Mihomo,
    SingBox,
}

impl Default for EngineType {
    fn default() -> Self {
        EngineType::Mihomo
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KernelEntry {
    pub id: String,
    pub name: String,
    pub engine: EngineType,
    pub version: String,
    pub source: String, // bootstrap | github | upload
    pub path: String,
    pub size_bytes: u64,
    pub created_at: i64,
}

impl Default for KernelEntry {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            engine: EngineType::Mihomo,
            version: String::new(),
            source: "bootstrap".to_string(),
            path: String::new(),
            size_bytes: 0,
            created_at: now_ts(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PortBinding {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub protocol: String, // mixed | http | socks
    pub port: u16,
    pub target: String,   // proxy group name or single node name
    pub mode: String,     // strict | keep_direct
    pub username: String,
    pub password: String,
}

impl Default for PortBinding {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            enabled: true,
            protocol: "mixed".to_string(),
            port: 0,
            target: String::new(),
            mode: "keep_direct".to_string(),
            username: String::new(),
            password: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct InstanceConfig {
    pub id: String,
    pub name: String,
    pub engine: EngineType,
    pub kernel_id: Option<String>,
    pub active_profile_id: Option<String>,
    pub controller_port: u16,
    pub controller_secret: String,
    pub mixed_port: u16,
    pub socks_port: u16,
    pub socks_enabled: bool,
    pub http_port: u16,
    pub http_enabled: bool,
    pub redir_port: u16,
    pub redir_enabled: bool,
    pub allow_lan: bool,
    pub auto_start: bool,
    pub port_bindings: Vec<PortBinding>,
    pub tun: TunSettings,
    pub proxy_auth_enabled: bool,
    pub proxy_auth_username: String,
    pub proxy_auth_password: String,
    pub lan_allowed_ips: Vec<String>,
    pub lan_disallowed_ips: Vec<String>,
    pub dns_split_cn: bool,
    pub fake_ip_enabled: bool,
    pub last_warnings: Vec<String>,
}

impl Default for InstanceConfig {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: "New Instance".to_string(),
            engine: EngineType::Mihomo,
            kernel_id: None,
            active_profile_id: None,
            controller_port: 19098,
            controller_secret: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
            mixed_port: 17900,
            socks_port: 0,
            socks_enabled: false,
            http_port: 0,
            http_enabled: false,
            redir_port: 0,
            redir_enabled: false,
            allow_lan: true,
            auto_start: true,
            port_bindings: Vec::new(),
            tun: TunSettings::default(),
            proxy_auth_enabled: false,
            proxy_auth_username: String::new(),
            proxy_auth_password: String::new(),
            lan_allowed_ips: Vec::new(),
            lan_disallowed_ips: Vec::new(),
            dns_split_cn: true,
            fake_ip_enabled: false,
            last_warnings: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpTokenRecord {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub token_hash: String,
    pub enabled: bool,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

impl Default for McpTokenRecord {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            token_prefix: String::new(),
            token_hash: String::new(),
            enabled: true,
            created_at: now_ts(),
            last_used_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreData {
    pub settings: AppSettings,
    pub active_profile_id: Option<String>,
    pub profiles: Vec<ProfileMeta>,
    pub manual_nodes: Vec<ManualNode>,
    pub rule_providers: Vec<RuleProviderItem>,
    pub custom_groups: Vec<CustomGroupConfig>,
    pub kernels: Vec<KernelEntry>,
    pub instances: Vec<InstanceConfig>,
    pub mcp_tokens: Vec<McpTokenRecord>,
    pub global_enhancements: EnhancementSet,
}

impl Default for StoreData {
    fn default() -> Self {
        Self {
            settings: AppSettings::default(),
            active_profile_id: None,
            profiles: Vec::new(),
            manual_nodes: Vec::new(),
            rule_providers: Vec::new(),
            custom_groups: Vec::new(),
            kernels: Vec::new(),
            instances: Vec::new(),
            mcp_tokens: Vec::new(),
            global_enhancements: EnhancementSet::with_defaults(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub token_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub last_seen_at: i64,
    pub user_agent: String,
    pub remote_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStore {
    pub username: String,
    pub password_hash: String,
    pub sessions: Vec<SessionRecord>,
}

pub struct DataPaths {
    pub root: PathBuf,
}

impl DataPaths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        fs::create_dir_all(self.profiles_dir())?;
        fs::create_dir_all(self.enhancements_dir())?;
        fs::create_dir_all(self.mihomo_home())?;
        Ok(())
    }

    pub fn store_file(&self) -> PathBuf {
        self.root.join("store.json")
    }

    pub fn auth_file(&self) -> PathBuf {
        self.root.join("auth.json")
    }

    pub fn init_creds_file(&self) -> PathBuf {
        self.root.join("initial_credentials.txt")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    pub fn profile_yaml(&self, id: &str) -> PathBuf {
        self.profiles_dir().join(format!("{}.yaml", id))
    }

    pub fn enhancements_dir(&self) -> PathBuf {
        self.root.join("enhancements")
    }

    pub fn profile_enhancement_file(&self, id: &str, kind: &str) -> PathBuf {
        let ext = if kind == "script" { "js" } else { "yaml" };
        self.enhancements_dir().join(format!("{}.{}.{}", id, kind, ext))
    }

    pub fn mihomo_home(&self) -> PathBuf {
        self.root.join("mihomo")
    }

    pub fn kernels_dir(&self) -> PathBuf {
        self.root.parent().unwrap_or(&self.root).join("kernels")
    }

    pub fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn instance_home(&self, instance_id: &str) -> PathBuf {
        if instance_id == "default" {
            self.mihomo_home()
        } else {
            self.instances_dir().join(instance_id)
        }
    }

    pub fn instance_config_path(&self, instance_id: &str, engine: &EngineType) -> PathBuf {
        let fname = match engine {
            EngineType::Mihomo => "config.yaml",
            EngineType::SingBox => "config.json",
        };
        self.instance_home(instance_id).join(fname)
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    pub fn load_store(&self) -> Result<StoreData> {
        let p = self.store_file();
        if !p.exists() {
            let data = StoreData::default();
            self.save_store(&data)?;
            return Ok(data);
        }
        let raw = fs::read_to_string(&p).with_context(|| format!("read {:?}", p))?;
        let mut data: StoreData =
            serde_json::from_str(&raw).with_context(|| format!("parse {:?}", p))?;
        if data.settings.controller_secret.is_empty() {
            data.settings.controller_secret =
                format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
            self.save_store(&data)?;
        }
        Ok(data)
    }

    pub fn save_store(&self, data: &StoreData) -> Result<()> {
        let json = serde_json::to_vec_pretty(data)?;
        atomic_write(&self.store_file(), &json)
    }

    pub fn save_auth(&self, auth: &AuthStore) -> Result<()> {
        let json = serde_json::to_vec_pretty(auth)?;
        atomic_write(&self.auth_file(), &json)
    }

    pub fn read_profile_yaml(&self, id: &str) -> String {
        fs::read_to_string(self.profile_yaml(id)).unwrap_or_default()
    }

    pub fn write_profile_yaml(&self, id: &str, content: &str) -> Result<()> {
        atomic_write(&self.profile_yaml(id), content.as_bytes())
    }

    pub fn delete_profile_files(&self, id: &str) {
        let _ = fs::remove_file(self.profile_yaml(id));
        for kind in ["merge", "script", "rules", "proxies", "groups"] {
            let _ = fs::remove_file(self.profile_enhancement_file(id, kind));
        }
    }

    pub fn read_enhancement_set(&self, id: &str) -> EnhancementSet {
        let defaults = EnhancementSet::with_defaults();
        let read = |kind: &str, fallback: String| {
            fs::read_to_string(self.profile_enhancement_file(id, kind)).unwrap_or(fallback)
        };
        EnhancementSet {
            merge: read("merge", defaults.merge),
            script: read("script", defaults.script),
            rules: read("rules", defaults.rules),
            proxies: read("proxies", defaults.proxies),
            groups: read("groups", defaults.groups),
        }
    }

    pub fn write_enhancement_kind(&self, id: &str, kind: &str, content: &str) -> Result<()> {
        atomic_write(&self.profile_enhancement_file(id, kind), content.as_bytes())
    }

    pub fn write_enhancement_set(&self, id: &str, set: &EnhancementSet) -> Result<()> {
        self.write_enhancement_kind(id, "merge", &set.merge)?;
        self.write_enhancement_kind(id, "script", &set.script)?;
        self.write_enhancement_kind(id, "rules", &set.rules)?;
        self.write_enhancement_kind(id, "proxies", &set.proxies)?;
        self.write_enhancement_kind(id, "groups", &set.groups)?;
        Ok(())
    }
}

pub fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn validate_cidr(raw: &str) -> Result<()> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(anyhow::anyhow!("CIDR 不能为空"));
    }
    let Some((ip_str, prefix_str)) = s.split_once('/') else {
        return Err(anyhow::anyhow!("CIDR 格式无效（缺少 /前缀）: {}", s));
    };
    let ip: std::net::IpAddr = ip_str
        .parse()
        .map_err(|_| anyhow::anyhow!("IP 地址无效: {}", s))?;
    let prefix: u8 = prefix_str
        .parse()
        .map_err(|_| anyhow::anyhow!("CIDR 前缀无效: {}", s))?;
    let max_bits = match ip {
        std::net::IpAddr::V4(_) => 32,
        std::net::IpAddr::V6(_) => 128,
    };
    if prefix > max_bits {
        return Err(anyhow::anyhow!("CIDR 前缀超出范围 (0-{}): {}", max_bits, s));
    }
    Ok(())
}

pub fn local_proxy_url(settings: &AppSettings) -> Option<String> {
    if settings.mixed_port == 0 {
        return None;
    }
    if settings.proxy_auth_enabled {
        let user = settings.proxy_auth_username.trim();
        let pass = &settings.proxy_auth_password;
        if !user.is_empty() && !pass.is_empty() {
            return Some(format!(
                "http://{}:{}@127.0.0.1:{}",
                urlencoding::encode(user),
                urlencoding::encode(pass),
                settings.mixed_port
            ));
        }
    }
    Some(format!("http://127.0.0.1:{}", settings.mixed_port))
}

pub fn build_local_reqwest_proxy(settings: &AppSettings) -> Option<reqwest::Proxy> {
    if settings.mixed_port == 0 {
        return None;
    }
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{}", settings.mixed_port)).ok()?;
    if settings.proxy_auth_enabled {
        let user = settings.proxy_auth_username.trim();
        let pass = &settings.proxy_auth_password;
        if !user.is_empty() && !pass.is_empty() {
            return Some(proxy.basic_auth(user, pass));
        }
    }
    Some(proxy)
}

pub fn validate_cidr_list(items: &[String]) -> Result<()> {
    for raw in items {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        validate_cidr(s)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_cidr_list() {
        assert!(validate_cidr_list(&[
            "127.0.0.0/8".to_string(),
            "192.168.0.0/16".to_string(),
            "fe80::/10".to_string(),
        ])
        .is_ok());
        assert!(validate_cidr_list(&["192.168.1.1".to_string()]).is_err());
        assert!(validate_cidr_list(&["192.168.0.0/33".to_string()]).is_err());
        assert!(validate_cidr_list(&["not-an-ip/24".to_string()]).is_err());
    }

    #[test]
    fn test_local_proxy_url_with_and_without_auth() {
        let mut s = AppSettings::default();
        s.mixed_port = 17890;
        s.proxy_auth_enabled = false;
        assert_eq!(
            local_proxy_url(&s).as_deref(),
            Some("http://127.0.0.1:17890")
        );
        assert!(build_local_reqwest_proxy(&s).is_some());

        s.proxy_auth_enabled = true;
        s.proxy_auth_username = "alice".to_string();
        s.proxy_auth_password = "p@ss:word/1".to_string();
        assert_eq!(
            local_proxy_url(&s).as_deref(),
            Some("http://alice:p%40ss%3Aword%2F1@127.0.0.1:17890")
        );
        assert!(build_local_reqwest_proxy(&s).is_some());

        s.mixed_port = 0;
        assert!(local_proxy_url(&s).is_none());
        assert!(build_local_reqwest_proxy(&s).is_none());
    }
}
