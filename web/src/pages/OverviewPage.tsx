import React, { useEffect, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Cpu,
  HardDrive,
  RefreshCw,
  Power,
  ShieldCheck,
  Clock,
} from "lucide-react";
import {
  api,
  clashWsUrl,
  formatBytes,
  formatExpire,
  formatRelativeCountdown,
} from "../api";
import type { AppSettings, CoreStatus, ProfileMeta } from "../types";

interface Props {
  core: CoreStatus | null;
  settings: AppSettings | null;
  onRefreshCore: () => void;
  onRefreshSettings: () => void;
}

export const OverviewPage: React.FC<Props> = ({
  core,
  settings,
  onRefreshCore,
  onRefreshSettings,
}) => {
  const [traffic, setTraffic] = useState({ up: 0, down: 0 });
  const [history, setHistory] = useState<{ up: number; down: number }[]>([]);
  const [memory, setMemory] = useState(0);
  const [connCount, setConnCount] = useState(0);
  const [totals, setTotals] = useState({ up: 0, down: 0 });
  const [activeProfile, setActiveProfile] = useState<ProfileMeta | null>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");

  useEffect(() => {
    api
      .listProfiles()
      .then((res) => {
        const p = res.profiles.find((x) => x.id === res.active_profile_id) || null;
        setActiveProfile(p);
      })
      .catch(() => {});
  }, [core?.running]);

  useEffect(() => {
    if (!core?.running) return;
    const wsT = new WebSocket(clashWsUrl("traffic"));
    wsT.onmessage = (ev) => {
      try {
        const d = JSON.parse(ev.data);
        setTraffic({ up: d.up || 0, down: d.down || 0 });
        setHistory((prev) => [...prev.slice(-39), { up: d.up || 0, down: d.down || 0 }]);
      } catch {}
    };
    const wsM = new WebSocket(clashWsUrl("memory"));
    wsM.onmessage = (ev) => {
      try {
        const d = JSON.parse(ev.data);
        setMemory(d.inuse || 0);
      } catch {}
    };
    const wsC = new WebSocket(clashWsUrl("connections"));
    wsC.onmessage = (ev) => {
      try {
        const d = JSON.parse(ev.data);
        setConnCount(Array.isArray(d.connections) ? d.connections.length : 0);
        setTotals({ up: d.uploadTotal || 0, down: d.downloadTotal || 0 });
      } catch {}
    };
    return () => {
      wsT.close();
      wsM.close();
      wsC.close();
    };
  }, [core?.running]);

  const setMode = async (mode: string) => {
    if (!settings) return;
    setBusy(true);
    try {
      await api.clash("configs", {
        method: "PATCH",
        body: JSON.stringify({ mode }),
      });
      await api.saveSettings({ ...settings, mode });
      onRefreshSettings();
    } catch (e: any) {
      setMsg(e.message);
    } finally {
      setBusy(false);
    }
  };

  const toggleTun = async () => {
    if (!settings) return;
    setBusy(true);
    setMsg("");
    try {
      await api.saveSettings({
        ...settings,
        tun: { ...settings.tun, enable: !settings.tun.enable },
      });
      onRefreshSettings();
      onRefreshCore();
    } catch (e: any) {
      setMsg(e.message);
    } finally {
      setBusy(false);
    }
  };

  const restartCore = async () => {
    setBusy(true);
    setMsg("");
    try {
      await api.coreRestart();
      onRefreshCore();
      setMsg("内核已重启并重新应用配置");
    } catch (e: any) {
      setMsg(e.message);
    } finally {
      setBusy(false);
    }
  };

  const maxSpeed = Math.max(
    1024,
    ...history.map((h) => Math.max(h.up, h.down))
  );
  const toPoints = (key: "up" | "down") =>
    history
      .map((h, i) => {
        const x = history.length <= 1 ? 0 : (i / (history.length - 1)) * 100;
        const y = 100 - (h[key] / maxSpeed) * 90;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");

  const extra = activeProfile?.extra;
  const used = (extra?.upload || 0) + (extra?.download || 0);
  const pct =
    extra && extra.total > 0 ? Math.min(100, (used / extra.total) * 100) : 0;

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold tracking-tight">首页总览</h2>
          <p className="text-xs text-slate-500 dark:text-slate-400">
            {core?.version || "Mihomo 未检测到内核"} · 内部控制器 127.0.0.1:
            {core?.controller_port ?? 19097}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={restartCore}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs font-medium hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`} />
            重启内核
          </button>
          <button
            onClick={async () => {
              setBusy(true);
              try {
                if (core?.running) await api.coreStop();
                else await api.coreStart();
                onRefreshCore();
              } catch (e: any) {
                setMsg(e.message);
              } finally {
                setBusy(false);
              }
            }}
            disabled={busy}
            className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium text-white disabled:opacity-50 ${
              core?.running
                ? "bg-rose-600 hover:bg-rose-700"
                : "bg-emerald-600 hover:bg-emerald-700"
            }`}
          >
            <Power className="h-3.5 w-3.5" />
            {core?.running ? "停止" : "启动"}
          </button>
        </div>
      </div>

      {msg && (
        <div className="rounded-xl border border-indigo-200 bg-indigo-50 px-3.5 py-2 text-xs text-indigo-700 dark:border-indigo-900/60 dark:bg-indigo-950/50 dark:text-indigo-300">
          {msg}
        </div>
      )}

      {/* Top stats */}
      <div className="grid grid-cols-2 gap-3.5 lg:grid-cols-4">
        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <ArrowDown className="h-3.5 w-3.5 text-emerald-500" /> 下载速率
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {formatBytes(traffic.down)}/s
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            累计 {formatBytes(totals.down)}
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <ArrowUp className="h-3.5 w-3.5 text-indigo-500" /> 上传速率
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {formatBytes(traffic.up)}/s
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            累计 {formatBytes(totals.up)}
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <HardDrive className="h-3.5 w-3.5 text-amber-500" /> 内核内存
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {formatBytes(memory)}
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            活跃连接 {connCount}
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <Cpu className="h-3.5 w-3.5 text-sky-500" /> 监听端口
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            :{settings?.mixed_port ?? 17890}
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            Mixed · {settings?.allow_lan ? "局域网已开放" : "仅本机"}
          </div>
        </div>
      </div>

      {/* Chart + Controls */}
      <div className="grid gap-4 lg:grid-cols-3">
        <div className="rounded-2xl border border-slate-200 bg-white p-5 lg:col-span-2 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <span className="text-sm font-semibold">实时流量趋势</span>
            <div className="flex items-center gap-3 text-[11px] text-slate-500">
              <span className="flex items-center gap-1">
                <span className="h-2 w-2 rounded-full bg-emerald-500" /> 下载
              </span>
              <span className="flex items-center gap-1">
                <span className="h-2 w-2 rounded-full bg-indigo-500" /> 上传
              </span>
            </div>
          </div>
          <div className="h-44 w-full rounded-xl bg-slate-50 p-2 dark:bg-slate-950/60">
            <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="h-full w-full">
              {history.length > 1 && (
                <>
                  <polyline
                    fill="none"
                    stroke="#10b981"
                    strokeWidth="1.6"
                    vectorEffect="non-scaling-stroke"
                    points={toPoints("down")}
                  />
                  <polyline
                    fill="none"
                    stroke="#6366f1"
                    strokeWidth="1.6"
                    vectorEffect="non-scaling-stroke"
                    points={toPoints("up")}
                  />
                </>
              )}
            </svg>
          </div>
        </div>

        <div className="space-y-4">
          <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
            <div className="mb-3 text-sm font-semibold">代理模式</div>
            <div className="grid grid-cols-3 gap-2">
              {(["rule", "global", "direct"] as const).map((m) => (
                <button
                  key={m}
                  onClick={() => setMode(m)}
                  disabled={busy}
                  className={`rounded-xl py-2 text-xs font-medium transition ${
                    settings?.mode === m
                      ? "bg-indigo-600 text-white shadow-sm"
                      : "bg-slate-100 text-slate-700 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300 dark:hover:bg-slate-700"
                  }`}
                >
                  {m === "rule" ? "规则" : m === "global" ? "全局" : "直连"}
                </button>
              ))}
            </div>

            <div className="mt-4 flex items-center justify-between border-t border-slate-100 pt-3.5 dark:border-slate-800">
              <div className="flex items-center gap-2 text-xs font-medium">
                <ShieldCheck className="h-4 w-4 text-slate-400" />
                TUN 透明代理
              </div>
              <button
                onClick={toggleTun}
                disabled={busy}
                className={`relative h-5 w-9 rounded-full transition ${
                  settings?.tun.enable ? "bg-indigo-600" : "bg-slate-300 dark:bg-slate-700"
                }`}
              >
                <span
                  className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-white transition ${
                    settings?.tun.enable ? "translate-x-4" : ""
                  }`}
                />
              </button>
            </div>
          </div>

          <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
            <div className="mb-1 flex items-center justify-between">
              <span className="text-sm font-semibold">当前激活配置</span>
              <span className="rounded-full bg-indigo-50 px-2 py-0.5 text-[10px] font-medium text-indigo-600 dark:bg-indigo-950/60 dark:text-indigo-300">
                {activeProfile?.type === "collection"
                  ? "组合订阅"
                  : activeProfile?.type === "local"
                  ? "本地"
                  : activeProfile
                  ? "远程"
                  : "未配置"}
              </span>
            </div>
            {activeProfile ? (
              <>
                <div className="truncate text-sm font-medium text-slate-800 dark:text-slate-200">
                  {activeProfile.name}
                </div>
                <div className="mt-2 flex items-center gap-3 text-[11px] text-slate-500">
                  <span>{activeProfile.node_count} 节点</span>
                  {activeProfile.type === "remote" && activeProfile.allow_auto_update && (
                    <span className="inline-flex items-center gap-1">
                      <Clock className="h-3 w-3" />
                      {formatRelativeCountdown(
                        activeProfile.updated_at,
                        activeProfile.update_interval_minutes
                      )}
                    </span>
                  )}
                </div>
                {extra && extra.total > 0 && (
                  <div className="mt-3">
                    <div className="mb-1 flex justify-between text-[11px] text-slate-500">
                      <span>
                        {formatBytes(used)} / {formatBytes(extra.total)}
                      </span>
                      <span>{formatExpire(extra.expire)}</span>
                    </div>
                    <div className="h-1.5 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                      <div
                        className="h-full rounded-full bg-indigo-500"
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                  </div>
                )}
              </>
            ) : (
              <div className="text-xs text-slate-400">前往「配置」页添加或导入订阅</div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
