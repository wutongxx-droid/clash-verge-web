import React, { useEffect, useState } from "react";
import {
  Save,
  Download,
  Upload,
  RefreshCw,
  RotateCcw,
  Trash2,
} from "lucide-react";
import { api, formatTime } from "../api";
import type { AppSettings, CoreStatus, SessionInfo } from "../types";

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

  useEffect(() => {
    setForm(settings);
  }, [settings]);

  const loadSessions = async () => {
    try {
      const res = await api.listSessions();
      setSessions(res.sessions);
      setNewUser(res.username);
    } catch {}
  };

  useEffect(() => {
    loadSessions();
  }, []);

  const notify = (type: "ok" | "err", text: string) => {
    setToast({ type, text });
    setTimeout(() => setToast(null), 5000);
  };

  if (!form) return null;

  const save = async () => {
    setSaving(true);
    try {
      const saved = await api.saveSettings(form);
      onSaved(saved);
      onRefreshCore();
      notify("ok", "设置已保存并重新应用到内核");
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setSaving(false);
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

      {/* Backup & Restore */}
      <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        <h3 className="mb-3 text-sm font-semibold">完整备份与恢复</h3>
        <div className="flex flex-wrap items-center gap-3">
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
