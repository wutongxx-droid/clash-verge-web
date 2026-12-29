import React, { useEffect, useMemo, useState } from "react";
import { Search, Trash2, X } from "lucide-react";
import { api, clashWsUrl, formatBytes } from "../api";
import type { ClashConnection } from "../types";

export const ConnectionsPage: React.FC<{ instanceId: string }> = ({
  instanceId,
}) => {
  const [conns, setConns] = useState<ClashConnection[]>([]);
  const [totals, setTotals] = useState({ up: 0, down: 0 });
  const [query, setQuery] = useState("");
  const [sortBy, setSortBy] = useState<"download" | "upload" | "time">(
    "download"
  );

  useEffect(() => {
    const ws = new WebSocket(clashWsUrl("connections", instanceId));
    ws.onmessage = (ev) => {
      try {
        const d = JSON.parse(ev.data);
        setConns(Array.isArray(d.connections) ? d.connections : []);
        setTotals({ up: d.uploadTotal || 0, down: d.downloadTotal || 0 });
      } catch {}
    };
    return () => ws.close();
  }, [instanceId]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = conns.filter((c) => {
      if (!q) return true;
      const host = (c.metadata.host || c.metadata.destinationIP || "").toLowerCase();
      const proc = (c.metadata.process || "").toLowerCase();
      const rule = `${c.rule} ${c.rulePayload}`.toLowerCase();
      const chain = (c.chains || []).join(" ").toLowerCase();
      return (
        host.includes(q) || proc.includes(q) || rule.includes(q) || chain.includes(q)
      );
    });
    return [...list].sort((a, b) => {
      if (sortBy === "download") return b.download - a.download;
      if (sortBy === "upload") return b.upload - a.upload;
      return new Date(b.start).getTime() - new Date(a.start).getTime();
    });
  }, [conns, query, sortBy]);

  const closeOne = async (id: string) => {
    await api.clash(
      `connections/${encodeURIComponent(id)}`,
      { method: "DELETE" },
      instanceId
    );
  };

  const closeAll = async () => {
    await api.clash("connections", { method: "DELETE" }, instanceId);
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold tracking-tight">活跃连接</h2>
          <p className="text-xs text-slate-500 tabular-nums">
            当前 {conns.length} 条 · 总下载 {formatBytes(totals.down)} · 总上传{" "}
            {formatBytes(totals.up)}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索域名/节点/规则..."
              className="w-48 rounded-xl border border-slate-200 bg-white py-1.5 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <select
            value={sortBy}
            onChange={(e) => setSortBy(e.target.value as any)}
            className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="download">按下载</option>
            <option value="upload">按上传</option>
            <option value="time">按时间</option>
          </select>
          <button
            onClick={closeAll}
            className="inline-flex items-center gap-1 rounded-xl bg-rose-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-rose-700"
          >
            <Trash2 className="h-3.5 w-3.5" /> 断开全部
          </button>
        </div>
      </div>

      <div className="overflow-x-auto rounded-2xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <table className="w-full min-w-[720px] text-left text-xs">
          <thead className="border-b border-slate-200 bg-slate-50 text-[11px] text-slate-500 dark:border-slate-800 dark:bg-slate-950/60">
            <tr>
              <th className="px-4 py-2.5 font-medium">目标主机</th>
              <th className="px-3 py-2.5 font-medium">网络</th>
              <th className="px-3 py-2.5 font-medium">规则</th>
              <th className="px-3 py-2.5 font-medium">代理链路</th>
              <th className="px-3 py-2.5 text-right font-medium">下载</th>
              <th className="px-3 py-2.5 text-right font-medium">上传</th>
              <th className="px-3 py-2.5 text-right font-medium">操作</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
            {filtered.map((c) => (
              <tr
                key={c.id}
                className="hover:bg-slate-50 dark:hover:bg-slate-800/40"
              >
                <td className="max-w-xs truncate px-4 py-2 font-medium">
                  {c.metadata.host || c.metadata.destinationIP}:
                  {c.metadata.destinationPort}
                </td>
                <td className="px-3 py-2 text-slate-500 uppercase">
                  {c.metadata.network}
                </td>
                <td className="max-w-[180px] truncate px-3 py-2 text-slate-500">
                  {c.rule}
                  {c.rulePayload ? ` (${c.rulePayload})` : ""}
                </td>
                <td className="max-w-[200px] truncate px-3 py-2 text-indigo-600 dark:text-indigo-400">
                  {(c.chains || []).slice().reverse().join(" → ")}
                </td>
                <td className="px-3 py-2 text-right tabular-nums text-emerald-600 dark:text-emerald-400">
                  {formatBytes(c.download)}
                </td>
                <td className="px-3 py-2 text-right tabular-nums text-slate-500">
                  {formatBytes(c.upload)}
                </td>
                <td className="px-3 py-2 text-right">
                  <button
                    onClick={() => closeOne(c.id)}
                    className="rounded-lg p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/50"
                    title="断开"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </td>
              </tr>
            ))}
            {filtered.length === 0 && (
              <tr>
                <td
                  colSpan={7}
                  className="px-4 py-10 text-center text-slate-400"
                >
                  暂无匹配连接
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
};
