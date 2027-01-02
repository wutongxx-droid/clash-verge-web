import type { PageId } from "./types";

export const VALID_PAGES: readonly PageId[] = [
  "overview",
  "proxies",
  "groups",
  "profiles",
  "instances",
  "connections",
  "rules",
  "logs",
  "settings",
] as const;

export interface HashRoute {
  page: PageId;
  tab?: string;
  profileId?: string;
  instanceId?: string;
}

export function parseHashRoute(hash: string): { route: HashRoute; valid: boolean } {
  const cleaned = hash.replace(/^#\/?/, "");
  if (!cleaned) {
    return { route: { page: "overview" }, valid: false };
  }
  const qIdx = cleaned.indexOf("?");
  const rawPath = (qIdx >= 0 ? cleaned.slice(0, qIdx) : cleaned).replace(/\/+$/, "");
  const query = qIdx >= 0 ? cleaned.slice(qIdx + 1) : "";
  const params = new URLSearchParams(query);

  const isValidPage = (VALID_PAGES as readonly string[]).includes(rawPath);
  const page: PageId = isValidPage ? (rawPath as PageId) : "overview";

  const tab = params.get("tab") || undefined;
  const profileId = params.get("profile") || undefined;
  const instanceId = params.get("instance") || undefined;

  return {
    route: { page, tab, profileId, instanceId },
    valid: isValidPage,
  };
}

export function buildHashRoute(route: HashRoute): string {
  const params = new URLSearchParams();
  if (route.tab) params.set("tab", route.tab);
  if (route.profileId) params.set("profile", route.profileId);
  if (route.instanceId && route.instanceId !== "default") {
    params.set("instance", route.instanceId);
  }
  const qs = params.toString();
  return `#/${route.page}${qs ? `?${qs}` : ""}`;
}

export function navigateHash(route: HashRoute, replace = false): void {
  const next = buildHashRoute(route);
  if (window.location.hash === next) return;
  if (replace) {
    window.history.replaceState(null, "", next);
  } else {
    window.location.hash = next;
  }
}
