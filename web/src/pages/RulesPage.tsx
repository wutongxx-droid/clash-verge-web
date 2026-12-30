import React, { useEffect, useMemo, useState } from "react";
import {
  ArrowDown,
  ArrowLeftRight,
  ArrowUp,
  Ban,
  CheckCircle2,
  Code2,
  Database,
  GripVertical,
  LayoutList,
  Play,
  Plus,
  RefreshCw,
  Save,
  Search,
  Sparkles,
  Trash2,
} from "lucide-react";
import { api } from "../api";
import type {
  AnnotatedRule,
  ClashRuleProvider,
  EnhancementSet,
  ProfileMeta,
  RuleProviderItem,
  RulesDetailResponse,
  RuleTestResult,
} from "../types";
import { CodeEditor } from "../components/CodeEditor";
import { Modal } from "../components/Modal";

const RULE_TYPES = [
  "DOMAIN-SUFFIX",
  "DOMAIN",
  "DOMAIN-KEYWORD",
  "DOMAIN-REGEX",
  "GEOSITE",
  "IP-CIDR",
  "IP-CIDR6",
  "GEOIP",
  "SRC-IP-CIDR",
  "DST-PORT",
  "SRC-PORT",
  "PROCESS-NAME",
  "PROCESS-NAME-REGEX",
  "RULE-SET",
  "MATCH",
];

const NO_RESOLVE_TYPES = new Set([
  "IP-CIDR",
  "IP-CIDR6",
  "GEOIP",
  "SRC-IP-CIDR",
  "RULE-SET",
]);

interface ParsedEnhRules {
  prepend: string[];
  append: string[];
  delete: string[];
}

function parseRulesEnhYaml(yamlText: string): ParsedEnhRules {
  const result: ParsedEnhRules = { prepend: [], append: [], delete: [] };
  let cur: keyof ParsedEnhRules | null = null;
  for (const rawLine of yamlText.split("\n")) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const mKey = line.match(/^(prepend|append|delete)\s*:\s*(.*)$/);
    if (mKey) {
      cur = mKey[1] as keyof ParsedEnhRules;
      const rest = mKey[2].trim();
      if (rest.startsWith("[") && rest.endsWith("]") && rest.length > 2) {
        const inner = rest.slice(1, -1).trim();
        if (inner) {
          for (const part of inner.split(/,(?=(?:[^'"]*['"][^'"]*['"])*[^'"]*$)/)) {
            const v = part.trim().replace(/^['"]|['"]$/g, "");
            if (v) result[cur].push(v);
          }
        }
      }
      continue;
    }
    if (cur && line.startsWith("-")) {
      const val = line
        .slice(1)
        .trim()
        .replace(/^['"]|['"]$/g, "");
      if (val) result[cur].push(val);
    }
  }
  return result;
}

function dumpRulesEnhYaml(data: ParsedEnhRules): string {
  const dumpList = (key: string, items: string[]) => {
    if (items.length === 0) return `${key}: []`;
    return `${key}:\n` + items.map((s) => `  - '${s.replace(/'/g, "''")}'`).join("\n");
  };
  return (
    [
      "# Rules enhancement (prepend / append / delete)",
      dumpList("prepend", data.prepend),
      dumpList("append", data.append),
      dumpList("delete", data.delete),
    ].join("\n") + "\n"
  );
}

const SOURCE_META: Record<string, { label: string; cls: string }> = {
  global_prepend: {
    label: "全局前置",
    cls: "bg-fuchsia-50 text-fuchsia-700 dark:bg-fuchsia-950/60 dark:text-fuchsia-300",
  },
  profile_prepend: {
    label: "订阅前置",
    cls: "bg-indigo-50 text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300",
  },
  base: {
    label: "配置自带",
    cls: "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300",
  },
  profile_append: {
    label: "订阅后置",
    cls: "bg-sky-50 text-sky-700 dark:bg-sky-950/60 dark:text-sky-300",
  },
  global_append: {
    label: "全局后置",
    cls: "bg-cyan-50 text-cyan-700 dark:bg-cyan-950/60 dark:text-cyan-300",
  },
  match: {
    label: "兜底 MATCH",
    cls: "bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300",
  },
};

export const RulesPage: React.FC<{
  instanceId?: string;
  initialTab?: "active" | "editor" | "providers" | "test";
  initialProfileId?: string | null;
  onTabChange?: (tab: "active" | "editor" | "providers" | "test") => void;
  onCoreChanged?: () => void;
}> = ({
  instanceId = "default",
  initialTab,
  initialProfileId,
  onTabChange,
  onCoreChanged,
}) => {
  const [tab, setTabState] = useState<"active" | "editor" | "providers" | "test">(
    initialTab || (initialProfileId ? "editor" : "active")
  );
  const setTab = (next: "active" | "editor" | "providers" | "test") => {
    setTabState(next);
    onTabChange?.(next);
  };
  useEffect(() => {
    if (initialTab) setTabState(initialTab);
  }, [initialTab]);
  const [profiles, setProfiles] = useState<ProfileMeta[]>([]);
  const [activeProfileId, setActiveProfileId] = useState<string | null>(null);
  const [targetId, setTargetId] = useState<string>("__active__");
  const [detail, setDetail] = useState<RulesDetailResponse | null>(null);
  const [loadedProviders, setLoadedProviders] = useState<
    Record<string, ClashRuleProvider>
  >({});
  const [presets, setPresets] = useState<RuleProviderItem[]>([]);
  const [globalProviders, setGlobalProviders] = useState<RuleProviderItem[]>([]);

  // Editor state
  const [enhSet, setEnhSet] = useState<EnhancementSet | null>(null);
  const [editorMode, setEditorMode] = useState<"visual" | "yaml">("visual");
  const [visualRules, setVisualRules] = useState<ParsedEnhRules>({
    prepend: [],
    append: [],
    delete: [],
  });
  const [yamlDraft, setYamlDraft] = useState("");
  const [newRuleBucket, setNewRuleBucket] = useState<"prepend" | "append">(
    "prepend"
  );
  const [newRuleType, setNewRuleType] = useState("DOMAIN-SUFFIX");
  const [newRulePayload, setNewRulePayload] = useState("");
  const [newRuleProxy, setNewRuleProxy] = useState("DIRECT");
  const [newRuleNoResolve, setNewRuleNoResolve] = useState(false);
  const [dragInfo, setDragInfo] = useState<{
    bucket: keyof ParsedEnhRules;
    idx: number;
  } | null>(null);

  // Active filter
  const [query, setQuery] = useState("");
  const [sourceFilter, setSourceFilter] = useState("all");

  // Simulator
  const [testTarget, setTestTarget] = useState("www.google.com");
  const [testPort, setTestPort] = useState("");
  const [testProcess, setTestProcess] = useState("");
  const [testResult, setTestResult] = useState<RuleTestResult | null>(null);

  // Provider modal
  const [rpModalOpen, setRpModalOpen] = useState(false);
  const [editingRp, setEditingRp] = useState<Partial<RuleProviderItem>>({});

  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [toast, setToast] = useState<{ type: "ok" | "err"; text: string } | null>(
    null
  );

  const notify = (type: "ok" | "err", text: string) => {
    setToast({ type, text });
    setTimeout(() => setToast(null), 5000);
  };

  const resolvedProfileId =
    targetId === "global"
      ? activeProfileId
      : targetId === "__active__"
      ? activeProfileId
      : targetId;

  const isGlobalEdit = targetId === "global";

  const loadMeta = async () => {
    const [pRes, rpList, presetList] = await Promise.all([
      api.listProfiles(),
      api.listRuleProviders(),
      api.listRuleProviderPresets(),
    ]);
    setProfiles(pRes.profiles);
    setActiveProfileId(pRes.active_profile_id);
    setGlobalProviders(rpList);
    setPresets(presetList);
    if (initialProfileId && pRes.profiles.some((p) => p.id === initialProfileId)) {
      setTargetId(initialProfileId);
    }
  };

  const loadDetailAndEnh = async (pid: string, globalMode: boolean) => {
    setLoading(true);
    try {
      const [det, enh, clashProv] = await Promise.all([
        api.getRulesDetail(pid),
        globalMode
          ? api.getGlobalEnhancements()
          : api.getProfileEnhancements(pid),
        api
          .clash<{ providers: Record<string, ClashRuleProvider> }>(
            "providers/rules",
            undefined,
            instanceId
          )
          .catch(() => ({ providers: {} })),
      ]);
      setDetail(det);
      setEnhSet(enh);
      setYamlDraft(enh.rules);
      setVisualRules(parseRulesEnhYaml(enh.rules));
      setLoadedProviders(clashProv.providers || {});
      if (det.proxy_groups.length > 0 && !det.proxy_groups.includes(newRuleProxy)) {
        setNewRuleProxy(det.proxy_groups[0]);
      }
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadMeta().catch((e) => notify("err", e.message));
  }, [initialProfileId]);

  useEffect(() => {
    if (resolvedProfileId) {
      loadDetailAndEnh(resolvedProfileId, isGlobalEdit);
    }
  }, [resolvedProfileId, isGlobalEdit]);

  const filteredRules = useMemo(() => {
    if (!detail) return [];
    const q = query.trim().toLowerCase();
    return detail.rules.filter((r) => {
      if (sourceFilter !== "all" && r.source !== sourceFilter) return false;
      if (!q) return true;
      return (
        r.rule.toLowerCase().includes(q) ||
        r.proxy.toLowerCase().includes(q) ||
        r.rule_type.toLowerCase().includes(q)
      );
    });
  }, [detail, query, sourceFilter]);

  const persistRulesEnh = async (next: ParsedEnhRules, rawOverride?: string) => {
    if (!resolvedProfileId || !enhSet) return;
    setSaving(true);
    try {
      const rulesYaml = rawOverride !== undefined ? rawOverride : dumpRulesEnhYaml(next);
      const updatedEnh: EnhancementSet = { ...enhSet, rules: rulesYaml };
      if (isGlobalEdit) {
        await api.saveGlobalEnhancements(updatedEnh);
      } else {
        await api.saveProfileEnhancements(resolvedProfileId, updatedEnh);
      }
      setEnhSet(updatedEnh);
      setVisualRules(parseRulesEnhYaml(rulesYaml));
      setYamlDraft(rulesYaml);
      await loadDetailAndEnh(resolvedProfileId, isGlobalEdit);
      onCoreChanged?.();
      notify("ok", "规则已通过 mihomo -t 校验并应用");
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setSaving(false);
    }
  };

  const addBuiltRule = () => {
    if (newRuleType !== "MATCH" && !newRulePayload.trim()) {
      notify("err", "请填写匹配内容（Payload）");
      return;
    }
    const line =
      newRuleType === "MATCH"
        ? `MATCH,${newRuleProxy}`
        : `${newRuleType},${newRulePayload.trim()},${newRuleProxy}${
            newRuleNoResolve && NO_RESOLVE_TYPES.has(newRuleType)
              ? ",no-resolve"
              : ""
          }`;
    const next: ParsedEnhRules = {
      ...visualRules,
      [newRuleBucket]: [...visualRules[newRuleBucket], line],
    };
    setVisualRules(next);
    setYamlDraft(dumpRulesEnhYaml(next));
    setNewRulePayload("");
  };

  const quickBlockRule = async (r: AnnotatedRule) => {
    if (r.rule_type === "MATCH") {
      notify("err", "不能直接屏蔽兜底 MATCH，请使用上方「兜底 MATCH」下拉切换");
      return;
    }
    const next: ParsedEnhRules = {
      ...visualRules,
      delete: visualRules.delete.includes(r.rule)
        ? visualRules.delete
        : [...visualRules.delete, r.rule],
    };
    await persistRulesEnh(next);
  };

  const quickPrependFromRule = (r: AnnotatedRule) => {
    setNewRuleBucket("prepend");
    setNewRuleType(r.rule_type === "MATCH" ? "DOMAIN-SUFFIX" : r.rule_type);
    setNewRulePayload(r.payload);
    setNewRuleProxy(r.proxy || "DIRECT");
    setNewRuleNoResolve(r.no_resolve);
    setTab("editor");
    setEditorMode("visual");
  };

  const moveItem = (
    bucket: keyof ParsedEnhRules,
    idx: number,
    delta: number
  ) => {
    const arr = [...visualRules[bucket]];
    const target = idx + delta;
    if (target < 0 || target >= arr.length) return;
    [arr[idx], arr[target]] = [arr[target], arr[idx]];
    const next = { ...visualRules, [bucket]: arr };
    setVisualRules(next);
    setYamlDraft(dumpRulesEnhYaml(next));
  };

  const moveAcross = (from: "prepend" | "append", idx: number) => {
    const to = from === "prepend" ? "append" : "prepend";
    const srcArr = [...visualRules[from]];
    const [item] = srcArr.splice(idx, 1);
    const next = {
      ...visualRules,
      [from]: srcArr,
      [to]: [...visualRules[to], item],
    };
    setVisualRules(next);
    setYamlDraft(dumpRulesEnhYaml(next));
  };

  const removeItem = (bucket: keyof ParsedEnhRules, idx: number) => {
    const arr = [...visualRules[bucket]];
    arr.splice(idx, 1);
    const next = { ...visualRules, [bucket]: arr };
    setVisualRules(next);
    setYamlDraft(dumpRulesEnhYaml(next));
  };

  const handleDrop = (toBucket: keyof ParsedEnhRules, toIdx: number) => {
    if (!dragInfo) return;
    const { bucket: fromBucket, idx: fromIdx } = dragInfo;
    if (fromBucket === toBucket && fromIdx === toIdx) {
      setDragInfo(null);
      return;
    }
    const src = [...visualRules[fromBucket]];
    const [moved] = src.splice(fromIdx, 1);
    if (fromBucket === toBucket) {
      src.splice(toIdx, 0, moved);
      const next = { ...visualRules, [fromBucket]: src };
      setVisualRules(next);
      setYamlDraft(dumpRulesEnhYaml(next));
    } else {
      const dst = [...visualRules[toBucket]];
      dst.splice(toIdx, 0, moved);
      const next = { ...visualRules, [fromBucket]: src, [toBucket]: dst };
      setVisualRules(next);
      setYamlDraft(dumpRulesEnhYaml(next));
    }
    setDragInfo(null);
  };

  const changeMatchGroup = async (group: string) => {
    if (!resolvedProfileId || !group) return;
    try {
      await api.setMatchGroup(resolvedProfileId, group);
      await loadDetailAndEnh(resolvedProfileId, isGlobalEdit);
      onCoreChanged?.();
      notify("ok", `兜底 MATCH 已切换为「${group}」`);
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const applyTemplate = async (template: string) => {
    if (!resolvedProfileId || !template) return;
    const label =
      template === "minimal"
        ? "精简直连"
        : template === "daily_ai"
        ? "AI + 流媒体 + 去广告"
        : "继承所选订阅规则";
    if (
      !confirm(
        `应用模板「${label}」会替换当前配置的 prepend 前置规则，确认继续？`
      )
    )
      return;
    try {
      await api.applyRuleTemplate(resolvedProfileId, template);
      await loadMeta();
      await loadDetailAndEnh(resolvedProfileId, isGlobalEdit);
      onCoreChanged?.();
      notify("ok", `已应用模板：${label}`);
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const runSimulation = async (e?: React.FormEvent) => {
    e?.preventDefault();
    if (!resolvedProfileId || !testTarget.trim()) return;
    try {
      const res = await api.testRules(resolvedProfileId, {
        target: testTarget.trim(),
        port: testPort ? Number(testPort) : undefined,
        process: testProcess.trim() || undefined,
      });
      setTestResult(res);
    } catch (err: any) {
      notify("err", err.message);
    }
  };

  const saveRuleProvider = async () => {
    try {
      if (editingRp.id) {
        await api.updateRuleProvider(editingRp.id, editingRp as RuleProviderItem);
      } else {
        await api.createRuleProvider(editingRp);
      }
      setRpModalOpen(false);
      await loadMeta();
      if (resolvedProfileId) await loadDetailAndEnh(resolvedProfileId, isGlobalEdit);
      notify("ok", "规则集已保存");
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  return (
    <div className="space-y-4">
      {/* Header & global quick bar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold tracking-tight">规则管理中心</h2>
          <p className="text-xs text-slate-500">
            {detail
              ? `${detail.profile_name} · ${detail.rules.length} 条生效规则`
              : "可视化编辑 prepend / append / delete、规则集与命中模拟"}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <select
            value={targetId}
            onChange={(e) => setTargetId(e.target.value)}
            className="rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium outline-none dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="__active__">当前激活配置</option>
            <option value="global">全局规则增强</option>
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
                {p.id === activeProfileId ? " (激活中)" : ""}
              </option>
            ))}
          </select>

          {detail && !isGlobalEdit && (
            <div className="flex items-center gap-1.5 rounded-xl border border-amber-200 bg-amber-50/80 px-2.5 py-1 dark:border-amber-900/60 dark:bg-amber-950/40">
              <span className="text-[11px] font-medium text-amber-700 dark:text-amber-300">
                兜底 MATCH:
              </span>
              <select
                value={detail.match_group || ""}
                onChange={(e) => changeMatchGroup(e.target.value)}
                className="rounded-lg bg-white px-2 py-0.5 text-xs font-medium outline-none dark:bg-slate-900"
              >
                {detail.proxy_groups.map((g) => (
                  <option key={g} value={g}>
                    {g}
                  </option>
                ))}
              </select>
            </div>
          )}

          {!isGlobalEdit && (
            <select
              value=""
              onChange={(e) => {
                if (e.target.value) applyTemplate(e.target.value);
              }}
              className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs outline-none dark:border-slate-700 dark:bg-slate-900"
            >
              <option value="">✨ 应用模板...</option>
              <option value="minimal">精简直连（内网 + CN）</option>
              <option value="daily_ai">AI + 流媒体 + 去广告</option>
              {profiles
                .filter((p) => p.type === "remote" || p.type === "local")
                .map((p) => (
                  <option key={p.id} value={`inherit:${p.id}`}>
                    继承规则：{p.name}
                  </option>
                ))}
            </select>
          )}

          <button
            onClick={() =>
              resolvedProfileId &&
              loadDetailAndEnh(resolvedProfileId, isGlobalEdit)
            }
            disabled={loading}
            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium dark:border-slate-700 dark:bg-slate-900"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新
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

      {/* Tabs */}
      <div className="flex flex-wrap gap-1.5 rounded-2xl border border-slate-200 bg-white p-1.5 dark:border-slate-800 dark:bg-slate-900">
        {[
          { id: "active", label: `生效规则 (${detail?.rules.length ?? 0})`, icon: LayoutList },
          {
            id: "editor",
            label: `可视化编辑 (${
              visualRules.prepend.length +
              visualRules.append.length +
              visualRules.delete.length
            })`,
            icon: Sparkles,
          },
          {
            id: "providers",
            label: `规则集 (${globalProviders.length})`,
            icon: Database,
          },
          { id: "test", label: "命中模拟", icon: Play },
        ].map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            onClick={() => setTab(id as any)}
            className={`inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-xs font-medium transition ${
              tab === id
                ? "bg-indigo-600 text-white shadow-sm"
                : "text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            }`}
          >
            <Icon className="h-3.5 w-3.5" />
            {label}
          </button>
        ))}
      </div>

      {/* TAB 1: Active rules */}
      {tab === "active" && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-slate-400" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="搜索规则/域名/策略..."
                className="w-56 rounded-xl border border-slate-200 bg-white py-1.5 pr-3 pl-8 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-900"
              />
            </div>
            <select
              value={sourceFilter}
              onChange={(e) => setSourceFilter(e.target.value)}
              className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-900"
            >
              <option value="all">全部来源</option>
              <option value="global_prepend">全局前置</option>
              <option value="profile_prepend">订阅前置</option>
              <option value="base">配置自带</option>
              <option value="profile_append">订阅后置</option>
              <option value="global_append">全局后置</option>
              <option value="match">兜底 MATCH</option>
            </select>
          </div>

          <div className="overflow-x-auto rounded-2xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
            <table className="w-full min-w-[680px] text-left text-xs">
              <thead className="border-b border-slate-200 bg-slate-50 text-[11px] text-slate-500 dark:border-slate-800 dark:bg-slate-950/60">
                <tr>
                  <th className="w-12 px-3 py-2.5 font-medium">#</th>
                  <th className="w-24 px-2 py-2.5 font-medium">来源</th>
                  <th className="w-36 px-3 py-2.5 font-medium">类型</th>
                  <th className="px-3 py-2.5 font-medium">匹配内容</th>
                  <th className="w-36 px-3 py-2.5 font-medium">策略</th>
                  <th className="w-24 px-3 py-2.5 text-right font-medium">操作</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
                {filteredRules.slice(0, 600).map((r) => {
                  const sm = SOURCE_META[r.source] || SOURCE_META.base;
                  return (
                    <tr
                      key={`${r.index}-${r.rule}`}
                      className="hover:bg-slate-50 dark:hover:bg-slate-800/40"
                    >
                      <td className="px-3 py-2 text-slate-400 tabular-nums">
                        {r.index + 1}
                      </td>
                      <td className="px-2 py-2">
                        <span
                          className={`inline-block rounded-md px-1.5 py-0.5 text-[10px] font-medium ${sm.cls}`}
                        >
                          {sm.label}
                        </span>
                      </td>
                      <td className="mono px-3 py-2 text-[11px] font-medium text-indigo-600 dark:text-indigo-400">
                        {r.rule_type}
                      </td>
                      <td className="mono max-w-sm truncate px-3 py-2 text-[11px]">
                        {r.payload || "—"}
                        {r.no_resolve && (
                          <span className="ml-1.5 rounded bg-slate-100 px-1 py-0.5 text-[9px] text-slate-500 dark:bg-slate-800">
                            no-resolve
                          </span>
                        )}
                      </td>
                      <td className="px-3 py-2 font-medium">{r.proxy}</td>
                      <td className="px-3 py-2 text-right">
                        <div className="inline-flex items-center gap-1">
                          <button
                            onClick={() => quickPrependFromRule(r)}
                            className="rounded-lg px-1.5 py-1 text-[10px] text-indigo-600 hover:bg-indigo-50 dark:text-indigo-400 dark:hover:bg-indigo-950/50"
                            title="复制并前置覆盖"
                          >
                            前置
                          </button>
                          {r.rule_type !== "MATCH" && (
                            <button
                              onClick={() => quickBlockRule(r)}
                              className="rounded-lg p-1 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40"
                              title="屏蔽此规则（加入 delete）"
                            >
                              <Ban className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* TAB 2: Visual Editor */}
      {tab === "editor" && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="inline-flex rounded-xl border border-slate-200 bg-white p-0.5 dark:border-slate-800 dark:bg-slate-900">
              <button
                onClick={() => {
                  setVisualRules(parseRulesEnhYaml(yamlDraft));
                  setEditorMode("visual");
                }}
                className={`inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium ${
                  editorMode === "visual"
                    ? "bg-indigo-600 text-white"
                    : "text-slate-600 dark:text-slate-300"
                }`}
              >
                <LayoutList className="h-3.5 w-3.5" /> 可视化
              </button>
              <button
                onClick={() => {
                  setYamlDraft(dumpRulesEnhYaml(visualRules));
                  setEditorMode("yaml");
                }}
                className={`inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium ${
                  editorMode === "yaml"
                    ? "bg-indigo-600 text-white"
                    : "text-slate-600 dark:text-slate-300"
                }`}
              >
                <Code2 className="h-3.5 w-3.5" /> YAML 源码
              </button>
            </div>
            <button
              onClick={() =>
                editorMode === "yaml"
                  ? persistRulesEnh(visualRules, yamlDraft)
                  : persistRulesEnh(visualRules)
              }
              disabled={saving}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
            >
              <Save className="h-3.5 w-3.5" />
              {saving ? "校验应用中..." : "校验并保存规则"}
            </button>
          </div>

          {editorMode === "yaml" ? (
            <CodeEditor value={yamlDraft} onChange={setYamlDraft} rows={20} />
          ) : (
            <>
              {/* Builder bar */}
              <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
                <div className="mb-2.5 text-xs font-semibold">添加规则</div>
                <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-6">
                  <select
                    value={newRuleBucket}
                    onChange={(e) =>
                      setNewRuleBucket(e.target.value as "prepend" | "append")
                    }
                    className="rounded-xl border border-slate-300 bg-white px-2.5 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
                  >
                    <option value="prepend">前置 (prepend · 最高优)</option>
                    <option value="append">后置 (append · MATCH 前)</option>
                  </select>
                  <select
                    value={newRuleType}
                    onChange={(e) => setNewRuleType(e.target.value)}
                    className="mono rounded-xl border border-slate-300 bg-white px-2.5 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
                  >
                    {RULE_TYPES.map((rt) => (
                      <option key={rt} value={rt}>
                        {rt}
                      </option>
                    ))}
                  </select>

                  {newRuleType === "RULE-SET" ? (
                    <select
                      value={newRulePayload}
                      onChange={(e) => setNewRulePayload(e.target.value)}
                      className="mono rounded-xl border border-slate-300 bg-white px-2.5 py-2 text-xs lg:col-span-2 dark:border-slate-700 dark:bg-slate-950"
                    >
                      <option value="">选择全局规则集...</option>
                      {globalProviders.map((rp) => (
                        <option key={rp.id} value={rp.name}>
                          {rp.name} ({rp.behavior}/{rp.format})
                        </option>
                      ))}
                    </select>
                  ) : (
                    <input
                      value={newRulePayload}
                      onChange={(e) => setNewRulePayload(e.target.value)}
                      disabled={newRuleType === "MATCH"}
                      placeholder={
                        newRuleType === "MATCH"
                          ? "无需匹配内容"
                          : "例如 google.com / 192.168.0.0/16 / CN"
                      }
                      className="mono rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs disabled:opacity-40 lg:col-span-2 dark:border-slate-700 dark:bg-slate-950"
                    />
                  )}

                  <select
                    value={newRuleProxy}
                    onChange={(e) => setNewRuleProxy(e.target.value)}
                    className="rounded-xl border border-slate-300 bg-white px-2.5 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
                  >
                    {(detail?.proxy_groups || ["DIRECT", "REJECT"]).map((g) => (
                      <option key={g} value={g}>
                        {g}
                      </option>
                    ))}
                  </select>

                  <button
                    onClick={addBuiltRule}
                    className="inline-flex items-center justify-center gap-1 rounded-xl bg-indigo-600 px-3 py-2 text-xs font-medium text-white hover:bg-indigo-700"
                  >
                    <Plus className="h-3.5 w-3.5" /> 加入列表
                  </button>
                </div>
                {NO_RESOLVE_TYPES.has(newRuleType) && (
                  <label className="mt-2.5 inline-flex items-center gap-1.5 text-[11px] text-slate-500">
                    <input
                      type="checkbox"
                      checked={newRuleNoResolve}
                      onChange={(e) => setNewRuleNoResolve(e.target.checked)}
                    />
                    附加 <code className="mono">no-resolve</code>（避免触发 DNS 解析）
                  </label>
                )}
              </div>

              {/* 3 buckets with drag & drop */}
              <div className="grid gap-4 lg:grid-cols-3">
                {(
                  [
                    {
                      key: "prepend",
                      title: "前置规则 (prepend)",
                      hint: "最高优先级，永远在最顶部",
                    },
                    {
                      key: "append",
                      title: "后置规则 (append)",
                      hint: "自动插入在最后一条 MATCH 之前",
                    },
                    {
                      key: "delete",
                      title: "屏蔽规则 (delete)",
                      hint: "剔除配置自带的同名规则",
                    },
                  ] as const
                ).map((sec) => (
                  <div
                    key={sec.key}
                    onDragOver={(e) => e.preventDefault()}
                    onDrop={() => {
                      if (dragInfo && visualRules[sec.key].length === 0) {
                        handleDrop(sec.key, 0);
                      }
                    }}
                    className="flex flex-col rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900"
                  >
                    <div className="mb-1 flex items-center justify-between">
                      <h3 className="text-sm font-semibold">{sec.title}</h3>
                      <span className="text-[11px] text-slate-400">
                        {visualRules[sec.key].length}
                      </span>
                    </div>
                    <p className="mb-3 text-[11px] text-slate-400">{sec.hint}</p>
                    <div className="flex-1 space-y-1.5">
                      {visualRules[sec.key].length === 0 ? (
                        <div className="rounded-xl border border-dashed border-slate-200 py-8 text-center text-[11px] text-slate-400 dark:border-slate-700">
                          暂无规则（可拖拽至此）
                        </div>
                      ) : (
                        visualRules[sec.key].map((item, idx) => (
                          <div
                            key={`${sec.key}-${idx}-${item}`}
                            draggable
                            onDragStart={() =>
                              setDragInfo({ bucket: sec.key, idx })
                            }
                            onDragOver={(e) => e.preventDefault()}
                            onDrop={() => handleDrop(sec.key, idx)}
                            className="flex items-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-2 py-1.5 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                          >
                            <GripVertical className="h-3.5 w-3.5 shrink-0 cursor-grab text-slate-400" />
                            <span
                              className="mono min-w-0 flex-1 truncate"
                              title={item}
                            >
                              {item}
                            </span>
                            <div className="flex shrink-0 items-center gap-0.5">
                              <button
                                onClick={() => moveItem(sec.key, idx, -1)}
                                className="rounded p-0.5 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-800"
                                title="上移"
                              >
                                <ArrowUp className="h-3 w-3" />
                              </button>
                              <button
                                onClick={() => moveItem(sec.key, idx, 1)}
                                className="rounded p-0.5 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-800"
                                title="下移"
                              >
                                <ArrowDown className="h-3 w-3" />
                              </button>
                              {(sec.key === "prepend" ||
                                sec.key === "append") && (
                                <button
                                  onClick={() => moveAcross(sec.key, idx)}
                                  className="rounded p-0.5 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-800"
                                  title={
                                    sec.key === "prepend"
                                      ? "移到后置"
                                      : "移到前置"
                                  }
                                >
                                  <ArrowLeftRight className="h-3 w-3" />
                                </button>
                              )}
                              <button
                                onClick={() => removeItem(sec.key, idx)}
                                className="rounded p-0.5 text-slate-400 hover:text-rose-500"
                                title="删除"
                              >
                                <Trash2 className="h-3 w-3" />
                              </button>
                            </div>
                          </div>
                        ))
                      )}
                    </div>
                  </div>
                ))}
              </div>
            </>
          )}
        </div>
      )}

      {/* TAB 3: Rule-Providers */}
      {tab === "providers" && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs text-slate-500">
              全局规则集库：启用或被 <code className="mono">RULE-SET</code>{" "}
              引用时会自动注入配置
            </div>
            <button
              onClick={() => {
                setEditingRp({
                  name: "",
                  behavior: "domain",
                  format: "mrs",
                  url: "",
                  interval: 86400,
                  enabled: true,
                  desc: "",
                });
                setRpModalOpen(true);
              }}
              className="inline-flex items-center gap-1 rounded-xl bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
            >
              <Plus className="h-3.5 w-3.5" /> 自定义规则集
            </button>
          </div>

          <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
            <div className="mb-2.5 text-xs font-semibold">一键添加内置预设</div>
            <div className="flex flex-wrap gap-2">
              {presets.map((pr) => {
                const exists = globalProviders.some((x) => x.name === pr.name);
                return (
                  <button
                    key={pr.name}
                    disabled={exists}
                    onClick={async () => {
                      await api.addRuleProviderPreset(pr.name);
                      await loadMeta();
                      notify("ok", `已添加规则集预设：${pr.name}`);
                    }}
                    className={`rounded-xl border px-3 py-1.5 text-xs font-medium transition ${
                      exists
                        ? "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/50 dark:text-emerald-300"
                        : "border-slate-200 hover:border-indigo-400 hover:bg-indigo-50 dark:border-slate-700 dark:hover:bg-indigo-950/40"
                    }`}
                    title={pr.desc}
                  >
                    {exists ? "✓ " : "+ "}
                    {pr.name}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {globalProviders.map((rp) => {
              const live = loadedProviders[rp.name];
              return (
                <div
                  key={rp.id}
                  className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="truncate text-sm font-semibold">
                        {rp.name}
                      </div>
                      <div className="mt-0.5 text-[11px] text-slate-500">
                        {rp.behavior} · {rp.format} · {Math.round(rp.interval / 3600)}h
                        {live ? ` · 已加载 ${live.ruleCount} 条` : ""}
                      </div>
                    </div>
                    <button
                      onClick={async () => {
                        await api.updateRuleProvider(rp.id, {
                          ...rp,
                          enabled: !rp.enabled,
                        });
                        await loadMeta();
                      }}
                      className={`shrink-0 rounded-lg px-2 py-0.5 text-[10px] font-medium ${
                        rp.enabled
                          ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                          : "bg-slate-100 text-slate-500 dark:bg-slate-800"
                      }`}
                    >
                      {rp.enabled ? "已启用" : "停用"}
                    </button>
                  </div>
                  <div className="mono mt-2 truncate text-[10px] text-slate-400" title={rp.url}>
                    {rp.url}
                  </div>
                  <div className="mt-3 flex items-center justify-end gap-1.5 border-t border-slate-100 pt-2.5 dark:border-slate-800">
                    {live && (
                      <button
                        onClick={async () => {
                          await api.clash(
                            `providers/rules/${encodeURIComponent(rp.name)}`,
                            { method: "PUT" }
                          );
                          if (resolvedProfileId)
                            await loadDetailAndEnh(resolvedProfileId, isGlobalEdit);
                          notify("ok", `已刷新规则集 ${rp.name}`);
                        }}
                        className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                        title="刷新内核缓存"
                      >
                        <RefreshCw className="h-3.5 w-3.5" />
                      </button>
                    )}
                    <button
                      onClick={() => {
                        setEditingRp(rp);
                        setRpModalOpen(true);
                      }}
                      className="rounded-lg px-2 py-1 text-[11px] text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                    >
                      编辑
                    </button>
                    <button
                      onClick={async () => {
                        if (!confirm(`删除规则集「${rp.name}」？`)) return;
                        await api.deleteRuleProvider(rp.id);
                        await loadMeta();
                      }}
                      className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* TAB 4: Simulator */}
      {tab === "test" && (
        <div className="space-y-4">
          <form
            onSubmit={runSimulation}
            className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900"
          >
            <div className="mb-3 text-sm font-semibold">规则命中模拟</div>
            <div className="grid gap-3 sm:grid-cols-4">
              <input
                value={testTarget}
                onChange={(e) => setTestTarget(e.target.value)}
                placeholder="域名或 IP（如 www.google.com）"
                className="mono rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs sm:col-span-2 dark:border-slate-700 dark:bg-slate-950"
              />
              <input
                value={testPort}
                onChange={(e) => setTestPort(e.target.value)}
                placeholder="端口（可选）"
                className="rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
              <input
                value={testProcess}
                onChange={(e) => setTestProcess(e.target.value)}
                placeholder="进程名（可选）"
                className="rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <button
              type="submit"
              className="mt-3 inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700"
            >
              <Play className="h-3.5 w-3.5" /> 开始模拟
            </button>
          </form>

          {testResult && (
            <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
              <div className="flex flex-wrap items-center gap-2">
                <CheckCircle2 className="h-5 w-5 text-emerald-500" />
                <span className="text-sm font-semibold">
                  最终策略：
                  <span className="ml-1 text-indigo-600 dark:text-indigo-400">
                    {testResult.final_proxy || "未命中"}
                  </span>
                </span>
                <span
                  className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                    testResult.confidence === "exact"
                      ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                      : "bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300"
                  }`}
                >
                  {testResult.confidence === "exact"
                    ? "精确匹配"
                    : testResult.confidence === "best_effort"
                    ? "尽力匹配（含 Geo/规则集跳过）"
                    : "无匹配"}
                </span>
              </div>
              {testResult.rule && (
                <div className="mono mt-3 rounded-xl bg-slate-50 p-3 text-xs dark:bg-slate-950">
                  #{testResult.rule.index + 1} · {testResult.rule.rule}
                </div>
              )}
              {testResult.notes.length > 0 && (
                <ul className="mt-3 list-disc space-y-1 pl-5 text-[11px] text-slate-500">
                  {testResult.notes.map((n, i) => (
                    <li key={i}>{n}</li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>
      )}

      {/* Rule Provider Modal */}
      <Modal
        open={rpModalOpen}
        title={editingRp.id ? `编辑规则集：${editingRp.name}` : "新建规则集"}
        onClose={() => setRpModalOpen(false)}
      >
        <div className="space-y-3">
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-500">名称</label>
              <input
                value={editingRp.name || ""}
                onChange={(e) =>
                  setEditingRp({ ...editingRp, name: e.target.value })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-500">
                更新周期（秒）
              </label>
              <input
                type="number"
                value={editingRp.interval ?? 86400}
                onChange={(e) =>
                  setEditingRp({
                    ...editingRp,
                    interval: Number(e.target.value),
                  })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-500">行为</label>
              <select
                value={editingRp.behavior || "domain"}
                onChange={(e) =>
                  setEditingRp({ ...editingRp, behavior: e.target.value })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="domain">domain</option>
                <option value="ipcidr">ipcidr</option>
                <option value="classical">classical</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-500">格式</label>
              <select
                value={editingRp.format || "mrs"}
                onChange={(e) =>
                  setEditingRp({ ...editingRp, format: e.target.value })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="mrs">mrs</option>
                <option value="yaml">yaml</option>
                <option value="text">text</option>
              </select>
            </div>
          </div>
          <div>
            <label className="mb-1 block text-xs text-slate-500">URL</label>
            <input
              value={editingRp.url || ""}
              onChange={(e) =>
                setEditingRp({ ...editingRp, url: e.target.value })
              }
              className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
            />
          </div>
          <div className="flex justify-end gap-2 pt-2">
            <button
              onClick={() => setRpModalOpen(false)}
              className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
            >
              取消
            </button>
            <button
              onClick={saveRuleProvider}
              className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700"
            >
              保存
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
