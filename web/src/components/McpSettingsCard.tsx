import React, { useEffect, useState } from "react";
import {
  Check,
  Copy,
  KeyRound,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { api, formatTime } from "../api";
import type { AppSettings, McpAuditRecord, McpTokenRecord } from "../types";
import { Modal } from "./Modal";

interface Props {
  settings: AppSettings;
  onSettingsChanged: (s: AppSettings) => void;
  onNotify: (type: "ok" | "err", text: string) => void;
}

type ClientTab = "claude-code" | "codex" | "cursor" | "antigravity";

export const McpSettingsCard: React.FC<Props> = ({
  settings,
  onSettingsChanged,
  onNotify,
}) => {
  const [tokens, setTokens] = useState<McpTokenRecord[]>([]);
  const [audit, setAudit] = useState<McpAuditRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [toggling, setToggling] = useState(false);

  // Create token modal
  const [createOpen, setCreateOpen] = useState(false);
  const [tokenName, setTokenName] = useState("");
  const [creating, setCreating] = useState(false);
  const [revealedToken, setRevealedToken] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [clientTab, setClientTab] = useState<ClientTab>("claude-code");

  const mcpUrl = `${window.location.origin}/mcp`;

  const loadAll = async () => {
    setLoading(true);
    try {
      const [tkList, auList] = await Promise.all([
        api.listMcpTokens(),
        api.listMcpAudit(100),
      ]);
      setTokens(tkList);
      setAudit(auList);
    } catch (e: any) {
      onNotify("err", e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadAll().catch(() => {});
  }, []);

  const copy = async (text: string, key: string) => {
    await navigator.clipboard.writeText(text);
    setCopiedKey(key);
    setTimeout(() => setCopiedKey(null), 1600);
  };

  const toggleEnabled = async () => {
    setToggling(true);
    try {
      const saved = await api.saveSettings({
        ...settings,
        mcp_enabled: !settings.mcp_enabled,
      });
      onSettingsChanged(saved);
      onNotify(
        "ok",
        saved.mcp_enabled ? "MCP 服务已开启（/mcp）" : "MCP 服务已关闭"
      );
    } catch (e: any) {
      onNotify("err", e.message);
    } finally {
      setToggling(false);
    }
  };

  const handleCreate = async () => {
    const trimmed = tokenName.trim();
    if (!trimmed) return;
    setCreating(true);
    try {
      const res = await api.createMcpToken(trimmed);
      setRevealedToken(res.token);
      setTokenName("");
      await loadAll();
      onNotify("ok", `已创建 MCP Token「${res.record.name}」`);
    } catch (e: any) {
      onNotify("err", e.message);
    } finally {
      setCreating(false);
    }
  };

  const tokenPlaceholder = revealedToken || "<YOUR_MCP_TOKEN>";

  const snippets: Record<ClientTab, { label: string; code: string }> = {
    "claude-code": {
      label: "Claude Code",
      code: `claude mcp add --transport http clash-verge-web ${mcpUrl} \\\n  --header "Authorization: Bearer ${tokenPlaceholder}"`,
    },
    codex: {
      label: "Codex",
      code: `[mcp_servers.clash_verge_web]\nurl = "${mcpUrl}"\nhttp_headers = { Authorization = "Bearer ${tokenPlaceholder}" }`,
    },
    cursor: {
      label: "Cursor",
      code: JSON.stringify(
        {
          mcpServers: {
            "clash-verge-web": {
              url: mcpUrl,
              headers: {
                Authorization: `Bearer ${tokenPlaceholder}`,
              },
            },
          },
        },
        null,
        2
      ),
    },
    antigravity: {
      label: "Antigravity",
      code: JSON.stringify(
        {
          mcpServers: {
            "clash-verge-web": {
              serverUrl: mcpUrl,
              headers: {
                Authorization: `Bearer ${tokenPlaceholder}`,
              },
            },
          },
        },
        null,
        2
      ),
    },
  };

  return (
    <div className="rounded-2xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-4 w-4 text-indigo-500" />
            <h3 className="text-sm font-semibold">MCP 服务（AI 工具接入）</h3>
            <span
              className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                settings.mcp_enabled
                  ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                  : "bg-slate-100 text-slate-500 dark:bg-slate-800 dark:text-slate-400"
              }`}
            >
              {settings.mcp_enabled ? "已开启" : "已关闭"}
            </span>
          </div>
          <p className="mt-0.5 text-xs text-slate-500">
            Streamable HTTP 端点：<code className="mono">{mcpUrl}</code>（20 个工具：监控/日志/规则/节点切换/测速/网络与 TUN 模式/实例启停）
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={toggling}
            onClick={toggleEnabled}
            className={`rounded-xl px-3.5 py-1.5 text-xs font-medium text-white disabled:opacity-50 ${
              settings.mcp_enabled
                ? "bg-rose-600 hover:bg-rose-700"
                : "bg-emerald-600 hover:bg-emerald-700"
            }`}
          >
            {settings.mcp_enabled ? "关闭 MCP" : "开启 MCP"}
          </button>
          <button
            type="button"
            onClick={() => {
              setRevealedToken(null);
              setTokenName("");
              setCreateOpen(true);
            }}
            className="inline-flex items-center gap-1 rounded-xl bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700"
          >
            <Plus className="h-3.5 w-3.5" /> 生成 Token
          </button>
        </div>
      </div>

      {/* Tokens table */}
      <div className="mt-4">
        <div className="mb-2 flex items-center justify-between text-xs font-medium text-slate-600 dark:text-slate-300">
          <span className="flex items-center gap-1.5">
            <KeyRound className="h-3.5 w-3.5" /> API Tokens（{tokens.length}）
          </span>
          <button
            type="button"
            onClick={() => loadAll()}
            className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-indigo-600"
          >
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} /> 刷新
          </button>
        </div>
        {tokens.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-200 px-3 py-4 text-center text-xs text-slate-400 dark:border-slate-800">
            暂未创建 MCP Token，点击右上角「生成 Token」后开启 MCP 服务即可接入
          </div>
        ) : (
          <div className="space-y-2">
            {tokens.map((tk) => (
              <div
                key={tk.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-200 px-3 py-2 text-xs dark:border-slate-800"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-medium">{tk.name}</span>
                    <code className="mono rounded bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                      {tk.token_prefix}…
                    </code>
                    {!tk.enabled && (
                      <span className="rounded bg-amber-50 px-1.5 py-0.5 text-[10px] text-amber-700 dark:bg-amber-950/60 dark:text-amber-300">
                        已停用
                      </span>
                    )}
                  </div>
                  <div className="mt-0.5 text-[11px] text-slate-400">
                    创建于 {formatTime(tk.created_at)} · 最近使用{" "}
                    {tk.last_used_at ? formatTime(tk.last_used_at) : "未使用"}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={async () => {
                      await api.updateMcpToken(tk.id, { enabled: !tk.enabled });
                      await loadAll();
                    }}
                    className="rounded-lg border border-slate-200 px-2.5 py-1 text-[11px] hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800"
                  >
                    {tk.enabled ? "停用" : "启用"}
                  </button>
                  <button
                    type="button"
                    onClick={async () => {
                      if (!confirm(`确认吊销并删除 Token「${tk.name}」吗？`)) return;
                      await api.deleteMcpToken(tk.id);
                      await loadAll();
                      onNotify("ok", "已吊销 Token");
                    }}
                    className="rounded-lg p-1.5 text-slate-400 hover:bg-rose-50 hover:text-rose-600 dark:hover:bg-rose-950/40"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Client config snippets */}
      <div className="mt-4 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5 dark:border-slate-800 dark:bg-slate-950/50">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap gap-1">
            {(Object.keys(snippets) as ClientTab[]).map((k) => (
              <button
                key={k}
                type="button"
                onClick={() => setClientTab(k)}
                className={`rounded-lg px-2.5 py-1 text-[11px] font-medium ${
                  clientTab === k
                    ? "bg-indigo-600 text-white"
                    : "text-slate-600 hover:bg-slate-200/70 dark:text-slate-300 dark:hover:bg-slate-800"
                }`}
              >
                {snippets[k].label}
              </button>
            ))}
          </div>
          <button
            type="button"
            onClick={() => copy(snippets[clientTab].code, `snippet:${clientTab}`)}
            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900"
          >
            {copiedKey === `snippet:${clientTab}` ? (
              <Check className="h-3 w-3 text-emerald-500" />
            ) : (
              <Copy className="h-3 w-3" />
            )}
            复制配置
          </button>
        </div>
        <pre className="mono overflow-x-auto rounded-lg bg-slate-900 p-3 text-[11px] leading-relaxed text-slate-100">
          {snippets[clientTab].code}
        </pre>
      </div>

      {/* Audit logs */}
      <div className="mt-4">
        <div className="mb-2 flex items-center justify-between text-xs font-medium text-slate-600 dark:text-slate-300">
          <span>调用审计日志（最近 {audit.length} 条）</span>
          {audit.length > 0 && (
            <button
              type="button"
              onClick={async () => {
                if (!confirm("确认清空 MCP 调用审计日志吗？")) return;
                await api.clearMcpAudit();
                setAudit([]);
              }}
              className="text-[11px] text-slate-400 hover:text-rose-600"
            >
              清空
            </button>
          )}
        </div>
        {audit.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-200 px-3 py-3 text-center text-[11px] text-slate-400 dark:border-slate-800">
            暂无 MCP 调用记录
          </div>
        ) : (
          <div className="max-h-56 overflow-x-auto overflow-y-auto rounded-xl border border-slate-200 dark:border-slate-800">
            <table className="w-full min-w-[600px] text-left text-[11px]">
              <thead className="sticky top-0 bg-slate-50 text-slate-500 dark:bg-slate-950">
                <tr>
                  <th className="px-3 py-1.5 font-medium">时间</th>
                  <th className="px-3 py-1.5 font-medium">Token</th>
                  <th className="px-3 py-1.5 font-medium">工具</th>
                  <th className="px-3 py-1.5 font-medium">实例</th>
                  <th className="px-3 py-1.5 font-medium">结果</th>
                  <th className="px-3 py-1.5 text-right font-medium">耗时</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800/70">
                {audit.map((a) => (
                  <tr key={a.id}>
                    <td className="px-3 py-1.5 text-slate-400 tabular-nums">
                      {formatTime(a.ts)}
                    </td>
                    <td className="px-3 py-1.5">{a.token_name}</td>
                    <td className="mono px-3 py-1.5 font-medium">{a.tool_name}</td>
                    <td className="mono px-3 py-1.5 text-slate-500">{a.instance_id}</td>
                    <td className="px-3 py-1.5">
                      {a.ok ? (
                        <span className="text-emerald-600 dark:text-emerald-400">OK</span>
                      ) : (
                        <span
                          className="text-rose-600 dark:text-rose-400"
                          title={a.error_msg}
                        >
                          ERR
                        </span>
                      )}
                    </td>
                    <td className="px-3 py-1.5 text-right text-slate-400 tabular-nums">
                      {a.duration_ms}ms
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Create Token Modal */}
      <Modal
        open={createOpen}
        onClose={() => {
          setCreateOpen(false);
          setRevealedToken(null);
        }}
        title={revealedToken ? "保存你的 MCP Token" : "生成新的 MCP Token"}
      >
        {revealedToken ? (
          <div className="space-y-3 text-xs">
            <div className="rounded-xl border border-amber-200 bg-amber-50 px-3 py-2 text-amber-800 dark:border-amber-900/60 dark:bg-amber-950/50 dark:text-amber-300">
              此 Token 仅显示这一次，请立即复制保存（后端仅存储 SHA-256 哈希）。
            </div>
            <div className="flex items-center gap-2">
              <code className="mono flex-1 overflow-x-auto rounded-xl bg-slate-900 px-3 py-2.5 text-xs text-emerald-300">
                {revealedToken}
              </code>
              <button
                type="button"
                onClick={() => copy(revealedToken, "modal-token")}
                className="inline-flex shrink-0 items-center gap-1 rounded-xl bg-indigo-600 px-3 py-2.5 text-xs font-medium text-white hover:bg-indigo-700"
              >
                {copiedKey === "modal-token" ? (
                  <Check className="h-3.5 w-3.5" />
                ) : (
                  <Copy className="h-3.5 w-3.5" />
                )}
                复制
              </button>
            </div>
            <div className="flex justify-end pt-1">
              <button
                type="button"
                onClick={() => {
                  setCreateOpen(false);
                  setRevealedToken(null);
                }}
                className="rounded-xl bg-slate-900 px-4 py-2 text-xs font-medium text-white dark:bg-slate-100 dark:text-slate-900"
              >
                我已保存
              </button>
            </div>
          </div>
        ) : (
          <div className="space-y-3 text-xs">
            <div>
              <label className="mb-1 block text-slate-500">Token 备注名称</label>
              <input
                value={tokenName}
                onChange={(e) => setTokenName(e.target.value)}
                placeholder="例如：claude-code-laptop"
                className="w-full rounded-xl border border-slate-300 bg-white px-3 py-2 text-sm dark:border-slate-700 dark:bg-slate-950"
                onKeyDown={(e) => {
                  if (e.key === "Enter") handleCreate();
                }}
              />
            </div>
            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setCreateOpen(false)}
                className="rounded-xl border border-slate-200 px-4 py-2 text-xs font-medium dark:border-slate-700"
              >
                取消
              </button>
              <button
                type="button"
                disabled={creating || !tokenName.trim()}
                onClick={handleCreate}
                className="rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
              >
                {creating ? "生成中..." : "生成"}
              </button>
            </div>
          </div>
        )}
      </Modal>
    </div>
  );
};
