import React, { useEffect, useState } from "react";
import {
  Plus,
  RefreshCw,
  Trash2,
  Edit3,
  Eye,
  Wand2,
  CheckCircle2,
  Upload,
  Clock,
  Server,
  Layers,
  Globe,
  FileCode2,
  GitBranch,
} from "lucide-react";
import {
  api,
  formatBytes,
  formatExpire,
  formatRelativeCountdown,
  formatTime,
} from "../api";
import type {
  CollectionConfig,
  EnhancementSet,
  ManualNode,
  ProfileMeta,
} from "../types";
import { Modal } from "../components/Modal";
import { CodeEditor } from "../components/CodeEditor";
import { CustomGroupsTab } from "../components/CustomGroupsTab";

const ENH_TABS: { key: keyof EnhancementSet; label: string; hint: string }[] = [
  { key: "merge", label: "Merge (YAML)", hint: "深度合并到最终配置中" },
  {
    key: "script",
    label: "Script (JS)",
    hint: "QuickJS 执行 function main(config, profileName) { return config; }",
  },
  {
    key: "rules",
    label: "Rules",
    hint: "支持 prepend / append / delete 数组",
  },
  {
    key: "proxies",
    label: "Proxies",
    hint: "支持 prepend / append / delete 节点",
  },
  {
    key: "groups",
    label: "Groups",
    hint: "支持 prepend / append / delete 策略组",
  },
];

const DEFAULT_COLLECTION: CollectionConfig = {
  sources: [],
  include_manual_nodes: true,
  add_prefix: true,
  filter_regex: "",
  exclude_regex:
    "(?i)(剩余流量|套餐到期|官网|失联|防丢|过期|到期|流量|重置|地址|群组|通知|客服)",
  test_url: "https://www.gstatic.com/generate_204",
  test_interval: 120,
  test_tolerance: 30,
  test_lazy: true,
  test_timeout: 3000,
  test_max_failed_times: 2,
  test_expected_status: "204",
  test_interrupt_exist_connections: false,
  test_idle_timeout: 0,
  default_match_group: "手动选择",
};

export const ProfilesPage: React.FC<{
  initialTab?: "profiles" | "nodes" | "groups";
  onTabChange?: (tab: "profiles" | "nodes" | "groups") => void;
  onCoreChanged: () => void;
  onOpenRules?: (profileId: string) => void;
  onOpenGroups?: () => void;
}> = ({ initialTab, onTabChange, onCoreChanged, onOpenRules, onOpenGroups }) => {
  const [tab, setTabState] = useState<"profiles" | "nodes" | "groups">(
    initialTab || "profiles"
  );
  const setTab = (next: "profiles" | "nodes" | "groups") => {
    if (next === "groups" && onOpenGroups) {
      onOpenGroups();
      return;
    }
    setTabState(next);
    onTabChange?.(next);
  };
  useEffect(() => {
    if (initialTab === "groups" && onOpenGroups) {
      onOpenGroups();
      return;
    }
    if (initialTab) setTabState(initialTab);
  }, [initialTab]);
  const [profiles, setProfiles] = useState<ProfileMeta[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [nodes, setNodes] = useState<ManualNode[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [toast, setToast] = useState<{ type: "ok" | "err"; text: string } | null>(
    null
  );

  // Modals
  const [editOpen, setEditOpen] = useState(false);
  const [editingProfile, setEditingProfile] = useState<Partial<ProfileMeta> & {
    content?: string;
    isNew?: boolean;
  }>({});

  const [enhOpen, setEnhOpen] = useState(false);
  const [enhTarget, setEnhTarget] = useState<{
    id: string | "global";
    name: string;
  } | null>(null);
  const [enhData, setEnhData] = useState<EnhancementSet>({
    merge: "",
    script: "",
    rules: "",
    proxies: "",
    groups: "",
  });
  const [enhTab, setEnhTab] = useState<keyof EnhancementSet>("merge");

  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewYaml, setPreviewYaml] = useState("");
  const [previewTitle, setPreviewTitle] = useState("");

  const [importOpen, setImportOpen] = useState(false);
  const [importPath, setImportPath] = useState(
    "/home/xiesibo/.local/share/io.github.clash-verge-rev.clash-verge-rev"
  );
  const [skipStaleDays, setSkipStaleDays] = useState(60);

  const [nodeModalOpen, setNodeModalOpen] = useState(false);
  const [editingNode, setEditingNode] = useState<Partial<ManualNode>>({
    raw_yaml: "",
    enabled: true,
  });

  const notify = (type: "ok" | "err", text: string) => {
    setToast({ type, text });
    setTimeout(() => setToast(null), 5000);
  };

  const load = async () => {
    const [pRes, nRes] = await Promise.all([
      api.listProfiles(),
      api.listManualNodes(),
    ]);
    setProfiles(pRes.profiles);
    setActiveId(pRes.active_profile_id);
    setNodes(nRes);
  };

  useEffect(() => {
    load().catch((e) => notify("err", e.message));
  }, []);

  const openNewProfile = (type: "remote" | "local" | "collection") => {
    setEditingProfile({
      isNew: true,
      type,
      name: "",
      url: "",
      user_agent: "clash-verge/v2.6.0",
      update_interval_minutes: 1440,
      allow_auto_update: true,
      self_proxy: false,
      custom_proxy: "",
      enable_global_enhancements: true,
      content:
        type === "local"
          ? "proxies: []\nproxy-groups:\n  - name: 节点选择\n    type: select\n    proxies: [DIRECT]\nrules:\n  - MATCH,节点选择\n"
          : "",
      collection: type === "collection" ? { ...DEFAULT_COLLECTION } : undefined,
    });
    setEditOpen(true);
  };

  const openEditProfile = async (p: ProfileMeta) => {
    let content = "";
    if (p.type === "local") {
      const full = await api.getProfile(p.id);
      content = full.content;
    }
    setEditingProfile({
      ...p,
      content,
      collection: p.collection || { ...DEFAULT_COLLECTION },
      isNew: false,
    });
    setEditOpen(true);
  };

  const saveProfile = async () => {
    try {
      if (editingProfile.isNew) {
        await api.createProfile({
          ...editingProfile,
          activate: profiles.length === 0,
        });
        notify("ok", "配置已创建");
      } else if (editingProfile.id) {
        await api.updateProfile(editingProfile.id, editingProfile);
        notify("ok", "配置已保存");
      }
      setEditOpen(false);
      await load();
      onCoreChanged();
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const activate = async (id: string) => {
    setBusyId(id);
    try {
      const res = await api.activateProfile(id);
      notify("ok", `已切换并加载 ${res.node_count} 个节点`);
      await load();
      onCoreChanged();
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setBusyId(null);
    }
  };

  const refresh = async (id: string) => {
    setBusyId(id);
    try {
      const meta = await api.refreshProfile(id);
      notify("ok", `刷新成功：${meta.name}（${meta.node_count} 节点）`);
      await load();
      onCoreChanged();
    } catch (e: any) {
      notify("err", `刷新失败：${e.message}`);
      await load();
    } finally {
      setBusyId(null);
    }
  };

  const remove = async (p: ProfileMeta) => {
    if (!confirm(`确定删除配置「${p.name}」？`)) return;
    try {
      await api.deleteProfile(p.id);
      notify("ok", "已删除");
      await load();
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const openEnhancements = async (id: string | "global", name: string) => {
    try {
      const data =
        id === "global"
          ? await api.getGlobalEnhancements()
          : await api.getProfileEnhancements(id);
      setEnhData(data);
      setEnhTarget({ id, name });
      setEnhTab("merge");
      setEnhOpen(true);
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const saveEnhancements = async () => {
    if (!enhTarget) return;
    try {
      if (enhTarget.id === "global") {
        await api.saveGlobalEnhancements(enhData);
      } else {
        await api.saveProfileEnhancements(enhTarget.id, enhData);
      }
      notify("ok", "覆写增强已校验并应用");
      setEnhOpen(false);
      onCoreChanged();
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const openPreview = async (p: ProfileMeta) => {
    try {
      const res = await api.previewProfile(p.id);
      setPreviewTitle(`${p.name} — 合成预览（${res.node_count} 节点）`);
      setPreviewYaml(res.yaml);
      setPreviewOpen(true);
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const saveNode = async () => {
    try {
      if (editingNode.id) {
        await api.updateManualNode(
          editingNode.id,
          editingNode.raw_yaml || "",
          editingNode.enabled ?? true
        );
        notify("ok", "节点已更新");
      } else {
        const res = await api.createManualNode(
          editingNode.raw_yaml || "",
          editingNode.enabled ?? true
        );
        notify("ok", `已添加 ${res.length} 个自建节点`);
      }
      setNodeModalOpen(false);
      await load();
      onCoreChanged();
    } catch (e: any) {
      notify("err", e.message);
    }
  };

  const remoteAndLocalSources = profiles.filter(
    (p) => p.type === "remote" || p.type === "local"
  );

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <h2 className="text-xl font-bold tracking-tight">配置与订阅</h2>
          <div className="ml-2 inline-flex rounded-xl border border-slate-200 bg-white p-0.5 dark:border-slate-800 dark:bg-slate-900">
            <button
              onClick={() => setTab("profiles")}
              className={`rounded-lg px-3 py-1 text-xs font-medium transition ${
                tab === "profiles"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              订阅与组合 ({profiles.length})
            </button>
            <button
              onClick={() => setTab("nodes")}
              className={`rounded-lg px-3 py-1 text-xs font-medium transition ${
                tab === "nodes"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              自建节点池 ({nodes.length})
            </button>
            <button
              onClick={() => setTab("groups")}
              className={`rounded-lg px-3 py-1 text-xs font-medium transition ${
                tab === "groups"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              策略组
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            onClick={() => openEnhancements("global", "全局增强五件套")}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
          >
            <Wand2 className="h-3.5 w-3.5 text-indigo-500" />
            全局覆写
          </button>
          <button
            onClick={() => setImportOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
          >
            <Upload className="h-3.5 w-3.5 text-emerald-500" />
            导入 Verge
          </button>
          {tab === "groups" ? null : tab === "profiles" ? (
            <>
              <button
                onClick={() => openNewProfile("remote")}
                className="inline-flex items-center gap-1 rounded-xl bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
              >
                <Plus className="h-3.5 w-3.5" /> 远程订阅
              </button>
              <button
                onClick={() => openNewProfile("collection")}
                className="inline-flex items-center gap-1 rounded-xl bg-violet-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-violet-700"
              >
                <Layers className="h-3.5 w-3.5" /> 组合订阅
              </button>
              <button
                onClick={() => openNewProfile("local")}
                className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900"
              >
                <FileCode2 className="h-3.5 w-3.5" /> 本地配置
              </button>
            </>
          ) : (
            <button
              onClick={() => {
                setEditingNode({
                  raw_yaml:
                    "# 粘贴单个节点或 proxies 列表 YAML\n- name: 示例节点\n  type: vless\n  server: example.com\n  port: 443\n",
                  enabled: true,
                });
                setNodeModalOpen(true);
              }}
              className="inline-flex items-center gap-1 rounded-xl bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
            >
              <Plus className="h-3.5 w-3.5" /> 添加节点
            </button>
          )}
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

      {tab === "groups" ? (
        <CustomGroupsTab onCoreChanged={onCoreChanged} onNotify={notify} />
      ) : tab === "profiles" ? (
        profiles.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-slate-300 bg-white p-12 text-center dark:border-slate-700 dark:bg-slate-900">
            <Layers className="mx-auto mb-3 h-8 w-8 text-slate-300" />
            <div className="text-sm font-medium">还没有任何订阅配置</div>
            <p className="mt-1 text-xs text-slate-500">
              点击上方「远程订阅」「组合订阅」新建，或点「导入 Verge」一键迁入备份
            </p>
          </div>
        ) : (
          <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
            {profiles.map((p) => {
              const isActive = p.id === activeId;
              const extra = p.extra;
              const used = (extra?.upload || 0) + (extra?.download || 0);
              const pct =
                extra && extra.total > 0
                  ? Math.min(100, (used / extra.total) * 100)
                  : 0;
              return (
                <div
                  key={p.id}
                  className={`flex flex-col rounded-2xl border bg-white p-4 transition dark:bg-slate-900 ${
                    isActive
                      ? "border-indigo-500 ring-2 ring-indigo-500/15"
                      : "border-slate-200 dark:border-slate-800"
                  }`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        {p.type === "collection" ? (
                          <Layers className="h-4 w-4 shrink-0 text-violet-500" />
                        ) : p.type === "local" ? (
                          <FileCode2 className="h-4 w-4 shrink-0 text-amber-500" />
                        ) : (
                          <Globe className="h-4 w-4 shrink-0 text-indigo-500" />
                        )}
                        <h3 className="truncate text-sm font-semibold">
                          {p.name}
                        </h3>
                      </div>
                      <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
                        <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] dark:bg-slate-800">
                          {p.type === "collection"
                            ? "组合订阅"
                            : p.type === "local"
                            ? "本地"
                            : "远程"}
                        </span>
                        <span>{p.node_count} 节点</span>
                        {isActive && (
                          <span className="inline-flex items-center gap-0.5 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                            <CheckCircle2 className="h-2.5 w-2.5" /> 使用中
                          </span>
                        )}
                      </div>
                    </div>
                    <button
                      onClick={() => refresh(p.id)}
                      disabled={busyId === p.id}
                      className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                      title="立即刷新"
                    >
                      <RefreshCw
                        className={`h-4 w-4 ${busyId === p.id ? "animate-spin" : ""}`}
                      />
                    </button>
                  </div>

                  {extra && extra.total > 0 && (
                    <div className="mt-3">
                      <div className="mb-1 flex justify-between text-[11px] text-slate-500 tabular-nums">
                        <span>
                          {formatBytes(used)} / {formatBytes(extra.total)}
                        </span>
                        <span>到期 {formatExpire(extra.expire)}</span>
                      </div>
                      <div className="h-1.5 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                        <div
                          className={`h-full rounded-full ${
                            pct > 90 ? "bg-rose-500" : "bg-indigo-500"
                          }`}
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                    </div>
                  )}

                  {p.type === "collection" && p.collection && (
                    <div className="mt-3 text-[11px] text-slate-500">
                      来源：{p.collection.sources.length} 条订阅
                      {p.collection.include_manual_nodes ? " + 自建节点池" : ""}
                    </div>
                  )}

                  <div className="mt-3 flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-400">
                    <span>更新：{formatTime(p.updated_at)}</span>
                    {p.type === "remote" && (
                      <span className="inline-flex items-center gap-1">
                        <Clock className="h-3 w-3" />
                        {p.allow_auto_update
                          ? `每 ${p.update_interval_minutes} 分钟 · ${formatRelativeCountdown(
                              p.updated_at,
                              p.update_interval_minutes
                            )}`
                          : "已关闭自动更新"}
                      </span>
                    )}
                  </div>

                  {p.last_error && (
                    <div className="mt-2 truncate rounded-lg bg-rose-50 px-2.5 py-1.5 text-[11px] text-rose-600 dark:bg-rose-950/50 dark:text-rose-300" title={p.last_error}>
                      {p.last_error}
                    </div>
                  )}

                  <div className="mt-auto flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 pt-3 mt-3 dark:border-slate-800">
                    <button
                      onClick={() => activate(p.id)}
                      disabled={isActive || busyId === p.id}
                      className={`rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                        isActive
                          ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300"
                          : "bg-indigo-600 text-white hover:bg-indigo-700 disabled:opacity-50"
                      }`}
                    >
                      {isActive ? "已激活" : "切换启用"}
                    </button>
                    <div className="flex items-center gap-1">
                      {onOpenRules && (
                        <button
                          onClick={() => onOpenRules(p.id)}
                          className="rounded-lg p-1.5 text-slate-500 hover:bg-indigo-50 hover:text-indigo-600 dark:hover:bg-indigo-950/40"
                          title="可视化编辑规则"
                        >
                          <GitBranch className="h-3.5 w-3.5" />
                        </button>
                      )}
                      <button
                        onClick={() => openEnhancements(p.id, p.name)}
                        className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                        title="覆写增强五件套"
                      >
                        <Wand2 className="h-3.5 w-3.5" />
                      </button>
                      <button
                        onClick={() => openPreview(p)}
                        className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                        title="预览最终 YAML"
                      >
                        <Eye className="h-3.5 w-3.5" />
                      </button>
                      <button
                        onClick={() => openEditProfile(p)}
                        className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                        title="编辑"
                      >
                        <Edit3 className="h-3.5 w-3.5" />
                      </button>
                      <button
                        onClick={() => remove(p)}
                        disabled={isActive}
                        className="rounded-lg p-1.5 text-slate-500 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-30 dark:hover:bg-rose-950/40"
                        title="删除"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )
      ) : (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {nodes.map((n) => (
            <div
              key={n.id}
              className="flex items-center justify-between gap-2 rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900"
            >
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <Server className="h-4 w-4 shrink-0 text-indigo-500" />
                  <span className="truncate text-sm font-semibold">{n.name}</span>
                </div>
                <div className="mt-1 truncate text-[11px] text-slate-500">
                  <span className="uppercase">{n.protocol}</span> · {n.server}:
                  {n.port}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <button
                  onClick={async () => {
                    await api.updateManualNode(n.id, n.raw_yaml, !n.enabled);
                    await load();
                    onCoreChanged();
                  }}
                  className={`rounded-lg px-2 py-1 text-[10px] font-medium ${
                    n.enabled
                      ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                      : "bg-slate-100 text-slate-500 dark:bg-slate-800"
                  }`}
                >
                  {n.enabled ? "已启用" : "已停用"}
                </button>
                <button
                  onClick={() => {
                    setEditingNode(n);
                    setNodeModalOpen(true);
                  }}
                  className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                >
                  <Edit3 className="h-3.5 w-3.5" />
                </button>
                <button
                  onClick={async () => {
                    if (!confirm(`删除自建节点「${n.name}」？`)) return;
                    await api.deleteManualNode(n.id);
                    await load();
                    onCoreChanged();
                  }}
                  className="rounded-lg p-1.5 text-slate-500 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Edit/Create Profile Modal */}
      <Modal
        open={editOpen}
        title={editingProfile.isNew ? "新建配置" : `编辑：${editingProfile.name}`}
        onClose={() => setEditOpen(false)}
        wide
      >
        <div className="space-y-4">
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                名称
              </label>
              <input
                value={editingProfile.name || ""}
                onChange={(e) =>
                  setEditingProfile({ ...editingProfile, name: e.target.value })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                描述（可选）
              </label>
              <input
                value={editingProfile.desc || ""}
                onChange={(e) =>
                  setEditingProfile({ ...editingProfile, desc: e.target.value })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>

          {editingProfile.type === "remote" && (
            <>
              <div>
                <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                  订阅 URL
                </label>
                <input
                  value={editingProfile.url || ""}
                  onChange={(e) =>
                    setEditingProfile({ ...editingProfile, url: e.target.value })
                  }
                  placeholder="https://..."
                  className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                />
              </div>

              <div className="grid gap-3 sm:grid-cols-3">
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    自动更新间隔（分钟）
                  </label>
                  <input
                    type="number"
                    min={0}
                    value={editingProfile.update_interval_minutes ?? 1440}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        update_interval_minutes: Number(e.target.value),
                      })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    User-Agent
                  </label>
                  <input
                    value={editingProfile.user_agent || ""}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        user_agent: e.target.value,
                      })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                    自定义拉取代理（可选）
                  </label>
                  <input
                    value={editingProfile.custom_proxy || ""}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        custom_proxy: e.target.value,
                      })
                    }
                    placeholder="http://127.0.0.1:7890"
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
              </div>

              <div className="flex flex-wrap gap-5 text-xs">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={editingProfile.allow_auto_update ?? true}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        allow_auto_update: e.target.checked,
                      })
                    }
                  />
                  启用定时自动更新
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={editingProfile.self_proxy ?? false}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        self_proxy: e.target.checked,
                      })
                    }
                  />
                  使用自身代理更新（self_proxy）
                </label>
              </div>
            </>
          )}

          {editingProfile.type === "collection" && editingProfile.collection && (
            <div className="space-y-3 rounded-xl border border-violet-200 bg-violet-50/40 p-4 dark:border-violet-900/60 dark:bg-violet-950/20">
              <div className="text-xs font-semibold text-violet-700 dark:text-violet-300">
                勾选要合并的订阅源
              </div>
              <div className="flex flex-wrap gap-2">
                {remoteAndLocalSources.map((src) => {
                  const checked = editingProfile.collection!.sources.includes(
                    src.id
                  );
                  return (
                    <label
                      key={src.id}
                      className={`inline-flex cursor-pointer items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs ${
                        checked
                          ? "border-violet-500 bg-violet-100 text-violet-800 dark:bg-violet-900/50 dark:text-violet-200"
                          : "border-slate-300 bg-white dark:border-slate-700 dark:bg-slate-900"
                      }`}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={(e) => {
                          const cur = editingProfile.collection!.sources;
                          const next = e.target.checked
                            ? [...cur, src.id]
                            : cur.filter((x) => x !== src.id);
                          setEditingProfile({
                            ...editingProfile,
                            collection: {
                              ...editingProfile.collection!,
                              sources: next,
                            },
                          });
                        }}
                      />
                      {src.name} ({src.node_count})
                    </label>
                  );
                })}
              </div>
              <div className="flex flex-wrap gap-5 text-xs">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={editingProfile.collection.include_manual_nodes}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          include_manual_nodes: e.target.checked,
                        },
                      })
                    }
                  />
                  包含自建节点池（{nodes.filter((n) => n.enabled).length} 个启用）
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={editingProfile.collection.add_prefix}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          add_prefix: e.target.checked,
                        },
                      })
                    }
                  />
                  自动加订阅名前缀
                </label>
              </div>
              <div className="grid gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                    节点包含正则（可选）
                  </label>
                  <input
                    value={editingProfile.collection.filter_regex}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          filter_regex: e.target.value,
                        },
                      })
                    }
                    className="mono w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                    节点排除正则（如流量/到期提示）
                  </label>
                  <input
                    value={editingProfile.collection.exclude_regex}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          exclude_regex: e.target.value,
                        },
                      })
                    }
                    className="mono w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
              </div>
              <div className="grid gap-3 sm:grid-cols-3">
                <div>
                  <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                    默认兜底策略组（MATCH）
                  </label>
                  <select
                    value={editingProfile.collection.default_match_group}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          default_match_group: e.target.value,
                        },
                      })
                    }
                    className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  >
                    <option value="手动选择">手动选择</option>
                    <option value="自动选择">自动选择</option>
                    <option value="负载均衡">负载均衡</option>
                    <option value="故障转移">故障转移</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                    测速容差 tolerance（ms）
                  </label>
                  <input
                    type="number"
                    min={0}
                    value={editingProfile.collection.test_tolerance ?? 30}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          test_tolerance: Number(e.target.value),
                        },
                      })
                    }
                    className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                    测速间隔（秒，最小 30）
                  </label>
                  <input
                    type="number"
                    min={30}
                    value={editingProfile.collection.test_interval ?? 120}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          test_interval: Math.max(30, Number(e.target.value) || 30),
                        },
                      })
                    }
                    className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
              </div>
              <div className="space-y-2 rounded-lg border border-slate-200/80 bg-white/70 p-2.5 dark:border-slate-700/70 dark:bg-slate-900/50">
                <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                  <span className="text-slate-500">测速预设：</span>
                  <button
                    type="button"
                    onClick={() =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          test_interval: 60,
                          test_tolerance: 20,
                          test_timeout: 3000,
                          test_max_failed_times: 2,
                          test_expected_status: "204",
                          test_lazy: false,
                          test_interrupt_exist_connections: true,
                        },
                      })
                    }
                    className="rounded border border-rose-200 bg-rose-50 px-2 py-0.5 font-medium text-rose-700 dark:border-rose-800/60 dark:bg-rose-950/50 dark:text-rose-300"
                  >
                    敏感切换
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          test_interval: 120,
                          test_tolerance: 30,
                          test_timeout: 3000,
                          test_max_failed_times: 2,
                          test_expected_status: "204",
                          test_lazy: true,
                          test_interrupt_exist_connections: false,
                        },
                      })
                    }
                    className="rounded border border-indigo-200 bg-indigo-50 px-2 py-0.5 font-medium text-indigo-700 dark:border-indigo-800/60 dark:bg-indigo-950/50 dark:text-indigo-300"
                  >
                    均衡
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          test_interval: 300,
                          test_tolerance: 80,
                          test_timeout: 5000,
                          test_max_failed_times: 5,
                          test_expected_status: "204",
                          test_lazy: true,
                          test_interrupt_exist_connections: false,
                        },
                      })
                    }
                    className="rounded border border-emerald-200 bg-emerald-50 px-2 py-0.5 font-medium text-emerald-700 dark:border-emerald-800/60 dark:bg-emerald-950/50 dark:text-emerald-300"
                  >
                    省流稳定
                  </button>
                </div>
                <div>
                  <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
                    <label className="text-[11px] text-slate-600 dark:text-slate-300">
                      测速 URL
                    </label>
                    <div className="flex gap-1.5 text-[10px]">
                      <button
                        type="button"
                        onClick={() =>
                          setEditingProfile({
                            ...editingProfile,
                            collection: {
                              ...editingProfile.collection!,
                              test_url: "https://cp.cloudflare.com/generate_204",
                            },
                          })
                        }
                        className="rounded border border-slate-200 px-1.5 py-0.5 text-slate-500 hover:border-indigo-400 hover:text-indigo-600 dark:border-slate-700"
                      >
                        Cloudflare 204
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          setEditingProfile({
                            ...editingProfile,
                            collection: {
                              ...editingProfile.collection!,
                              test_url: "https://www.gstatic.com/generate_204",
                            },
                          })
                        }
                        className="rounded border border-slate-200 px-1.5 py-0.5 text-slate-500 hover:border-indigo-400 hover:text-indigo-600 dark:border-slate-700"
                      >
                        Google gstatic
                      </button>
                    </div>
                  </div>
                  <input
                    value={editingProfile.collection.test_url || ""}
                    onChange={(e) =>
                      setEditingProfile({
                        ...editingProfile,
                        collection: {
                          ...editingProfile.collection!,
                          test_url: e.target.value,
                        },
                      })
                    }
                    className="mono w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div className="grid gap-3 sm:grid-cols-4">
                  <div>
                    <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                      超时 timeout（ms）
                    </label>
                    <input
                      type="number"
                      min={0}
                      step={500}
                      value={editingProfile.collection.test_timeout ?? 3000}
                      onChange={(e) =>
                        setEditingProfile({
                          ...editingProfile,
                          collection: {
                            ...editingProfile.collection!,
                            test_timeout: Math.max(0, Number(e.target.value) || 0),
                          },
                        })
                      }
                      className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                      最大失败次数
                    </label>
                    <input
                      type="number"
                      min={0}
                      max={10}
                      value={editingProfile.collection.test_max_failed_times ?? 2}
                      onChange={(e) =>
                        setEditingProfile({
                          ...editingProfile,
                          collection: {
                            ...editingProfile.collection!,
                            test_max_failed_times: Math.max(
                              0,
                              Number(e.target.value) || 0
                            ),
                          },
                        })
                      }
                      className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                      期望状态码
                    </label>
                    <input
                      value={editingProfile.collection.test_expected_status ?? "204"}
                      onChange={(e) =>
                        setEditingProfile({
                          ...editingProfile,
                          collection: {
                            ...editingProfile.collection!,
                            test_expected_status: e.target.value,
                          },
                        })
                      }
                      placeholder="204"
                      className="mono w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[11px] text-slate-600 dark:text-slate-300">
                      空闲停止(秒/sing-box)
                    </label>
                    <input
                      type="number"
                      min={0}
                      step={60}
                      value={editingProfile.collection.test_idle_timeout ?? 0}
                      onChange={(e) =>
                        setEditingProfile({
                          ...editingProfile,
                          collection: {
                            ...editingProfile.collection!,
                            test_idle_timeout: Math.max(
                              0,
                              Number(e.target.value) || 0
                            ),
                          },
                        })
                      }
                      className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-950"
                    />
                  </div>
                </div>
                <div className="flex flex-wrap gap-4 pt-0.5 text-[11px]">
                  <label className="flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={editingProfile.collection.test_lazy ?? true}
                      onChange={(e) =>
                        setEditingProfile({
                          ...editingProfile,
                          collection: {
                            ...editingProfile.collection!,
                            test_lazy: e.target.checked,
                          },
                        })
                      }
                    />
                    lazy 懒测速（Mihomo）
                  </label>
                  <label className="flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={
                        editingProfile.collection
                          .test_interrupt_exist_connections ?? false
                      }
                      onChange={(e) =>
                        setEditingProfile({
                          ...editingProfile,
                          collection: {
                            ...editingProfile.collection!,
                            test_interrupt_exist_connections: e.target.checked,
                          },
                        })
                      }
                    />
                    切换时中断存量连接（sing-box）
                  </label>
                </div>
              </div>
            </div>
          )}

          {editingProfile.type === "local" && (
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                YAML 配置内容
              </label>
              <CodeEditor
                value={editingProfile.content || ""}
                onChange={(v) =>
                  setEditingProfile({ ...editingProfile, content: v })
                }
                rows={16}
              />
            </div>
          )}

          <label className="flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={editingProfile.enable_global_enhancements ?? true}
              onChange={(e) =>
                setEditingProfile({
                  ...editingProfile,
                  enable_global_enhancements: e.target.checked,
                })
              }
            />
            应用全局增强五件套
          </label>

          <div className="flex justify-end gap-2 pt-2">
            <button
              onClick={() => setEditOpen(false)}
              className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
            >
              取消
            </button>
            <button
              onClick={saveProfile}
              className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700"
            >
              保存
            </button>
          </div>
        </div>
      </Modal>

      {/* Enhancements 5-piece Modal */}
      <Modal
        open={enhOpen}
        title={`增强五件套 — ${enhTarget?.name || ""}`}
        onClose={() => setEnhOpen(false)}
        wide
      >
        <div className="space-y-3">
          <div className="flex flex-wrap gap-1.5 border-b border-slate-200 pb-2 dark:border-slate-800">
            {ENH_TABS.map((et) => (
              <button
                key={et.key}
                onClick={() => setEnhTab(et.key)}
                className={`rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                  enhTab === et.key
                    ? "bg-indigo-600 text-white"
                    : "bg-slate-100 text-slate-600 hover:bg-slate-200 dark:bg-slate-800 dark:text-slate-300"
                }`}
              >
                {et.label}
              </button>
            ))}
          </div>
          <p className="text-[11px] text-slate-500">
            {ENH_TABS.find((x) => x.key === enhTab)?.hint}
          </p>
          <CodeEditor
            value={enhData[enhTab]}
            onChange={(v) => setEnhData({ ...enhData, [enhTab]: v })}
            rows={18}
          />
          <div className="flex justify-end gap-2 pt-2">
            <button
              onClick={() => setEnhOpen(false)}
              className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
            >
              取消
            </button>
            <button
              onClick={saveEnhancements}
              className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700"
            >
              校验并保存
            </button>
          </div>
        </div>
      </Modal>

      {/* Preview Modal */}
      <Modal
        open={previewOpen}
        title={previewTitle}
        onClose={() => setPreviewOpen(false)}
        wide
      >
        <CodeEditor value={previewYaml} onChange={() => {}} rows={22} readOnly />
      </Modal>

      {/* Import Clash Verge Modal */}
      <Modal
        open={importOpen}
        title="一键导入 Clash Verge Rev 配置 / 备份"
        onClose={() => setImportOpen(false)}
      >
        <div className="space-y-5">
          <div className="space-y-2 rounded-xl border border-slate-200 p-4 dark:border-slate-800">
            <div className="text-xs font-semibold">方式一：上传备份 .zip</div>
            <input
              type="file"
              accept=".zip"
              onChange={async (e) => {
                const file = e.target.files?.[0];
                if (!file) return;
                try {
                  const res = await api.importClashVergeZip(file);
                  notify(
                    "ok",
                    `导入完成：${res.imported_profiles} 条配置，跳过 ${res.skipped.length} 条`
                  );
                  setImportOpen(false);
                  await load();
                } catch (err: any) {
                  notify("err", err.message);
                }
              }}
              className="block w-full text-xs text-slate-500 file:mr-3 file:rounded-lg file:border-0 file:bg-indigo-50 file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-indigo-700 hover:file:bg-indigo-100"
            />
          </div>

          <div className="space-y-3 rounded-xl border border-slate-200 p-4 dark:border-slate-800">
            <div className="text-xs font-semibold">
              方式二：从服务器本地目录导入（支持自动识别 backup 中的 8 个自建节点）
            </div>
            <input
              value={importPath}
              onChange={(e) => setImportPath(e.target.value)}
              className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
            />
            <div className="flex items-center gap-2 text-xs text-slate-500">
              <span>跳过超过</span>
              <input
                type="number"
                value={skipStaleDays}
                onChange={(e) => setSkipStaleDays(Number(e.target.value))}
                className="w-16 rounded-lg border border-slate-300 px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
              <span>天未更新的过期订阅（填 0 不过滤）</span>
            </div>
            <button
              onClick={async () => {
                try {
                  const res = await api.importClashVergeDir(
                    importPath,
                    skipStaleDays > 0 ? skipStaleDays : undefined
                  );
                  notify(
                    "ok",
                    `导入完成：${res.imported_profiles} 条订阅，${res.imported_manual_nodes} 个自建节点`
                  );
                  setImportOpen(false);
                  await load();
                } catch (err: any) {
                  notify("err", err.message);
                }
              }}
              className="rounded-xl bg-emerald-600 px-4 py-2 text-xs font-medium text-white hover:bg-emerald-700"
            >
              开始导入
            </button>
          </div>
        </div>
      </Modal>

      {/* Manual Node Modal */}
      <Modal
        open={nodeModalOpen}
        title={editingNode.id ? `编辑节点：${editingNode.name}` : "添加自建节点（YAML）"}
        onClose={() => setNodeModalOpen(false)}
      >
        <div className="space-y-3">
          <CodeEditor
            value={editingNode.raw_yaml || ""}
            onChange={(v) => setEditingNode({ ...editingNode, raw_yaml: v })}
            rows={12}
          />
          <label className="flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={editingNode.enabled ?? true}
              onChange={(e) =>
                setEditingNode({ ...editingNode, enabled: e.target.checked })
              }
            />
            启用此节点（纳入组合订阅）
          </label>
          <div className="flex justify-end gap-2">
            <button
              onClick={() => setNodeModalOpen(false)}
              className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
            >
              取消
            </button>
            <button
              onClick={saveNode}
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
