import React, { useState } from "react";
import {
  LayoutDashboard,
  Globe2,
  ListFilter,
  Layers,
  Server,
  Activity,
  GitBranch,
  Terminal,
  Settings,
  LogOut,
  Menu,
  X,
  Shield,
  Moon,
  Sun,
} from "lucide-react";
import type { CoreStatus, InstanceConfig, PageId } from "../types";
import { t, type Lang } from "../i18n";

interface LayoutProps {
  page: PageId;
  onNavigate: (p: PageId) => void;
  core: CoreStatus | null;
  instances: InstanceConfig[];
  currentInstanceId: string;
  onSelectInstance: (id: string) => void;
  username: string;
  lang: Lang;
  dark: boolean;
  onToggleTheme: () => void;
  onLogout: () => void;
  children: React.ReactNode;
}

const NAV_ITEMS: { id: PageId; icon: React.ComponentType<{ className?: string }> }[] = [
  { id: "overview", icon: LayoutDashboard },
  { id: "proxies", icon: Globe2 },
  { id: "groups", icon: ListFilter },
  { id: "profiles", icon: Layers },
  { id: "instances", icon: Server },
  { id: "connections", icon: Activity },
  { id: "rules", icon: GitBranch },
  { id: "logs", icon: Terminal },
  { id: "settings", icon: Settings },
];

export const Layout: React.FC<LayoutProps> = ({
  page,
  onNavigate,
  core,
  instances,
  currentInstanceId,
  onSelectInstance,
  username,
  lang,
  dark,
  onToggleTheme,
  onLogout,
  children,
}) => {
  const [mobileOpen, setMobileOpen] = useState(false);

  const navContent = (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2.5 px-4 py-5">
        <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-indigo-600 text-white shadow-sm">
          <Shield className="h-5 w-5" />
        </div>
        <div className="min-w-0">
          <div className="truncate text-sm font-bold tracking-tight">
            Clash Verge Web
          </div>
          <div className="flex items-center gap-1.5 text-[11px] text-slate-500 dark:text-slate-400">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                core?.running ? "bg-emerald-500" : "bg-rose-500"
              }`}
            />
            {core?.running ? t(lang, "running") : t(lang, "stopped")}
            {core?.mixed_port ? ` · :${core.mixed_port}` : ""}
          </div>
        </div>
      </div>

      {/* Instance Switcher */}
      {instances.length > 0 && (
        <div className="px-3 pb-2">
          <label className="mb-1 block px-1 text-[10px] font-medium text-slate-400">
            当前控制实例
          </label>
          <select
            value={currentInstanceId}
            onChange={(e) => onSelectInstance(e.target.value)}
            className="w-full rounded-xl border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800/80"
          >
            {instances.map((inst) => (
              <option key={inst.id} value={inst.id}>
                {inst.status?.running ? "● " : "○ "}
                {inst.name} ({inst.engine}) :{inst.mixed_port}
              </option>
            ))}
          </select>
        </div>
      )}

      <nav className="flex-1 space-y-1 px-3 py-2">
        {NAV_ITEMS.map(({ id, icon: Icon }) => {
          const active = page === id;
          return (
            <button
              key={id}
              onClick={() => {
                onNavigate(id);
                setMobileOpen(false);
              }}
              className={`flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition ${
                active
                  ? "bg-indigo-600 text-white shadow-sm"
                  : "text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-300 dark:hover:bg-slate-800/80 dark:hover:text-white"
              }`}
            >
              <Icon className="h-4 w-4 shrink-0" />
              <span>{t(lang, id)}</span>
            </button>
          );
        })}
      </nav>

      <div className="border-t border-slate-200 p-3 dark:border-slate-800">
        <div className="mb-2 flex items-center justify-between px-2">
          <span className="truncate text-xs text-slate-500 dark:text-slate-400">
            {username}
          </span>
          <button
            onClick={onToggleTheme}
            className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
            title="切换主题"
          >
            {dark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </button>
        </div>
        <button
          onClick={onLogout}
          className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-xs font-medium text-slate-600 hover:bg-rose-50 hover:text-rose-600 dark:text-slate-300 dark:hover:bg-rose-950/40 dark:hover:text-rose-400"
        >
          <LogOut className="h-3.5 w-3.5" />
          {t(lang, "logout")}
        </button>
      </div>
    </div>
  );

  return (
    <div className="flex min-h-screen bg-slate-50 dark:bg-slate-950">
      {/* Desktop Sidebar */}
      <aside className="sticky top-0 hidden h-screen w-56 shrink-0 border-r border-slate-200 bg-white lg:block dark:border-slate-800 dark:bg-slate-900">
        {navContent}
      </aside>

      {/* Mobile Drawer */}
      {mobileOpen && (
        <div className="fixed inset-0 z-50 flex lg:hidden">
          <div
            className="fixed inset-0 bg-slate-950/50 backdrop-blur-xs"
            onClick={() => setMobileOpen(false)}
          />
          <aside className="relative z-10 h-full w-64 bg-white shadow-xl dark:bg-slate-900">
            <button
              onClick={() => setMobileOpen(false)}
              className="absolute top-4 right-3 rounded-lg p-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-slate-800"
            >
              <X className="h-4 w-4" />
            </button>
            {navContent}
          </aside>
        </div>
      )}

      {/* Main Content */}
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-30 flex items-center justify-between border-b border-slate-200 bg-white/85 px-4 py-3 backdrop-blur lg:hidden dark:border-slate-800 dark:bg-slate-900/85">
          <div className="flex items-center gap-2.5">
            <button
              onClick={() => setMobileOpen(true)}
              className="rounded-lg p-1.5 text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
            >
              <Menu className="h-5 w-5" />
            </button>
            <span className="text-sm font-bold">{t(lang, page)}</span>
          </div>
          <span
            className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
              core?.running
                ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                : "bg-rose-50 text-rose-700 dark:bg-rose-950/60 dark:text-rose-300"
            }`}
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                core?.running ? "bg-emerald-500" : "bg-rose-500"
              }`}
            />
            {core?.running ? t(lang, "running") : t(lang, "stopped")}
          </span>
        </header>

        <main className="mx-auto w-full max-w-7xl flex-1 p-4 sm:p-6">
          {children}
        </main>
      </div>
    </div>
  );
};
