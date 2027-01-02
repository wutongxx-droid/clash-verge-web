export type PageId =
  | "overview"
  | "proxies"
  | "groups"
  | "profiles"
  | "instances"
  | "connections"
  | "rules"
  | "logs"
  | "settings";

export type EngineType = "mihomo" | "sing-box";

export interface KernelEntry {
  id: string;
  name: string;
  engine: EngineType;
  version: string;
  source: string;
  size_bytes: number;
  created_at: number;
  used_by?: string[];
}

export interface KernelReleaseItem {
  tag: string;
  prerelease: boolean;
  published_at: string;
  asset_name: string;
  download_url: string;
  size: number;
}

export interface PortBinding {
  id: string;
  name: string;
  enabled: boolean;
  protocol: "mixed" | "http" | "socks" | string;
  port: number;
  target: string;
  mode: "strict" | "keep_direct" | string;
  username: string;
  password: string;
}

export interface CoreStatus {
  instance_id?: string;
  engine?: EngineType;
  running: boolean;
  pid: number | null;
  started_at: number | null;
  version: string | null;
  binary_path: string;
  binary_exists: boolean;
  has_rollback: boolean;
  last_error: string | null;
  last_warnings?: string[];
  controller_port: number;
  mixed_port: number;
}

export interface InstanceConfig {
  id: string;
  name: string;
  engine: EngineType;
  kernel_id: string | null;
  active_profile_id: string | null;
  controller_port: number;
  mixed_port: number;
  socks_port: number;
  socks_enabled: boolean;
  http_port: number;
  http_enabled: boolean;
  redir_port: number;
  redir_enabled: boolean;
  allow_lan: boolean;
  auto_start: boolean;
  port_bindings: PortBinding[];
  tun: TunSettings;
  proxy_auth_enabled?: boolean;
  proxy_auth_username?: string;
  proxy_auth_password?: string;
  lan_allowed_ips?: string[];
  lan_disallowed_ips?: string[];
  dns_split_cn?: boolean;
  fake_ip_enabled?: boolean;
  last_warnings: string[];
  // Enriched by /api/instances
  status?: CoreStatus;
  profile_name?: string | null;
  kernel_name?: string | null;
  start_error?: string | null;
}

export interface TunSettings {
  enable: boolean;
  stack: string;
  device: string;
  auto_route: boolean;
  strict_route: boolean;
  auto_detect_interface: boolean;
  dns_hijack: string[];
  mtu: number;
}

export interface DnsSettings {
  override_enabled: boolean;
  enable: boolean;
  ipv6: boolean;
  enhanced_mode: string;
  fake_ip_range: string;
  respect_rules: boolean;
  use_hosts: boolean;
  default_nameserver: string[];
  nameserver: string[];
  proxy_server_nameserver: string[];
  fake_ip_filter: string[];
}

export interface AppSettings {
  web_bind: string;
  web_port: number;
  controller_port: number;
  mixed_port: number;
  socks_port: number;
  socks_enabled: boolean;
  http_port: number;
  http_enabled: boolean;
  redir_port: number;
  redir_enabled: boolean;
  tproxy_port: number;
  tproxy_enabled: boolean;
  allow_lan: boolean;
  bind_address: string;
  mode: string;
  log_level: string;
  ipv6: boolean;
  unified_delay: boolean;
  tcp_concurrent: boolean;
  store_selected: boolean;
  geodata_mode: boolean;
  tun: TunSettings;
  dns: DnsSettings;
  theme: "light" | "dark" | "system";
  language: "zh" | "en";
  mihomo_bin: string;
  proxy_auth_enabled?: boolean;
  proxy_auth_username?: string;
  proxy_auth_password?: string;
  lan_allowed_ips?: string[];
  lan_disallowed_ips?: string[];
  auto_backup_enabled?: boolean;
  auto_backup_interval_hours?: number;
  auto_backup_keep?: number;
  mcp_enabled?: boolean;
}

export interface McpTokenRecord {
  id: string;
  name: string;
  token_prefix: string;
  enabled: boolean;
  created_at: number;
  last_used_at?: number | null;
}

export interface McpAuditRecord {
  id: number;
  ts: number;
  token_id: string;
  token_name: string;
  tool_name: string;
  instance_id: string;
  ok: boolean;
  duration_ms: number;
  error_msg: string;
}

export interface BackupEntry {
  name: string;
  size_bytes: number;
  created_at: number;
}

export interface TelemetryDbInfo {
  db_bytes: number;
  wal_bytes: number;
  shm_bytes: number;
  total_bytes: number;
}

export interface InstancePreviewResponse {
  instance_id: string;
  engine: EngineType;
  format: "yaml" | "json";
  content: string;
  node_count: number;
  warnings: string[];
}

export interface SubscriptionExtra {
  upload: number;
  download: number;
  total: number;
  expire: number;
}

export interface CollectionConfig {
  sources: string[];
  include_manual_nodes: boolean;
  add_prefix: boolean;
  filter_regex: string;
  exclude_regex: string;
  test_url: string;
  test_interval: number;
  test_tolerance: number;
  test_lazy: boolean;
  test_timeout?: number;
  test_max_failed_times?: number;
  test_expected_status?: string;
  test_interrupt_exist_connections?: boolean;
  test_idle_timeout?: number;
  default_match_group: string;
}

export interface CustomGroupConfig {
  id: string;
  name: string;
  enabled: boolean;
  group_type: "url-test" | "fallback" | "load-balance" | "select" | string;
  pattern: string;
  exclude: string;
  is_regex: boolean;
  url: string;
  interval: number;
  tolerance: number;
  lazy: boolean;
  timeout?: number;
  max_failed_times?: number;
  expected_status?: string;
  interrupt_exist_connections?: boolean;
  idle_timeout?: number;
  inject_into_select: boolean;
  include_all?: boolean;
  source_ids?: string[];
  protocols?: string[];
  include_groups?: string[];
  manual_nodes?: string[];
  member_order?: string[];
  strategy?: string;
  hidden?: boolean;
  inject_targets?: string[];
  is_default_match?: boolean;
  scope_instance_ids?: string[];
  scope_profile_ids?: string[];
  sort_order?: number;
}

export interface NodeCandidate {
  name: string;
  protocol: string;
  source_id: string;
  source_name: string;
}

export interface GroupCandidatesResponse {
  nodes: NodeCandidate[];
  sources: { id: string; name: string }[];
  existing_groups: string[];
  instances: { id: string; name: string; engine: string }[];
  profiles: { id: string; name: string; type: string }[];
  groups_takeover: boolean;
}

export interface CustomGroupItem {
  group: CustomGroupConfig;
  match_count: number;
  matched_nodes: string[];
  included_groups_count?: number;
  manual_nodes_count?: number;
  dynamic_nodes_count?: number;
  skipped_empty: boolean;
  match_error: string | null;
}

export interface CustomGroupPreset {
  preset: CustomGroupConfig;
  match_count: number;
}

export interface CustomGroupPreview {
  match_count: number;
  matched_nodes: string[];
  included_groups?: string[];
  manual_nodes?: string[];
  dynamic_nodes?: string[];
  skipped_empty: boolean;
  total_nodes: number;
}

export interface ProfileMeta {
  id: string;
  name: string;
  type: "remote" | "local" | "collection";
  url?: string | null;
  home?: string | null;
  desc: string;
  user_agent: string;
  update_interval_minutes: number;
  allow_auto_update: boolean;
  self_proxy: boolean;
  custom_proxy?: string | null;
  updated_at?: number | null;
  last_error?: string | null;
  node_count: number;
  extra?: SubscriptionExtra | null;
  selected: Record<string, string>;
  collection?: CollectionConfig | null;
  enable_global_enhancements: boolean;
}

export interface EnhancementSet {
  merge: string;
  script: string;
  rules: string;
  proxies: string;
  groups: string;
}

export interface ManualNode {
  id: string;
  name: string;
  enabled: boolean;
  protocol: string;
  server: string;
  port: number;
  raw_yaml: string;
}

export interface SessionInfo {
  id: string;
  created_at: number;
  expires_at: number;
  last_seen_at: number;
  user_agent: string;
  remote_ip: string;
  current: boolean;
}

export interface ClashProxy {
  name: string;
  type: string;
  all?: string[];
  now?: string;
  history?: { time: string; delay: number }[];
  udp?: boolean;
}

export interface ClashProvider {
  name: string;
  type: string;
  vehicleType: string;
  updatedAt?: string;
  proxies?: ClashProxy[];
  subscriptionInfo?: {
    Upload?: number;
    Download?: number;
    Total?: number;
    Expire?: number;
  };
}

export interface ClashConnection {
  id: string;
  metadata: {
    network: string;
    type: string;
    sourceIP: string;
    destinationIP: string;
    sourcePort: string;
    destinationPort: string;
    host: string;
    process?: string;
    processPath?: string;
  };
  upload: number;
  download: number;
  start: string;
  chains: string[];
  rule: string;
  rulePayload: string;
}

export interface ClashRule {
  type: string;
  payload: string;
  proxy: string;
}

export interface ClashRuleProvider {
  name: string;
  behavior: string;
  vehicleType: string;
  ruleCount: number;
  updatedAt?: string;
}

export interface RuleProviderItem {
  id: string;
  name: string;
  enabled: boolean;
  behavior: "domain" | "ipcidr" | "classical" | string;
  format: "mrs" | "yaml" | "text" | string;
  url: string;
  interval: number;
  desc: string;
}

export interface AnnotatedRule {
  index: number;
  rule: string;
  rule_type: string;
  payload: string;
  proxy: string;
  no_resolve: boolean;
  source:
    | "global_prepend"
    | "profile_prepend"
    | "base"
    | "profile_append"
    | "global_append"
    | "match"
    | string;
}

export interface RulesDetailResponse {
  profile_id: string;
  profile_name: string;
  profile_type: "remote" | "local" | "collection";
  match_group: string | null;
  proxy_groups: string[];
  rules: AnnotatedRule[];
  rule_providers: RuleProviderItem[];
}

export interface RuleTestResult {
  matched: boolean;
  rule: AnnotatedRule | null;
  final_proxy: string | null;
  confidence: "exact" | "best_effort" | "none" | string;
  notes: string[];
}

export interface TrafficPoint {
  ts: number;
  up: number;
  down: number;
}

export interface TrafficWindowResponse {
  window: string;
  points: TrafficPoint[];
  peak_up: number;
  peak_down: number;
  avg_up: number;
  avg_down: number;
  ws_connected: boolean;
}

export interface DailyTraffic {
  date: string;
  up: number;
  down: number;
}

export interface RankItem {
  name: string;
  up: number;
  down: number;
  total: number;
  count: number;
}

export interface TelemetrySummary {
  current_up: number;
  current_down: number;
  today: DailyTraffic;
  upload_total: number;
  download_total: number;
  memory_inuse: number;
  conn_count: number;
  ws_connected: boolean;
  daily: DailyTraffic[];
  top_hosts: RankItem[];
  top_nodes: RankItem[];
  top_rules: RankItem[];
}

export interface LogRecord {
  id: number;
  ts: number;
  level: string;
  payload: string;
}

export interface LogsHistoryResponse {
  source: string;
  counts: {
    debug: number;
    info: number;
    warning: number;
    error: number;
    total: number;
  };
  logs: LogRecord[];
}
