import React, { useEffect, useMemo, useState } from "react";
import { RefreshCw, Zap, Search, ChevronDown, ChevronRight, SlidersHorizontal } from "lucide-react";
import { api, formatBytes, formatExpire } from "../api";
import type { ClashProvider, ClashProxy } from "../types";

export const ProxiesPage: React.FC<{
  instanceId: string;
  onManageGroups?: () => void;
}> = ({ instanceId, onManageGroups }) => {
  const [proxies, setProxies] = useState<Record<string, ClashProxy>>({});
  const [providers, setProviders] = useState<Record<string, ClashProvider>>({});
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [query, setQuery] = useState("");
  const [sortBy, setSortBy] = useState<"default" | "delay">("default");
  const [testing, setTesting] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(false);

  const load = async () => {
    setLoading(true);
    try {
      const [pRes, provRes] = await Promise.all([
        api.clash<{ proxies: Record<string, ClashProxy> }>(
          "proxies",
          undefined,
          instanceId
        ),
        api
          .clash<{ providers: Record<string, ClashProvider> }>(
            "providers/proxies",
            undefined,
            instanceId
          )
          .catch(() => ({ providers: {} })),
      ]);
      setProxies(pRes.proxies || {});
      setProviders(provRes.providers || {});
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load().catch(() => {});
  }, [instanceId]);

  const groups = useMemo(() => {
    const order = proxies.GLOBAL?.all || Object.keys(proxies);
    const list: ClashProxy[] = [];
    for (const name of order) {
      const p = proxies[name];
      if (p && p.all && p.all.length > 0 && name !== "GLOBAL") {
        list.push(p);
      }
    }
    if (proxies.GLOBAL?.all?.length) {
      list.push(proxies.GLOBAL);
    }
    return list;
  }, [proxies]);

  const httpProviders = useMemo(
    () =>
      Object.values(providers).filter(
        (p) => p.vehicleType === "HTTP" || p.vehicleType === "File"
      ),
    [providers]
  );

  const lastDelay = (name: string) => {
    const h = proxies[name]?.history;
    if (!h || h.length === 0) return null;
    const d = h[h.length - 1].delay;
    return d > 0 ? d : 0;
  };

  const delayColor = (d: number | null) => {
    if (d === null) return "text-slate-400";
    if (d === 0) return "text-rose-500";
    if (d < 200) return "text-emerald-600 dark:text-emerald-400";
    if (d < 500) return "text-amber-600 dark:text-amber-400";
    return "text-rose-500";
  };

  const selectProxy = async (group: string, name: string) => {
    await api.clash(
      `proxies/${encodeURIComponent(group)}`,
      {
        method: "PUT",
        body: JSON.stringify({ name }),
      },
      instanceId
    );
    setProxies((prev) => ({
      ...prev,
      [group]: { ...prev[group], now: name },
    }));
  };

  const testGroup = async (group: string) => {
    setTesting((p) => ({ ...p, [group]: true }));
    try {
      await api.clash(
        `group/${encodeURIComponent(group)}/delay?url=${encodeURIComponent(
          "https://www.gstatic.com/generate_204"
        )}&timeout=5000`,
        undefined,
        instanceId
      );
      await load();
    } finally {
      setTesting((p) => ({ ...p, [group]: false }));
    }
  };

  const testSingle = async (name: string) => {
    setTesting((p) => ({ ...p, [`n:${name}`]: true }));
    try {
      const res = await api.clash<{ delay: number }>(
        `proxies/${encodeURIComponent(name)}/delay?url=${encodeURIComponent(
          "https://www.gstatic.com/generate_204"
        )}&timeout=5000`,
        undefined,
        instanceId
      );
      setProxies((prev) => ({
        ...prev,
        [name]: {
          ...prev[name],
          history: [
            ...(prev[name]?.history || []),
            { time: new Date().toISOString(), delay: res.delay || 0 },
          ],
        },
      }));
    } catch {
      setProxies((prev) => ({
        ...prev,
        [name]: {
          ...prev[name],
          history: [
            ...(prev[name]?.history || []),
            { time: new Date().toISOString(), delay: 0 },
          ],
        },
      }));
    } finally {
      setTesting((p) => ({ ...p, [`n:${name}`]: false }));
    }
  };

  const refreshProvider = async (name: string) => {
    setTesting((p) => ({ ...p, [`prov:${name}`]: true }));
    try {
      await api.clash(`providers/proxies/${encodeURIComponent(name)}`, {
        method: "PUT",
      });
      await load();
    } finally {
      setTesting((p) => ({ ...p, [`prov:${name}`]: false }));
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-xl font-bold tracking-tight">代理节点</h2>
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-400" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="筛选节点..."
              className="w-44 rounded-xl border border-slate-200 bg-white py-1.5 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-900"
            />
          </div>
          <select
            value={sortBy}
            onChange={(e) => setSortBy(e.target.value as any)}
            className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs outline-none dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="default">默认排序</option>
            <option value="delay">按延迟排序</option>
          </select>
          {onManageGroups && (
            <button
              onClick={onManageGroups}
              className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
            >
              <SlidersHorizontal className="h-3.5 w-3.5 text-indigo-500" />
              管理策略组
            </button>
          )}
          <button
            onClick={load}
            disabled={loading}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新
          </button>
        </div>
      </div>

      {httpProviders.length > 0 && (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {httpProviders.map((prov) => {
            const sub = prov.subscriptionInfo;
            return (
              <div
                key={prov.name}
                className="flex items-center justify-between rounded-2xl border border-slate-200 bg-white px-4 py-3 dark:border-slate-800 dark:bg-slate-900"
              >
                <div className="min-w-0">
                  <div className="truncate text-sm font-semibold">{prov.name}</div>
                  <div className="text-[11px] text-slate-500">
                    {prov.proxies?.length ?? 0} 节点 · {prov.vehicleType}
                    {sub?.Total
                      ? ` · ${formatBytes((sub.Upload || 0) + (sub.Download || 0))}/${formatBytes(
                          sub.Total
                        )} · ${formatExpire(sub.Expire)}`
                      : ""}
                  </div>
                </div>
                <button
                  onClick={() => refreshProvider(prov.name)}
                  className="rounded-lg p-2 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                  title="更新代理提供者"
                >
                  <RefreshCw
                    className={`h-4 w-4 ${
                      testing[`prov:${prov.name}`] ? "animate-spin" : ""
                    }`}
                  />
                </button>
              </div>
            );
          })}
        </div>
      )}

      <div className="space-y-4">
        {groups.map((g) => {
          const isCollapsed = collapsed[g.name];
          let items = (g.all || []).filter((n) =>
            !query.trim() ? true : n.toLowerCase().includes(query.toLowerCase())
          );
          if (sortBy === "delay") {
            items = [...items].sort((a, b) => {
              const da = lastDelay(a);
              const db = lastDelay(b);
              const va = da === null || da === 0 ? 999999 : da;
              const vb = db === null || db === 0 ? 999999 : db;
              return va - vb;
            });
          }
          return (
            <div
              key={g.name}
              className="rounded-2xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900"
            >
              <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
                <button
                  onClick={() =>
                    setCollapsed((p) => ({ ...p, [g.name]: !p[g.name] }))
                  }
                  className="flex min-w-0 items-center gap-2 text-left"
                >
                  {isCollapsed ? (
                    <ChevronRight className="h-4 w-4 text-slate-400" />
                  ) : (
                    <ChevronDown className="h-4 w-4 text-slate-400" />
                  )}
                  <span className="truncate text-sm font-semibold">{g.name}</span>
                  <span className="rounded-md bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                    {g.type}
                  </span>
                  {g.now && (
                    <span className="truncate text-xs text-indigo-600 dark:text-indigo-400">
                      → {g.now}
                    </span>
                  )}
                </button>
                <div className="flex items-center gap-2">
                  <span className="text-[11px] text-slate-400">{items.length}</span>
                  <button
                    onClick={() => testGroup(g.name)}
                    disabled={testing[g.name]}
                    className="inline-flex items-center gap-1 rounded-lg bg-slate-100 px-2.5 py-1 text-[11px] font-medium hover:bg-slate-200 dark:bg-slate-800 dark:hover:bg-slate-700"
                  >
                    <Zap
                      className={`h-3 w-3 ${testing[g.name] ? "animate-pulse text-amber-500" : ""}`}
                    />
                    测速
                  </button>
                </div>
              </div>

              {!isCollapsed && (
                <div className="grid grid-cols-1 gap-2 border-t border-slate-100 p-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 dark:border-slate-800">
                  {items.map((name) => {
                    const node = proxies[name];
                    const selected = g.now === name;
                    const delay = lastDelay(name);
                    return (
                      <div
                        key={name}
                        onClick={() =>
                          g.type === "Selector" || g.type === "select"
                            ? selectProxy(g.name, name)
                            : testSingle(name)
                        }
                        className={`group flex cursor-pointer items-center justify-between gap-2 rounded-xl border px-3 py-2.5 transition ${
                          selected
                            ? "border-indigo-500 bg-indigo-50/70 dark:border-indigo-500 dark:bg-indigo-950/40"
                            : "border-slate-200 bg-slate-50/40 hover:border-slate-300 dark:border-slate-800 dark:bg-slate-950/40 dark:hover:border-slate-700"
                        }`}
                      >
                        <div className="min-w-0">
                          <div className="truncate text-xs font-medium">{name}</div>
                          <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-slate-400">
                            <span>{node?.type || "—"}</span>
                            {node?.udp && <span>UDP</span>}
                          </div>
                        </div>
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            testSingle(name);
                          }}
                          className={`shrink-0 text-[11px] font-medium tabular-nums ${delayColor(
                            delay
                          )}`}
                          title="点击单独测速"
                        >
                          {testing[`n:${name}`]
                            ? "..."
                            : delay === null
                            ? "测速"
                            : delay === 0
                            ? "超时"
                            : `${delay} ms`}
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
