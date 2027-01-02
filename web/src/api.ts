import type {
  AppSettings,
  BackupEntry,
  CoreStatus,
  CustomGroupConfig,
  GroupCandidatesResponse,
  CustomGroupItem,
  CustomGroupPreset,
  CustomGroupPreview,
  EngineType,
  EnhancementSet,
  InstanceConfig,
  InstancePreviewResponse,
  KernelEntry,
  KernelReleaseItem,
  LogsHistoryResponse,
  ManualNode,
  McpAuditRecord,
  McpTokenRecord,
  ProfileMeta,
  RuleProviderItem,
  RulesDetailResponse,
  RuleTestResult,
  SessionInfo,
  TelemetryDbInfo,
  TelemetrySummary,
  TrafficWindowResponse,
} from "./types";

function withInst(url: string, instanceId?: string): string {
  const iid = instanceId || "default";
  if (iid === "default") return url;
  return `${url}${url.includes("?") ? "&" : "?"}instance=${encodeURIComponent(iid)}`;
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    credentials: "same-origin",
    ...init,
    headers: {
      ...(init?.body && !(init.body instanceof FormData)
        ? { "Content-Type": "application/json" }
        : {}),
      ...(init?.headers || {}),
    },
  });
  if (res.status === 401 && !url.includes("/api/auth/")) {
    window.dispatchEvent(new CustomEvent("cvw:unauthorized"));
  }
  const text = await res.text();
  let json: any = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = null;
  }
  if (!res.ok) {
    throw new Error(json?.error || text || `HTTP ${res.status}`);
  }
  return json as T;
}

export const api = {
  // Auth
  authStatus: () =>
    req<{ authenticated: boolean; username: string | null }>("/api/auth/status"),
  login: (username: string, password: string) =>
    req<{ ok: boolean; username: string }>("/api/auth/login", {
      method: "POST",
      body: JSON.stringify({ username, password }),
    }),
  logout: () => req<{ ok: boolean }>("/api/auth/logout", { method: "POST" }),
  changePassword: (payload: {
    current_password: string;
    new_username?: string;
    new_password: string;
  }) =>
    req<{ ok: boolean; username: string }>("/api/auth/password", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  listSessions: () =>
    req<{ username: string; sessions: SessionInfo[] }>("/api/auth/sessions"),
  revokeSession: (id: string) =>
    req<{ ok: boolean }>(`/api/auth/sessions/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  // Core (instance-aware)
  coreStatus: (instanceId?: string) =>
    req<CoreStatus>(withInst("/api/core/status", instanceId)),
  coreStart: (instanceId?: string) =>
    req<CoreStatus>(withInst("/api/core/start", instanceId), { method: "POST" }),
  coreStop: (instanceId?: string) =>
    req<CoreStatus>(withInst("/api/core/stop", instanceId), { method: "POST" }),
  coreRestart: (instanceId?: string) =>
    req<CoreStatus>(withInst("/api/core/restart", instanceId), {
      method: "POST",
    }),
  coreCheckUpdate: () =>
    req<{
      latest_tag: string;
      published_at?: string;
      asset_name?: string;
      download_url?: string;
      html_url?: string;
    }>("/api/core/check-update"),
  coreUpdate: (download_url: string) =>
    req<CoreStatus>("/api/core/update", {
      method: "POST",
      body: JSON.stringify({ download_url }),
    }),
  coreRollback: () => req<CoreStatus>("/api/core/rollback", { method: "POST" }),

  // Kernel Library
  listKernels: () => req<KernelEntry[]>("/api/kernels"),
  listKernelReleases: (engine: EngineType) =>
    req<{ engine: EngineType; releases: KernelReleaseItem[] }>(
      `/api/kernels/releases?engine=${encodeURIComponent(engine)}`
    ),
  downloadKernel: (payload: {
    engine: EngineType;
    name?: string;
    download_url: string;
  }) =>
    req<KernelEntry>("/api/kernels/download", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  uploadKernel: (file: File, engine?: EngineType | "", name?: string) => {
    const fd = new FormData();
    if (engine) fd.append("engine", engine);
    if (name) fd.append("name", name);
    fd.append("file", file);
    return req<KernelEntry>("/api/kernels/upload", {
      method: "POST",
      body: fd,
    });
  },
  deleteKernel: (id: string) =>
    req<{ ok: boolean }>(`/api/kernels/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  // Multi-Instance Runtime & Port Bindings
  listInstances: () => req<InstanceConfig[]>("/api/instances"),
  checkInstancePorts: (candidate: Partial<InstanceConfig>) =>
    req<{ ok: boolean; conflicts: string[] }>("/api/instances/check-ports", {
      method: "POST",
      body: JSON.stringify(candidate),
    }),
  createInstance: (payload: Partial<InstanceConfig>) =>
    req<InstanceConfig>("/api/instances", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  updateInstance: (id: string, payload: Partial<InstanceConfig>) =>
    req<InstanceConfig>(`/api/instances/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(payload),
    }),
  deleteInstance: (id: string) =>
    req<{ ok: boolean }>(`/api/instances/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),
  startInstance: (id: string) =>
    req<CoreStatus>(`/api/instances/${encodeURIComponent(id)}/start`, {
      method: "POST",
    }),
  stopInstance: (id: string) =>
    req<CoreStatus>(`/api/instances/${encodeURIComponent(id)}/stop`, {
      method: "POST",
    }),
  restartInstance: (id: string) =>
    req<CoreStatus>(`/api/instances/${encodeURIComponent(id)}/restart`, {
      method: "POST",
    }),
  previewInstance: (id: string) =>
    req<InstancePreviewResponse>(
      `/api/instances/${encodeURIComponent(id)}/preview`
    ),

  // Settings
  getSettings: () => req<AppSettings>("/api/settings"),
  saveSettings: (s: AppSettings) =>
    req<AppSettings>("/api/settings", {
      method: "PUT",
      body: JSON.stringify(s),
    }),

  // Profiles
  listProfiles: () =>
    req<{ active_profile_id: string | null; profiles: ProfileMeta[] }>(
      "/api/profiles"
    ),
  getProfile: (id: string) =>
    req<{ meta: ProfileMeta; content: string }>(`/api/profiles/${id}`),
  createProfile: (payload: Record<string, any>) =>
    req<ProfileMeta>("/api/profiles", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  updateProfile: (id: string, payload: Record<string, any>) =>
    req<ProfileMeta>(`/api/profiles/${id}`, {
      method: "PUT",
      body: JSON.stringify(payload),
    }),
  deleteProfile: (id: string) =>
    req<{ ok: boolean }>(`/api/profiles/${id}`, { method: "DELETE" }),
  activateProfile: (id: string) =>
    req<{ ok: boolean; node_count: number }>(`/api/profiles/${id}/activate`, {
      method: "POST",
    }),
  refreshProfile: (id: string) =>
    req<ProfileMeta>(`/api/profiles/${id}/refresh`, { method: "POST" }),
  previewProfile: (id: string) =>
    req<{ node_count: number; yaml: string }>(`/api/profiles/${id}/preview`),
  getProfileEnhancements: (id: string) =>
    req<EnhancementSet>(`/api/profiles/${id}/enhancements`),
  saveProfileEnhancements: (id: string, set: EnhancementSet) =>
    req<{ ok: boolean }>(`/api/profiles/${id}/enhancements`, {
      method: "PUT",
      body: JSON.stringify(set),
    }),
  getGlobalEnhancements: () => req<EnhancementSet>("/api/enhancements/global"),
  saveGlobalEnhancements: (set: EnhancementSet) =>
    req<{ ok: boolean }>("/api/enhancements/global", {
      method: "PUT",
      body: JSON.stringify(set),
    }),

  // Manual nodes
  listManualNodes: () => req<ManualNode[]>("/api/manual-nodes"),
  createManualNode: (raw_yaml: string, enabled = true) =>
    req<ManualNode[]>("/api/manual-nodes", {
      method: "POST",
      body: JSON.stringify({ raw_yaml, enabled }),
    }),
  updateManualNode: (id: string, raw_yaml: string, enabled: boolean) =>
    req<ManualNode>(`/api/manual-nodes/${id}`, {
      method: "PUT",
      body: JSON.stringify({ raw_yaml, enabled }),
    }),
  deleteManualNode: (id: string) =>
    req<{ ok: boolean }>(`/api/manual-nodes/${id}`, { method: "DELETE" }),

  // Backup & Import
  listAutoBackups: () => req<BackupEntry[]>("/api/backup/auto"),
  runAutoBackup: () =>
    req<BackupEntry>("/api/backup/auto/run", { method: "POST" }),
  deleteAutoBackup: (name: string) =>
    req<{ ok: boolean }>(`/api/backup/auto/${encodeURIComponent(name)}`, {
      method: "DELETE",
    }),

  // MCP management
  listMcpTokens: () => req<McpTokenRecord[]>("/api/mcp/tokens"),
  createMcpToken: (name: string) =>
    req<{ token: string; record: McpTokenRecord }>("/api/mcp/tokens", {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  updateMcpToken: (id: string, payload: { name?: string; enabled?: boolean }) =>
    req<McpTokenRecord>(`/api/mcp/tokens/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(payload),
    }),
  deleteMcpToken: (id: string) =>
    req<{ ok: boolean }>(`/api/mcp/tokens/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),
  listMcpAudit: (limit = 100) =>
    req<McpAuditRecord[]>(`/api/mcp/audit?limit=${encodeURIComponent(String(limit))}`),
  clearMcpAudit: () =>
    req<{ ok: boolean }>("/api/mcp/audit", { method: "DELETE" }),
  importFullBackup: (file: File) => {
    const fd = new FormData();
    fd.append("file", file);
    return req<{ ok: boolean; profiles: number; manual_nodes: number }>(
      "/api/backup/import",
      { method: "POST", body: fd }
    );
  },
  importClashVergeZip: (file: File) => {
    const fd = new FormData();
    fd.append("file", file);
    return req<{
      ok: boolean;
      imported_profiles: number;
      imported_manual_nodes: number;
      skipped: string[];
    }>("/api/import/clash-verge-zip", { method: "POST", body: fd });
  },
  importClashVergeDir: (path: string, skip_stale_days?: number) =>
    req<{
      ok: boolean;
      imported_profiles: number;
      imported_manual_nodes: number;
      skipped: string[];
    }>("/api/import/clash-verge-dir", {
      method: "POST",
      body: JSON.stringify({ path, skip_stale_days }),
    }),

  // Rules center & Rule-Providers
  getRulesDetail: (id: string) =>
    req<RulesDetailResponse>(`/api/profiles/${id}/rules-detail`),
  setMatchGroup: (id: string, group: string) =>
    req<{ ok: boolean; group: string }>(`/api/profiles/${id}/match-group`, {
      method: "PUT",
      body: JSON.stringify({ group }),
    }),
  applyRuleTemplate: (id: string, template: string) =>
    req<{ ok: boolean }>(`/api/profiles/${id}/apply-rule-template`, {
      method: "POST",
      body: JSON.stringify({ template }),
    }),
  testRules: (
    id: string,
    payload: { target: string; port?: number; process?: string }
  ) =>
    req<RuleTestResult>(`/api/profiles/${id}/rules-test`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  listRuleProviders: () => req<RuleProviderItem[]>("/api/rule-providers"),
  listRuleProviderPresets: () =>
    req<RuleProviderItem[]>("/api/rule-providers/presets"),
  addRuleProviderPreset: (name: string) =>
    req<RuleProviderItem>("/api/rule-providers/presets", {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  createRuleProvider: (item: Partial<RuleProviderItem>) =>
    req<RuleProviderItem>("/api/rule-providers", {
      method: "POST",
      body: JSON.stringify(item),
    }),
  updateRuleProvider: (id: string, item: RuleProviderItem) =>
    req<RuleProviderItem>(`/api/rule-providers/${id}`, {
      method: "PUT",
      body: JSON.stringify(item),
    }),
  deleteRuleProvider: (id: string) =>
    req<{ ok: boolean }>(`/api/rule-providers/${id}`, { method: "DELETE" }),

  // Custom / Region Proxy Groups
  listCustomGroups: () => req<CustomGroupItem[]>("/api/custom-groups"),
  getGroupCandidates: () => req<GroupCandidatesResponse>("/api/custom-groups/candidates"),
  reorderCustomGroups: (ids: string[]) =>
    req<{ ok: boolean }>("/api/custom-groups/reorder", {
      method: "POST",
      body: JSON.stringify({ ids }),
    }),
  toggleGroupsTakeover: (enable: boolean) =>
    req<{ ok: boolean; groups_takeover: boolean }>("/api/custom-groups/takeover", {
      method: "POST",
      body: JSON.stringify({ enable }),
    }),
  batchApplyGroupPreset: (preset: "sensitive" | "balanced" | "stable") =>
    req<{ ok: boolean; updated: number }>("/api/custom-groups/batch-preset", {
      method: "POST",
      body: JSON.stringify({ preset }),
    }),
  listCustomGroupPresets: () =>
    req<CustomGroupPreset[]>("/api/custom-groups/presets"),
  addCustomGroupPreset: (name: string) =>
    req<CustomGroupConfig>("/api/custom-groups/presets", {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  previewCustomGroup: (group: Partial<CustomGroupConfig>) =>
    req<CustomGroupPreview>("/api/custom-groups/preview", {
      method: "POST",
      body: JSON.stringify(group),
    }),
  createCustomGroup: (group: Partial<CustomGroupConfig>) =>
    req<CustomGroupConfig>("/api/custom-groups", {
      method: "POST",
      body: JSON.stringify(group),
    }),
  updateCustomGroup: (id: string, group: CustomGroupConfig) =>
    req<CustomGroupConfig>(`/api/custom-groups/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(group),
    }),
  deleteCustomGroup: (id: string) =>
    req<{ ok: boolean }>(`/api/custom-groups/${encodeURIComponent(id)}`, {
      method: "DELETE",
    }),

  // Telemetry & Logs History (instance-aware)
  getTelemetryTraffic: (window: string, instanceId?: string) =>
    req<TrafficWindowResponse>(
      withInst(
        `/api/telemetry/traffic?window=${encodeURIComponent(window)}`,
        instanceId
      )
    ),
  getTelemetrySummary: (instanceId?: string) =>
    req<TelemetrySummary>(withInst("/api/telemetry/summary", instanceId)),
  telemetryDbInfo: () => req<TelemetryDbInfo>("/api/telemetry/db-info"),
  compactTelemetry: () =>
    req<{ ok: boolean; info: TelemetryDbInfo }>("/api/telemetry/compact", {
      method: "POST",
    }),
  getLogsHistory: (params: {
    source?: string;
    level?: string;
    q?: string;
    limit?: number;
    instance?: string;
  }) => {
    const qs = new URLSearchParams();
    if (params.source) qs.set("source", params.source);
    if (params.level) qs.set("level", params.level);
    if (params.q) qs.set("q", params.q);
    if (params.limit) qs.set("limit", String(params.limit));
    if (params.instance && params.instance !== "default")
      qs.set("instance", params.instance);
    return req<LogsHistoryResponse>(`/api/logs/history?${qs.toString()}`);
  },
  clearLogs: (source: string, instanceId?: string) =>
    req<{ ok: boolean }>(
      withInst(`/api/logs/clear?source=${encodeURIComponent(source)}`, instanceId),
      { method: "DELETE" }
    ),

  // Same-origin controller REST API (Mihomo / sing-box clash_api)
  clash: <T = any>(path: string, init?: RequestInit, instanceId?: string) =>
    req<T>(withInst(`/api/clash/${path.replace(/^\//, "")}`, instanceId), init),
};

export function clashWsUrl(path: string, instanceId?: string): string {
  const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
  return withInst(
    `${proto}//${window.location.host}/api/clash-ws/${path.replace(/^\//, "")}`,
    instanceId
  );
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val.toFixed(val >= 100 || idx === 0 ? 0 : 1)} ${units[idx]}`;
}

export function formatTime(ts?: number | null): string {
  if (!ts) return "—";
  const d = new Date(ts > 1e12 ? ts : ts * 1000);
  return d.toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatExpire(ts?: number | null): string {
  if (!ts || ts <= 0) return "长期有效";
  const d = new Date(ts * 1000);
  return d.toLocaleDateString("zh-CN");
}

export function formatRelativeCountdown(
  updatedAt?: number | null,
  intervalMinutes?: number
): string {
  if (!intervalMinutes || intervalMinutes <= 0) return "未开启";
  if (!updatedAt) return "待首次更新";
  const next = updatedAt + intervalMinutes * 60;
  const diff = next - Math.floor(Date.now() / 1000);
  if (diff <= 0) return "即将更新";
  if (diff < 3600) return `${Math.ceil(diff / 60)} 分钟后`;
  return `${(diff / 3600).toFixed(1)} 小时后`;
}
