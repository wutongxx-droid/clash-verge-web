import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Copy,
  Download,
  Pause,
  Play,
  RefreshCw,
  Search,
  Trash2,
  WrapText,
} from "lucide-react";
import { api, clashWsUrl } from "../api";
import type { LogRecord } from "../types";

const LEVELS = ["all", "debug", "info", "warning", "error"] as const;
type LogLevel = (typeof LEVELS)[number];

function formatClock(ts: number): string {
  return new Date(ts * 1000).toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

function highlightText(text: string, query: string, useRegex: boolean): React.ReactNode {
  if (!query.trim()) return text;
  try {
    const re = useRegex
      ? new RegExp(`(${query})`, "gi")
      : new RegExp(`(${query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})`, "gi");
    const parts = text.split(re);
    return parts.map((p, i) =>
      i % 2 === 1 ? (
        <mark
          key={i}
          className="rounded bg-amber-400/35 px-0.5 text-amber-200"
        >
          {p}
        </mark>
      ) : (
        p
      )
    );
  } catch {
    return text;
  }
}

export const LogsPage: React.FC<{ instanceId: string }> = ({ instanceId }) => {
  const [source, setSource] = useState<"mihomo" | "process">("mihomo");
  const [logs, setLogs] = useState<LogRecord[]>([]);
  const [level, setLevel] = useState<LogLevel>("all");
  const [query, setQuery] = useState("");
  const [useRegex, setUseRegex] = useState(false);
  const [paused, setPaused] = useState(false);
  const [bufferedCount, setBufferedCount] = useState(0);
  const [wrap, setWrap] = useState(true);
  const [wsState, setWsState] = useState<"connected" | "reconnecting" | "off">(
    "off"
  );
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const pausedRef = useRef(false);
  pausedRef.current = paused;
  const pendingRef = useRef<LogRecord[]>([]);
  const idRef = useRef(1000000);

  const loadHistory = async (src: "mihomo" | "process") => {
    setLoading(true);
    try {
      const res = await api.getLogsHistory({
        source: src,
        level: "all",
        limit: 1000,
        instance: instanceId,
      });
      setLogs(res.logs || []);
      pendingRef.current = [];
      setBufferedCount(0);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadHistory(source).catch(() => {});
  }, [source, instanceId]);

  // Live WebSocket with auto-reconnect (only for mihomo live source)
  useEffect(() => {
    if (source !== "mihomo") {
      setWsState("off");
      return;
    }
    let closed = false;
    let ws: WebSocket | null = null;
    let retryTimer: number | null = null;

    const connect = () => {
      if (closed) return;
      ws = new WebSocket(clashWsUrl("logs?level=debug", instanceId));
      ws.onopen = () => setWsState("connected");
      ws.onmessage = (ev) => {
        try {
          const d = JSON.parse(ev.data);
          const rec: LogRecord = {
            id: ++idRef.current,
            ts: Math.floor(Date.now() / 1000),
            level: d.type || "info",
            payload: d.payload || "",
          };
          if (!rec.payload) return;
          if (pausedRef.current) {
            pendingRef.current = [rec, ...pendingRef.current].slice(0, 500);
            setBufferedCount(pendingRef.current.length);
          } else {
            setLogs((prev) => [rec, ...prev.slice(0, 1999)]);
          }
        } catch {}
      };
      ws.onclose = () => {
        if (closed) return;
        setWsState("reconnecting");
        retryTimer = window.setTimeout(connect, 2000);
      };
      ws.onerror = () => ws?.close();
    };

    connect();
    return () => {
      closed = true;
      if (retryTimer) clearTimeout(retryTimer);
      ws?.close();
    };
  }, [source, instanceId]);

  const counts = useMemo(() => {
    const c = { all: logs.length, debug: 0, info: 0, warning: 0, error: 0 };
    for (const l of logs) {
      if (l.level === "debug") c.debug++;
      else if (l.level === "info") c.info++;
      else if (l.level === "warning") c.warning++;
      else if (l.level === "error") c.error++;
    }
    return c;
  }, [logs]);

  const filtered = useMemo(() => {
    let re: RegExp | null = null;
    if (query.trim() && useRegex) {
      try {
        re = new RegExp(query.trim(), "i");
      } catch {
        re = null;
      }
    }
    const q = query.trim().toLowerCase();
    return logs.filter((l) => {
      if (level !== "all" && l.level !== level) return false;
      if (!q) return true;
      if (useRegex && re) return re.test(l.payload);
      return l.payload.toLowerCase().includes(q) || l.level.includes(q);
    });
  }, [logs, level, query, useRegex]);

  const togglePause = () => {
    if (paused) {
      if (pendingRef.current.length > 0) {
        setLogs((prev) => [...pendingRef.current, ...prev].slice(0, 2000));
        pendingRef.current = [];
        setBufferedCount(0);
      }
      setPaused(false);
    } else {
      setPaused(true);
    }
  };

  const clearAll = async () => {
    await api.clearLogs(source, instanceId);
    setLogs([]);
    pendingRef.current = [];
    setBufferedCount(0);
  };

  const copyText = async (text: string, key: string) => {
    await navigator.clipboard.writeText(text);
    setCopiedId(key);
    setTimeout(() => setCopiedId(null), 1500);
  };

  const badge = (t: string) => {
    if (t === "error") return "bg-rose-500/20 text-rose-300";
    if (t === "warning") return "bg-amber-500/20 text-amber-300";
    if (t === "debug") return "bg-slate-600/40 text-slate-300";
    return "bg-emerald-500/20 text-emerald-300";
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2.5">
            <h2 className="text-xl font-bold tracking-tight">日志中心</h2>
            {source === "mihomo" && (
              <span
                className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium ${
                  paused
                    ? "bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300"
                    : wsState === "connected"
                    ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                    : "bg-slate-100 text-slate-500 dark:bg-slate-800"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    paused
                      ? "bg-amber-500"
                      : wsState === "connected"
                      ? "bg-emerald-500"
                      : "bg-slate-400"
                  }`}
                />
                {paused
                  ? `已暂停${bufferedCount ? ` (+${bufferedCount})` : ""}`
                  : wsState === "connected"
                  ? "实时连接"
                  : "重连中..."}
              </span>
            )}
          </div>
          <p className="text-xs text-slate-500">
            SQLite 磁盘持久化（info+ 保留 10000 条 / debug 1000 条），切页与重启均不丢失
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex rounded-xl border border-slate-200 bg-white p-0.5 dark:border-slate-800 dark:bg-slate-900">
            <button
              onClick={() => setSource("mihomo")}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium ${
                source === "mihomo"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              内核日志
            </button>
            <button
              onClick={() => setSource("process")}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium ${
                source === "process"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              启动 / 进程日志
            </button>
          </div>
          <button
            onClick={() => loadHistory(source)}
            disabled={loading}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
            title="重新拉取历史"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
          {source === "mihomo" && (
            <button
              onClick={togglePause}
              className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
            >
              {paused ? (
                <Play className="h-3.5 w-3.5" />
              ) : (
                <Pause className="h-3.5 w-3.5" />
              )}
              {paused ? "继续" : "暂停"}
            </button>
          )}
          <button
            onClick={() => setWrap((w) => !w)}
            className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1.5 text-xs font-medium ${
              wrap
                ? "border-indigo-300 bg-indigo-50 text-indigo-700 dark:border-indigo-800 dark:bg-indigo-950/50 dark:text-indigo-300"
                : "border-slate-200 bg-white dark:border-slate-700 dark:bg-slate-900"
            }`}
            title="切换自动换行"
          >
            <WrapText className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={() =>
              copyText(
                filtered
                  .map((l) => `[${formatClock(l.ts)}] [${l.level}] ${l.payload}`)
                  .join("\n"),
                "__all__"
              )
            }
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
            title="复制当前筛选结果"
          >
            {copiedId === "__all__" ? (
              <Check className="h-3.5 w-3.5 text-emerald-500" />
            ) : (
              <Copy className="h-3.5 w-3.5" />
            )}
          </button>
          <a
            href={`/api/logs/download?source=${source}&instance=${encodeURIComponent(
              instanceId
            )}`}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
            title="下载 .log 文件"
          >
            <Download className="h-3.5 w-3.5" />
          </a>
          <button
            onClick={clearAll}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium hover:text-rose-600 dark:border-slate-700 dark:bg-slate-900"
            title="清空"
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Filter row */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap gap-1.5">
          {LEVELS.map((lv) => (
            <button
              key={lv}
              onClick={() => setLevel(lv)}
              className={`rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                level === lv
                  ? "bg-indigo-600 text-white"
                  : "border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-800 dark:bg-slate-900 dark:text-slate-300"
              }`}
            >
              {lv === "all" ? "全部" : lv.toUpperCase()}{" "}
              <span className="opacity-70 tabular-nums">{counts[lv]}</span>
            </button>
          ))}
        </div>

        <div className="flex items-center gap-1.5">
          <div className="relative">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={useRegex ? "正则过滤..." : "关键词过滤..."}
              className="mono w-56 rounded-xl border border-slate-200 bg-white py-1.5 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <button
            onClick={() => setUseRegex((r) => !r)}
            className={`mono rounded-xl border px-2.5 py-1.5 text-xs font-medium ${
              useRegex
                ? "border-indigo-400 bg-indigo-50 text-indigo-700 dark:border-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300"
                : "border-slate-200 bg-white text-slate-500 dark:border-slate-700 dark:bg-slate-900"
            }`}
            title="启用正则表达式"
          >
            .*
          </button>
        </div>
      </div>

      {/* Log stream */}
      <div className="mono h-[66vh] overflow-auto rounded-2xl border border-slate-800 bg-slate-950 p-3 text-xs leading-5 text-slate-200">
        {filtered.length === 0 ? (
          <div className="py-12 text-center text-slate-500">
            {logs.length === 0 ? "暂无日志记录" : "无匹配日志"}
          </div>
        ) : (
          filtered.map((l) => {
            const key = `${l.id}`;
            const isConn =
              l.payload.startsWith("[TCP]") || l.payload.startsWith("[UDP]");
            return (
              <div
                key={key}
                className="group flex items-start gap-2 border-b border-slate-900/90 px-1 py-1 hover:bg-slate-900/60"
              >
                <span className="shrink-0 text-[11px] text-slate-500 tabular-nums">
                  {formatClock(l.ts)}
                </span>
                <span
                  className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium uppercase ${badge(
                    l.level
                  )}`}
                >
                  {l.level}
                </span>
                {isConn && (
                  <span
                    className={`shrink-0 rounded px-1 py-0.5 text-[10px] ${
                      l.payload.startsWith("[TCP]")
                        ? "bg-sky-500/20 text-sky-300"
                        : "bg-violet-500/20 text-violet-300"
                    }`}
                  >
                    {l.payload.slice(1, 4)}
                  </span>
                )}
                <span
                  className={`min-w-0 flex-1 ${
                    wrap ? "break-all whitespace-pre-wrap" : "whitespace-nowrap"
                  }`}
                >
                  {highlightText(
                    isConn ? l.payload.slice(6) : l.payload,
                    query,
                    useRegex
                  )}
                </span>
                <button
                  onClick={() => copyText(l.payload, key)}
                  className="shrink-0 rounded p-0.5 text-slate-500 opacity-0 transition hover:text-slate-200 group-hover:opacity-100"
                  title="复制此行"
                >
                  {copiedId === key ? (
                    <Check className="h-3.5 w-3.5 text-emerald-400" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
