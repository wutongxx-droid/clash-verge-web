import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  Download,
  Edit3,
  Eye,
  EyeOff,
  FileCode2,
  KeyRound,
  Lock,
  Plus,
  Power,
  RefreshCw,
  Server,
  Shield,
  Trash2,
  Upload,
  Cpu,
  Network,
} from "lucide-react";
import { api, formatBytes, formatTime } from "../api";
import type {
  EngineType,
  InstanceConfig,
  InstancePreviewResponse,
  KernelEntry,
  KernelReleaseItem,
  PortBinding,
  ProfileMeta,
} from "../types";
import { Modal } from "../components/Modal";
import { CodeEditor } from "../components/CodeEditor";

const PRIVATE_CIDRS = [
  "127.0.0.0/8",
  "10.0.0.0/8",
  "172.16.0.0/12",
  "192.168.0.0/16",
];

function parseLines(raw: string): string[] {
  return raw
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);
}

function generateRandomPassword(length = 16): string {
  const chars =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*_-";
  const buf = new Uint32Array(length);
  crypto.getRandomValues(buf);
  let out = "";
  for (let i = 0; i < length; i++) {
    out += chars[buf[i] % chars.length];
  }
  return out;
}

function mergePrivateCidrs(current: string): string {
  const list = parseLines(current);
  const set = new Set(list);
  for (const c of PRIVATE_CIDRS) {
    if (!set.has(c)) {
      list.push(c);
      set.add(c);
    }
  }
  return list.join("\n");
}

interface Props {
  initialTab?: "instances" | "kernels";
  onTabChange?: (tab: "instances" | "kernels") => void;
  currentInstanceId: string;
  onSelectInstance: (id: string) => void;
  onChanged: () => void;
}

const DEFAULT_TUN = {
  enable: false,
  stack: "mixed",
  device: "MetaWeb",
  auto_route: true,
  strict_route: false,
  auto_detect_interface: true,
  dns_hijack: ["any:53"],
  mtu: 1500,
};

function makeEmptyBinding(port = 17891): PortBinding {
  return {
    id: `pb-${Date.now()}-${Math.floor(Math.random() * 1000)}`,
    name: "",
    enabled: true,
    protocol: "mixed",
    port,
    target: "",
    mode: "keep_direct",
    username: "",
    password: "",
  };
}

export const InstancesPage: React.FC<Props> = ({
  initialTab,
  onTabChange,
  currentInstanceId,
  onSelectInstance,
  onChanged,
}) => {
  const [tab, setTabState] = useState<"instances" | "kernels">(
    initialTab || "instances"
  );
  const setTab = (next: "instances" | "kernels") => {
    setTabState(next);
    onTabChange?.(next);
  };
  useEffect(() => {
    if (initialTab) setTabState(initialTab);
  }, [initialTab]);
  const [instances, setInstances] = useState<InstanceConfig[]>([]);
  const [kernels, setKernels] = useState<KernelEntry[]>([]);
  const [profiles, setProfiles] = useState<ProfileMeta[]>([]);
  const [groupOptions, setGroupOptions] = useState<string[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [toast, setToast] = useState<{ type: "ok" | "err"; text: string } | null>(
    null
  );

  // Instance Modal
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingHadAuth, setEditingHadAuth] = useState(false);
  const [draft, setDraft] = useState<Partial<InstanceConfig>>({});
  const [showAuthPwd, setShowAuthPwd] = useState(false);
  const [lanAllowedText, setLanAllowedText] = useState("");
  const [lanDisallowedText, setLanDisallowedText] = useState("");
  const [portConflicts, setPortConflicts] = useState<string[]>([]);
  const [checkingPorts, setCheckingPorts] = useState(false);
  const [saving, setSaving] = useState(false);

  // Preview Config Modal
  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewName, setPreviewName] = useState("");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewData, setPreviewData] = useState<InstancePreviewResponse | null>(
    null
  );
  const [previewErr, setPreviewErr] = useState<string | null>(null);
  const [previewCopied, setPreviewCopied] = useState(false);

  // Warnings Modal
  const [warningsOpen, setWarningsOpen] = useState(false);
  const [warningsTitle, setWarningsTitle] = useState("");
  const [warningsList, setWarningsList] = useState<string[]>([]);
  const [warningsFilter, setWarningsFilter] = useState<"all" | "info" | "warn">(
    "all"
  );
  const [warningsCopied, setWarningsCopied] = useState(false);

  // Kernel library online releases & upload
  const [releaseEngine, setReleaseEngine] = useState<EngineType>("sing-box");
  const [releases, setReleases] = useState<KernelReleaseItem[]>([]);
  const [loadingRel, setLoadingRel] = useState(false);
  const [downloadingUrl, setDownloadingUrl] = useState<string | null>(null);
  const [uploadEngine, setUploadEngine] = useState<"" | EngineType>("");
  const [uploadName, setUploadName] = useState("");
  const [uploading, setUploading] = useState(false);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const notify = (type: "ok" | "err", text: string) => {
    setToast({ type, text });
    setTimeout(() => setToast(null), 5000);
  };

  const loadAll = async () => {
    const [instList, kList, pRes] = await Promise.all([
      api.listInstances(),
      api.listKernels(),
      api.listProfiles(),
    ]);
    setInstances(instList);
    setKernels(kList);
    setProfiles(pRes.profiles);
  };

  useEffect(() => {
    loadAll().catch((e) => notify("err", e.message));
  }, []);

  useEffect(() => {
    if (tab === "kernels" && releases.length === 0) {
      fetchReleases(releaseEngine);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab]);

  const loadGroupOptions = async (profileId?: string | null) => {
    if (!profileId) {
      setGroupOptions([]);
      return;
    }
    try {
      const det = await api.getRulesDetail(profileId);
      setGroupOptions(det.proxy_groups || []);
    } catch {
      setGroupOptions([]);
    }
  };

  const nextAvailablePort = (start: number) => {
    const used = new Set<number>([18088]);
    for (const i of instances) {
      used.add(i.controller_port);
      used.add(i.mixed_port);
      if (i.socks_enabled) used.add(i.socks_port);
      if (i.http_enabled) used.add(i.http_port);
      if (i.redir_enabled) used.add(i.redir_port);
      for (const pb of i.port_bindings || []) {
        if (pb.enabled) used.add(pb.port);
      }
    }
    let p = start;
    while (used.has(p)) p++;
    return p;
  };

  const openCreateInstance = () => {
    const defaultEngine: EngineType = kernels.some((k) => k.engine === "sing-box")
      ? "sing-box"
      : "mihomo";
    const defaultKernel =
      kernels.find((k) => k.engine === defaultEngine)?.id || null;
    const defaultProf = profiles[0]?.id || null;
    const init: Partial<InstanceConfig> = {
      id: "",
      name: defaultEngine === "sing-box" ? "sing-box 实例" : "副实例",
      engine: defaultEngine,
      kernel_id: defaultKernel,
      active_profile_id: defaultProf,
      controller_port: nextAvailablePort(19098),
      mixed_port: nextAvailablePort(17900),
      socks_port: 0,
      socks_enabled: false,
      http_port: 0,
      http_enabled: false,
      redir_port: 0,
      redir_enabled: false,
      allow_lan: true,
      auto_start: true,
      port_bindings: [],
      tun: DEFAULT_TUN,
      proxy_auth_enabled: false,
      proxy_auth_username: "",
      proxy_auth_password: "",
      lan_allowed_ips: [],
      lan_disallowed_ips: [],
      dns_split_cn: true,
      fake_ip_enabled: false,
    };
    setEditingId(null);
    setEditingHadAuth(false);
    setShowAuthPwd(false);
    setLanAllowedText("");
    setLanDisallowedText("");
    setDraft(init);
    setPortConflicts([]);
    loadGroupOptions(defaultProf);
    setModalOpen(true);
  };

  const openEditInstance = (inst: InstanceConfig) => {
    setEditingId(inst.id);
    setEditingHadAuth(!!inst.proxy_auth_enabled);
    setShowAuthPwd(false);
    setLanAllowedText((inst.lan_allowed_ips || []).join("\n"));
    setLanDisallowedText((inst.lan_disallowed_ips || []).join("\n"));
    setDraft({
      ...inst,
      proxy_auth_enabled: !!inst.proxy_auth_enabled,
      proxy_auth_username: inst.proxy_auth_username || "",
      proxy_auth_password: inst.proxy_auth_enabled
        ? ""
        : inst.proxy_auth_password || "",
      lan_allowed_ips: inst.lan_allowed_ips || [],
      lan_disallowed_ips: inst.lan_disallowed_ips || [],
      dns_split_cn: inst.dns_split_cn ?? true,
      fake_ip_enabled: !!inst.fake_ip_enabled,
      port_bindings: (inst.port_bindings || []).map((b) => ({ ...b })),
    });
    setPortConflicts([]);
    loadGroupOptions(inst.active_profile_id);
    setModalOpen(true);
  };

  const openPreview = async (inst: InstanceConfig) => {
    setPreviewName(inst.name);
    setPreviewData(null);
    setPreviewErr(null);
    setPreviewCopied(false);
    setPreviewLoading(true);
    setPreviewOpen(true);
    try {
      const res = await api.previewInstance(inst.id);
      setPreviewData(res);
    } catch (e: any) {
      setPreviewErr(e.message || "预览失败");
    } finally {
      setPreviewLoading(false);
    }
  };

  const openWarnings = (inst: InstanceConfig, warnings: string[]) => {
    setWarningsTitle(inst.name);
    setWarningsList(warnings);
    setWarningsFilter("all");
    setWarningsCopied(false);
    setWarningsOpen(true);
  };

  const copyText = async (text: string, onDone: () => void) => {
    try {
      await navigator.clipboard.writeText(text);
      onDone();
    } catch {
      notify("err", "复制失败，请手动选中复制");
    }
  };

  const runPortCheck = async (candidate: Partial<InstanceConfig>) => {
    setCheckingPorts(true);
    try {
      const res = await api.checkInstancePorts({
        ...candidate,
        id: editingId || "",
      });
      setPortConflicts(res.conflicts || []);
      return res.ok;
    } catch {
      return true;
    } finally {
      setCheckingPorts(false);
    }
  };

  const saveInstance = async () => {
    const payload: Partial<InstanceConfig> = {
      ...draft,
      lan_allowed_ips: parseLines(lanAllowedText),
      lan_disallowed_ips: parseLines(lanDisallowedText),
    };
    const ok = await runPortCheck(payload);
    if (!ok) {
      notify("err", "存在端口冲突，请先调整端口");
      return;
    }
    setSaving(true);
    try {
      if (editingId) {
        await api.updateInstance(editingId, payload);
        notify("ok", "实例已保存并应用");
      } else {
        const created = await api.createInstance(payload);
        if (created.start_error) {
          notify("err", `实例已创建但启动失败：${created.start_error}`);
        } else {
          notify("ok", "实例已创建并启动");
        }
      }
      setModalOpen(false);
      await loadAll();
      onChanged();
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleAction = async (
    id: string,
    action: "start" | "stop" | "restart" | "delete"
  ) => {
    if (action === "delete" && !confirm("确认删除该实例及其运行目录吗？")) {
      return;
    }
    setBusyId(`${id}:${action}`);
    try {
      if (action === "start") await api.startInstance(id);
      else if (action === "stop") await api.stopInstance(id);
      else if (action === "restart") await api.restartInstance(id);
      else if (action === "delete") {
        await api.deleteInstance(id);
        if (currentInstanceId === id) onSelectInstance("default");
      }
      await loadAll();
      onChanged();
      notify("ok", action === "delete" ? "已删除实例" : "操作已完成");
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setBusyId(null);
    }
  };

  const fetchReleases = async (eng: EngineType) => {
    setLoadingRel(true);
    try {
      const res = await api.listKernelReleases(eng);
      setReleases(res.releases || []);
    } catch (e: any) {
      notify("err", e.message);
      setReleases([]);
    } finally {
      setLoadingRel(false);
    }
  };

  const installRelease = async (rel: KernelReleaseItem) => {
    setDownloadingUrl(rel.download_url);
    try {
      const entry = await api.downloadKernel({
        engine: releaseEngine,
        name: `${releaseEngine} ${rel.tag}`,
        download_url: rel.download_url,
      });
      notify("ok", `已安装内核 ${entry.version}`);
      await loadAll();
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setDownloadingUrl(null);
    }
  };

  const handleUploadKernel = async (file: File) => {
    setUploading(true);
    try {
      const entry = await api.uploadKernel(file, uploadEngine, uploadName);
      notify("ok", `已上传并校验内核 ${entry.version}`);
      setUploadName("");
      await loadAll();
    } catch (e: any) {
      notify("err", e.message);
    } finally {
      setUploading(false);
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  const filteredKernels = useMemo(
    () => kernels.filter((k) => !draft.engine || k.engine === draft.engine),
    [kernels, draft.engine]
  );

  const engineBadge = (eng: EngineType) =>
    eng === "sing-box"
      ? "bg-teal-50 text-teal-700 border-teal-200 dark:bg-teal-950/60 dark:text-teal-300 dark:border-teal-800/70"
      : "bg-indigo-50 text-indigo-700 border-indigo-200 dark:bg-indigo-950/60 dark:text-indigo-300 dark:border-indigo-800/70";

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold tracking-tight">
            多内核实例与多端口分流
          </h2>
          <p className="text-xs text-slate-500">
            同时运行多个 Mihomo / sing-box 实例，或单内核绑定多个端口到不同策略组/节点
          </p>
        </div>

        <div className="flex items-center gap-2">
          <div className="inline-flex rounded-xl border border-slate-200 bg-white p-0.5 dark:border-slate-800 dark:bg-slate-900">
            <button
              onClick={() => setTab("instances")}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium ${
                tab === "instances"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              <Server className="h-3.5 w-3.5" /> 运行实例 ({instances.length})
            </button>
            <button
              onClick={() => {
                setTab("kernels");
                if (releases.length === 0) fetchReleases(releaseEngine);
              }}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium ${
                tab === "kernels"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-600 dark:text-slate-300"
              }`}
            >
              <Cpu className="h-3.5 w-3.5" /> 内核库 ({kernels.length})
            </button>
          </div>
          {tab === "instances" && (
            <button
              onClick={openCreateInstance}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3 py-2 text-xs font-medium text-white hover:bg-indigo-700"
            >
              <Plus className="h-3.5 w-3.5" /> 新建实例
            </button>
          )}
        </div>
      </div>

      {toast && (
        <div
          className={`flex items-center gap-2 rounded-xl border px-3.5 py-2.5 text-xs ${
            toast.type === "ok"
              ? "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/50 dark:text-emerald-300"
              : "border-rose-200 bg-rose-50 text-rose-700 dark:border-rose-900/60 dark:bg-rose-950/50 dark:text-rose-300"
          }`}
        >
          {toast.type === "ok" ? (
            <CheckCircle2 className="h-4 w-4 shrink-0" />
          ) : (
            <AlertTriangle className="h-4 w-4 shrink-0" />
          )}
          {toast.text}
        </div>
      )}

      {/* TAB 1: INSTANCES */}
      {tab === "instances" && (
        <div className="grid gap-4 md:grid-cols-2">
          {instances.map((inst) => {
            const st = inst.status;
            const running = !!st?.running;
            const isCurrent = inst.id === currentInstanceId;
            const warnings = st?.last_warnings?.length
              ? st.last_warnings
              : inst.last_warnings || [];
            return (
              <div
                key={inst.id}
                className={`rounded-2xl border bg-white p-5 transition dark:bg-slate-900 ${
                  isCurrent
                    ? "border-indigo-400 ring-1 ring-indigo-200 dark:border-indigo-700 dark:ring-indigo-900/50"
                    : "border-slate-200 dark:border-slate-800"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-bold">{inst.name}</span>
                      <span
                        className={`rounded-full border px-2 py-0.5 text-[10px] font-semibold uppercase ${engineBadge(
                          inst.engine
                        )}`}
                      >
                        {inst.engine}
                      </span>
                      {inst.id === "default" && (
                        <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                          主实例
                        </span>
                      )}
                      {isCurrent && (
                        <span className="rounded-full bg-indigo-50 px-2 py-0.5 text-[10px] font-medium text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300">
                          当前控制
                        </span>
                      )}
                      {inst.proxy_auth_enabled && (
                        <span className="inline-flex items-center gap-0.5 rounded-full border border-emerald-200 bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:border-emerald-900/60 dark:bg-emerald-950/50 dark:text-emerald-300">
                          <Lock className="h-2.5 w-2.5" />
                          已启用认证
                        </span>
                      )}
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-slate-500">
                      <span className="inline-flex items-center gap-1">
                        <span
                          className={`h-1.5 w-1.5 rounded-full ${
                            running ? "bg-emerald-500" : "bg-rose-500"
                          }`}
                        />
                        {running ? `运行中 (PID ${st?.pid ?? "—"})` : "已停止"}
                      </span>
                      <span>·</span>
                      <span className="truncate">{st?.version || inst.kernel_name || "未绑定内核"}</span>
                    </div>
                  </div>
                </div>

                <div className="mt-3 grid grid-cols-2 gap-2 rounded-xl bg-slate-50 p-3 text-xs dark:bg-slate-950/60">
                  <div>
                    <div className="text-[10px] text-slate-400">主代理端口</div>
                    <div className="font-mono font-semibold">
                      :{inst.mixed_port}{" "}
                      <span className="text-[10px] font-normal text-slate-400">
                        (Mixed{inst.allow_lan ? " · LAN" : ""})
                      </span>
                    </div>
                  </div>
                  <div>
                    <div className="text-[10px] text-slate-400">绑定配置</div>
                    <div className="truncate font-medium">
                      {inst.profile_name || "默认最小配置"}
                    </div>
                  </div>
                </div>

                {/* Port bindings list */}
                {(inst.port_bindings?.length || 0) > 0 && (
                  <div className="mt-3 space-y-1.5">
                    <div className="flex items-center gap-1 text-[10px] font-semibold text-slate-400 uppercase">
                      <Network className="h-3 w-3" /> 多端口分流 ({inst.port_bindings.length})
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {inst.port_bindings.map((pb) => (
                        <span
                          key={pb.id}
                          className={`inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] font-mono ${
                            pb.enabled
                              ? "border-emerald-200 bg-emerald-50/70 text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-300"
                              : "border-slate-200 bg-slate-50 text-slate-400 line-through dark:border-slate-800 dark:bg-slate-900"
                          }`}
                        >
                          :{pb.port} ({pb.protocol}) → {pb.target || "?"}
                          <span className="text-[9px] opacity-75">
                            [{pb.mode === "strict" ? "严格" : "保留直连"}]
                          </span>
                        </span>
                      ))}
                    </div>
                  </div>
                )}

                {st?.last_error && (
                  <div className="mt-3 rounded-lg bg-rose-50 px-2.5 py-1.5 text-[11px] text-rose-700 dark:bg-rose-950/40 dark:text-rose-300">
                    {st.last_error}
                  </div>
                )}
                {warnings.length > 0 && (
                  <div className="mt-2 rounded-lg bg-amber-50 px-2.5 py-1.5 text-[11px] text-amber-800 dark:bg-amber-950/40 dark:text-amber-300">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold">
                        编译提示 ({warnings.length})：
                      </span>
                      <button
                        type="button"
                        onClick={() => openWarnings(inst, warnings)}
                        className="text-[10px] font-medium text-amber-700 underline hover:text-amber-900 dark:text-amber-300 dark:hover:text-amber-100"
                      >
                        查看全部
                      </button>
                    </div>
                    <ul className="mt-0.5 list-inside list-disc space-y-0.5">
                      {warnings.slice(0, 4).map((w, i) => (
                        <li key={i} className="truncate">
                          {w}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}

                {/* Actions */}
                <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-slate-100 pt-3 dark:border-slate-800">
                  {!isCurrent && (
                    <button
                      onClick={() => onSelectInstance(inst.id)}
                      className="rounded-lg bg-indigo-50 px-2.5 py-1.5 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 dark:bg-indigo-950/60 dark:text-indigo-300"
                    >
                      切换到控制
                    </button>
                  )}
                  <button
                    onClick={() =>
                      handleAction(inst.id, running ? "stop" : "start")
                    }
                    disabled={busyId !== null}
                    className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-white ${
                      running
                        ? "bg-rose-600 hover:bg-rose-700"
                        : "bg-emerald-600 hover:bg-emerald-700"
                    }`}
                  >
                    <Power className="h-3 w-3" /> {running ? "停止" : "启动"}
                  </button>
                  <button
                    onClick={() => handleAction(inst.id, "restart")}
                    disabled={busyId !== null}
                    className="inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                  >
                    <RefreshCw
                      className={`h-3 w-3 ${
                        busyId === `${inst.id}:restart` ? "animate-spin" : ""
                      }`}
                    />{" "}
                    重启
                  </button>
                  <button
                    onClick={() => openEditInstance(inst)}
                    className="inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                  >
                    <Edit3 className="h-3 w-3" /> 编辑 / 多端口
                  </button>
                  <button
                    onClick={() => openPreview(inst)}
                    className="inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                  >
                    <FileCode2 className="h-3 w-3" /> 预览配置
                  </button>
                  {inst.id !== "default" && (
                    <button
                      onClick={() => handleAction(inst.id, "delete")}
                      disabled={busyId !== null}
                      className="ml-auto inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2 py-1.5 text-[11px] text-slate-500 hover:text-rose-600 dark:border-slate-700"
                    >
                      <Trash2 className="h-3 w-3" />
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* TAB 2: KERNEL LIBRARY */}
      {tab === "kernels" && (
        <div className="space-y-4">
          {/* Installed kernels */}
          <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
            <h3 className="mb-3 text-sm font-semibold">已安装内核</h3>
            <div className="overflow-x-auto">
              <table className="w-full min-w-[600px] text-left text-xs">
                <thead className="border-b border-slate-200 text-[11px] text-slate-500 dark:border-slate-800">
                  <tr>
                    <th className="py-2 pr-3 font-medium">名称</th>
                    <th className="py-2 px-3 font-medium">引擎</th>
                    <th className="py-2 px-3 font-medium">版本</th>
                    <th className="py-2 px-3 font-medium">来源 / 大小</th>
                    <th className="py-2 px-3 font-medium">占用实例</th>
                    <th className="py-2 pl-3 text-right font-medium">操作</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
                  {kernels.map((k) => {
                    const inUse = (k.used_by?.length || 0) > 0;
                    return (
                      <tr key={k.id}>
                        <td className="py-2.5 pr-3 font-medium">{k.name}</td>
                        <td className="py-2.5 px-3">
                          <span
                            className={`rounded-full border px-2 py-0.5 text-[10px] font-semibold uppercase ${engineBadge(
                              k.engine
                            )}`}
                          >
                            {k.engine}
                          </span>
                        </td>
                        <td className="py-2.5 px-3 font-mono text-[11px] text-slate-600 dark:text-slate-300">
                          {k.version}
                        </td>
                        <td className="py-2.5 px-3 text-slate-500">
                          {k.source} · {formatBytes(k.size_bytes)}
                        </td>
                        <td className="py-2.5 px-3 text-slate-500">
                          {inUse ? k.used_by!.join(", ") : "未使用"}
                        </td>
                        <td className="py-2.5 pl-3 text-right">
                          <button
                            disabled={inUse}
                            title={inUse ? "被实例占用，无法删除" : "删除内核"}
                            onClick={async () => {
                              if (!confirm(`确认删除内核「${k.name}」吗？`)) return;
                              try {
                                await api.deleteKernel(k.id);
                                await loadAll();
                                notify("ok", "内核已删除");
                              } catch (e: any) {
                                notify("err", e.message);
                              }
                            }}
                            className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 disabled:opacity-30 dark:hover:bg-rose-950/40"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>

          {/* Online download + Custom upload */}
          <div className="grid gap-4 lg:grid-cols-3">
            <div className="rounded-2xl border border-slate-200 bg-white p-5 lg:col-span-2 dark:border-slate-800 dark:bg-slate-900">
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                <h3 className="text-sm font-semibold">在线拉取 GitHub Release</h3>
                <div className="flex items-center gap-2">
                  <select
                    value={releaseEngine}
                    onChange={(e) => {
                      const eng = e.target.value as EngineType;
                      setReleaseEngine(eng);
                      fetchReleases(eng);
                    }}
                    className="rounded-xl border border-slate-200 bg-white px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-900"
                  >
                    <option value="sing-box">SagerNet/sing-box</option>
                    <option value="mihomo">MetaCubeX/mihomo</option>
                  </select>
                  <button
                    onClick={() => fetchReleases(releaseEngine)}
                    disabled={loadingRel}
                    className="inline-flex items-center gap-1 rounded-xl border border-slate-200 px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${loadingRel ? "animate-spin" : ""}`}
                    />{" "}
                    刷新
                  </button>
                </div>
              </div>
              <div className="max-h-72 space-y-2 overflow-y-auto pr-1">
                {releases.length === 0 ? (
                  <div className="py-8 text-center text-xs text-slate-400">
                    {loadingRel
                      ? "正在获取 Release 列表..."
                      : "暂无数据，可点击刷新或直接上传本地二进制"}
                  </div>
                ) : (
                  releases.map((r) => (
                    <div
                      key={r.download_url}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-100 bg-slate-50/70 px-3.5 py-2.5 text-xs dark:border-slate-800 dark:bg-slate-950/50"
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="font-mono font-semibold">{r.tag}</span>
                          {r.prerelease && (
                            <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[9px] font-medium text-amber-800 dark:bg-amber-950/60 dark:text-amber-300">
                              Pre-release
                            </span>
                          )}
                          <span className="text-[11px] text-slate-400">
                            {formatBytes(r.size)}
                          </span>
                        </div>
                        <div className="truncate text-[11px] text-slate-400">
                          {r.asset_name} · {formatTime(Date.parse(r.published_at))}
                        </div>
                      </div>
                      <button
                        disabled={downloadingUrl !== null}
                        onClick={() => installRelease(r)}
                        className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-3 py-1.5 text-[11px] font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
                      >
                        <Download className="h-3.5 w-3.5" />
                        {downloadingUrl === r.download_url ? "下载中..." : "下载安装"}
                      </button>
                    </div>
                  ))
                )}
              </div>
            </div>

            <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
              <h3 className="mb-3 text-sm font-semibold">上传本地二进制内核</h3>
              <div className="space-y-3 text-xs">
                <div>
                  <label className="mb-1 block text-[11px] text-slate-500">
                    内核名称（可选）
                  </label>
                  <input
                    value={uploadName}
                    onChange={(e) => setUploadName(e.target.value)}
                    placeholder="如 mihomo-alpha"
                    className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] text-slate-500">
                    引擎类型
                  </label>
                  <select
                    value={uploadEngine}
                    onChange={(e) => setUploadEngine(e.target.value as any)}
                    className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
                  >
                    <option value="">自动识别</option>
                    <option value="mihomo">mihomo</option>
                    <option value="sing-box">sing-box</option>
                  </select>
                </div>
                <input
                  ref={fileRef}
                  type="file"
                  className="hidden"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) handleUploadKernel(f);
                  }}
                />
                <button
                  disabled={uploading}
                  onClick={() => fileRef.current?.click()}
                  className="inline-flex w-full items-center justify-center gap-1.5 rounded-xl border border-dashed border-indigo-300 bg-indigo-50/60 px-4 py-3 text-xs font-medium text-indigo-700 hover:bg-indigo-100/70 disabled:opacity-50 dark:border-indigo-800 dark:bg-indigo-950/30 dark:text-indigo-300"
                >
                  <Upload className="h-4 w-4" />
                  {uploading ? "校验并安装中..." : "选择二进制文件上传"}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* CREATE / EDIT INSTANCE MODAL */}
      <Modal
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        title={editingId ? `编辑实例 · ${draft.name}` : "新建代理实例"}
        wide
      >
        <div className="space-y-4 text-xs">
          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-500">
                实例名称
              </label>
              <input
                value={draft.name || ""}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-500">
                引擎类型
              </label>
              <select
                value={draft.engine || "mihomo"}
                onChange={(e) => {
                  const eng = e.target.value as EngineType;
                  const firstK =
                    kernels.find((k) => k.engine === eng)?.id || null;
                  setDraft({ ...draft, engine: eng, kernel_id: firstK });
                }}
                className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="mihomo">Mihomo (Clash Meta)</option>
                <option value="sing-box">sing-box (Clash API 兼容模式)</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-500">
                内核版本
              </label>
              <select
                value={draft.kernel_id || ""}
                onChange={(e) =>
                  setDraft({ ...draft, kernel_id: e.target.value || null })
                }
                className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="">自动选择同引擎内核</option>
                {filteredKernels.map((k) => (
                  <option key={k.id} value={k.id}>
                    {k.name} ({k.version})
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-500">
                绑定配置 / 聚合订阅
              </label>
              <select
                value={draft.active_profile_id || ""}
                onChange={(e) => {
                  const pid = e.target.value || null;
                  setDraft({ ...draft, active_profile_id: pid });
                  loadGroupOptions(pid);
                }}
                className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="">默认最小配置</option>
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.node_count} 节点)
                  </option>
                ))}
              </select>
            </div>
          </div>

          {/* Ports */}
          <div className="grid gap-3 sm:grid-cols-3">
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-500">
                主 Mixed 端口
              </label>
              <input
                type="number"
                value={draft.mixed_port || 0}
                onChange={(e) =>
                  setDraft({ ...draft, mixed_port: Number(e.target.value) })
                }
                className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 font-mono outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-[11px] font-medium text-slate-500">
                控制端口 (仅 127.0.0.1)
              </label>
              <input
                type="number"
                value={draft.controller_port || 0}
                onChange={(e) =>
                  setDraft({ ...draft, controller_port: Number(e.target.value) })
                }
                className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 font-mono outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div className="flex items-end gap-4 pb-2">
              <label className="inline-flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={!!draft.allow_lan}
                  onChange={(e) =>
                    setDraft({ ...draft, allow_lan: e.target.checked })
                  }
                />
                允许局域网
              </label>
              <label className="inline-flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={draft.auto_start !== false}
                  onChange={(e) =>
                    setDraft({ ...draft, auto_start: e.target.checked })
                  }
                />
                随服务启动
              </label>
            </div>
          </div>

          {/* sing-box specific DNS options */}
          {draft.engine === "sing-box" && (
            <div className="rounded-xl border border-teal-200 bg-teal-50/50 p-3.5 dark:border-teal-900/60 dark:bg-teal-950/30">
              <div className="mb-2 text-[11px] font-semibold text-teal-800 dark:text-teal-300">
                sing-box 专属 DNS 选项
              </div>
              <div className="flex flex-wrap gap-5">
                <label className="inline-flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.dns_split_cn ?? true}
                    onChange={(e) =>
                      setDraft({ ...draft, dns_split_cn: e.target.checked })
                    }
                  />
                  <span>CN / 海外 DNS 分流</span>
                </label>
                <label className="inline-flex cursor-pointer items-center gap-2">
                  <input
                    type="checkbox"
                    checked={!!draft.fake_ip_enabled}
                    onChange={(e) =>
                      setDraft({ ...draft, fake_ip_enabled: e.target.checked })
                    }
                  />
                  <span>启用 Fake-IP 模式</span>
                </label>
              </div>
            </div>
          )}

          {/* Main Port Auth */}
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5 dark:border-slate-800 dark:bg-slate-950/40">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="inline-flex items-center gap-1.5 font-semibold">
                <Lock className="h-3.5 w-3.5 text-indigo-500" />
                主端口认证 (HTTP / SOCKS5 / Mixed)
              </div>
              <label className="inline-flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={!!draft.proxy_auth_enabled}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      proxy_auth_enabled: e.target.checked,
                    })
                  }
                />
                启用主端口认证
              </label>
            </div>
            {draft.proxy_auth_enabled && (
              <div className="mt-3 grid gap-3 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-500">
                    用户名
                  </label>
                  <input
                    value={draft.proxy_auth_username || ""}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        proxy_auth_username: e.target.value,
                      })
                    }
                    placeholder="proxy_user"
                    className="w-full rounded-xl border border-slate-200 bg-white px-3 py-2 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-500">
                    密码
                  </label>
                  <div className="flex items-center gap-1.5">
                    <div className="relative flex-1">
                      <input
                        type={showAuthPwd ? "text" : "password"}
                        value={draft.proxy_auth_password || ""}
                        onChange={(e) =>
                          setDraft({
                            ...draft,
                            proxy_auth_password: e.target.value,
                          })
                        }
                        placeholder={
                          editingId && editingHadAuth
                            ? "留空则保持不变"
                            : "输入认证密码"
                        }
                        className="w-full rounded-xl border border-slate-200 bg-white py-2 pr-8 pl-3 font-mono outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                      />
                      <button
                        type="button"
                        onClick={() => setShowAuthPwd((v) => !v)}
                        className="absolute top-2 right-2 text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                        title={showAuthPwd ? "隐藏密码" : "显示密码"}
                      >
                        {showAuthPwd ? (
                          <EyeOff className="h-4 w-4" />
                        ) : (
                          <Eye className="h-4 w-4" />
                        )}
                      </button>
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        setDraft({
                          ...draft,
                          proxy_auth_password: generateRandomPassword(16),
                        });
                        setShowAuthPwd(true);
                      }}
                      className="inline-flex shrink-0 items-center gap-1 rounded-xl border border-slate-200 bg-white px-2.5 py-2 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
                      title="生成 16 位随机密码"
                    >
                      <KeyRound className="h-3.5 w-3.5 text-indigo-500" />
                      随机生成
                    </button>
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* LAN CIDR Allow/Disallow Lists */}
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5 dark:border-slate-800 dark:bg-slate-950/40">
            <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
              <div className="inline-flex items-center gap-1.5 font-semibold">
                <Shield className="h-3.5 w-3.5 text-indigo-500" />
                局域网 CIDR 访问控制
              </div>
              <button
                type="button"
                onClick={() =>
                  setLanAllowedText((cur) => mergePrivateCidrs(cur))
                }
                className="rounded-lg border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 dark:border-indigo-800/70 dark:bg-indigo-950/50 dark:text-indigo-300"
              >
                填入常用私有网段
              </button>
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] text-slate-500">
                  允许白名单（lan_allowed_ips，每行一个 CIDR）
                </label>
                <textarea
                  rows={3}
                  value={lanAllowedText}
                  onChange={(e) => setLanAllowedText(e.target.value)}
                  placeholder={"127.0.0.0/8\n192.168.0.0/16"}
                  className="mono w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-slate-500">
                  拒绝黑名单（lan_disallowed_ips，每行一个 CIDR）
                </label>
                <textarea
                  rows={3}
                  value={lanDisallowedText}
                  onChange={(e) => setLanDisallowedText(e.target.value)}
                  placeholder={"10.0.0.100/32"}
                  className="mono w-full rounded-xl border border-slate-200 bg-white px-3 py-2 text-xs outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950"
                />
              </div>
            </div>
          </div>

          {/* Multi-Port Bindings Editor */}
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5 dark:border-slate-800 dark:bg-slate-950/40">
            <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
              <div>
                <div className="font-semibold">
                  单内核多端口分流绑定 (port_bindings)
                </div>
                <div className="text-[11px] text-slate-500">
                  让同一内核同时监听多个端口，分别锁定到不同策略组或单节点（如 :17891 → 🇸🇬 新加坡自动）
                </div>
              </div>
              <button
                type="button"
                onClick={() => {
                  const list = draft.port_bindings || [];
                  const maxP = list.reduce(
                    (m, b) => Math.max(m, b.port || 0),
                    (draft.mixed_port || 17890)
                  );
                  setDraft({
                    ...draft,
                    port_bindings: [...list, makeEmptyBinding(maxP + 1)],
                  });
                }}
                className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 px-2.5 py-1.5 text-[11px] font-medium text-white hover:bg-indigo-700"
              >
                <Plus className="h-3.5 w-3.5" /> 添加端口
              </button>
            </div>

            <datalist id="cvw-group-options">
              {groupOptions.map((g) => (
                <option key={g} value={g} />
              ))}
              <option value="DIRECT" />
            </datalist>

            {(draft.port_bindings || []).length === 0 ? (
              <div className="py-4 text-center text-[11px] text-slate-400">
                暂无额外端口绑定，点击右上角「添加端口」即可配置
              </div>
            ) : (
              <div className="space-y-2.5">
                {(draft.port_bindings || []).map((pb, idx) => {
                  const update = (patch: Partial<PortBinding>) => {
                    const next = [...(draft.port_bindings || [])];
                    next[idx] = { ...next[idx], ...patch };
                    setDraft({ ...draft, port_bindings: next });
                  };
                  return (
                    <div
                      key={pb.id}
                      className="rounded-xl border border-slate-200 bg-white p-3 dark:border-slate-800 dark:bg-slate-900"
                    >
                      <div className="grid gap-2 sm:grid-cols-12">
                        <div className="flex items-center gap-1.5 sm:col-span-2">
                          <input
                            type="checkbox"
                            checked={pb.enabled}
                            onChange={(e) =>
                              update({ enabled: e.target.checked })
                            }
                          />
                          <input
                            type="number"
                            placeholder="端口"
                            value={pb.port || ""}
                            onChange={(e) =>
                              update({ port: Number(e.target.value) })
                            }
                            className="w-full rounded-lg border border-slate-200 px-2 py-1 font-mono dark:border-slate-700 dark:bg-slate-950"
                          />
                        </div>
                        <div className="sm:col-span-2">
                          <select
                            value={pb.protocol}
                            onChange={(e) =>
                              update({ protocol: e.target.value })
                            }
                            className="w-full rounded-lg border border-slate-200 px-2 py-1 dark:border-slate-700 dark:bg-slate-950"
                          >
                            <option value="mixed">Mixed</option>
                            <option value="http">HTTP</option>
                            <option value="socks">SOCKS5</option>
                          </select>
                        </div>
                        <div className="sm:col-span-3">
                          <input
                            list="cvw-group-options"
                            placeholder="目标策略组或节点名"
                            value={pb.target}
                            onChange={(e) =>
                              update({ target: e.target.value })
                            }
                            className="w-full rounded-lg border border-slate-200 px-2 py-1 dark:border-slate-700 dark:bg-slate-950"
                          />
                        </div>
                        <div className="sm:col-span-3">
                          <select
                            value={pb.mode}
                            onChange={(e) => update({ mode: e.target.value })}
                            className="w-full rounded-lg border border-slate-200 px-2 py-1 dark:border-slate-700 dark:bg-slate-950"
                          >
                            <option value="keep_direct">保留国内/局域网直连</option>
                            <option value="strict">严格：全部走目标</option>
                          </select>
                        </div>
                        <div className="flex items-center justify-end sm:col-span-2">
                          <button
                            type="button"
                            onClick={() => {
                              const next = [...(draft.port_bindings || [])];
                              next.splice(idx, 1);
                              setDraft({ ...draft, port_bindings: next });
                            }}
                            className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                      <div className="mt-2 grid gap-2 sm:grid-cols-3">
                        <input
                          placeholder="备注名称（可选）"
                          value={pb.name}
                          onChange={(e) => update({ name: e.target.value })}
                          className="rounded-lg border border-slate-200 px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                        />
                        <input
                          placeholder="认证用户名（可选）"
                          value={pb.username}
                          onChange={(e) => update({ username: e.target.value })}
                          className="rounded-lg border border-slate-200 px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                        />
                        <input
                          type="password"
                          placeholder="认证密码（可选）"
                          value={pb.password}
                          onChange={(e) => update({ password: e.target.value })}
                          className="rounded-lg border border-slate-200 px-2 py-1 text-[11px] dark:border-slate-700 dark:bg-slate-950"
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {portConflicts.length > 0 && (
            <div className="rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-[11px] text-rose-700 dark:border-rose-900/60 dark:bg-rose-950/40 dark:text-rose-300">
              {portConflicts.map((c, i) => (
                <div key={i}>• {c}</div>
              ))}
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
            <button
              type="button"
              disabled={checkingPorts}
              onClick={() => runPortCheck(draft)}
              className="rounded-xl border border-slate-200 px-3 py-2 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
            >
              {checkingPorts ? "检测中..." : "检查端口冲突"}
            </button>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setModalOpen(false)}
                className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
              >
                取消
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={saveInstance}
                className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
              >
                {saving ? "校验并应用中..." : "保存并应用"}
              </button>
            </div>
          </div>
        </div>
      </Modal>

      {/* PREVIEW CONFIG MODAL */}
      <Modal
        open={previewOpen}
        onClose={() => setPreviewOpen(false)}
        title={`配置预览 · ${previewName}`}
        wide
      >
        <div className="space-y-3">
          {previewLoading ? (
            <div className="flex items-center justify-center gap-2 py-12 text-xs text-slate-500">
              <RefreshCw className="h-4 w-4 animate-spin" />
              正在生成运行配置预览...
            </div>
          ) : previewErr ? (
            <div className="rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-3 text-xs text-rose-700 dark:border-rose-900/60 dark:bg-rose-950/40 dark:text-rose-300">
              {previewErr}
            </div>
          ) : previewData ? (
            <>
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                <div className="flex flex-wrap items-center gap-2">
                  <span
                    className={`rounded-full border px-2 py-0.5 text-[10px] font-semibold uppercase ${engineBadge(
                      previewData.engine
                    )}`}
                  >
                    {previewData.engine}
                  </span>
                  <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium uppercase text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                    {previewData.format}
                  </span>
                  <span className="text-slate-500 tabular-nums">
                    节点数：<b>{previewData.node_count}</b>
                  </span>
                  <span
                    className={`tabular-nums ${
                      previewData.warnings.length > 0
                        ? "text-amber-600 dark:text-amber-400"
                        : "text-slate-500"
                    }`}
                  >
                    提示/警告：<b>{previewData.warnings.length}</b>
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    copyText(previewData.content, () => {
                      setPreviewCopied(true);
                      setTimeout(() => setPreviewCopied(false), 2000);
                    })
                  }
                  className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
                >
                  {previewCopied ? (
                    <>
                      <Check className="h-3.5 w-3.5 text-emerald-500" />
                      已复制
                    </>
                  ) : (
                    <>
                      <Copy className="h-3.5 w-3.5" />
                      复制配置
                    </>
                  )}
                </button>
              </div>
              <CodeEditor
                value={previewData.content}
                onChange={() => {}}
                readOnly
                rows={22}
              />
            </>
          ) : null}
        </div>
      </Modal>

      {/* ALL WARNINGS MODAL */}
      <Modal
        open={warningsOpen}
        onClose={() => setWarningsOpen(false)}
        title={`编译提示 · ${warningsTitle} (${warningsList.length})`}
        wide
      >
        {(() => {
          const infoCount = warningsList.filter((w) =>
            w.toUpperCase().includes("[INFO]")
          ).length;
          const warnCount = warningsList.filter((w) =>
            w.toUpperCase().includes("[WARN]")
          ).length;
          const filtered = warningsList.filter((w) => {
            if (warningsFilter === "info")
              return w.toUpperCase().includes("[INFO]");
            if (warningsFilter === "warn")
              return w.toUpperCase().includes("[WARN]");
            return true;
          });
          return (
            <div className="space-y-3 text-xs">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="inline-flex rounded-xl border border-slate-200 bg-slate-50 p-0.5 dark:border-slate-700 dark:bg-slate-950">
                  {(
                    [
                      ["all", `全部 (${warningsList.length})`],
                      ["info", `[INFO] (${infoCount})`],
                      ["warn", `[WARN] (${warnCount})`],
                    ] as const
                  ).map(([key, label]) => (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setWarningsFilter(key)}
                      className={`rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                        warningsFilter === key
                          ? "bg-indigo-600 text-white"
                          : "text-slate-600 hover:text-slate-900 dark:text-slate-300 dark:hover:text-white"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <button
                  type="button"
                  onClick={() =>
                    copyText(warningsList.join("\n"), () => {
                      setWarningsCopied(true);
                      setTimeout(() => setWarningsCopied(false), 2000);
                    })
                  }
                  className="inline-flex items-center gap-1 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800"
                >
                  {warningsCopied ? (
                    <>
                      <Check className="h-3.5 w-3.5 text-emerald-500" />
                      已复制
                    </>
                  ) : (
                    <>
                      <Copy className="h-3.5 w-3.5" />
                      复制全部
                    </>
                  )}
                </button>
              </div>
              {filtered.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-200 py-8 text-center text-slate-400 dark:border-slate-700">
                  当前筛选条件下没有记录
                </div>
              ) : (
                <div className="max-h-96 space-y-1.5 overflow-y-auto pr-1">
                  {filtered.map((w, i) => {
                    const isWarn = w.toUpperCase().includes("[WARN]");
                    const isInfo = w.toUpperCase().includes("[INFO]");
                    return (
                      <div
                        key={i}
                        className={`mono rounded-xl border px-3 py-2 text-[11px] leading-relaxed break-all ${
                          isWarn
                            ? "border-amber-200 bg-amber-50 text-amber-800 dark:border-amber-900/60 dark:bg-amber-950/40 dark:text-amber-300"
                            : isInfo
                            ? "border-sky-200 bg-sky-50 text-sky-800 dark:border-sky-900/60 dark:bg-sky-950/40 dark:text-sky-300"
                            : "border-slate-200 bg-slate-50 text-slate-700 dark:border-slate-800 dark:bg-slate-950 dark:text-slate-300"
                        }`}
                      >
                        {w}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })()}
      </Modal>
    </div>
  );
};
