import React, { useEffect, useMemo, useState } from "react";
import { RefreshCw, Search } from "lucide-react";
import { api } from "../api";
import type { ClashRule, ClashRuleProvider } from "../types";

export const RulesPage: React.FC = () => {
  const [rules, setRules] = useState<ClashRule[]>([]);
  const [providers, setProviders] = useState<ClashRuleProvider[]>([]);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);

  const load = async () => {
    setLoading(true);
    try {
      const [rRes, pRes] = await Promise.all([
        api.clash<{ rules: ClashRule[] }>("rules"),
        api.clash<{ providers: Record<string, ClashRuleProvider> }>(
          "providers/rules"
        ),
      ]);
      setRules(rRes.rules || []);
      setProviders(Object.values(pRes.providers || {}));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load().catch(() => {});
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return rules
      .filter((r) =>
        !q
          ? true
          : r.type.toLowerCase().includes(q) ||
            r.payload.toLowerCase().includes(q) ||
            r.proxy.toLowerCase().includes(q)
      )
      .slice(0, 500);
  }, [rules, query]);

  const refreshProv = async (name: string) => {
    await api.clash(`providers/rules/${encodeURIComponent(name)}`, {
      method: "PUT",
    });
    await load();
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold tracking-tight">分流规则</h2>
          <p className="text-xs text-slate-500">
            共 {rules.length} 条规则{rules.length > 500 ? "（最多展示前 500 条）" : ""}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <div className="relative">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索规则/目标/策略..."
              className="w-52 rounded-xl border border-slate-200 bg-white py-1.5 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <button
            onClick={load}
            disabled={loading}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新
          </button>
        </div>
      </div>

      {providers.length > 0 && (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {providers.map((p) => (
            <div
              key={p.name}
              className="flex items-center justify-between rounded-2xl border border-slate-200 bg-white px-4 py-3 dark:border-slate-800 dark:bg-slate-900"
            >
              <div>
                <div className="text-sm font-semibold">{p.name}</div>
                <div className="text-[11px] text-slate-500">
                  {p.ruleCount} 条 · {p.behavior} · {p.vehicleType}
                </div>
              </div>
              <button
                onClick={() => refreshProv(p.name)}
                className="rounded-lg p-2 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <RefreshCw className="h-4 w-4" />
              </button>
            </div>
          ))}
        </div>
      )}

      <div className="overflow-x-auto rounded-2xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <table className="w-full text-left text-xs">
          <thead className="border-b border-slate-200 bg-slate-50 text-[11px] text-slate-500 dark:border-slate-800 dark:bg-slate-950/60">
            <tr>
              <th className="w-36 px-4 py-2.5 font-medium">类型</th>
              <th className="px-3 py-2.5 font-medium">匹配内容</th>
              <th className="w-40 px-4 py-2.5 font-medium">策略</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
            {filtered.map((r, i) => (
              <tr key={i} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                <td className="mono px-4 py-2 text-[11px] font-medium text-indigo-600 dark:text-indigo-400">
                  {r.type}
                </td>
                <td className="mono max-w-md truncate px-3 py-2 text-[11px]">
                  {r.payload || "—"}
                </td>
                <td className="px-4 py-2 font-medium">{r.proxy}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
};
