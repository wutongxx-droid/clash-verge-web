import React, { useEffect, useState } from "react";
import { api } from "./api";
import type { AppSettings, CoreStatus, InstanceConfig, PageId } from "./types";
import { Layout } from "./components/Layout";
import { LoginPage } from "./components/LoginPage";
import { OverviewPage } from "./pages/OverviewPage";
import { ProxiesPage } from "./pages/ProxiesPage";
import { ProfilesPage } from "./pages/ProfilesPage";
import { InstancesPage } from "./pages/InstancesPage";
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
  const [instances, setInstances] = useState<InstanceConfig[]>([]);
  const [instanceId, setInstanceId] = useState<string>(
    () => localStorage.getItem("cvw_instance") || "default"
  );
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
    localStorage.setItem("cvw_instance", instanceId);
  }, [instanceId]);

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

  const refreshInstances = () => {
    api
      .listInstances()
      .then((list) => {
        setInstances(list);
        if (list.length > 0 && !list.some((i) => i.id === instanceId)) {
          setInstanceId("default");
        }
      })
      .catch(() => {});
  };

  const refreshCore = (targetId?: string) => {
    const id = targetId || instanceId;
    api.coreStatus(id).then(setCore).catch(() => {});
    refreshInstances();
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
    refreshCore(instanceId);
    refreshSettings();
    const timer = setInterval(() => refreshCore(instanceId), 8000);
    return () => clearInterval(timer);
  }, [authenticated, instanceId]);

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
      instances={instances}
      currentInstanceId={instanceId}
      onSelectInstance={(id) => {
        setInstanceId(id);
        refreshCore(id);
      }}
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
          instanceId={instanceId}
          core={core}
          settings={settings}
          onRefreshCore={() => refreshCore(instanceId)}
          onRefreshSettings={refreshSettings}
        />
      )}
      {page === "proxies" && (
        <ProxiesPage
          instanceId={instanceId}
          onManageGroups={() => {
            setProfilesTab("groups");
            setPage("profiles");
          }}
        />
      )}
      {page === "profiles" && (
        <ProfilesPage
          initialTab={profilesTab}
          onCoreChanged={() => refreshCore(instanceId)}
          onOpenRules={(profileId) => {
            setRulesTargetId(profileId);
            setPage("rules");
          }}
        />
      )}
      {page === "instances" && (
        <InstancesPage
          currentInstanceId={instanceId}
          onSelectInstance={(id) => {
            setInstanceId(id);
            refreshCore(id);
          }}
          onChanged={() => refreshCore(instanceId)}
        />
      )}
      {page === "connections" && <ConnectionsPage instanceId={instanceId} />}
      {page === "rules" && (
        <RulesPage
          instanceId={instanceId}
          initialProfileId={rulesTargetId}
          onCoreChanged={() => refreshCore(instanceId)}
        />
      )}
      {page === "logs" && <LogsPage instanceId={instanceId} />}
      {page === "settings" && (
        <SettingsPage
          settings={settings}
          core={core}
          onSaved={(s) => setSettings(s)}
          onRefreshCore={() => refreshCore(instanceId)}
        />
      )}
    </Layout>
  );
};
