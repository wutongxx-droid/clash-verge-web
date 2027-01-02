import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  Copy,
  Edit3,
  EyeOff,
  ListFilter,
  Plus,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  Zap,
} from "lucide-react";
import { api } from "../api";
import type {
  CustomGroupConfig,
  CustomGroupItem,
  CustomGroupPreset,
  CustomGroupPreview,
  GroupCandidatesResponse,
} from "../types";
import { Modal } from "../components/Modal";

const DEFAULT_EXCLUDE =
  "(?i)(剩余流量|套餐到期|官网|失联|防丢|过期|到期|流量|重置|地址|群组|通知|客服)";

const PROTOCOLS = [
  "vless",
  "anytls",
  "ss",
  "trojan",
  "vmess",
  "hysteria2",
  "tuic",
  "wireguard",
];

type ModalTab = "basic" | "members" | "probe" | "scope";

interface LiveProxyInfo {
  now?: string;
  history?: { delay?: number }[];
}

export const GroupsPage: React.FC<{
  instanceId: string;
  onCoreChanged: () => void;
}> = ({ instanceId, onCoreChanged }) => {
  const [items, setItems] = useState<CustomGroupItem[]>([]);
  const [presets, setPresets] = useState<CustomGroupPreset[]>([]);
  const [cands, setCands] = useState<GroupCandidatesResponse | null>(null);
  const [liveProxies, setLiveProxies] = useState<Record<string, LiveProxyInfo>>({});
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [toast, setToast] = useState<{ type: "ok" | "err"; text: string } | null>(
    null
  );
  const [showPresets, setShowPresets] = useState(true);

  const [modalOpen, setModalOpen] = useState(false);
  const [modalTab, setModalTab] = useState<ModalTab>("basic");
  const [editing, setEditing] = useState<Partial<CustomGroupConfig>>({});
  const [preview, setPreview] = useState<CustomGroupPreview | null>(null);
  const [previewErr, setPreviewErr] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [nodeSearch, setNodeSearch] = useState("");
  const [nodeFilterSource, setNodeFilterSource] = useState("");
  const [nodeFilterProto, setNodeFilterProto] = useState("");

  const notify = (type: "ok" | "err", text: string) => {
    setToast({ type, text });
    setTimeout(() => setToast(null), 4000);
  };

  const load = async () => {
    const [gList, pList, cResp] = await Promise.all([
      api.listCustomGroups(),
      api.listCustomGroupPresets(),
      api.getGroupCandidates(),
    ]);
    setItems(gList);
    setPresets(pList);
    setCands(cResp);

    try {
      const lp = await api.clash<{ proxies?: Record<string, LiveProxyInfo> }>(
        "proxies",
        undefined,
        instanceId
      );
      setLiveProxies(lp.proxies || {});
    } catch {
      setLiveProxies({});
    }
  };

  useEffect(() => {
    load().catch((e) => notify("err", e.message));
  }, [instanceId]);

  useEffect(() => {
    if (!modalOpen) return;
    const timer = setTimeout(async () => {
      try {
        const res = await api.previewCustomGroup({
          name: editing.name || "preview",
          group_type: editing.group_type || "url-test",
          pattern: editing.pattern || "",
          exclude: editing.exclude || "",
          is_regex: !!editing.is_regex,
          include_all: !!editing.include_all,
          source_ids: editing.source_ids || [],
          protocols: editing.protocols || [],
          include_groups: editing.include_groups || [],
          manual_nodes: editing.manual_nodes || [],
          member_order: editing.member_order || [],
        });
        setPreview(res);
        setPreviewErr(null);
      } catch (e: unknown) {
        setPreview(null);
        setPreviewErr(e instanceof Error ? e.message : String(e));
      }
    }, 200);
    return () => clearTimeout(timer);
  }, [
    modalOpen,
    editing.name,
    editing.group_type,
    editing.pattern,
    editing.exclude,
    editing.is_regex,
    editing.include_all,
    JSON.stringify(editing.source_ids || []),
    JSON.stringify(editing.protocols || []),
    JSON.stringify(editing.include_groups || []),
    JSON.stringify(editing.manual_nodes || []),
    JSON.stringify(editing.member_order || []),
  ]);

  const takeover = !!cands?.groups_takeover;

  const openNew = () => {
    setEditing({
      name: "",
      enabled: true,
      group_type: "url-test",
      pattern: "",
      exclude: DEFAULT_EXCLUDE,
      is_regex: false,
      include_all: false,
      source_ids: [],
      protocols: [],
      include_groups: [],
      manual_nodes: [],
      member_order: [],
      strategy: "",
      hidden: false,
      inject_into_select: !takeover,
      inject_targets: [],
      is_default_match: false,
      scope_instance_ids: [],
      scope_profile_ids: [],
      url: "https://cp.cloudflare.com/generate_204",
      interval: 120,
      tolerance: 30,
      lazy: true,
      timeout: 3000,
      max_failed_times: 2,
      expected_status: "204",
      interrupt_exist_connections: false,
      idle_timeout: 0,
    });
    setModalTab("basic");
    setNodeSearch("");
    setNodeFilterSource("");
    setNodeFilterProto("");
    setPreview(null);
    setPreviewErr(null);
    setModalOpen(true);
  };

  const openEdit = (g: CustomGroupConfig) => {
    setEditing({
      ...g,
      source_ids: [...(g.source_ids || [])],
      protocols: [...(g.protocols || [])],
      include_groups: [...(g.include_groups || [])],
      manual_nodes: [...(g.manual_nodes || [])],
      member_order: [...(g.member_order || [])],
      inject_targets: [...(g.inject_targets || [])],
      scope_instance_ids: [...(g.scope_instance_ids || [])],
      scope_profile_ids: [...(g.scope_profile_ids || [])],
    });
    setModalTab("basic");
    setNodeSearch("");
    setNodeFilterSource("");
    setNodeFilterProto("");
    setPreview(null);
    setPreviewErr(null);
    setModalOpen(true);
  };

  const openClone = (g: CustomGroupConfig) => {
    const cloned = {
      ...g,
      id: undefined,
      name: `${g.name} 副本`,
      is_default_match: false,
      source_ids: [...(g.source_ids || [])],
      protocols: [...(g.protocols || [])],
      include_groups: [...(g.include_groups || [])],
      manual_nodes: [...(g.manual_nodes || [])],
      member_order: [...(g.member_order || [])],
      inject_targets: [...(g.inject_targets || [])],
      scope_instance_ids: [...(g.scope_instance_ids || [])],
      scope_profile_ids: [...(g.scope_profile_ids || [])],
    };
    setEditing(cloned);
    setModalTab("basic");
    setModalOpen(true);
  };

  const intervalInvalid =
    editing.group_type !== "select" &&
    (!Number.isFinite(Number(editing.interval)) ||
      Number(editing.interval) < 30);

  const save = async () => {
    if (intervalInvalid || !editing.name?.trim()) return;
    setSaving(true);
    try {
      if (editing.id) {
        await api.updateCustomGroup(editing.id, editing as CustomGroupConfig);
        notify("ok", `已更新策略组「${editing.name}」并下发`);
      } else {
        await api.createCustomGroup(editing);
        notify("ok", `已创建策略组「${editing.name}」并下发`);
      }
      setModalOpen(false);
      await load();
      onCoreChanged();
    } catch (e: unknown) {
      notify("err", e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  const moveGroup = async (idx: number, dir: -1 | 1) => {
    const target = idx + dir;
    if (target < 0 || target >= items.length) return;
    const ids = items.map((x) => x.group.id);
    const [moved] = ids.splice(idx, 1);
    ids.splice(target, 0, moved);
    try {
      await api.reorderCustomGroups(ids);
      await load();
      onCoreChanged();
    } catch (e: unknown) {
      notify("err", e instanceof Error ? e.message : String(e));
    }
  };

  const toggleArr = (arr: string[] | undefined, value: string): string[] => {
    const cur = arr || [];
    return cur.includes(value) ? cur.filter((x) => x !== value) : [...cur, value];
  };

  const moveMember = (member: string, dir: -1 | 1) => {
    const base = preview?.matched_nodes || [];
    if (base.length === 0) return;
    const idx = base.indexOf(member);
    const dst = idx + dir;
    if (idx < 0 || dst < 0 || dst >= base.length) return;
    const next = [...base];
    const [m] = next.splice(idx, 1);
    next.splice(dst, 0, m);
    setEditing({ ...editing, member_order: next });
  };

  const filteredCandidates = useMemo(() => {
    const q = nodeSearch.trim().toLowerCase();
    return (cands?.nodes || []).filter((n) => {
      if (nodeFilterSource && n.source_id !== nodeFilterSource) return false;
      if (nodeFilterProto && n.protocol !== nodeFilterProto) return false;
      if (q && !n.name.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [cands?.nodes, nodeSearch, nodeFilterSource, nodeFilterProto]);

  const selectableGroupNames = useMemo(() => {
    const set = new Set<string>(["DIRECT", "REJECT"]);
    for (const g of cands?.existing_groups || []) {
      if (g !== editing.name) set.add(g);
    }
    for (const it of items) {
      if (it.group.name !== editing.name) set.add(it.group.name);
    }
    return Array.from(set);
  }, [cands?.existing_groups, items, editing.name]);

  const injectTargetOptions = useMemo(() => {
    const set = new Set<string>(["手动选择"]);
    for (const g of cands?.existing_groups || []) {
      if (g !== editing.name) set.add(g);
    }
    for (const it of items) {
      if (it.group.group_type === "select" && it.group.name !== editing.name) {
        set.add(it.group.name);
      }
    }
    return Array.from(set);
  }, [cands?.existing_groups, items, editing.name]);

  const memberKind = (name: string): "group" | "manual" | "dynamic" => {
    if (preview?.included_groups?.includes(name)) return "group";
    if (preview?.manual_nodes?.includes(name)) return "manual";
    return "dynamic";
  };

  return (
    <div className="space-y-4">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <ListFilter className="h-5 w-5 text-indigo-500" />
            <h1 className="text-lg font-bold tracking-tight">策略组中心</h1>
            <span
              className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                takeover
                  ? "bg-amber-100 text-amber-800 dark:bg-amber-950/70 dark:text-amber-300"
                  : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300"
              }`}
            >
              {takeover ? "完全接管模式" : "增强叠加模式"}
            </span>
          </div>
          <p className="mt-0.5 text-xs text-slate-500">
            统一管理策略组嵌套引用、按来源/协议筛选、可视化勾选节点、成员优先级排序与故障切换参数
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            onClick={async () => {
              const msg = takeover
                ? "退出完全接管后将重新自动生成内置 4 个策略组（手动选择/自动选择/负载均衡/故障转移），你的自定义组会保留。确定继续？"
                : "接管内置组会把「手动选择 / 自动选择 / 负载均衡 / 故障转移」导入到本页，之后你可以自由修改、排序、隐藏或删除所有策略组。确定开启完全接管？";
              if (!confirm(msg)) return;
              try {
                await api.toggleGroupsTakeover(!takeover);
                await load();
                onCoreChanged();
                notify(
                  "ok",
                  !takeover
                    ? "已开启完全接管模式，内置 4 个策略组已导入"
                    : "已退出完全接管模式，恢复默认内置策略组"
                );
              } catch (e: unknown) {
                notify("err", e instanceof Error ? e.message : String(e));
              }
            }}
            className={`inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
              takeover
                ? "border-amber-300 bg-amber-50 text-amber-800 hover:bg-amber-100 dark:border-amber-800 dark:bg-amber-950/50 dark:text-amber-300"
                : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
            }`}
          >
            <ShieldCheck className="h-3.5 w-3.5" />
            {takeover ? "退出接管" : "接管内置组"}
          </button>

          {items.some((x) => x.group.group_type !== "select") && (
            <div className="flex items-center gap-1 rounded-xl border border-slate-200 bg-white p-1 text-[11px] dark:border-slate-700 dark:bg-slate-900">
              <Zap className="ml-1 h-3 w-3 text-rose-500" />
              <span className="px-1 text-slate-400">批量:</span>
              <button
                onClick={async () => {
                  const r = await api.batchApplyGroupPreset("sensitive");
                  await load();
                  onCoreChanged();
                  notify("ok", `已将 ${r.updated} 个自动组切换为「敏感切换」`);
                }}
                className="rounded-lg px-2 py-0.5 font-medium text-rose-600 hover:bg-rose-50 dark:text-rose-300 dark:hover:bg-rose-950/50"
              >
                敏感
              </button>
              <button
                onClick={async () => {
                  const r = await api.batchApplyGroupPreset("balanced");
                  await load();
                  onCoreChanged();
                  notify("ok", `已将 ${r.updated} 个自动组切换为「均衡」`);
                }}
                className="rounded-lg px-2 py-0.5 font-medium text-indigo-600 hover:bg-indigo-50 dark:text-indigo-300 dark:hover:bg-indigo-950/50"
              >
                均衡
              </button>
              <button
                onClick={async () => {
                  const r = await api.batchApplyGroupPreset("stable");
                  await load();
                  onCoreChanged();
                  notify("ok", `已将 ${r.updated} 个自动组切换为「省流」`);
                }}
                className="rounded-lg px-2 py-0.5 font-medium text-emerald-600 hover:bg-emerald-50 dark:text-emerald-300 dark:hover:bg-emerald-950/50"
              >
                省流
              </button>
            </div>
          )}

          <button
            onClick={openNew}
            className="inline-flex items-center gap-1 rounded-xl bg-indigo-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-indigo-700"
          >
            <Plus className="h-3.5 w-3.5" /> 新建策略组
          </button>
        </div>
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

      {/* Collapsible Region Presets */}
      <div className="rounded-2xl border border-slate-200 bg-white p-3.5 dark:border-slate-800 dark:bg-slate-900">
        <button
          onClick={() => setShowPresets((v) => !v)}
          className="flex w-full items-center justify-between text-xs font-semibold"
        >
          <span className="flex items-center gap-1.5">
            <Sparkles className="h-3.5 w-3.5 text-indigo-500" />
            常见地区自动选择预设
          </span>
          {showPresets ? (
            <ChevronDown className="h-4 w-4 text-slate-400" />
          ) : (
            <ChevronRight className="h-4 w-4 text-slate-400" />
          )}
        </button>
        {showPresets && (
          <div className="mt-2.5 flex flex-wrap gap-2">
            {presets.map(({ preset, match_count }) => {
              const exists = items.some((x) => x.group.name === preset.name);
              return (
                <button
                  key={preset.name}
                  disabled={exists}
                  onClick={async () => {
                    try {
                      await api.addCustomGroupPreset(preset.name);
                      await load();
                      onCoreChanged();
                      notify(
                        "ok",
                        `已添加「${preset.name}」（匹配 ${match_count} 个节点）`
                      );
                    } catch (e: unknown) {
                      notify("err", e instanceof Error ? e.message : String(e));
                    }
                  }}
                  className={`rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
                    exists
                      ? "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/50 dark:text-emerald-300"
                      : match_count === 0
                      ? "border-slate-200 text-slate-400 hover:border-slate-300 dark:border-slate-700"
                      : "border-slate-200 hover:border-indigo-400 hover:bg-indigo-50 dark:border-slate-700 dark:hover:bg-indigo-950/40"
                  }`}
                >
                  {exists ? "✓ " : "+ "}
                  {preset.name}{" "}
                  <span className="opacity-65 tabular-nums">({match_count})</span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {/* Group Cards */}
      {items.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-slate-300 bg-white p-12 text-center dark:border-slate-700 dark:bg-slate-900">
          <ListFilter className="mx-auto mb-2.5 h-8 w-8 text-slate-300" />
          <div className="text-sm font-medium">还没有自定义策略组</div>
          <p className="mt-1 text-xs text-slate-500">
            点击上方「接管内置组」管理全部策略组，或点「新建策略组」自由组合节点与引用组
          </p>
        </div>
      ) : (
        <div className="grid gap-3 md:grid-cols-2">
          {items.map(
            (
              {
                group: g,
                match_count,
                matched_nodes,
                included_groups_count = 0,
                manual_nodes_count = 0,
                dynamic_nodes_count = 0,
                skipped_empty,
                match_error,
              },
              idx
            ) => {
              const isOpen = !!expanded[g.id];
              const live = liveProxies[g.name];
              const liveDelay = live?.now
                ? liveProxies[live.now]?.history?.slice(-1)[0]?.delay
                : undefined;
              const scopedInst = g.scope_instance_ids || [];
              const scopedProf = g.scope_profile_ids || [];
              return (
                <div
                  key={g.id}
                  className={`rounded-2xl border bg-white p-4 dark:bg-slate-900 ${
                    skipped_empty && g.enabled
                      ? "border-amber-300 dark:border-amber-800/70"
                      : g.enabled
                      ? "border-slate-200 dark:border-slate-800"
                      : "border-slate-200/60 opacity-65 dark:border-slate-800/60"
                  }`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-[10px] font-mono text-slate-400">
                          #{idx + 1}
                        </span>
                        <span className="truncate text-sm font-semibold">
                          {g.name}
                        </span>
                        <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                          {g.group_type}
                          {g.group_type === "load-balance" && g.strategy
                            ? ` · ${g.strategy}`
                            : ""}
                        </span>
                        {g.is_default_match && (
                          <span className="rounded bg-violet-100 px-1.5 py-0.5 text-[10px] font-medium text-violet-700 dark:bg-violet-950/60 dark:text-violet-300">
                            MATCH 兜底
                          </span>
                        )}
                        {g.hidden && (
                          <span className="inline-flex items-center gap-0.5 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-500 dark:bg-slate-800">
                            <EyeOff className="h-2.5 w-2.5" /> 隐藏
                          </span>
                        )}
                        {skipped_empty && g.enabled ? (
                          <span className="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
                            <AlertTriangle className="h-2.5 w-2.5" /> 0 成员 · 已跳过
                          </span>
                        ) : (
                          <span className="rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-medium text-indigo-700 tabular-nums dark:bg-indigo-950/60 dark:text-indigo-300">
                            {match_count} 成员
                          </span>
                        )}
                      </div>

                      {/* Member composition summary */}
                      <div className="mt-1.5 flex flex-wrap gap-1.5 text-[10px] text-slate-500">
                        {included_groups_count > 0 && (
                          <span className="rounded bg-fuchsia-50 px-1.5 py-0.5 text-fuchsia-700 dark:bg-fuchsia-950/50 dark:text-fuchsia-300">
                            引用 {included_groups_count} 组
                          </span>
                        )}
                        {manual_nodes_count > 0 && (
                          <span className="rounded bg-sky-50 px-1.5 py-0.5 text-sky-700 dark:bg-sky-950/50 dark:text-sky-300">
                            固定 {manual_nodes_count} 节点
                          </span>
                        )}
                        {dynamic_nodes_count > 0 && (
                          <span className="rounded bg-emerald-50 px-1.5 py-0.5 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300">
                            动态 {dynamic_nodes_count} 节点
                          </span>
                        )}
                        {(g.source_ids || []).length > 0 && (
                          <span className="rounded bg-slate-100 px-1.5 py-0.5 dark:bg-slate-800">
                            限 {(g.source_ids || []).length} 来源
                          </span>
                        )}
                        {(g.protocols || []).length > 0 && (
                          <span className="rounded bg-slate-100 px-1.5 py-0.5 dark:bg-slate-800">
                            {(g.protocols || []).join("/")}
                          </span>
                        )}
                        {scopedInst.length > 0 && (
                          <span className="rounded bg-amber-50 px-1.5 py-0.5 text-amber-700 dark:bg-amber-950/50 dark:text-amber-300">
                            实例: {scopedInst.join(", ")}
                          </span>
                        )}
                        {scopedProf.length > 0 && (
                          <span className="rounded bg-amber-50 px-1.5 py-0.5 text-amber-700 dark:bg-amber-950/50 dark:text-amber-300">
                            限 {scopedProf.length} 订阅
                          </span>
                        )}
                      </div>

                      {/* Probe summary + live active node */}
                      <div className="mt-1.5 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[10px] text-slate-400">
                        {g.group_type !== "select" && (
                          <>
                            <span>间隔 {g.interval}s</span>
                            {g.group_type === "url-test" && (
                              <span>容差 {g.tolerance}ms</span>
                            )}
                            {(g.timeout ?? 0) > 0 && <span>超时 {g.timeout}ms</span>}
                            {(g.max_failed_times ?? 0) > 0 && (
                              <span>失败 {g.max_failed_times}次</span>
                            )}
                            <span>{g.lazy ? "懒测速" : "主动"}</span>
                            {g.interrupt_exist_connections && (
                              <span className="text-amber-500">断流(sb)</span>
                            )}
                          </>
                        )}
                        {live?.now && (
                          <span className="text-emerald-600 dark:text-emerald-400">
                            当前: {live.now}
                            {liveDelay ? ` (${liveDelay}ms)` : ""}
                          </span>
                        )}
                      </div>
                    </div>

                    <div className="flex shrink-0 items-center gap-0.5">
                      <button
                        title="上移"
                        disabled={idx === 0}
                        onClick={() => moveGroup(idx, -1)}
                        className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 disabled:opacity-30 dark:hover:bg-slate-800"
                      >
                        <ArrowUp className="h-3.5 w-3.5" />
                      </button>
                      <button
                        title="下移"
                        disabled={idx === items.length - 1}
                        onClick={() => moveGroup(idx, 1)}
                        className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 disabled:opacity-30 dark:hover:bg-slate-800"
                      >
                        <ArrowDown className="h-3.5 w-3.5" />
                      </button>
                      <button
                        title={g.enabled ? "停用" : "启用"}
                        onClick={async () => {
                          await api.updateCustomGroup(g.id, {
                            ...g,
                            enabled: !g.enabled,
                          });
                          await load();
                          onCoreChanged();
                        }}
                        className={`ml-0.5 rounded-lg px-2 py-1 text-[10px] font-medium ${
                          g.enabled
                            ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                            : "bg-slate-100 text-slate-500 dark:bg-slate-800"
                        }`}
                      >
                        {g.enabled ? "启用" : "停用"}
                      </button>
                      <button
                        title="编辑"
                        onClick={() => openEdit(g)}
                        className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                      >
                        <Edit3 className="h-3.5 w-3.5" />
                      </button>
                      <button
                        title="复制"
                        onClick={() => openClone(g)}
                        className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
                      >
                        <Copy className="h-3.5 w-3.5" />
                      </button>
                      <button
                        title="删除"
                        onClick={async () => {
                          if (!confirm(`确定删除策略组「${g.name}」？`)) return;
                          await api.deleteCustomGroup(g.id);
                          await load();
                          onCoreChanged();
                        }}
                        className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  {match_error && (
                    <div className="mt-2 rounded-lg bg-rose-50 px-2.5 py-1 text-[11px] text-rose-600 dark:bg-rose-950/50 dark:text-rose-300">
                      {match_error}
                    </div>
                  )}

                  {matched_nodes.length > 0 && (
                    <div className="mt-2.5 border-t border-slate-100 pt-2 dark:border-slate-800">
                      <button
                        onClick={() =>
                          setExpanded((p) => ({ ...p, [g.id]: !p[g.id] }))
                        }
                        className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                      >
                        {isOpen ? (
                          <ChevronDown className="h-3 w-3" />
                        ) : (
                          <ChevronRight className="h-3 w-3" />
                        )}
                        {isOpen ? "收起成员顺序" : "展开查看成员顺序"}
                      </button>
                      {isOpen && (
                        <div className="mt-2 flex max-h-36 flex-wrap gap-1.5 overflow-y-auto">
                          {matched_nodes.map((n, mi) => (
                            <span
                              key={`${n}-${mi}`}
                              className="rounded-lg bg-slate-100 px-2 py-0.5 text-[10px] text-slate-700 dark:bg-slate-800 dark:text-slate-200"
                            >
                              <span className="mr-1 opacity-45">{mi + 1}.</span>
                              {n}
                            </span>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            }
          )}
        </div>
      )}

      {/* Tabbed Create / Edit Modal */}
      <Modal
        open={modalOpen}
        title={editing.id ? `编辑策略组：${editing.name}` : "新建策略组"}
        onClose={() => setModalOpen(false)}
        wide
      >
        <div className="space-y-4">
          {/* Modal Tabs */}
          <div className="flex flex-wrap gap-1 rounded-xl bg-slate-100 p-1 text-xs dark:bg-slate-800">
            {(
              [
                ["basic", "基础与挂载"],
                ["members", "成员与筛选"],
                ...(editing.group_type !== "select"
                  ? [["probe", "测速与切换"]]
                  : []),
                ["scope", "生效范围"],
              ] as [ModalTab, string][]
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                onClick={() => setModalTab(k)}
                className={`rounded-lg px-3 py-1.5 font-medium transition ${
                  modalTab === k
                    ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                    : "text-slate-600 hover:text-slate-900 dark:text-slate-300"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {/* TAB: basic */}
          {modalTab === "basic" && (
            <div className="space-y-4">
              <div className="grid gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    策略组名称
                  </label>
                  <input
                    value={editing.name || ""}
                    onChange={(e) =>
                      setEditing({ ...editing, name: e.target.value })
                    }
                    placeholder="例如：AI 专用出口 / 🇸🇬 新加坡自动"
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    分组类型
                  </label>
                  <select
                    value={editing.group_type || "url-test"}
                    onChange={(e) => {
                      const nt = e.target.value;
                      setEditing({ ...editing, group_type: nt });
                    }}
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
                  >
                    <option value="url-test">url-test（自动测速选最低延迟）</option>
                    <option value="fallback">fallback（按序故障自动转移）</option>
                    <option value="load-balance">load-balance（负载均衡）</option>
                    <option value="select">select（手动选择）</option>
                  </select>
                </div>
              </div>

              {editing.group_type === "load-balance" && (
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    负载均衡策略（strategy，Mihomo）
                  </label>
                  <select
                    value={editing.strategy || ""}
                    onChange={(e) =>
                      setEditing({ ...editing, strategy: e.target.value })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
                  >
                    <option value="">默认（consistent-hashing）</option>
                    <option value="consistent-hashing">consistent-hashing（一致性哈希）</option>
                    <option value="round-robin">round-robin（轮询）</option>
                    <option value="sticky-sessions">sticky-sessions（粘性会话）</option>
                  </select>
                </div>
              )}

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-300">
                  自动挂入目标策略组（可多选，不选且未勾下方默认项则独立存在）
                </label>
                <div className="flex flex-wrap gap-1.5">
                  {injectTargetOptions.map((tg) => {
                    const selected = (editing.inject_targets || []).includes(tg);
                    return (
                      <button
                        key={tg}
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            inject_targets: toggleArr(editing.inject_targets, tg),
                          })
                        }
                        className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium transition ${
                          selected
                            ? "border-indigo-500 bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300"
                            : "border-slate-200 text-slate-600 hover:border-slate-300 dark:border-slate-700 dark:text-slate-300"
                        }`}
                      >
                        {selected ? "✓ " : "+ "}
                        {tg}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="flex flex-wrap gap-x-5 gap-y-2 text-xs">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={editing.enabled ?? true}
                    onChange={(e) =>
                      setEditing({ ...editing, enabled: e.target.checked })
                    }
                  />
                  启用此策略组
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={!!editing.is_default_match}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        is_default_match: e.target.checked,
                      })
                    }
                  />
                  设为 MATCH 默认兜底出口
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={!!editing.hidden}
                    onChange={(e) =>
                      setEditing({ ...editing, hidden: e.target.checked })
                    }
                  />
                  hidden（在客户端中隐藏）
                </label>
                {!takeover && (editing.inject_targets || []).length === 0 && (
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={editing.inject_into_select ?? true}
                      onChange={(e) =>
                        setEditing({
                          ...editing,
                          inject_into_select: e.target.checked,
                        })
                      }
                    />
                    自动挂入「手动选择」（默认）
                  </label>
                )}
              </div>
            </div>
          )}

          {/* TAB: members */}
          {modalTab === "members" && (
            <div className="space-y-4">
              {/* Nested groups */}
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-300">
                  嵌套引用其他策略组 / 内置动作
                </label>
                <div className="flex max-h-24 flex-wrap gap-1.5 overflow-y-auto">
                  {selectableGroupNames.map((gn) => {
                    const active = (editing.include_groups || []).includes(gn);
                    return (
                      <button
                        key={gn}
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            include_groups: toggleArr(editing.include_groups, gn),
                          })
                        }
                        className={`rounded-lg border px-2 py-0.5 text-[11px] font-medium transition ${
                          active
                            ? "border-fuchsia-500 bg-fuchsia-50 text-fuchsia-700 dark:bg-fuchsia-950/60 dark:text-fuchsia-300"
                            : "border-slate-200 text-slate-600 dark:border-slate-700 dark:text-slate-300"
                        }`}
                      >
                        {active ? "✓ " : "+ "}
                        {gn}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Source & Protocol filters */}
              <div className="grid gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    限定订阅来源（不选 = 全部来源）
                  </label>
                  <div className="flex flex-wrap gap-1.5">
                    {(cands?.sources || []).map((s) => {
                      const active = (editing.source_ids || []).includes(s.id);
                      return (
                        <button
                          key={s.id}
                          type="button"
                          onClick={() =>
                            setEditing({
                              ...editing,
                              source_ids: toggleArr(editing.source_ids, s.id),
                            })
                          }
                          className={`rounded-lg border px-2 py-0.5 text-[11px] transition ${
                            active
                              ? "border-emerald-500 bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                              : "border-slate-200 text-slate-600 dark:border-slate-700 dark:text-slate-300"
                          }`}
                        >
                          {s.name}
                        </button>
                      );
                    })}
                    <button
                      type="button"
                      onClick={() =>
                        setEditing({
                          ...editing,
                          source_ids: toggleArr(editing.source_ids, "manual"),
                        })
                      }
                      className={`rounded-lg border px-2 py-0.5 text-[11px] transition ${
                        (editing.source_ids || []).includes("manual")
                          ? "border-emerald-500 bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                          : "border-slate-200 text-slate-600 dark:border-slate-700 dark:text-slate-300"
                      }`}
                    >
                      自建节点
                    </button>
                  </div>
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    限定协议（不选 = 全部协议）
                  </label>
                  <div className="flex flex-wrap gap-1.5">
                    {PROTOCOLS.map((pr) => {
                      const active = (editing.protocols || []).includes(pr);
                      return (
                        <button
                          key={pr}
                          type="button"
                          onClick={() =>
                            setEditing({
                              ...editing,
                              protocols: toggleArr(editing.protocols, pr),
                            })
                          }
                          className={`rounded-lg border px-2 py-0.5 text-[11px] font-mono transition ${
                            active
                              ? "border-indigo-500 bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300"
                              : "border-slate-200 text-slate-600 dark:border-slate-700 dark:text-slate-300"
                          }`}
                        >
                          {pr}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>

              {/* Keyword / Regex */}
              <div className="grid gap-3 sm:grid-cols-2">
                <div>
                  <div className="mb-1 flex items-center justify-between text-xs">
                    <span className="font-medium text-slate-600 dark:text-slate-300">
                      动态包含（{editing.is_regex ? "正则" : "关键词 , / | 分隔"}）
                    </span>
                    <div className="flex items-center gap-3 text-[11px] text-slate-500">
                      <label className="flex items-center gap-1">
                        <input
                          type="checkbox"
                          checked={!!editing.include_all}
                          onChange={(e) =>
                            setEditing({
                              ...editing,
                              include_all: e.target.checked,
                            })
                          }
                        />
                        全部节点
                      </label>
                      <label className="flex items-center gap-1">
                        <input
                          type="checkbox"
                          checked={!!editing.is_regex}
                          onChange={(e) =>
                            setEditing({ ...editing, is_regex: e.target.checked })
                          }
                        />
                        正则
                      </label>
                    </div>
                  </div>
                  <input
                    value={editing.pattern || ""}
                    onChange={(e) =>
                      setEditing({ ...editing, pattern: e.target.value })
                    }
                    placeholder={
                      editing.is_regex
                        ? "(?i)(新加坡|SG)"
                        : "新加坡, SG, Singapore（留空且已有引用组时不混入全部节点）"
                    }
                    className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    动态排除（关键词或 (?i)... 正则）
                  </label>
                  <input
                    value={editing.exclude || ""}
                    onChange={(e) =>
                      setEditing({ ...editing, exclude: e.target.value })
                    }
                    className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
              </div>

              {/* Visual node checklist */}
              <div className="rounded-xl border border-slate-200 p-3 dark:border-slate-800">
                <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                  <div className="text-xs font-medium">
                    手动勾选固定节点（已选 {(editing.manual_nodes || []).length}）
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <div className="relative">
                      <Search className="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-slate-400" />
                      <input
                        value={nodeSearch}
                        onChange={(e) => setNodeSearch(e.target.value)}
                        placeholder="搜索节点..."
                        className="w-36 rounded-lg border border-slate-200 bg-white py-1 pl-6 pr-2 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                      />
                    </div>
                    <select
                      value={nodeFilterSource}
                      onChange={(e) => setNodeFilterSource(e.target.value)}
                      className="rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                    >
                      <option value="">全部来源</option>
                      {(cands?.sources || []).map((s) => (
                        <option key={s.id} value={s.id}>
                          {s.name}
                        </option>
                      ))}
                      <option value="manual">自建节点</option>
                    </select>
                    <select
                      value={nodeFilterProto}
                      onChange={(e) => setNodeFilterProto(e.target.value)}
                      className="rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                    >
                      <option value="">全部协议</option>
                      {PROTOCOLS.map((p) => (
                        <option key={p} value={p}>
                          {p}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>
                <div className="grid max-h-36 grid-cols-1 gap-1 overflow-y-auto sm:grid-cols-2">
                  {filteredCandidates.slice(0, 200).map((n) => {
                    const checked = (editing.manual_nodes || []).includes(n.name);
                    return (
                      <label
                        key={n.name}
                        className={`flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1 text-[11px] ${
                          checked
                            ? "bg-sky-50 text-sky-800 dark:bg-sky-950/50 dark:text-sky-200"
                            : "hover:bg-slate-50 dark:hover:bg-slate-800/60"
                        }`}
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() =>
                            setEditing({
                              ...editing,
                              manual_nodes: toggleArr(editing.manual_nodes, n.name),
                            })
                          }
                        />
                        <span className="truncate flex-1">{n.name}</span>
                        <span className="shrink-0 rounded bg-slate-100 px-1 py-0.2 text-[9px] font-mono text-slate-500 dark:bg-slate-800">
                          {n.protocol}
                        </span>
                      </label>
                    );
                  })}
                  {filteredCandidates.length === 0 && (
                    <div className="col-span-2 py-3 text-center text-[11px] text-slate-400">
                      无匹配候选节点
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}

          {/* TAB: probe */}
          {modalTab === "probe" && editing.group_type !== "select" && (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-[11px] text-slate-500">快速预设：</span>
                <button
                  type="button"
                  onClick={() =>
                    setEditing({
                      ...editing,
                      interval: 60,
                      tolerance: 20,
                      lazy: false,
                      timeout: 3000,
                      max_failed_times: 2,
                      expected_status: "204",
                      interrupt_exist_connections: true,
                    })
                  }
                  className="rounded-lg border border-rose-200 bg-rose-50 px-2.5 py-1 text-[11px] font-medium text-rose-700 hover:bg-rose-100 dark:border-rose-800/70 dark:bg-rose-950/50 dark:text-rose-300"
                >
                  敏感故障切换（60s / 20ms / 3s / 失败2次 / 主动）
                </button>
                <button
                  type="button"
                  onClick={() =>
                    setEditing({
                      ...editing,
                      interval: 120,
                      tolerance: 30,
                      lazy: true,
                      timeout: 3000,
                      max_failed_times: 2,
                      expected_status: "204",
                      interrupt_exist_connections: false,
                    })
                  }
                  className="rounded-lg border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 dark:border-indigo-800/70 dark:bg-indigo-950/50 dark:text-indigo-300"
                >
                  均衡（120s / 30ms / 懒测速）
                </button>
                <button
                  type="button"
                  onClick={() =>
                    setEditing({
                      ...editing,
                      interval: 300,
                      tolerance: 80,
                      lazy: true,
                      timeout: 5000,
                      max_failed_times: 5,
                      expected_status: "204",
                      interrupt_exist_connections: false,
                    })
                  }
                  className="rounded-lg border border-emerald-200 bg-emerald-50 px-2.5 py-1 text-[11px] font-medium text-emerald-700 hover:bg-emerald-100 dark:border-emerald-800/70 dark:bg-emerald-950/50 dark:text-emerald-300"
                >
                  省流稳定（300s / 80ms / 懒测速）
                </button>
              </div>
              <div className="grid gap-3 sm:grid-cols-3">
                <div className="sm:col-span-3">
                  <div className="mb-1 flex items-center justify-between">
                    <label className="text-xs text-slate-500">测速 URL</label>
                    <div className="flex gap-1.5 text-[10px]">
                      <button
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            url: "https://cp.cloudflare.com/generate_204",
                          })
                        }
                        className="rounded border border-slate-200 px-1.5 py-0.5 text-slate-500 hover:border-indigo-400 hover:text-indigo-600 dark:border-slate-700"
                      >
                        Cloudflare 204
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            url: "https://www.gstatic.com/generate_204",
                          })
                        }
                        className="rounded border border-slate-200 px-1.5 py-0.5 text-slate-500 hover:border-indigo-400 hover:text-indigo-600 dark:border-slate-700"
                      >
                        Google gstatic
                      </button>
                    </div>
                  </div>
                  <input
                    value={editing.url || "https://cp.cloudflare.com/generate_204"}
                    onChange={(e) =>
                      setEditing({ ...editing, url: e.target.value })
                    }
                    className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    测速间隔（秒，最小 30）
                  </label>
                  <input
                    type="number"
                    min={30}
                    value={editing.interval ?? 120}
                    onChange={(e) =>
                      setEditing({ ...editing, interval: Number(e.target.value) })
                    }
                    className={`w-full rounded-xl border bg-white px-3 py-1.5 text-sm dark:bg-slate-950 ${
                      intervalInvalid
                        ? "border-rose-400 dark:border-rose-600"
                        : "border-slate-300 dark:border-slate-700"
                    }`}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    容差 tolerance（ms）
                  </label>
                  <input
                    type="number"
                    min={0}
                    value={editing.tolerance ?? 30}
                    onChange={(e) =>
                      setEditing({ ...editing, tolerance: Number(e.target.value) })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    探测超时 timeout（ms）
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={500}
                    value={editing.timeout ?? 3000}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        timeout: Math.max(0, Number(e.target.value) || 0),
                      })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    最大失败次数 max-failed-times
                  </label>
                  <input
                    type="number"
                    min={0}
                    max={10}
                    value={editing.max_failed_times ?? 2}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        max_failed_times: Math.max(0, Number(e.target.value) || 0),
                      })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    期望状态码 expected-status
                  </label>
                  <input
                    value={editing.expected_status ?? "204"}
                    onChange={(e) =>
                      setEditing({ ...editing, expected_status: e.target.value })
                    }
                    placeholder="204 或 200/204"
                    className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    空闲停止 idle_timeout（秒，sing-box）
                  </label>
                  <input
                    type="number"
                    min={0}
                    step={60}
                    value={editing.idle_timeout ?? 0}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        idle_timeout: Math.max(0, Number(e.target.value) || 0),
                      })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div className="sm:col-span-3 flex flex-wrap gap-5 pt-1 text-xs">
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={editing.lazy ?? true}
                      onChange={(e) =>
                        setEditing({ ...editing, lazy: e.target.checked })
                      }
                    />
                    lazy 懒测速（仅使用时测速，Mihomo）
                  </label>
                  <label className="flex items-center gap-2">
                    <input
                      type="checkbox"
                      checked={editing.interrupt_exist_connections ?? false}
                      onChange={(e) =>
                        setEditing({
                          ...editing,
                          interrupt_exist_connections: e.target.checked,
                        })
                      }
                    />
                    切换时中断存量连接（sing-box）
                  </label>
                </div>
              </div>
            </div>
          )}

          {/* TAB: scope */}
          {modalTab === "scope" && (
            <div className="space-y-4">
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-300">
                  限定生效实例（不勾 = 对所有实例生效）
                </label>
                <div className="flex flex-wrap gap-2">
                  {(cands?.instances || []).map((inst) => {
                    const active = (editing.scope_instance_ids || []).includes(inst.id);
                    return (
                      <button
                        key={inst.id}
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            scope_instance_ids: toggleArr(
                              editing.scope_instance_ids,
                              inst.id
                            ),
                          })
                        }
                        className={`rounded-xl border px-3 py-1.5 text-xs transition ${
                          active
                            ? "border-amber-500 bg-amber-50 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
                            : "border-slate-200 text-slate-600 dark:border-slate-700 dark:text-slate-300"
                        }`}
                      >
                        {active ? "✓ " : ""}
                        {inst.name} ({inst.engine})
                      </button>
                    );
                  })}
                </div>
              </div>
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-300">
                  限定生效订阅（不勾 = 对所有订阅生效）
                </label>
                <div className="flex flex-wrap gap-2">
                  {(cands?.profiles || []).map((p) => {
                    const active = (editing.scope_profile_ids || []).includes(p.id);
                    return (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() =>
                          setEditing({
                            ...editing,
                            scope_profile_ids: toggleArr(
                              editing.scope_profile_ids,
                              p.id
                            ),
                          })
                        }
                        className={`rounded-xl border px-3 py-1.5 text-xs transition ${
                          active
                            ? "border-amber-500 bg-amber-50 text-amber-800 dark:bg-amber-950/60 dark:text-amber-300"
                            : "border-slate-200 text-slate-600 dark:border-slate-700 dark:text-slate-300"
                        }`}
                      >
                        {active ? "✓ " : ""}
                        {p.name} ({p.type})
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>
          )}

          {/* Live Ordered Member Preview (always visible!) */}
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3 dark:border-slate-800 dark:bg-slate-950/60">
            <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2 text-xs font-medium">
              <span>实时成员预览与优先顺序（↑/↓ 调整，fallback 按此顺序切换）</span>
              <div className="flex items-center gap-2">
                {preview && (
                  <span
                    className={
                      preview.match_count === 0
                        ? "text-amber-600 dark:text-amber-400"
                        : "text-emerald-600 dark:text-emerald-400"
                    }
                  >
                    {preview.match_count === 0
                      ? "0 成员 · 应用时跳过"
                      : `共 ${preview.match_count} 成员`}
                  </span>
                )}
                {(editing.member_order || []).length > 0 && (
                  <button
                    type="button"
                    onClick={() => setEditing({ ...editing, member_order: [] })}
                    className="text-[10px] text-slate-400 hover:text-rose-500"
                  >
                    重置顺序
                  </button>
                )}
              </div>
            </div>
            {previewErr ? (
              <div className="text-[11px] text-rose-500">{previewErr}</div>
            ) : preview && preview.matched_nodes.length > 0 ? (
              <div className="flex max-h-36 flex-wrap gap-1.5 overflow-y-auto">
                {preview.matched_nodes.map((n, mi) => {
                  const kind = memberKind(n);
                  const cls =
                    kind === "group"
                      ? "border-fuchsia-200 bg-fuchsia-50 text-fuchsia-800 dark:border-fuchsia-900 dark:bg-fuchsia-950/60 dark:text-fuchsia-200"
                      : kind === "manual"
                      ? "border-sky-200 bg-sky-50 text-sky-800 dark:border-sky-900 dark:bg-sky-950/60 dark:text-sky-200"
                      : "border-slate-200 bg-white text-slate-700 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200";
                  return (
                    <span
                      key={`${n}-${mi}`}
                      className={`inline-flex items-center gap-1 rounded-lg border px-1.5 py-0.5 text-[10px] ${cls}`}
                    >
                      <span className="opacity-45">{mi + 1}.</span>
                      <span>{n}</span>
                      <button
                        type="button"
                        disabled={mi === 0}
                        onClick={() => moveMember(n, -1)}
                        className="opacity-50 hover:opacity-100 disabled:opacity-20"
                      >
                        ↑
                      </button>
                      <button
                        type="button"
                        disabled={mi === preview.matched_nodes.length - 1}
                        onClick={() => moveMember(n, 1)}
                        className="opacity-50 hover:opacity-100 disabled:opacity-20"
                      >
                        ↓
                      </button>
                    </span>
                  );
                })}
              </div>
            ) : (
              <div className="text-[11px] text-slate-400">
                在「成员与筛选」中引用策略组、勾选节点或输入筛选条件
              </div>
            )}
          </div>

          <div className="flex justify-end gap-2 pt-1">
            <button
              onClick={() => setModalOpen(false)}
              className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
            >
              取消
            </button>
            <button
              onClick={save}
              disabled={saving || !editing.name?.trim() || intervalInvalid}
              className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              {saving ? "保存并应用中..." : "保存并应用"}
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
