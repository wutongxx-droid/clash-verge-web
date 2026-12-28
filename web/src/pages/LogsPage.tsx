import React, { useEffect, useMemo, useRef, useState } from "react";
import { Pause, Play, Search, Trash2 } from "lucide-react";
import { clashWsUrl } from "../api";

interface LogEntry {
  time: string;
  type: string;
  payload: string;
}

export const LogsPage: React.FC = () => {
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [level, setLevel] = useState("info");
  const [query, setQuery] = useState("");
  const [paused, setPaused] = useState(false);
  const pausedRef = useRef(false);
  pausedRef.current = paused;

  useEffect(() => {
    const ws = new WebSocket(clashWsUrl(`logs?level=${level}`));
    ws.onmessage = (ev) => {
      if (pausedRef.current) return;
      try {
        const d = JSON.parse(ev.data);
        setLogs((prev) => [
          {
            time: new Date().toLocaleTimeString("zh-CN"),
            type: d.type || "info",
            payload: d.payload || "",
          },
          ...prev.slice(0, 499),
        ]);
      } catch {}
    };
    return () => ws.close();
  }, [level]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return logs.filter(
      (l) => !q || l.payload.toLowerCase().includes(q) || l.type.includes(q)
    );
  }, [logs, query]);

  const badge = (t: string) => {
    if (t === "error") return "bg-rose-500/20 text-rose-400";
    if (t === "warning") return "bg-amber-500/20 text-amber-300";
    if (t === "debug") return "bg-slate-600/40 text-slate-300";
    return "bg-emerald-500/20 text-emerald-300";
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-xl font-bold tracking-tight">实时日志</h2>
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="过滤关键词..."
              className="w-44 rounded-xl border border-slate-200 bg-white py-1.5 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <select
            value={level}
            onChange={(e) => setLevel(e.target.value)}
            className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="debug">debug</option>
            <option value="info">info</option>
            <option value="warning">warning</option>
            <option value="error">error</option>
          </select>
          <button
            onClick={() => setPaused((p) => !p)}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
          >
            {paused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
            {paused ? "继续" : "暂停"}
          </button>
          <button
            onClick={() => setLogs([])}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
          >
            <Trash2 className="h-3.5 w-3.5" /> 清空
          </button>
        </div>
      </div>

      <div className="mono h-[68vh] overflow-y-auto rounded-2xl border border-slate-800 bg-slate-950 p-3 text-xs leading-5 text-slate-200">
        {filtered.length === 0 ? (
          <div className="py-10 text-center text-slate-500">等待日志流...</div>
        ) : (
          filtered.map((l, i) => (
            <div
              key={i}
              className="flex items-start gap-2 border-b border-slate-900 py-1"
            >
              <span className="shrink-0 text-slate-500">{l.time}</span>
              <span
                className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] uppercase ${badge(
                  l.type
                )}`}
              >
                {l.type}
              </span>
              <span className="break-all">{l.payload}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
};
