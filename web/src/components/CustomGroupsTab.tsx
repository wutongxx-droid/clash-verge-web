import React, { useEffect, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Edit3,
  Plus,
  Trash2,
  AlertTriangle,
  Sparkles,
} from "lucide-react";
import { api } from "../api";
import type {
  CustomGroupConfig,
  CustomGroupItem,
  CustomGroupPreset,
  CustomGroupPreview,
} from "../types";
import { Modal } from "./Modal";

const DEFAULT_EXCLUDE =
  "(?i)(剩余流量|套餐到期|官网|失联|防丢|过期|到期|流量|重置|地址|群组|通知|客服)";

interface Props {
  onCoreChanged: () => void;
  onNotify: (type: "ok" | "err", text: string) => void;
}

export const CustomGroupsTab: React.FC<Props> = ({
  onCoreChanged,
  onNotify,
}) => {
  const [items, setItems] = useState<CustomGroupItem[]>([]);
  const [presets, setPresets] = useState<CustomGroupPreset[]>([]);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<Partial<CustomGroupConfig>>({});
  const [preview, setPreview] = useState<CustomGroupPreview | null>(null);
  const [previewErr, setPreviewErr] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const load = async () => {
    const [gList, pList] = await Promise.all([
      api.listCustomGroups(),
      api.listCustomGroupPresets(),
    ]);
    setItems(gList);
    setPresets(pList);
  };

  useEffect(() => {
    load().catch((e) => onNotify("err", e.message));
  }, []);

  // Live debounced preview inside modal
  useEffect(() => {
    if (!modalOpen) return;
    const timer = setTimeout(async () => {
      try {
        const res = await api.previewCustomGroup({
          name: editing.name || "preview",
          group_type: editing.group_type || "url-test",
          pattern: editing.pattern || "",
          exclude: editing.exclude || "",
          is_regex: editing.is_regex || false,
        });
        setPreview(res);
        setPreviewErr(null);
      } catch (e: any) {
        setPreview(null);
        setPreviewErr(e.message);
      }
    }, 250);
    return () => clearTimeout(timer);
  }, [
    modalOpen,
    editing.pattern,
    editing.exclude,
    editing.is_regex,
    editing.group_type,
  ]);

  const openNew = () => {
    setEditing({
      name: "",
      enabled: true,
      group_type: "url-test",
      pattern: "",
      exclude: DEFAULT_EXCLUDE,
      is_regex: false,
      url: "https://www.gstatic.com/generate_204",
      interval: 120,
      tolerance: 30,
      lazy: true,
      timeout: 3000,
      max_failed_times: 2,
      expected_status: "204",
      interrupt_exist_connections: false,
      idle_timeout: 0,
      inject_into_select: true,
    });
    setPreview(null);
    setPreviewErr(null);
    setModalOpen(true);
  };

  const openEdit = (g: CustomGroupConfig) => {
    setEditing({ ...g });
    setPreview(null);
    setPreviewErr(null);
    setModalOpen(true);
  };

  const intervalInvalid =
    editing.group_type !== "select" &&
    (!Number.isFinite(Number(editing.interval)) ||
      Number(editing.interval) < 30);

  const save = async () => {
    if (intervalInvalid) return;
    setSaving(true);
    try {
      if (editing.id) {
        await api.updateCustomGroup(editing.id, editing as CustomGroupConfig);
        onNotify("ok", `已更新策略组「${editing.name}」`);
      } else {
        await api.createCustomGroup(editing);
        onNotify("ok", `已创建策略组「${editing.name}」`);
      }
      setModalOpen(false);
      await load();
      onCoreChanged();
    } catch (e: any) {
      onNotify("err", e.message);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* Presets bar */}
      <div className="rounded-2xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
        <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 text-xs font-semibold">
            <Sparkles className="h-3.5 w-3.5 text-indigo-500" />
            一键添加常见地区自动选择组（对所有订阅生效）
          </div>
          <button
            onClick={openNew}
            className="inline-flex items-center gap-1 rounded-xl bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
          >
            <Plus className="h-3.5 w-3.5" /> 新建策略组
          </button>
        </div>
        <div className="flex flex-wrap gap-2">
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
                    onNotify(
                      "ok",
                      `已添加「${preset.name}」（匹配 ${match_count} 个节点）`
                    );
                  } catch (e: any) {
                    onNotify("err", e.message);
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
      </div>

      {/* Custom group cards */}
      {items.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-slate-300 bg-white p-10 text-center dark:border-slate-700 dark:bg-slate-900">
          <div className="text-sm font-medium">还没有自定义策略组</div>
          <p className="mt-1 text-xs text-slate-500">
            点击上方地区预设（如「🇸🇬 新加坡自动」），或新建自定义关键词/正则分组
          </p>
        </div>
      ) : (
        <div className="grid gap-3 md:grid-cols-2">
          {items.map(({ group: g, match_count, matched_nodes, skipped_empty, match_error }) => {
            const isOpen = !!expanded[g.id];
            return (
              <div
                key={g.id}
                className={`rounded-2xl border bg-white p-4 dark:bg-slate-900 ${
                  skipped_empty && g.enabled
                    ? "border-amber-300 dark:border-amber-800/70"
                    : "border-slate-200 dark:border-slate-800"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-sm font-semibold">
                        {g.name}
                      </span>
                      <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                        {g.group_type}
                      </span>
                      {skipped_empty && g.enabled ? (
                        <span className="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
                          <AlertTriangle className="h-2.5 w-2.5" /> 0 匹配 · 已跳过
                        </span>
                      ) : (
                        <span className="rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-medium text-indigo-700 tabular-nums dark:bg-indigo-950/60 dark:text-indigo-300">
                          {match_count} 节点
                        </span>
                      )}
                    </div>
                    <div className="mono mt-1.5 truncate text-[11px] text-slate-500">
                      {g.is_regex ? "正则: " : "关键词: "}
                      {g.pattern || "全部节点"}
                    </div>
                    <div className="mt-1 flex flex-wrap gap-2 text-[10px] text-slate-400">
                      {g.group_type !== "select" && (
                        <>
                          <span>间隔 {g.interval}s</span>
                          {g.group_type === "url-test" && (
                            <span>容差 {g.tolerance}ms</span>
                          )}
                          {(g.timeout ?? 0) > 0 && <span>超时 {g.timeout}ms</span>}
                          {(g.max_failed_times ?? 0) > 0 && (
                            <span>失败阈值 {g.max_failed_times}次</span>
                          )}
                          <span>{g.lazy ? "懒测速" : "主动测速"}</span>
                          {g.interrupt_exist_connections && (
                            <span className="text-amber-500">切节点断流(sing-box)</span>
                          )}
                        </>
                      )}
                      {g.inject_into_select && <span>已挂入 手动选择</span>}
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      onClick={async () => {
                        await api.updateCustomGroup(g.id, {
                          ...g,
                          enabled: !g.enabled,
                        });
                        await load();
                        onCoreChanged();
                      }}
                      className={`rounded-lg px-2 py-1 text-[10px] font-medium ${
                        g.enabled
                          ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                          : "bg-slate-100 text-slate-500 dark:bg-slate-800"
                      }`}
                    >
                      {g.enabled ? "已启用" : "停用"}
                    </button>
                    <button
                      onClick={() => openEdit(g)}
                      className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
                    >
                      <Edit3 className="h-3.5 w-3.5" />
                    </button>
                    <button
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

                {match_count > 0 && (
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
                      {isOpen ? "收起节点预览" : "展开查看匹配节点"}
                    </button>
                    {isOpen && (
                      <div className="mt-2 flex max-h-36 flex-wrap gap-1.5 overflow-y-auto">
                        {matched_nodes.map((n) => (
                          <span
                            key={n}
                            className="rounded-lg bg-slate-100 px-2 py-0.5 text-[10px] text-slate-700 dark:bg-slate-800 dark:text-slate-200"
                          >
                            {n}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Create / Edit Modal */}
      <Modal
        open={modalOpen}
        title={editing.id ? `编辑策略组：${editing.name}` : "新建自定义策略组"}
        onClose={() => setModalOpen(false)}
        wide
      >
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
                placeholder="例如：🇸🇬 新加坡自动"
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                分组类型
              </label>
              <select
                value={editing.group_type || "url-test"}
                onChange={(e) =>
                  setEditing({ ...editing, group_type: e.target.value })
                }
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
              >
                <option value="url-test">url-test（自动测速选最低延迟）</option>
                <option value="fallback">fallback（故障自动转移）</option>
                <option value="load-balance">load-balance（负载均衡）</option>
                <option value="select">select（手动选择）</option>
              </select>
            </div>
          </div>

          <div className="grid gap-3 sm:grid-cols-2">
            <div>
              <div className="mb-1 flex items-center justify-between">
                <label className="text-xs font-medium text-slate-600 dark:text-slate-300">
                  包含条件（{editing.is_regex ? "正则" : "关键词，支持 , 或 | 分隔"}）
                </label>
                <label className="flex items-center gap-1 text-[11px] text-slate-500">
                  <input
                    type="checkbox"
                    checked={!!editing.is_regex}
                    onChange={(e) =>
                      setEditing({ ...editing, is_regex: e.target.checked })
                    }
                  />
                  正则模式
                </label>
              </div>
              <input
                value={editing.pattern || ""}
                onChange={(e) =>
                  setEditing({ ...editing, pattern: e.target.value })
                }
                placeholder={
                  editing.is_regex
                    ? "(?i)(新加坡|SG|Singapore)"
                    : "新加坡, SG, Singapore, 狮城"
                }
                className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-300">
                排除条件（可选，支持关键词或 (?i)... 正则）
              </label>
              <input
                value={editing.exclude || ""}
                onChange={(e) =>
                  setEditing({ ...editing, exclude: e.target.value })
                }
                className="mono w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-xs dark:border-slate-700 dark:bg-slate-950"
              />
            </div>
          </div>

          {editing.group_type !== "select" && (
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
                  <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
                    <label className="block text-xs text-slate-500">
                      测速 URL
                    </label>
                    <div className="flex items-center gap-1.5 text-[10px]">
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
                    value={editing.url || "https://www.gstatic.com/generate_204"}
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
                      setEditing({
                        ...editing,
                        interval: Number(e.target.value),
                      })
                    }
                    className={`w-full rounded-xl border bg-white px-3 py-1.5 text-sm dark:bg-slate-950 ${
                      intervalInvalid
                        ? "border-rose-400 focus:border-rose-500 dark:border-rose-600"
                        : "border-slate-300 dark:border-slate-700"
                    }`}
                  />
                  {intervalInvalid && (
                    <div className="mt-1 inline-flex items-center gap-1 text-[11px] text-rose-500">
                      <AlertTriangle className="h-3 w-3 shrink-0" />
                      测速间隔不能小于 30 秒
                    </div>
                  )}
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    容差 tolerance（ms，防抖动）
                  </label>
                  <input
                    type="number"
                    min={0}
                    value={editing.tolerance ?? 30}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        tolerance: Number(e.target.value),
                      })
                    }
                    className="w-full rounded-xl border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-950"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs text-slate-500">
                    探测超时 timeout（ms，0 默认）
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
                    placeholder="0 = 内核默认"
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

          <div className="flex flex-wrap gap-5 text-xs">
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
              自动挂入「手动选择」策略组
            </label>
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
          </div>

          {/* Live Match Preview */}
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-3 dark:border-slate-800 dark:bg-slate-950/60">
            <div className="mb-1.5 flex items-center justify-between text-xs font-medium">
              <span>实时匹配预览（当前激活配置）</span>
              {preview && (
                <span
                  className={
                    preview.match_count === 0
                      ? "text-amber-600 dark:text-amber-400"
                      : "text-emerald-600 dark:text-emerald-400"
                  }
                >
                  {preview.match_count === 0
                    ? "0 匹配 · 应用时将自动跳过"
                    : `命中 ${preview.match_count} / ${preview.total_nodes} 个节点`}
                </span>
              )}
            </div>
            {previewErr ? (
              <div className="text-[11px] text-rose-500">{previewErr}</div>
            ) : preview && preview.matched_nodes.length > 0 ? (
              <div className="flex max-h-32 flex-wrap gap-1.5 overflow-y-auto">
                {preview.matched_nodes.map((n) => (
                  <span
                    key={n}
                    className="rounded-lg bg-white px-2 py-0.5 text-[10px] text-slate-700 shadow-2xs dark:bg-slate-800 dark:text-slate-200"
                  >
                    {n}
                  </span>
                ))}
              </div>
            ) : (
              <div className="text-[11px] text-slate-400">
                输入关键词查看匹配到的节点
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
