import React, { useEffect, useState } from "react";
import {
  Save,
  Download,
  Upload,
  RefreshCw,
  RotateCcw,
  Trash2,
  Database,
  Lock,
  Shield,
  KeyRound,
  Eye,
  EyeOff,
  Camera,
} from "lucide-react";
import { api, formatBytes, formatTime } from "../api";
import { McpSettingsCard } from "../components/McpSettingsCard";
import type {
  AppSettings,
  BackupEntry,
  CoreStatus,
  SessionInfo,
  TelemetryDbInfo,
} from "../types";

const PRIVATE_CIDRS = [
  "127.0.0.0/8",
  "10.0.0.0/8",
  "172.16.0.0/12",
  "192.168.0.0/16",
];

function parseLines(raw: string): string[] {
  return raw
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);
}

function mergePrivateCidrs(current: string): string {
  const list = parseLines(current);
  const set = new Set(list);
  for (const c of PRIVATE_CIDRS) {
    if (!set.has(c)) {
      list.push(c);
      set.add(c);
    }
  }
  return list.join("\n");
}

function generateRandomPassword(length = 16): string {
  const chars =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*_-";
  const buf = new Uint32Array(length);
  crypto.getRandomValues(buf);
  let out = "";
  for (let i = 0; i < length; i++) {
    out += chars[buf[i] % chars.length];
  }
  return out;
}

interface Props {
  settings: AppSettings | null;
  core: CoreStatus | null;
  onSaved: (s: AppSettings) => void;
  onRefreshCore: () => void;
}

export const SettingsPage: React.FC<Props> = ({
  settings,
  core,
  onSaved,
  onRefreshCore,
}) => {
  const [form, setForm] = useState<AppSettings | null>(settings);
  const [toast, setToast] = useState<{ type: "ok" | "err"; text: string } | null>(
    null
  );
  const [saving, setSaving] = useState(false);

  // Core update
  const [release, setRelease] = useState<{
    latest_tag: string;
    asset_name?: string;
    download_url?: string;
  } | null>(null);
  const [checking, setChecking] = useState(false);
  const [updating, setUpdating] = useState(false);

  // Auth & sessions
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [curPwd, setCurPwd] = useState("");
  const [newUser, setNewUser] = useState("");
  const [newPwd, setNewPwd] = useState("");

  // Proxy auth & CIDR list inputs
  const [authWasEnabled, setAuthWasEnabled] = useState(false);
  const [showAuthPwd, setShowAuthPwd] = useState(false);
  const [lanAllowedText, setLanAllowedText] = useState("");
  const [lanDisallowedText, setLanDisallowedText] = useState("");

  // SQLite Telemetry storage
  const [dbInfo, setDbInfo] = useState<TelemetryDbInfo | null>(null);
  const [compacting, setCompacting] = useState(false);

  // Auto backups
  const [autoBackups, setAutoBackups] = useState<BackupEntry[]>([]);
  const [runningBackup, setRunningBackup] = useState(false);

  useEffect(() => {
    if (settings) {
      setAuthWasEnabled(!!settings.proxy_auth_enabled);
      setLanAllowedText((settings.lan_allowed_ips || []).join("\n"));
      setLanDisallowedText((settings.lan_disallowed_ips || []).join("\n"));
      setForm({
        ...settings,
        proxy_auth_enabled: !!settings.proxy_auth_enabled,
        proxy_auth_username: settings.proxy_auth_username || "",
        proxy_auth_password: settings.proxy_auth_enabled
          ? ""
          : settings.proxy_auth_password || "",
        auto_backup_enabled: !!settings.auto_backup_enabled,
        auto_backup_interval_hours: settings.auto_backup_interval_hours ?? 24,
        auto_backup_keep: settings.auto_backup_keep ?? 7,
      });
    } else {
      setForm(null);
    }
  }, [settings]);

  const loadSessions = async () => {
    try {
      const res = await api.listSessions();
      setSessions(res.sessions);
      setNewUser(res.username);
    } catch {}
  };

  const loadDbInfo = async () => {
    try {
      const info = await api.telemetryDbInfo();
      setDbInfo(info);
    } catch {}
  };

  const loadAutoBackups = async () => {
    try {
      const list = await api.listAutoBackups();
      setAutoBackups(list);
    } catch {}
  };

  useEffect(() => {
    loadSessions();
    loadDbInfo();
    loadAutoBackups();
  }, []);

  const notify = (type: "ok" | "err", text: string) => {
    setToast({ type, text });
    setTimeout(() => setToast(null), 5000);
  };

  if (!form) return null;

  const save = async () => {
    setSaving(true);
    try {
      const payload: AppSettings = {
        ...form,
        lan_allowed_ips: parseLines(lanAllowedText),
        lan_disallowed_ips: parseLines(lanDisallowedText),
      };
      const saved = await api.saveSettings(payload);
      onSaved(saved);
      onRefreshCore();
      notify("ok", "设置已保存并重新应用到内核");
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setSaving(false);
    }
  };

  const compactDb = async () => {
    setCompacting(true);
    try {
      const before = dbInfo?.total_bytes ?? 0;
      const res = await api.compactTelemetry();
      setDbInfo(res.info);
      const savedBytes = Math.max(0, before - res.info.total_bytes);
      notify(
        "ok",
        savedBytes > 0
          ? `压缩完成，释放 ${formatBytes(savedBytes)}，当前总占用 ${formatBytes(
              res.info.total_bytes
            )}`
          : `压缩完成，当前总占用 ${formatBytes(res.info.total_bytes)}`
      );
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setCompacting(false);
    }
  };

  const triggerAutoBackup = async () => {
    setRunningBackup(true);
    try {
      const entry = await api.runAutoBackup();
      await loadAutoBackups();
      notify("ok", `已生成快照 ${entry.name} (${formatBytes(entry.size_bytes)})`);
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setRunningBackup(false);
    }
  };

  const checkUpdate = async () => {
    setChecking(true);
    try {
      const res = await api.coreCheckUpdate();
      setRelease(res);
      notify("ok", `检测到最新内核版本：${res.latest_tag}`);
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setChecking(false);
    }
  };

  const doUpdate = async () => {
    if (!release?.download_url) return;
    setUpdating(true);
    try {
      await api.coreUpdate(release.download_url);
      onRefreshCore();
      notify("ok", `内核已更新到 ${release.latest_tag}`);
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setUpdating(false);
    }
  };

  const changePassword = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      await api.changePassword({
        current_password: curPwd,
        new_username: newUser,
        new_password: newPwd,
      });
      setCurPwd("");
      setNewPwd("");
      notify("ok", "账号密码已更新");
      loadSessions();
    } catch (err: any) {
      notify("err", err.message);
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-xl font-bold tracking-tight">系统设置</h2>
        <button
          onClick={save}
          disabled={saving}
          className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
        >
          <Save className="h-3.5 w-3.5" />
          {saving ? "保存中..." : "保存并应用"}
        </button>
      </div>

      {toast && (
        <div
          className={`rounded-xl border px-3.5 py-2 text-xs ${
            toast.type === "ok"
              ? "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/50 dark:text-emerald-300"
              : "border-rose-200 bg-rose-50 text-rose-700 dark:border-rose-900/60 dark:bg-rose-950/50 dark:text-rose-300"
          }`}
        >
          {toast.text}
        </div>
      )}

      {/* Ports & Network */}
      <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        <h3 className="mb-4 text-sm font-semibold">代理端口与基础网络</h3>
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
          <div>
            <label className="mb-1 block text-xs text-slate-500">
              Mixed 混合端口
            </label>
            <input
              type="number"
              value={form.mixed_port}
              onChange={(e) =>
                setForm({ ...form, mixed_port: Number(e.target.value) })
              }
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
          <div>
            <label className="mb-1 flex items-center gap-2 text-xs text-slate-500">
              <input
                type="checkbox"
                checked={form.socks_enabled}
                onChange={(e) =>
                  setForm({ ...form, socks_enabled: e.target.checked })
                }
              />
              Socks5 端口
            </label>
            <input
              type="number"
              value={form.socks_port}
              onChange={(e) =>
                setForm({ ...form, socks_port: Number(e.target.value) })
              }
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
          <div>
            <label className="mb-1 flex items-center gap-2 text-xs text-slate-500">
              <input
                type="checkbox"
                checked={form.http_enabled}
                onChange={(e) =>
                  setForm({ ...form, http_enabled: e.target.checked })
                }
              />
              HTTP 端口
            </label>
            <input
              type="number"
              value={form.http_port}
              onChange={(e) =>
                setForm({ ...form, http_port: Number(e.target.value) })
              }
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
          <div>
            <label className="mb-1 flex items-center gap-2 text-xs text-slate-500">
              <input
                type="checkbox"
                checked={form.redir_enabled}
                onChange={(e) =>
                  setForm({ ...form, redir_enabled: e.target.checked })
                }
              />
              Redir 端口
            </label>
            <input
              type="number"
              value={form.redir_port}
              onChange={(e) =>
                setForm({ ...form, redir_port: Number(e.target.value) })
              }
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
        </div>

        <div className="mt-4 flex flex-wrap gap-5 text-xs">
          {[
            ["allow_lan", "允许局域网连接"],
            ["ipv6", "启用 IPv6"],
            ["unified_delay", "统一延迟测试"],
            ["tcp_concurrent", "TCP 并发"],
            ["store_selected", "记住节点选择"],
            ["geodata_mode", "Geodata 模式"],
          ].map(([k, label]) => (
            <label key={k} className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={(form as any)[k]}
                onChange={(e) => setForm({ ...form, [k]: e.target.checked })}
              />
              {label}
            </label>
          ))}
        </div>

        <div className="mt-4 grid gap-4 sm:grid-cols-3">
          <div>
            <label className="mb-1 block text-xs text-slate-500">日志级别</label>
            <select
              value={form.log_level}
              onChange={(e) => setForm({ ...form, log_level: e.target.value })}
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="debug">debug</option>
              <option value="info">info</option>
              <option value="warning">warning</option>
              <option value="error">error</option>
              <option value="silent">silent</option>
            </select>
          </div>
          <div>
            <label className="mb-1 block text-xs text-slate-500">主题</label>
            <select
              value={form.theme}
              onChange={(e) =>
                setForm({ ...form, theme: e.target.value as any })
              }
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="system">跟随系统</option>
              <option value="light">浅色</option>
              <option value="dark">深色</option>
            </select>
          </div>
          <div>
            <label className="mb-1 block text-xs text-slate-500">语言</label>
            <select
              value={form.language}
              onChange={(e) =>
                setForm({ ...form, language: e.target.value as any })
              }
              className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
            >
              <option value="zh">中文</option>
              <option value="en">English</option>
            </select>
          </div>
        </div>

        {/* Main proxy port auth */}
        <div className="mt-5 rounded-xl border border-slate-200 bg-slate-50/70 p-4 dark:border-slate-800 dark:bg-slate-950/40">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="inline-flex items-center gap-1.5 text-xs font-semibold">
              <Lock className="h-3.5 w-3.5 text-indigo-500" />
              主代理端口认证
            </div>
            <label className="inline-flex cursor-pointer items-center gap-2 text-xs">
              <input
                type="checkbox"
                checked={!!form.proxy_auth_enabled}
                onChange={(e) =>
                  setForm({ ...form, proxy_auth_enabled: e.target.checked })
                }
              />
              启用主端口认证
            </label>
          </div>
          {form.proxy_auth_enabled && (
            <div className="mt-3 grid gap-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-xs text-slate-500">
                  用户名
                </label>
                <input
                  value={form.proxy_auth_username || ""}
                  onChange={(e) =>
                    setForm({ ...form, proxy_auth_username: e.target.value })
                  }
                  placeholder="proxy_user"
                  className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
                />
              </div>
              <div>
                <label className="mb-1 block text-xs text-slate-500">
                  密码
                </label>
                <div className="flex items-center gap-2">
                  <div className="relative flex-1">
                    <input
                      type={showAuthPwd ? "text" : "password"}
                      value={form.proxy_auth_password || ""}
                      onChange={(e) =>
                        setForm({
                          ...form,
                          proxy_auth_password: e.target.value,
                        })
                      }
                      placeholder={
                        authWasEnabled ? "留空则保持不变" : "输入认证密码"
                      }
                      className="mono w-full rounded-xl border border-slate-300 bg-white py-2 pr-8 pl-3 text-xs dark:border-slate-700 dark:bg-slate-950"
                    />
                    <button
                      type="button"
                      onClick={() => setShowAuthPwd((v) => !v)}
                      className="absolute top-2 right-2 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                      title={showAuthPwd ? "隐藏密码" : "显示密码"}
                    >
                      {showAuthPwd ? (
                        <EyeOff className="h-4 w-4" />
                      ) : (
                        <Eye className="h-4 w-4" />
                      )}
                    </button>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      setForm({
                        ...form,
                        proxy_auth_password: generateRandomPassword(16),
                      });
                      setShowAuthPwd(true);
                    }}
                    className="inline-flex shrink-0 items-center gap-1 rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
                  >
                    <KeyRound className="h-3.5 w-3.5 text-indigo-500" />
                    随机生成
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>

        {/* LAN CIDR Allow / Disallow Lists */}
        <div className="mt-4 rounded-xl border border-slate-200 bg-slate-50/70 p-4 dark:border-slate-800 dark:bg-slate-950/40">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="inline-flex items-center gap-1.5 text-xs font-semibold">
              <Shield className="h-3.5 w-3.5 text-indigo-500" />
              局域网 CIDR 白名单 / 黑名单
            </div>
            <button
              type="button"
              onClick={() => setLanAllowedText((cur) => mergePrivateCidrs(cur))}
              className="rounded-lg border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 dark:border-indigo-800/70 dark:bg-indigo-950/50 dark:text-indigo-300"
            >
              填入常用私有网段
            </button>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-500">
                允许白名单（lan_allowed_ips，每行一个 CIDR）
              </label>
              <textarea
                rows={3}
                value={lanAllowedText}
                onChange={(e) => setLanAllowedText(e.target.value)}
                placeholder={"127.0.0.0/8\n192.168.0.0/16"}
                className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-500">
                拒绝黑名单（lan_disallowed_ips，每行一个 CIDR）
              </label>
              <textarea
                rows={3}
                value={lanDisallowedText}
                onChange={(e) => setLanDisallowedText(e.target.value)}
                placeholder={"10.0.0.100/32"}
                className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>
        </div>
      </div>

      {/* TUN & DNS */}
      <div className="grid gap-4 lg:grid-cols-2">
        <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold">TUN 虚拟网卡</h3>
            <label className="flex items-center gap-2 text-xs">
              <input
                type="checkbox"
                checked={form.tun.enable}
                onChange={(e) =>
                  setForm({
                    ...form,
                    tun: { ...form.tun, enable: e.target.checked },
                  })
                }
              />
              启用 TUN（需 CAP_NET_ADMIN 权限）
            </label>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-500">Stack</label>
              <select
                value={form.tun.stack}
                onChange={(e) =>
                  setForm({
                    ...form,
                    tun: { ...form.tun, stack: e.target.value },
                  })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="mixed">mixed</option>
                <option value="gvisor">gvisor</option>
                <option value="system">system</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-500">网卡名</label>
              <input
                value={form.tun.device}
                onChange={(e) =>
                  setForm({
                    ...form,
                    tun: { ...form.tun, device: e.target.value },
                  })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold">DNS 覆写</h3>
            <label className="flex items-center gap-2 text-xs">
              <input
                type="checkbox"
                checked={form.dns.override_enabled}
                onChange={(e) =>
                  setForm({
                    ...form,
                    dns: { ...form.dns, override_enabled: e.target.checked },
                  })
                }
              />
              接管 DNS 配置
            </label>
          </div>
          <div className="space-y-2">
            <label className="block text-xs text-slate-500">
              Nameserver（每行一个）
            </label>
            <textarea
              rows={3}
              value={form.dns.nameserver.join("\n")}
              onChange={(e) =>
                setForm({
                  ...form,
                  dns: {
                    ...form.dns,
                    nameserver: e.target.value
                      .split("\n")
                      .map((s) => s.trim())
                      .filter(Boolean),
                  },
                })
              }
              className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
        </div>
      </div>

      {/* Core management */}
      <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 className="text-sm font-semibold">独立 Mihomo 内核管理</h3>
            <p className="mt-0.5 text-xs text-slate-500">
              {core?.version || "未安装"} · {core?.binary_path}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              onClick={checkUpdate}
              disabled={checking}
              className="inline-flex items-center gap-1 rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${checking ? "animate-spin" : ""}`} />
              检查更新
            </button>
            {release?.download_url && (
              <button
                onClick={doUpdate}
                disabled={updating}
                className="rounded-xl bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
              >
                {updating ? "下载更新中..." : `更新到 ${release.latest_tag}`}
              </button>
            )}
            {core?.has_rollback && (
              <button
                onClick={async () => {
                  try {
                    await api.coreRollback();
                    onRefreshCore();
                    notify("ok", "已回滚到上一版本内核");
                  } catch (e: any) {
                    notify("err", e.message);
                  }
                }}
                className="inline-flex items-center gap-1 rounded-xl border border-amber-300 bg-amber-50 px-3 py-1.5 text-xs font-medium text-amber-700 dark:border-amber-800 dark:bg-amber-950/50 dark:text-amber-300"
              >
                <RotateCcw className="h-3.5 w-3.5" /> 回滚
              </button>
            )}
          </div>
        </div>
      </div>

      {/* SQLite Telemetry Storage */}
      <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Database className="h-4 w-4 text-indigo-500" />
            <div>
              <h3 className="text-sm font-semibold">SQLite 遥测存储</h3>
              <p className="text-xs text-slate-500">
                统计流量、连接日志等持久化数据库占用空间
              </p>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={loadDbInfo}
              className="inline-flex items-center gap-1 rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
            >
              <RefreshCw className="h-3.5 w-3.5" /> 刷新
            </button>
            <button
              type="button"
              onClick={compactDb}
              disabled={compacting}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              <Database className={`h-3.5 w-3.5 ${compacting ? "animate-pulse" : ""}`} />
              {compacting ? "压缩中..." : "立即压缩 (Checkpoint + VACUUM)"}
            </button>
          </div>
        </div>
        <div className="mt-4 grid gap-3 sm:grid-cols-3">
          <div className="rounded-xl bg-slate-50 px-4 py-3 dark:bg-slate-950/60">
            <div className="text-[11px] text-slate-500">主数据库 (db_bytes)</div>
            <div className="mt-1 text-base font-bold tabular-nums">
              {dbInfo ? formatBytes(dbInfo.db_bytes) : "—"}
            </div>
          </div>
          <div className="rounded-xl bg-slate-50 px-4 py-3 dark:bg-slate-950/60">
            <div className="text-[11px] text-slate-500">WAL 日志 (wal_bytes)</div>
            <div className="mt-1 text-base font-bold tabular-nums">
              {dbInfo ? formatBytes(dbInfo.wal_bytes) : "—"}
            </div>
          </div>
          <div className="rounded-xl bg-slate-50 px-4 py-3 dark:bg-slate-950/60">
            <div className="text-[11px] text-slate-500">总占用 (total_bytes)</div>
            <div className="mt-1 text-base font-bold text-indigo-600 tabular-nums dark:text-indigo-400">
              {dbInfo ? formatBytes(dbInfo.total_bytes) : "—"}
            </div>
          </div>
        </div>
      </div>

      {/* Backup & Restore */}
      <div className="space-y-4 rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h3 className="text-sm font-semibold">完整备份与恢复</h3>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={triggerAutoBackup}
              disabled={runningBackup}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              <Camera className="h-3.5 w-3.5" />
              {runningBackup ? "生成中..." : "立即生成快照"}
            </button>
            <a
              href="/api/backup/export"
              className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-medium text-white hover:bg-slate-800 dark:bg-slate-100 dark:text-slate-900"
            >
              <Download className="h-3.5 w-3.5" /> 导出完整备份 (.zip)
            </a>
            <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-slate-300 px-4 py-2 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800">
              <Upload className="h-3.5 w-3.5" /> 恢复备份 (.zip)
              <input
                type="file"
                accept=".zip"
                className="hidden"
                onChange={async (e) => {
                  const file = e.target.files?.[0];
                  if (!file) return;
                  try {
                    const res = await api.importFullBackup(file);
                    notify(
                      "ok",
                      `恢复成功：${res.profiles} 条配置，${res.manual_nodes} 个自建节点`
                    );
                    onRefreshCore();
                  } catch (err: any) {
                    notify("err", err.message);
                  }
                }}
              />
            </label>
          </div>
        </div>

        {/* Auto backup config */}
        <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-4 dark:border-slate-800 dark:bg-slate-950/40">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <label className="inline-flex cursor-pointer items-center gap-2 text-xs font-semibold">
              <input
                type="checkbox"
                checked={!!form.auto_backup_enabled}
                onChange={(e) =>
                  setForm({ ...form, auto_backup_enabled: e.target.checked })
                }
              />
              启用自动定期备份
            </label>
            <span className="text-[11px] text-slate-400">
              修改后请点击右上角「保存并应用」生效
            </span>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-500">
                备份间隔（小时）
              </label>
              <input
                type="number"
                min={1}
                value={form.auto_backup_interval_hours ?? 24}
                onChange={(e) =>
                  setForm({
                    ...form,
                    auto_backup_interval_hours: Math.max(
                      1,
                      Number(e.target.value)
                    ),
                  })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-500">
                保留快照数量上限
              </label>
              <input
                type="number"
                min={1}
                value={form.auto_backup_keep ?? 7}
                onChange={(e) =>
                  setForm({
                    ...form,
                    auto_backup_keep: Math.max(1, Number(e.target.value)),
                  })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>
        </div>

        {/* Auto backup snapshot list */}
        <div>
          <div className="mb-2 flex items-center justify-between">
            <span className="text-xs font-semibold text-slate-600 dark:text-slate-300">
              自动快照列表（{autoBackups.length}）
            </span>
            <button
              type="button"
              onClick={loadAutoBackups}
              className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
            >
              <RefreshCw className="h-3 w-3" /> 刷新列表
            </button>
          </div>
          {autoBackups.length === 0 ? (
            <div className="rounded-xl border border-dashed border-slate-200 py-6 text-center text-xs text-slate-400 dark:border-slate-700">
              暂无自动备份快照，点击「立即生成快照」创建
            </div>
          ) : (
            <div className="max-h-60 space-y-2 overflow-y-auto pr-1">
              {autoBackups.map((b) => (
                <div
                  key={b.name}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-200 px-3.5 py-2.5 text-xs dark:border-slate-800"
                >
                  <div className="min-w-0">
                    <div className="mono truncate font-medium">{b.name}</div>
                    <div className="text-[11px] text-slate-400 tabular-nums">
                      {formatBytes(b.size_bytes)} · {formatTime(b.created_at)}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <a
                      href={`/api/backup/auto/download/${encodeURIComponent(
                        b.name
                      )}`}
                      className="inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                    >
                      <Download className="h-3 w-3" /> 下载
                    </a>
                    <button
                      type="button"
                      onClick={async () => {
                        if (!confirm(`确认删除快照「${b.name}」吗？`)) return;
                        try {
                          await api.deleteAutoBackup(b.name);
                          await loadAutoBackups();
                          notify("ok", "快照已删除");
                        } catch (e: any) {
                          notify("err", e.message);
                        }
                      }}
                      className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40"
                      title="删除快照"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>

      {/* MCP Server */}
      <McpSettingsCard
        settings={form}
        onSettingsChanged={(s) => {
          setForm(s);
          onSaved(s);
        }}
        onNotify={notify}
      />

      {/* Account & Sessions */}
      <div className="grid gap-4 lg:grid-cols-2">
        <form
          onSubmit={changePassword}
          className="space-y-3 rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900"
        >
          <h3 className="text-sm font-semibold">修改管理员账号 / 密码</h3>
          <input
            value={newUser}
            onChange={(e) => setNewUser(e.target.value)}
            placeholder="用户名"
            className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
          />
          <input
            type="password"
            value={curPwd}
            onChange={(e) => setCurPwd(e.target.value)}
            placeholder="当前密码"
            className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
          />
          <input
            type="password"
            value={newPwd}
            onChange={(e) => setNewPwd(e.target.value)}
            placeholder="新密码（至少 6 位）"
            className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
          />
          <button
            type="submit"
            disabled={!curPwd || newPwd.length < 6}
            className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            更新账号密码
          </button>
        </form>

        <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
          <h3 className="mb-3 text-sm font-semibold">
            已登录会话（{sessions.length}）
          </h3>
          <div className="max-h-56 space-y-2 overflow-y-auto">
            {sessions.map((s) => (
              <div
                key={s.id}
                className="flex items-center justify-between gap-2 rounded-xl border border-slate-200 px-3 py-2 text-xs dark:border-slate-800"
              >
                <div className="min-w-0">
                  <div className="truncate font-medium">
                    {s.current ? "当前会话 · " : ""}
                    {s.user_agent}
                  </div>
                  <div className="text-[11px] text-slate-400">
                    最近活跃 {formatTime(s.last_seen_at)} · 到期{" "}
                    {formatTime(s.expires_at)}
                  </div>
                </div>
                {!s.current && (
                  <button
                    onClick={async () => {
                      await api.revokeSession(s.id);
                      loadSessions();
                    }}
                    className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
};
