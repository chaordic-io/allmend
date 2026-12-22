// SPDX-License-Identifier: AGPL-3.0-or-later
// The app's places, addressed by the URL hash (`#/today`), which works the same in the Tauri
// shells and in a static web build. Paths inside a vault are carried percent-encoded per segment.

/** The sidebar's places (06-ux "Information architecture"); Capture is an action. */
export const SECTIONS = ["inbox", "today", "upcoming", "views", "projects", "agents", "notes", "changes", "insights"] as const;
export type Section = (typeof SECTIONS)[number];

/** Pages reached from elsewhere: the conflicts list (from the indicator), settings, search (R-3.6.55), help (R-3.6.95) and Recently deleted (from the Notes tab, R-3.6.115). */
export const PAGES = ["conflicts", "settings", "search", "help", "deleted"] as const;
export type Page = (typeof PAGES)[number];

/** A project page's tabs (06 "Projects"): its tasks, its notes, its procedures (R-3.6.117). */
export const PROJECT_TABS = ["tasks", "notes", "procedures"] as const;
export type ProjectTab = (typeof PROJECT_TABS)[number];
const isProjectTab = (tab: string): tab is ProjectTab => (PROJECT_TABS as readonly string[]).includes(tab);

/** The Insights page's tabs (R-3.6.127): the graph, note health, tasks, people and agents. */
export const INSIGHTS_TABS = ["graph", "notes", "tasks", "people"] as const;
export type InsightsTab = (typeof INSIGHTS_TABS)[number];
const isInsightsTab = (tab: string): tab is InsightsTab => (INSIGHTS_TABS as readonly string[]).includes(tab);

/**
 * A route to something inside a vault carries the vault (`?vault=<id>`) when it was opened from a
 * list that spans vaults, so a note of the second open vault never opens in the first one. Without
 * it, the route means the vault new things go to (the first open one). The bare Notes place is the
 * exception: there `vault` chooses that vault in the vault menu (an older link; the choice itself
 * is the app's, not the route's, R-3.6.149).
 */
export type Route =
  | { readonly section: "inbox" | "today" | "upcoming" | "agents" | "conflicts" | "deleted" }
  /** Settings; with an invite's token when an invite link opened it (R-3.8.22), to join its vault. */
  | { readonly section: "settings"; readonly invite?: string }
  /** The Changes feed, filtered to one actor when it names one (`agent:claude`, R-3.6.83). */
  | { readonly section: "changes"; readonly actor?: string }
  /** A help page by topic: the Recommended setup for agents (R-3.6.95). */
  | { readonly section: "help"; readonly topic: "agents" }
  /** The search page with what is typed in its field (R-3.6.55), so going back finds it again. */
  | { readonly section: "search"; readonly q?: string }
  /** The Insights page on one of its tabs (R-3.6.127); without one, the graph. */
  | { readonly section: "insights"; readonly tab?: InsightsTab }
  | { readonly section: "views"; readonly path?: string; readonly vault?: string }
  /**
   * A note, optionally scrolled to a 1-based line (task `o`, 06); a PDF, optionally at a 1-based page
   * (R-3.6.63, R-3.2.48). Without a path, the Notes place itself; a `vault` there chooses that
   * vault in the vault menu (R-3.6.149).
   */
  | { readonly section: "notes"; readonly path?: string; readonly line?: number; readonly page?: number; readonly vault?: string }
  | { readonly section: "projects"; readonly key?: string; readonly tab?: ProjectTab; readonly vault?: string };

/** An invite's token as the server makes it (R-3.8.5): `vlt_inv_` and 64 lowercase hex digits. */
export const INVITE_TOKEN = /^vlt_inv_[0-9a-f]{64}$/;

/** Where the app opens. */
export const DEFAULT_ROUTE: Route = { section: "today" };

const ALL: readonly string[] = [...SECTIONS, ...PAGES];

function isKnown(value: string): value is Section | Page {
  return ALL.includes(value);
}

function encodePath(path: string): string {
  return path.split("/").map(encodeURIComponent).join("/");
}

function parseQuery(query: string): Map<string, string> {
  return new Map(
    query
      .split("&")
      .filter((pair) => pair !== "")
      .map((pair) => {
        const [k = "", v = ""] = pair.split("=");
        return [k, v];
      }),
  );
}

/** The `vault` parameter, decoded; undefined when absent, null when malformed. */
function vaultParam(params: Map<string, string>): string | undefined | null {
  const raw = params.get("vault");
  if (raw === undefined) return undefined;
  try {
    const vault = decodeURIComponent(raw);
    return vault === "" ? null : vault;
  } catch {
    return null;
  }
}

/** Parses `#/notes/projects/Website.md?line=3` into a route; null for anything that isn't one. */
export function parseHash(hash: string): Route | null {
  const raw = hash.startsWith("#") ? hash.slice(1) : hash;
  if (!raw.startsWith("/")) return null;
  const [pathPart = "", query = ""] = raw.slice(1).split("?");
  const params = parseQuery(query);
  const [head = "", ...rest] = pathPart.split("/");
  if (!isKnown(head)) return null;
  let tail: string;
  try {
    tail = rest.map(decodeURIComponent).join("/");
  } catch {
    return null; // malformed percent-encoding
  }
  const vault = vaultParam(params);
  if (vault === null) return null;
  // The parameters other than `vault`.
  const others = params.size - (vault === undefined ? 0 : 1);
  const inVault = vault === undefined ? {} : { vault };
  switch (head) {
    case "inbox":
    case "today":
    case "upcoming":
    case "agents":
    case "conflicts":
    case "deleted":
      return rest.length === 0 && params.size === 0 ? { section: head } : null;
    case "settings": {
      // An invite link's token (R-3.8.22), and only a well-formed one.
      const invite = params.get("invite");
      if (rest.length !== 0 || params.size !== (invite === undefined ? 0 : 1)) return null;
      if (invite === undefined) return { section: head };
      return INVITE_TOKEN.test(invite) ? { section: head, invite } : null;
    }
    case "help":
      return rest.length === 1 && rest[0] === "agents" && params.size === 0 ? { section: head, topic: "agents" } : null;
    case "changes": {
      const actor = params.get("actor");
      if (rest.length !== 0 || params.size !== (actor === undefined ? 0 : 1)) return null;
      if (actor === undefined) return { section: head };
      try {
        const decoded = decodeURIComponent(actor);
        return decoded === "" ? null : { section: head, actor: decoded };
      } catch {
        return null;
      }
    }
    case "insights": {
      const tab = params.get("tab");
      if (rest.length !== 0 || params.size !== (tab === undefined ? 0 : 1)) return null;
      if (tab === undefined) return { section: head };
      return isInsightsTab(tab) ? { section: head, tab } : null;
    }
    case "search": {
      const q = params.get("q");
      if (rest.length !== 0 || vault !== undefined || params.size !== (q === undefined ? 0 : 1)) return null;
      if (q === undefined) return { section: head };
      try {
        return { section: head, q: decodeURIComponent(q.replace(/\+/g, "%20")) };
      } catch {
        return null;
      }
    }
    case "views":
      if (others > 0) return null;
      if (rest.length === 0) return vault === undefined ? { section: head } : null;
      return tail === "" ? null : { section: head, path: tail, ...inVault };
    case "notes": {
      // The Notes place may name a vault to choose (R-3.6.149).
      if (rest.length === 0) return others === 0 ? { section: head, ...inVault } : null;
      if (tail === "") return null;
      const line = params.get("line");
      const page = params.get("page");
      if (line === undefined && page === undefined) return others === 0 ? { section: head, path: tail, ...inVault } : null;
      // One of the two, never both: a line is a note's, a page a PDF's.
      const [key, value] = line === undefined ? (["page", page] as const) : (["line", line] as const);
      if (others !== 1 || value === undefined || !/^[1-9][0-9]{0,8}$/.test(value)) return null;
      return { section: head, path: tail, [key]: Number(value), ...inVault };
    }
    case "projects": {
      if (rest.length === 0) return params.size === 0 ? { section: head } : null;
      if (rest.length !== 1 || tail === "") return null;
      const tab = params.get("tab");
      if (tab === undefined) return others === 0 ? { section: head, key: tail, ...inVault } : null;
      if (others !== 1 || !isProjectTab(tab)) return null;
      return { section: head, key: tail, tab, ...inVault };
    }
  }
}

/** `?a=1&b=2` from the parameters that are set, or "" when none is. */
function queryOf(params: readonly (readonly [string, string | undefined])[]): string {
  const set = params.filter((p): p is readonly [string, string] => p[1] !== undefined);
  return set.length === 0 ? "" : `?${set.map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&")}`;
}

export function formatHash(route: Route): string {
  const base = `#/${route.section}`;
  switch (route.section) {
    case "views":
      return route.path === undefined ? base : `${base}/${encodePath(route.path)}${queryOf([["vault", route.vault]])}`;
    case "notes":
      if (route.path === undefined) return `${base}${queryOf([["vault", route.vault]])}`;
      return `${base}/${encodePath(route.path)}${queryOf([
        ["line", route.line === undefined ? undefined : String(route.line)],
        ["page", route.page === undefined || route.line !== undefined ? undefined : String(route.page)],
        ["vault", route.vault],
      ])}`;
    case "search":
      return route.q === undefined ? base : `${base}${queryOf([["q", route.q]])}`;
    case "changes":
      return route.actor === undefined ? base : `${base}${queryOf([["actor", route.actor]])}`;
    case "insights":
      return `${base}${queryOf([["tab", route.tab]])}`;
    case "help":
      return `${base}/${route.topic}`;
    case "projects":
      if (route.key === undefined) return base;
      return `${base}/${encodeURIComponent(route.key)}${queryOf([
        ["tab", route.tab],
        ["vault", route.vault],
      ])}`;
    case "settings":
      return `${base}${queryOf([["invite", route.invite]])}`;
    case "inbox":
    case "today":
    case "upcoming":
    case "agents":
    case "conflicts":
    case "deleted":
      return base;
  }
}
