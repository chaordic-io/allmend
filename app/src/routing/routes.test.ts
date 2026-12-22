// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { DEFAULT_ROUTE, formatHash, INSIGHTS_TABS, PAGES, parseHash, PROJECT_TABS, SECTIONS, type Route } from "./routes";

const segment = fc.string({ minLength: 1, maxLength: 12 }).filter((s) => !s.includes("/"));
const path = fc.array(segment, { minLength: 1, maxLength: 4 }).map((parts) => parts.join("/"));
const route: fc.Arbitrary<Route> = fc.oneof(
  fc.constantFrom("inbox", "today", "upcoming", "agents", "changes", "conflicts", "settings", "deleted").map((section) => ({ section })),
  fc.record({ section: fc.constant("changes" as const), actor: fc.string({ minLength: 1, maxLength: 30 }) }),
  fc.constantFrom("views", "notes").map((section) => ({ section })),
  fc.record({ section: fc.constantFrom("views", "notes"), path }),
  fc.record({ section: fc.constant("notes" as const), path, line: fc.integer({ min: 1, max: 999_999_999 }) }),
  // A PDF at a page (R-3.6.63, R-3.2.48).
  fc.record({ section: fc.constant("notes" as const), path, page: fc.integer({ min: 1, max: 999_999_999 }) }),
  fc.constant({ section: "projects" } as const),
  fc.constant({ section: "search" } as const),
  fc.constant({ section: "help", topic: "agents" } as const),
  fc.record({ section: fc.constant("search" as const), q: fc.string({ maxLength: 30 }) }),
  fc.record({ section: fc.constant("projects" as const), key: segment }),
  fc.record({ section: fc.constant("projects" as const), key: segment, tab: fc.constantFrom(...PROJECT_TABS) }),
  fc.constant({ section: "insights" } as const),
  fc.record({ section: fc.constant("insights" as const), tab: fc.constantFrom(...INSIGHTS_TABS) }),
  // Settings opened by an invite link (R-3.8.22).
  fc.record({ section: fc.constant("settings" as const), invite: fc.stringMatching(/^[0-9a-f]{64}$/).map((hex) => `vlt_inv_${hex}`) }),
);

describe("routes", () => {
  it("round-trips every route through the hash, whatever the path holds", () => {
    fc.assert(
      fc.property(route, (r) => {
        expect(parseHash(formatHash(r))).toEqual(r);
      }),
    );
  });

  it("R-3.6.117: addresses a project's Procedures tab", () => {
    const procedures: Route = { section: "projects", key: "website", tab: "procedures" };
    expect(parseHash("#/projects/website?tab=procedures")).toEqual(procedures);
    expect(parseHash(formatHash(procedures))).toEqual(procedures);
    expect(formatHash(procedures)).toBe("#/projects/website?tab=procedures");
  });

  it("R-3.6.127: addresses the Insights page and its tabs, and no other", () => {
    expect(formatHash({ section: "insights" })).toBe("#/insights");
    expect(formatHash({ section: "insights", tab: "people" })).toBe("#/insights?tab=people");
    expect(parseHash("#/insights?tab=notes")).toEqual({ section: "insights", tab: "notes" });
    expect(parseHash("#/insights?tab=other")).toBeNull();
    expect(parseHash("#/insights/x")).toBeNull();
    expect(parseHash("#/insights?tab=graph&x=1")).toBeNull();
  });

  it("R-3.8.22: addresses Settings with an invite's token, and only a well-formed one", () => {
    const token = `vlt_inv_${"0a".repeat(32)}`;
    expect(formatHash({ section: "settings", invite: token })).toBe(`#/settings?invite=${token}`);
    expect(parseHash(`#/settings?invite=${token}`)).toEqual({ section: "settings", invite: token });
    expect(parseHash("#/settings")).toEqual({ section: "settings" });
    expect(parseHash(`#/settings?invite=vlt_dev_${"0a".repeat(32)}`)).toBeNull();
    expect(parseHash(`#/settings?invite=${token.toUpperCase()}`)).toBeNull();
    expect(parseHash(`#/settings?invite=${token}&x=1`)).toBeNull();
    expect(parseHash("#/settings?x=1")).toBeNull();
  });

  it("R-3.6.115: addresses Recently deleted, and nothing under it", () => {
    expect(formatHash({ section: "deleted" })).toBe("#/deleted");
    expect(parseHash("#/deleted")).toEqual({ section: "deleted" });
    expect(parseHash("#/deleted/x")).toBeNull();
  });

  it("R-3.6.95: addresses the Recommended setup help page, and no other topic", () => {
    expect(formatHash({ section: "help", topic: "agents" })).toBe("#/help/agents");
    expect(parseHash("#/help/agents")).toEqual({ section: "help", topic: "agents" });
    expect(parseHash("#/help")).toBeNull();
    expect(parseHash("#/help/other")).toBeNull();
    expect(parseHash("#/help/agents?x=1")).toBeNull();
  });

  it("R-3.6.55: addresses the search page with its text, encoded", () => {
    expect(parseHash("#/search")).toEqual({ section: "search" });
    expect(formatHash({ section: "search", q: "invoice #work due:today" })).toBe("#/search?q=invoice%20%23work%20due%3Atoday");
    expect(parseHash("#/search?q=Gr%C3%BC%C3%9Fe%20%26%20m%C3%B6re")).toEqual({ section: "search", q: "Grüße & möre" });
    expect(parseHash("#/search?q=a+b")).toEqual({ section: "search", q: "a b" });
    expect(parseHash("#/search/x")).toBeNull();
    expect(parseHash("#/search?q=%E0")).toBeNull();
    expect(parseHash("#/search?vault=v1")).toBeNull();
  });

  it("R-3.6.82, R-3.6.83: addresses the Agents page and the Changes feed filtered to one actor", () => {
    expect(parseHash("#/agents")).toEqual({ section: "agents" });
    expect(parseHash("#/agents?x=1")).toBeNull();
    expect(formatHash({ section: "changes", actor: "agent:claude" })).toBe("#/changes?actor=agent%3Aclaude");
    expect(parseHash("#/changes?actor=agent%3Aclaude")).toEqual({ section: "changes", actor: "agent:claude" });
    expect(parseHash("#/changes?actor=")).toBeNull();
    expect(parseHash("#/changes?actor=%E0")).toBeNull();
    expect(parseHash("#/changes?vault=v1")).toBeNull();
    expect(parseHash("#/changes/x")).toBeNull();
  });

  it("never throws on arbitrary hashes", () => {
    fc.assert(
      fc.property(fc.string(), (hash) => {
        const parsed = parseHash(hash);
        if (parsed !== null) expect([...SECTIONS, ...PAGES]).toContain(parsed.section);
      }),
    );
  });

  it("addresses each section and percent-encodes vault paths", () => {
    expect(parseHash("#/inbox")).toEqual({ section: "inbox" });
    expect(formatHash({ section: "notes", path: "Projects/Web site #1.md" })).toBe("#/notes/Projects/Web%20site%20%231.md");
    expect(parseHash("#/notes/Projects/Web%20site%20%231.md")).toEqual({ section: "notes", path: "Projects/Web site #1.md" });
    expect(formatHash({ section: "notes", path: "What?.md", line: 12 })).toBe("#/notes/What%3F.md?line=12");
    expect(formatHash({ section: "notes", path: "docs/Contract.pdf", page: 12 })).toBe("#/notes/docs/Contract.pdf?page=12");
    expect(parseHash("#/notes/docs/Contract.pdf?page=12")).toEqual({ section: "notes", path: "docs/Contract.pdf", page: 12 });
    expect(parseHash("#/projects/website?tab=notes")).toEqual({ section: "projects", key: "website", tab: "notes" });
    // A project page's second tab is its folder's notes, no longer its one note
    // (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).
    expect(parseHash("#/projects/website?tab=note")).toBeNull();
  });

  it("rejects what isn't a route", () => {
    for (const hash of [
      "",
      "#",
      "#today",
      "#/nowhere",
      "#/today/extra",
      "#/today?x=1",
      "#/notes/",
      "#/notes?line=2",
      "#/notes/a.md?line=0",
      "#/notes/a.md?line=x",
      "#/notes/a.md?line=2&x=1",
      "#/notes/a.pdf?page=0",
      "#/notes/a.pdf?page=x",
      "#/notes/a.pdf?page=2&line=3",
      "#/notes?page=2",
      "#/notes/a.md?x=1",
      "#/views?x=1",
      "#/projects?x=1",
      "#/projects/a/b",
      "#/projects/a?tab=x",
      "#/projects/a?x=1",
      "#/notes/%E0%A4%A",
    ]) {
      expect(parseHash(hash)).toBeNull();
    }
  });

  it("carries the vault of a note, view or project, whatever its id holds", () => {
    const vault = fc.string({ minLength: 1, maxLength: 40 });
    const inVault: fc.Arbitrary<Route> = fc.oneof(
      fc.record({ section: fc.constantFrom("views", "notes"), path, vault }),
      fc.record({ section: fc.constant("notes" as const), vault }),
      fc.record({ section: fc.constant("notes" as const), path, line: fc.integer({ min: 1, max: 999 }), vault }),
      fc.record({ section: fc.constant("notes" as const), path, page: fc.integer({ min: 1, max: 999 }), vault }),
      fc.record({ section: fc.constant("projects" as const), key: segment, vault }),
      fc.record({ section: fc.constant("projects" as const), key: segment, tab: fc.constantFrom(...PROJECT_TABS), vault }),
    );
    fc.assert(
      fc.property(inVault, (r) => {
        expect(parseHash(formatHash(r))).toEqual(r);
      }),
    );
    expect(formatHash({ section: "notes", path: "Inbox.md", line: 3, vault: "/home/me/Team" })).toBe("#/notes/Inbox.md?line=3&vault=%2Fhome%2Fme%2FTeam");
    for (const hash of ["#/notes/a.md?vault=", "#/notes/a.md?vault=%E0%A4%A", "#/today?vault=x", "#/views?vault=x"]) {
      expect(parseHash(hash)).toBeNull();
    }
    // The Notes place names the vault in view once the vault menu chose it (R-3.6.149; review
    // question app-ui#8, assumed 2026-12-03): until then `#/notes?vault=x` was refused.
    expect(parseHash("#/notes?vault=x")).toEqual({ section: "notes", vault: "x" });
    expect(formatHash({ section: "notes", vault: "x" })).toBe("#/notes?vault=x");
    expect(parseHash("#/notes?vault=x&line=3")).toBeNull();
  });

  it("R-3.6.2: opens on Today", () => {
    expect(DEFAULT_ROUTE).toEqual({ section: "today" });
  });
});
