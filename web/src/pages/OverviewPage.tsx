import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  ArrowDown,
  ArrowUp,
  Clock,
  Cpu,
  HardDrive,
  Power,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import {
  api,
  formatBytes,
  formatExpire,
  formatRelativeCountdown,
} from "../api";
import type {
  AppSettings,
  CoreStatus,
  ProfileMeta,
  RankItem,
  TelemetrySummary,
  TrafficPoint,
} from "../types";

interface Props {
  instanceId: string;
  core: CoreStatus | null;
  settings: AppSettings | null;
  onRefreshCore: () => void;
  onRefreshSettings: () => void;
}

const WINDOWS = ["1m", "5m", "15m", "1h", "6h", "24h"] as const;
type TimeWindow = (typeof WINDOWS)[number];

function formatUptime(startedAt?: number | null): string {
  if (!startedAt) return "—";
  const sec = Math.max(0, Math.floor(Date.now() / 1000) - startedAt);
  if (sec < 60) return `${sec}s`;
  if (sec < 3600) return `${Math.floor(sec / 60)}m`;
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  if (h < 24) return `${h}h ${m}m`;
  return `${Math.floor(h / 24)}d ${h % 24}h`;
}

function formatAxisTime(ts: number, win: TimeWindow): string {
  const d = new Date(ts * 1000);
  if (win === "1h" || win === "6h" || win === "24h") {
    return d.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
  }
  return d.toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export const OverviewPage: React.FC<Props> = ({
  instanceId,
  core,
  settings,
  onRefreshCore,
  onRefreshSettings,
}) => {
  const [win, setWin] = useState<TimeWindow>("5m");
  const [points, setPoints] = useState<TrafficPoint[]>([]);
  const [peaks, setPeaks] = useState({ up: 0, down: 0, avgUp: 0, avgDown: 0 });
  const [summary, setSummary] = useState<TelemetrySummary | null>(null);
  const [activeProfile, setActiveProfile] = useState<ProfileMeta | null>(null);
  const [rankTab, setRankTab] = useState<"hosts" | "nodes" | "rules">("hosts");
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const svgRef = useRef<SVGSVGElement | null>(null);

  const loadTelemetry = async (targetWin: TimeWindow) => {
    try {
      const [tr, sum] = await Promise.all([
        api.getTelemetryTraffic(targetWin, instanceId),
        api.getTelemetrySummary(instanceId),
      ]);
      setPoints(tr.points || []);
      setPeaks({
        up: tr.peak_up || 0,
        down: tr.peak_down || 0,
        avgUp: tr.avg_up || 0,
        avgDown: tr.avg_down || 0,
      });
      setSummary(sum);
    } catch {}
  };

  useEffect(() => {
    api
      .listProfiles()
      .then((res) => {
        const p =
          res.profiles.find((x) => x.id === res.active_profile_id) || null;
        setActiveProfile(p);
      })
      .catch(() => {});
  }, [core?.running, instanceId]);

  useEffect(() => {
    loadTelemetry(win);
    const interval = win === "1m" || win === "5m" || win === "15m" ? 2000 : 10000;
    const timer = setInterval(() => loadTelemetry(win), interval);
    return () => clearInterval(timer);
  }, [win, instanceId]);

  const setMode = async (mode: string) => {
    if (!settings) return;
    setBusy(true);
    try {
      await api.clash(
        "configs",
        {
          method: "PATCH",
          body: JSON.stringify({ mode }),
        },
        instanceId
      );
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
      await api.coreRestart(instanceId);
      onRefreshCore();
      setMsg("内核已重启并重新应用配置");
    } catch (e: any) {
      setMsg(e.message);
    } finally {
      setBusy(false);
    }
  };

  // Chart geometry
  const W = 800;
  const H = 220;
  const maxSpeed = useMemo(
    () => Math.max(1024, ...points.map((p) => Math.max(p.up, p.down))) * 1.12,
    [points]
  );

  const coords = useMemo(() => {
    if (points.length === 0) return [];
    return points.map((p, i) => ({
      x: points.length <= 1 ? W : (i / (points.length - 1)) * W,
      yDown: H - (p.down / maxSpeed) * (H - 12) - 4,
      yUp: H - (p.up / maxSpeed) * (H - 12) - 4,
      ...p,
    }));
  }, [points, maxSpeed]);

  const makeLine = (key: "yDown" | "yUp") =>
    coords.map((c) => `${c.x.toFixed(1)},${c[key].toFixed(1)}`).join(" ");

  const makeArea = (key: "yDown" | "yUp") => {
    if (coords.length < 2) return "";
    return `M ${coords[0].x.toFixed(1)},${H} L ${coords
      .map((c) => `${c.x.toFixed(1)},${c[key].toFixed(1)}`)
      .join(" L ")} L ${coords[coords.length - 1].x.toFixed(1)},${H} Z`;
  };

  const hovered =
    hoverIdx !== null && coords[hoverIdx] ? coords[hoverIdx] : null;

  const daily = summary?.daily || [];
  const maxDaily = Math.max(
    1024,
    ...daily.map((d) => d.up + d.down)
  );

  const activeRanks: RankItem[] =
    rankTab === "hosts"
      ? summary?.top_hosts || []
      : rankTab === "nodes"
      ? summary?.top_nodes || []
      : summary?.top_rules || [];
  const maxRankTotal = Math.max(1, ...activeRanks.map((r) => r.total));

  const extra = activeProfile?.extra;
  const used = (extra?.upload || 0) + (extra?.download || 0);
  const pct =
    extra && extra.total > 0 ? Math.min(100, (used / extra.total) * 100) : 0;

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold tracking-tight">首页总览</h2>
          <div className="mt-0.5 flex flex-wrap items-center gap-2 text-xs text-slate-500 dark:text-slate-400">
            <span>{core?.version || "Mihomo 未检测到内核"}</span>
            <span>·</span>
            <span className="inline-flex items-center gap-1">
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  summary?.ws_connected ? "bg-emerald-500" : "bg-amber-500"
                }`}
              />
              {summary?.ws_connected ? "遥测实时同步中" : "遥测重连中"}
            </span>
          </div>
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
                if (core?.running) await api.coreStop(instanceId);
                else await api.coreStart(instanceId);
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

      {/* KPI cards */}
      <div className="grid grid-cols-2 gap-3.5 lg:grid-cols-4">
        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center justify-between text-xs text-slate-500">
            <span className="flex items-center gap-1">
              <ArrowDown className="h-3.5 w-3.5 text-emerald-500" /> 下载速率
            </span>
            <span className="text-[10px] text-slate-400">
              峰值 {formatBytes(peaks.down)}/s
            </span>
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {formatBytes(summary?.current_down || 0)}/s
          </div>
          <div className="mt-1 flex justify-between text-[11px] text-slate-400 tabular-nums">
            <span>今日 {formatBytes(summary?.today.down || 0)}</span>
            <span>会话 {formatBytes(summary?.download_total || 0)}</span>
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center justify-between text-xs text-slate-500">
            <span className="flex items-center gap-1">
              <ArrowUp className="h-3.5 w-3.5 text-indigo-500" /> 上传速率
            </span>
            <span className="text-[10px] text-slate-400">
              峰值 {formatBytes(peaks.up)}/s
            </span>
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {formatBytes(summary?.current_up || 0)}/s
          </div>
          <div className="mt-1 flex justify-between text-[11px] text-slate-400 tabular-nums">
            <span>今日 {formatBytes(summary?.today.up || 0)}</span>
            <span>会话 {formatBytes(summary?.upload_total || 0)}</span>
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <HardDrive className="h-3.5 w-3.5 text-amber-500" /> 内核内存
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {formatBytes(summary?.memory_inuse || 0)}
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            运行时长 {formatUptime(core?.started_at)}
          </div>
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="flex items-center gap-1.5 text-xs text-slate-500">
            <Cpu className="h-3.5 w-3.5 text-sky-500" /> 活跃连接 / 端口
          </div>
          <div className="mt-1.5 text-xl font-bold tabular-nums">
            {summary?.conn_count ?? 0}{" "}
            <span className="text-xs font-normal text-slate-400">
              · :{core?.mixed_port ?? settings?.mixed_port ?? 17890}
            </span>
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            Mixed · {settings?.allow_lan ? "局域网已开放" : "仅本机"}
          </div>
        </div>
      </div>

      {/* Main Chart + Quick Controls */}
      <div className="grid gap-4 lg:grid-cols-3">
        <div className="rounded-2xl border border-slate-200 bg-white p-5 lg:col-span-2 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div>
              <div className="flex items-center gap-2 text-sm font-semibold">
                <Activity className="h-4 w-4 text-indigo-500" />
                实时流量监控
              </div>
              <div className="mt-0.5 flex flex-wrap gap-3 text-[11px] text-slate-400 tabular-nums">
                <span>均下载 {formatBytes(peaks.avgDown)}/s</span>
                <span>均上传 {formatBytes(peaks.avgUp)}/s</span>
                <span>{points.length} 采样点</span>
              </div>
            </div>
            <div className="inline-flex rounded-xl border border-slate-200 bg-slate-50 p-0.5 dark:border-slate-700 dark:bg-slate-950">
              {WINDOWS.map((w) => (
                <button
                  key={w}
                  onClick={() => setWin(w)}
                  className={`rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                    win === w
                      ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-800 dark:text-indigo-300"
                      : "text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                  }`}
                >
                  {w}
                </button>
              ))}
            </div>
          </div>

          <div className="relative flex gap-2">
            {/* Y-axis scale */}
            <div className="flex w-16 shrink-0 flex-col justify-between py-1 text-right text-[10px] text-slate-400 tabular-nums">
              <span>{formatBytes(maxSpeed)}/s</span>
              <span>{formatBytes(maxSpeed / 2)}/s</span>
              <span>0 B/s</span>
            </div>

            <div className="relative flex-1">
              <svg
                ref={svgRef}
                viewBox={`0 0 ${W} ${H}`}
                preserveAspectRatio="none"
                className="h-52 w-full cursor-crosshair rounded-xl bg-slate-50/70 dark:bg-slate-950/60"
                onMouseMove={(e) => {
                  if (!svgRef.current || coords.length === 0) return;
                  const rect = svgRef.current.getBoundingClientRect();
                  const ratio = Math.max(
                    0,
                    Math.min(1, (e.clientX - rect.left) / rect.width)
                  );
                  setHoverIdx(Math.round(ratio * (coords.length - 1)));
                }}
                onMouseLeave={() => setHoverIdx(null)}
              >
                <defs>
                  <linearGradient id="gradDown" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor="#10b981" stopOpacity="0.32" />
                    <stop offset="100%" stopColor="#10b981" stopOpacity="0.02" />
                  </linearGradient>
                  <linearGradient id="gradUp" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor="#6366f1" stopOpacity="0.28" />
                    <stop offset="100%" stopColor="#6366f1" stopOpacity="0.02" />
                  </linearGradient>
                </defs>

                {/* Gridlines */}
                {[0.25, 0.5, 0.75].map((f) => (
                  <line
                    key={f}
                    x1={0}
                    x2={W}
                    y1={H * f}
                    y2={H * f}
                    stroke="currentColor"
                    strokeOpacity="0.08"
                    strokeDasharray="4 4"
                    vectorEffect="non-scaling-stroke"
                  />
                ))}

                {coords.length > 1 && (
                  <>
                    <path d={makeArea("yDown")} fill="url(#gradDown)" />
                    <path d={makeArea("yUp")} fill="url(#gradUp)" />
                    <polyline
                      fill="none"
                      stroke="#10b981"
                      strokeWidth="2"
                      vectorEffect="non-scaling-stroke"
                      points={makeLine("yDown")}
                    />
                    <polyline
                      fill="none"
                      stroke="#6366f1"
                      strokeWidth="2"
                      vectorEffect="non-scaling-stroke"
                      points={makeLine("yUp")}
                    />
                  </>
                )}

                {hovered && (
                  <line
                    x1={hovered.x}
                    x2={hovered.x}
                    y1={0}
                    y2={H}
                    stroke="#64748b"
                    strokeWidth="1"
                    strokeDasharray="3 3"
                    vectorEffect="non-scaling-stroke"
                  />
                )}
              </svg>

              {hovered && (
                <div
                  className="pointer-events-none absolute top-2 z-10 rounded-xl border border-slate-200 bg-white/95 px-2.5 py-1.5 text-[11px] shadow-lg backdrop-blur dark:border-slate-700 dark:bg-slate-900/95"
                  style={{
                    left: `${Math.min(72, Math.max(2, (hovered.x / W) * 100))}%`,
                  }}
                >
                  <div className="mb-0.5 text-[10px] text-slate-400">
                    {formatAxisTime(hovered.ts, win)}
                  </div>
                  <div className="flex items-center gap-1.5 text-emerald-600 tabular-nums dark:text-emerald-400">
                    <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                    {formatBytes(hovered.down)}/s
                  </div>
                  <div className="flex items-center gap-1.5 text-indigo-600 tabular-nums dark:text-indigo-400">
                    <span className="h-1.5 w-1.5 rounded-full bg-indigo-500" />
                    {formatBytes(hovered.up)}/s
                  </div>
                </div>
              )}

              {/* X-axis timestamps */}
              <div className="mt-1 flex justify-between text-[10px] text-slate-400 tabular-nums">
                <span>
                  {coords.length > 0 ? formatAxisTime(coords[0].ts, win) : "—"}
                </span>
                <span>
                  {coords.length > 2
                    ? formatAxisTime(
                        coords[Math.floor(coords.length / 2)].ts,
                        win
                      )
                    : ""}
                </span>
                <span>
                  {coords.length > 0
                    ? formatAxisTime(coords[coords.length - 1].ts, win)
                    : "—"}
                </span>
              </div>
            </div>
          </div>
        </div>

        {/* Right column: Mode/TUN + Active Profile */}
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
                  settings?.tun.enable
                    ? "bg-indigo-600"
                    : "bg-slate-300 dark:bg-slate-700"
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
                  {activeProfile.type === "remote" &&
                    activeProfile.allow_auto_update && (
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
              <div className="text-xs text-slate-400">
                前往「配置」页添加或导入订阅
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Bottom row: Top Traffic Breakdown + 30-day Daily Bars */}
      <div className="grid gap-4 lg:grid-cols-2">
        <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <span className="text-sm font-semibold">活跃流量排行</span>
            <div className="inline-flex rounded-xl border border-slate-200 bg-slate-50 p-0.5 dark:border-slate-700 dark:bg-slate-950">
              {(
                [
                  ["hosts", "域名"],
                  ["nodes", "节点"],
                  ["rules", "规则"],
                ] as const
              ).map(([k, label]) => (
                <button
                  key={k}
                  onClick={() => setRankTab(k)}
                  className={`rounded-lg px-2.5 py-1 text-[11px] font-medium ${
                    rankTab === k
                      ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-800 dark:text-indigo-300"
                      : "text-slate-500"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {activeRanks.length === 0 ? (
            <div className="py-10 text-center text-xs text-slate-400">
              当前暂无活跃连接流量
            </div>
          ) : (
            <div className="space-y-2.5">
              {activeRanks.slice(0, 8).map((item) => {
                const w = Math.max(3, (item.total / maxRankTotal) * 100);
                return (
                  <div key={item.name}>
                    <div className="mb-1 flex items-center justify-between gap-2 text-xs">
                      <span className="mono min-w-0 truncate" title={item.name}>
                        {item.name}
                      </span>
                      <span className="shrink-0 text-[11px] text-slate-500 tabular-nums">
                        {formatBytes(item.total)} ({item.count})
                      </span>
                    </div>
                    <div className="h-1.5 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                      <div
                        className="h-full rounded-full bg-gradient-to-r from-emerald-500 to-indigo-500"
                        style={{ width: `${w}%` }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <span className="text-sm font-semibold">近 30 天每日流量</span>
            <span className="text-[11px] text-slate-400 tabular-nums">
              已记录 {daily.length} 天
            </span>
          </div>
          {daily.length === 0 ? (
            <div className="py-10 text-center text-xs text-slate-400">
              流量统计持久化中，产生流量后自动累积
            </div>
          ) : (
            <div className="flex h-44 items-end gap-1.5 rounded-xl bg-slate-50/70 p-3 dark:bg-slate-950/60">
              {daily.slice(-30).map((d) => {
                const total = d.up + d.down;
                const h = Math.max(4, (total / maxDaily) * 100);
                return (
                  <div
                    key={d.date}
                    className="group relative flex h-full flex-1 flex-col justify-end"
                    title={`${d.date}\n下载 ${formatBytes(d.down)}\n上传 ${formatBytes(d.up)}`}
                  >
                    <div
                      className="w-full rounded-t bg-indigo-500/80 transition group-hover:bg-indigo-600"
                      style={{ height: `${h}%` }}
                    />
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
