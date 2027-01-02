import React, { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import { navigateHash, parseHashRoute } from "./router";
import type { AppSettings, CoreStatus, InstanceConfig, PageId } from "./types";
import { Layout } from "./components/Layout";
import { LoginPage } from "./components/LoginPage";
import { OverviewPage } from "./pages/OverviewPage";
import { ProxiesPage } from "./pages/ProxiesPage";
import { GroupsPage } from "./pages/GroupsPage";
import { ProfilesPage } from "./pages/ProfilesPage";
import { InstancesPage } from "./pages/InstancesPage";
import { ConnectionsPage } from "./pages/ConnectionsPage";
import { RulesPage } from "./pages/RulesPage";
import { LogsPage } from "./pages/LogsPage";
import { SettingsPage } from "./pages/SettingsPage";

type ProfilesTab = "profiles" | "nodes" | "groups";
type InstancesTab = "instances" | "kernels";
type RulesTab = "active" | "editor" | "providers" | "test";

function normalizeProfilesTab(t?: string): ProfilesTab {
  return t === "nodes" || t === "groups" ? t : "profiles";
}

function normalizeInstancesTab(t?: string): InstancesTab {
  return t === "kernels" ? "kernels" : "instances";
}

function normalizeRulesTab(t?: string, profileId?: string): RulesTab {
  if (t === "active" || t === "editor" || t === "providers" || t === "test") {
    return t;
  }
  return profileId ? "editor" : "active";
}

export const App: React.FC = () => {
  const [authChecked, setAuthChecked] = useState(false);
  const [authenticated, setAuthenticated] = useState(false);
  const [username, setUsername] = useState("admin");

  const initialParsed = parseHashRoute(window.location.hash);
  const [page, setPage] = useState<PageId>(initialParsed.route.page);
  const [rulesTargetId, setRulesTargetId] = useState<string | null>(
    initialParsed.route.page === "rules" ? initialParsed.route.profileId || null : null
  );
  const [rulesTab, setRulesTab] = useState<RulesTab>(() =>
    normalizeRulesTab(initialParsed.route.tab, initialParsed.route.profileId)
  );
  const [profilesTab, setProfilesTab] = useState<ProfilesTab>(() =>
    initialParsed.route.page === "profiles"
      ? normalizeProfilesTab(initialParsed.route.tab)
      : "profiles"
  );
  const [instancesTab, setInstancesTab] = useState<InstancesTab>(() =>
    initialParsed.route.page === "instances"
      ? normalizeInstancesTab(initialParsed.route.tab)
      : "instances"
  );
  const [instances, setInstances] = useState<InstanceConfig[]>([]);
  const [instanceId, setInstanceId] = useState<string>(
    () =>
      initialParsed.route.instanceId ||
      localStorage.getItem("cvw_instance") ||
      "default"
  );
  const [core, setCore] = useState<CoreStatus | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [dark, setDark] = useState(
    () => localStorage.getItem("cvw_theme") === "dark"
  );

  // Ensure initial hash is canonical (#/overview when empty/invalid)
  useEffect(() => {
    if (!initialParsed.valid) {
      navigateHash(
        {
          page: "overview",
          instanceId,
        },
        true
      );
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Sync React state on browser back/forward or manual hash edits
  useEffect(() => {
    const onHashChange = () => {
      const { route, valid } = parseHashRoute(window.location.hash);
      if (!valid) {
        navigateHash({ page: "overview", instanceId }, true);
        setPage("overview");
        return;
      }
      setPage(route.page);
      if (route.instanceId && route.instanceId !== instanceId) {
        setInstanceId(route.instanceId);
      }
      if (route.page === "profiles") {
        setProfilesTab(normalizeProfilesTab(route.tab));
      } else if (route.page === "instances") {
        setInstancesTab(normalizeInstancesTab(route.tab));
      } else if (route.page === "rules") {
        setRulesTargetId(route.profileId || null);
        setRulesTab(normalizeRulesTab(route.tab, route.profileId));
      }
    };
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, [instanceId]);

  const goTo = useCallback(
    (
      nextPage: PageId,
      opts?: { tab?: string; profileId?: string | null; instance?: string; replace?: boolean }
    ) => {
      const nextInst = opts?.instance ?? instanceId;
      setPage(nextPage);
      if (nextPage === "profiles") {
        const t = normalizeProfilesTab(opts?.tab);
        setProfilesTab(t);
        navigateHash(
          { page: nextPage, tab: t === "profiles" ? undefined : t, instanceId: nextInst },
          opts?.replace
        );
      } else if (nextPage === "instances") {
        const t = normalizeInstancesTab(opts?.tab);
        setInstancesTab(t);
        navigateHash(
          { page: nextPage, tab: t === "instances" ? undefined : t, instanceId: nextInst },
          opts?.replace
        );
      } else if (nextPage === "rules") {
        const pid = opts?.profileId === undefined ? null : opts.profileId;
        const t = normalizeRulesTab(opts?.tab, pid || undefined);
        setRulesTargetId(pid);
        setRulesTab(t);
        navigateHash(
          {
            page: nextPage,
            tab: t === "active" && !pid ? undefined : t,
            profileId: pid || undefined,
            instanceId: nextInst,
          },
          opts?.replace
        );
      } else {
        navigateHash({ page: nextPage, instanceId: nextInst }, opts?.replace);
      }
    },
    [instanceId]
  );

  const selectInstance = useCallback(
    (id: string) => {
      setInstanceId(id);
      const { route } = parseHashRoute(window.location.hash);
      navigateHash({ ...route, page, instanceId: id }, true);
    },
    [page]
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
          selectInstance("default");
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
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
      onNavigate={(p) => goTo(p)}
      core={core}
      instances={instances}
      currentInstanceId={instanceId}
      onSelectInstance={(id) => {
        selectInstance(id);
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
          onManageGroups={() => goTo("groups")}
        />
      )}
      {page === "groups" && (
        <GroupsPage
          instanceId={instanceId}
          onCoreChanged={() => refreshCore(instanceId)}
        />
      )}
      {page === "profiles" && (
        <ProfilesPage
          initialTab={profilesTab}
          onTabChange={(t) => {
            setProfilesTab(t);
            navigateHash(
              { page: "profiles", tab: t === "profiles" ? undefined : t, instanceId },
              true
            );
          }}
          onCoreChanged={() => refreshCore(instanceId)}
          onOpenRules={(profileId) =>
            goTo("rules", { tab: "editor", profileId })
          }
          onOpenGroups={() => goTo("groups")}
        />
      )}
      {page === "instances" && (
        <InstancesPage
          initialTab={instancesTab}
          onTabChange={(t) => {
            setInstancesTab(t);
            navigateHash(
              { page: "instances", tab: t === "instances" ? undefined : t, instanceId },
              true
            );
          }}
          currentInstanceId={instanceId}
          onSelectInstance={(id) => {
            selectInstance(id);
            refreshCore(id);
          }}
          onChanged={() => refreshCore(instanceId)}
        />
      )}
      {page === "connections" && <ConnectionsPage instanceId={instanceId} />}
      {page === "rules" && (
        <RulesPage
          instanceId={instanceId}
          initialTab={rulesTab}
          initialProfileId={rulesTargetId}
          onTabChange={(t) => {
            setRulesTab(t);
            navigateHash(
              {
                page: "rules",
                tab: t === "active" && !rulesTargetId ? undefined : t,
                profileId: rulesTargetId || undefined,
                instanceId,
              },
              true
            );
          }}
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
