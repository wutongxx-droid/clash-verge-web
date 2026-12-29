import React, { useEffect, useState } from "react";
import { api } from "./api";
import type { AppSettings, CoreStatus, PageId } from "./types";
import { Layout } from "./components/Layout";
import { LoginPage } from "./components/LoginPage";
import { OverviewPage } from "./pages/OverviewPage";
import { ProxiesPage } from "./pages/ProxiesPage";
import { ProfilesPage } from "./pages/ProfilesPage";
import { ConnectionsPage } from "./pages/ConnectionsPage";
import { RulesPage } from "./pages/RulesPage";
import { LogsPage } from "./pages/LogsPage";
import { SettingsPage } from "./pages/SettingsPage";

export const App: React.FC = () => {
  const [authChecked, setAuthChecked] = useState(false);
  const [authenticated, setAuthenticated] = useState(false);
  const [username, setUsername] = useState("admin");
  const [page, setPage] = useState<PageId>("overview");
  const [rulesTargetId, setRulesTargetId] = useState<string | null>(null);
  const [profilesTab, setProfilesTab] = useState<"profiles" | "nodes" | "groups">("profiles");
  const [core, setCore] = useState<CoreStatus | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [dark, setDark] = useState(
    () => localStorage.getItem("cvw_theme") === "dark"
  );

  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark);
    localStorage.setItem("cvw_theme", dark ? "dark" : "light");
  }, [dark]);

  useEffect(() => {
    const onUnauth = () => setAuthenticated(false);
    window.addEventListener("cvw:unauthorized", onUnauth);
    api
      .authStatus()
      .then((res) => {
        setAuthenticated(res.authenticated);
        if (res.username) setUsername(res.username);
      })
      .finally(() => setAuthChecked(true));
    return () => window.removeEventListener("cvw:unauthorized", onUnauth);
  }, []);

  const refreshCore = () => {
    api.coreStatus().then(setCore).catch(() => {});
  };
  const refreshSettings = () => {
    api
      .getSettings()
      .then((s) => {
        setSettings(s);
        if (s.theme === "dark") setDark(true);
        else if (s.theme === "light") setDark(false);
      })
      .catch(() => {});
  };

  useEffect(() => {
    if (!authenticated) return;
    refreshCore();
    refreshSettings();
    const timer = setInterval(refreshCore, 8000);
    return () => clearInterval(timer);
  }, [authenticated]);

  if (!authChecked) {
    return (
      <div className="flex min-h-screen items-center justify-center text-sm text-slate-400">
        加载中...
      </div>
    );
  }

  if (!authenticated) {
    return (
      <LoginPage
        onSuccess={(u) => {
          setUsername(u);
          setAuthenticated(true);
        }}
      />
    );
  }

  return (
    <Layout
      page={page}
      onNavigate={setPage}
      core={core}
      username={username}
      lang={settings?.language || "zh"}
      dark={dark}
      onToggleTheme={() => setDark((d) => !d)}
      onLogout={async () => {
        await api.logout();
        setAuthenticated(false);
      }}
    >
      {page === "overview" && (
        <OverviewPage
          core={core}
          settings={settings}
          onRefreshCore={refreshCore}
          onRefreshSettings={refreshSettings}
        />
      )}
      {page === "proxies" && (
        <ProxiesPage
          onManageGroups={() => {
            setProfilesTab("groups");
            setPage("profiles");
          }}
        />
      )}
      {page === "profiles" && (
        <ProfilesPage
          initialTab={profilesTab}
          onCoreChanged={refreshCore}
          onOpenRules={(profileId) => {
            setRulesTargetId(profileId);
            setPage("rules");
          }}
        />
      )}
      {page === "connections" && <ConnectionsPage />}
      {page === "rules" && (
        <RulesPage
          initialProfileId={rulesTargetId}
          onCoreChanged={refreshCore}
        />
      )}
      {page === "logs" && <LogsPage />}
      {page === "settings" && (
        <SettingsPage
          settings={settings}
          core={core}
          onSaved={(s) => setSettings(s)}
          onRefreshCore={refreshCore}
        />
      )}
    </Layout>
  );
};
