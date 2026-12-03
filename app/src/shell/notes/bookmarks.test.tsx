// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import { ERROR_MESSAGES } from "../errors";
import type { Bookmark, NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { formatHash } from "../../routing/routes";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { dragData } from "../../test/drag";
import { okResult, VAULT } from "../../test/fakeCore";
import { NoteBuilder } from "../../test/noteBuilder";
import { createFakePlatform, present, renderApp, type FakePlatform } from "../../test/render";
import { settle } from "../../test/settle";
import { bookmarkLabel, moveBy, pointsAt } from "./bookmarks";

const note = (line: number, path: string, title: string, heading: string | null = null, text: string | null = null): Bookmark => ({
  line,
  link: { kind: heading === null ? "note" : "heading", syntax: "wiki", target: title, heading },
  text,
  state: { kind: "note", path: path as NotePath, title, heading_found: heading === null ? null : true },
});
/** A bookmark's link as `bookmarks` gives it (and the fake core writes it): what `unbookmark` and
 * `move_bookmark` carry with the line, so the core refuses a line that holds another bookmark now (R-3.3.99). */
const wiki = (target: string, heading: string | null = null) => ({ kind: heading === null ? "note" : "heading", syntax: "wiki", target, heading }) as const;
const missing = (line: number, target: string): Bookmark => ({ line, link: { kind: "note", syntax: "wiki", target, heading: null }, text: null, state: { kind: "missing" } });

afterEach(() => {
  window.localStorage.clear();
});

describe("R-3.6.105: bookmarks, pure parts", () => {
  it("names a bookmark by its text, its note's title (› heading), its file's name, or its link when missing", () => {
    expect(bookmarkLabel(note(3, "Plan.md", "Plan"))).toBe("Plan");
    expect(bookmarkLabel(note(3, "Plan.md", "Plan", "Budget"))).toBe("Plan › Budget");
    expect(bookmarkLabel(note(3, "Plan.md", "Plan", null, "the plan"))).toBe("the plan");
    expect(bookmarkLabel({ line: 3, link: { kind: "note", syntax: "wiki", target: "a/b.pdf" }, text: null, state: { kind: "file", path: "a/b.pdf" as NotePath, file_kind: "pdf" } })).toBe("b.pdf");
    expect(bookmarkLabel(missing(3, "Gone"))).toBe("Gone");
  });

  it("knows which bookmark points at a note, a heading (case aside) or a file", () => {
    const plan = note(3, "Plan.md", "Plan");
    const budget = note(4, "Plan.md", "Plan", "Budget");
    expect(pointsAt(plan, { kind: "note", path: "Plan.md" as NotePath })).toBe(true);
    expect(pointsAt(plan, { kind: "note", path: "Plan.md" as NotePath, heading: "Budget" })).toBe(false);
    expect(pointsAt(budget, { kind: "note", path: "Plan.md" as NotePath, heading: "budget" })).toBe(true);
    expect(pointsAt(budget, { kind: "note", path: "Plan.md" as NotePath })).toBe(false);
    expect(pointsAt(plan, { kind: "file", path: "Plan.md" as NotePath })).toBe(false);
    expect(pointsAt(missing(5, "Plan"), { kind: "note", path: "Plan.md" as NotePath })).toBe(false);
  });

  it("moves a bookmark one place up or down as one move_bookmark op", () => {
    const items = [note(3, "A.md", "A"), note(4, "B.md", "B"), note(6, "C.md", "C")];
    expect(moveBy(items, 0, -1)).toBeNull();
    expect(moveBy(items, 2, 1)).toBeNull();
    expect(moveBy(items, 1, -1)).toEqual({ kind: "move_bookmark", line: 4, link: wiki("B"), before: 3 });
    expect(moveBy(items, 0, 1)).toEqual({ kind: "move_bookmark", line: 3, link: wiki("A"), before: 6 });
    expect(moveBy(items, 1, 1)).toEqual({ kind: "move_bookmark", line: 4, link: wiki("B"), before: null });
  });
});

/** The app on the Notes tab with `items` bookmarked in the demo vault. */
async function setup(items: Bookmark[] = [], platform?: FakePlatform) {
  window.location.hash = "#/notes";
  const core = createDemoCore({ conflicts: false });
  core.data.bookmarks[VAULT.id] = items;
  const view = renderApp({ core, ...(platform === undefined ? {} : { platform }) });
  await screen.findByRole("tree", { name: en["nav.notes"] });
  await settle();
  return { ...view, core };
}

const section = () => screen.queryByRole("navigation", { name: en["bookmarks.title"] });

describe("R-3.6.105: the Bookmarks section of the Notes tab", () => {
  it("is hidden while there are none", async () => {
    await setup();
    expect(section()).toBeNull();
  });

  it("lists them in order below Today's note, a view as its list, a missing one marked and kept", async () => {
    await setup([note(3, "Inbox.md", "Inbox"), note(4, "views/Writing.md", "Writing"), missing(5, "Gone")]);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    const rows = within(nav).getAllByRole("listitem");
    expect(rows.map((r) => r.querySelector(".nav__subitem")?.textContent)).toEqual(["Inbox", "Writing", `Gone ${en["bookmarks.missing"]}`]);
    expect(within(nav).getByRole("link", { name: "Inbox" })).toHaveAttribute("href", "#/notes/Inbox.md");
    expect(within(nav).getByRole("link", { name: "Writing" })).toHaveAttribute("href", "#/views/views/Writing.md");
    expect(within(nav).queryByRole("link", { name: /Gone/u })).toBeNull();
    // Today's note first, then the bookmarks.
    const groups = [...document.querySelectorAll(".sidebar__notes > .sidebar__group")];
    expect(groups.indexOf(nav)).toBe(1);
  });

  it("removes one from its menu, and moves one with Mod+Shift+Up/Down and the menu", async () => {
    const { core } = await setup([note(3, "Inbox.md", "Inbox"), note(4, "views/Writing.md", "Writing"), missing(5, "Gone")]);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    await userEvent.click(within(nav).getByRole("button", { name: en["bookmarks.menu"].replace("{name}", "Gone") }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["bookmarks.remove"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "unbookmark", line: 5, link: wiki("Gone") }]);
    });
    const writing = await within(nav).findByRole("link", { name: "Writing" });
    act(() => {
      writing.focus();
    });
    fireEvent.keyDown(writing, { key: "ArrowUp", code: "ArrowUp", ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_bookmark", line: 4, link: wiki("Writing"), before: 3 }]);
    });
    // Focus stays on the moved bookmark.
    await waitFor(() => {
      expect(document.activeElement).toHaveTextContent("Writing");
    });
    // Once read again, Writing is first and can move down.
    await waitFor(() => {
      expect(within(nav).getAllByRole("link")[0]).toHaveTextContent("Writing");
    });
    await userEvent.click(within(nav).getByRole("button", { name: en["bookmarks.menu"].replace("{name}", "Writing") }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["bookmarks.moveDown"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_bookmark", line: 3, link: wiki("Writing"), before: null }]);
    });
    await settle();
  });

  it("opens a bookmarked task at its line in its note, never marked missing (R-3.3.99)", async () => {
    const task: Bookmark = {
      line: 3,
      link: { kind: "task", syntax: "wiki", target: "@t-1a2b", heading: null },
      text: null,
      state: { kind: "task", path: "Inbox.md" as NotePath, line: 4, title: "Pay rent", status: "open", status_name: null, blocked: false, held_by: [] },
    };
    await setup([task]);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    const link = within(nav).getByRole("link", { name: "Pay rent" });
    expect(link).toHaveAttribute("href", formatHash({ section: "notes", path: "Inbox.md", line: 4 }));
    expect(within(nav).queryByText(en["bookmarks.missing"])).toBeNull();
  });

  it("opens a web bookmark in the browser, and says so in a toast when that fails", async () => {
    const address = "https://example.com/docs";
    const web: Bookmark = { line: 3, link: { kind: "external", syntax: "markdown", target: address, heading: null }, text: "Docs", state: { kind: "web", address } };
    const platform = createFakePlatform();
    await setup([web], platform);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    await userEvent.click(within(nav).getByRole("button", { name: "Docs" }));
    expect(platform.openedLinks).toEqual([address]);
    // The shell refuses it: the same toast as a web link in a note or a task title (R-3.6.13).
    platform.openWebLink = () => Promise.reject(new CoreError("invalid", "refused", "url"));
    await userEvent.click(within(nav).getByRole("button", { name: "Docs" }));
    const failed = en["task.openLinkFailed"].replace("{target}", address).replace("{reason}", en[ERROR_MESSAGES.invalid]);
    expect(await screen.findByText(failed)).toBeInTheDocument();
  });

  it("says so when a change to the bookmarks fails, and changes nothing", async () => {
    const { core } = await setup([note(3, "Inbox.md", "Inbox"), note(4, "views/Writing.md", "Writing")]);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    // The note changed since it was read (R-3.3.99): the core refuses the line.
    for (const [item, code] of [
      [en["bookmarks.remove"], "invalid"],
      [en["bookmarks.moveDown"], "conflict"],
    ] as const) {
      core.failNext("applyOps", new CoreError(code));
      await userEvent.click(within(nav).getByRole("button", { name: en["bookmarks.menu"].replace("{name}", "Inbox") }));
      await userEvent.click(screen.getByRole("menuitem", { name: item }));
      expect(await screen.findByText(en["bookmarks.failed"].replace("{reason}", en[`error.${code}`]))).toBeInTheDocument();
    }
    expect(within(nav).getAllByRole("link").map((l) => l.textContent)).toEqual(["Inbox", "Writing"]);
    expect(core.applied).toEqual([]);
  });

  it("sends each bookmark's link with its line, so a line that holds another bookmark now is refused (R-3.3.99)", async () => {
    const { core } = await setup([note(3, "Inbox.md", "Inbox"), note(4, "views/Writing.md", "Writing")]);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    // Another bookmark was added above since the list was read: line 3 is Plan now.
    core.data.bookmarks[VAULT.id] = [note(3, "Plan.md", "Plan"), note(4, "Inbox.md", "Inbox"), note(5, "views/Writing.md", "Writing")];
    await userEvent.click(within(nav).getByRole("button", { name: en["bookmarks.menu"].replace("{name}", "Inbox") }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["bookmarks.remove"] }));
    expect(await screen.findByText(en["bookmarks.failed"].replace("{reason}", en["error.invalid"]))).toBeInTheDocument();
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "unbookmark", line: 3, link: wiki("Inbox") }]);
    expect(core.data.bookmarks[VAULT.id]?.map((b) => b.link.target)).toEqual(["Plan", "Inbox", "Writing"]);
    await settle();
  });

  it("moves a bookmark dragged onto another to just before it", async () => {
    const { core } = await setup([note(3, "Inbox.md", "Inbox"), note(4, "views/Writing.md", "Writing"), note(5, "Plan.md", "Plan")]);
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    const row = (name: string) => present(within(nav).getByRole("link", { name }).closest("li"));
    fireEvent.dragStart(row("Plan"), { dataTransfer: dragData() });
    fireEvent.dragOver(row("Inbox"), { dataTransfer: dragData() });
    fireEvent.drop(row("Inbox"), { dataTransfer: dragData() });
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_bookmark", line: 5, link: wiki("Plan"), before: 3 }]);
    });
    await waitFor(() => {
      expect(within(nav).getAllByRole("link").map((l) => l.textContent)).toEqual(["Plan", "Inbox", "Writing"]);
    });
    await settle();
  });

  it("is bookmarked from the tree's row menu, and removed from it again", async () => {
    const { core } = await setup();
    const tree = screen.getByRole("tree", { name: en["nav.notes"] });
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Inbox" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["bookmarks.add"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "bookmark", target: { kind: "note", path: "Inbox.md" } }]);
    });
    const nav = await screen.findByRole("navigation", { name: en["bookmarks.title"] });
    expect(within(nav).getByRole("link", { name: "Inbox" })).toBeInTheDocument();
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Inbox" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["bookmarks.remove"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "unbookmark", line: 3, link: wiki("Inbox") }]);
    });
    await settle();
  });

  it("is bookmarked from the open note's \"…\" and from the one field's \"Bookmark this note\"", async () => {
    window.location.hash = `#/notes/${encodeURI(PROJECT_PATH)}`;
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    // The editor loads lazily, as print.test.tsx waits for it.
    await screen.findByRole("button", { name: en["print.noteMenu"] }, { timeout: 3000 });
    fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true });
    await userEvent.type(await screen.findByRole("combobox"), `>${en["bookmarks.thisNote"]}`);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "bookmark", target: { kind: "note", path: PROJECT_PATH } }]);
    });
    await userEvent.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
    await userEvent.click(await screen.findByRole("menuitem", { name: en["bookmarks.remove"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "unbookmark", line: 3, link: wiki(PROJECT_PATH.replace(/^.*\//u, "").replace(/\.md$/u, "")) }]);
    });
    await userEvent.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
    await userEvent.click(await screen.findByRole("menuitem", { name: en["bookmarks.add"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "bookmark", target: { kind: "note", path: PROJECT_PATH } }]);
    });
    await settle();
  });
});

describe("R-3.6.105: a view's \"…\" bookmarks it in its own vault", () => {
  it("bookmarks the view of the vault the route names, then offers to remove it", async () => {
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"], history_days: 30 }];
    core.data.notes["views/Writing.md"] = { ...new NoteBuilder("views/Writing.md", "Writing").heading(1, "Writing").query("#writing is:open").build(), hash: "h" };
    core.data.tasks["#writing is:open\n"] = [];
    window.location.hash = "#/views/views/Writing.md?vault=v-team";
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["print.listMenu"] }));
    await userEvent.click(await screen.findByRole("menuitem", { name: en["bookmarks.add"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: team, ops: [{ kind: "bookmark", target: { kind: "note", path: "views/Writing.md" } }] });
    });
    await settle();
    await userEvent.click(screen.getByRole("button", { name: en["print.listMenu"] }));
    await userEvent.click(await screen.findByRole("menuitem", { name: en["bookmarks.remove"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: team, ops: [{ kind: "unbookmark", line: 3, link: wiki("Writing") }] });
    });
    await settle();
  });
});

describe("R-3.6.105: a bookmarked search is a saved view, bookmarked", () => {
  it("\"Bookmark this search\" ticks \"Bookmark it\", which bookmarks the view it saves", async () => {
    window.location.hash = "#/search?q=launch";
    const core = createDemoCore({ conflicts: false });
    core.result = (ops) => okResult({ created: ops.some((op) => op.kind === "create_view") ? ("views/Launch.md" as NotePath) : null });
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["bookmarks.thisSearch"] }));
    const dialog = await screen.findByRole("dialog");
    const check = within(dialog).getByRole("checkbox", { name: en["search.bookmarkIt"] });
    expect(check).toBeChecked();
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Launch");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.applied.map((a) => a.ops[0]?.kind)).toEqual(["create_view", "bookmark"]);
    });
    expect(core.applied[1]?.ops).toEqual([{ kind: "bookmark", target: { kind: "note", path: "views/Launch.md" } }]);
    await settle();
  });

  it("keeps the saved view and says so when bookmarking it fails", async () => {
    window.location.hash = "#/search?q=launch";
    const core = createDemoCore({ conflicts: false });
    core.result = (ops) => {
      if (ops.some((op) => op.kind === "bookmark")) throw new CoreError("io");
      return okResult({ created: ops.some((op) => op.kind === "create_view") ? ("views/Launch.md" as NotePath) : null });
    };
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["bookmarks.thisSearch"] }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Launch");
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByText(en["bookmarks.failed"].replace("{reason}", en["error.io"]))).toBeInTheDocument();
    // The view is saved and shown all the same.
    await waitFor(() => {
      expect(window.location.hash).toContain("views/Launch.md");
    });
    expect(core.applied.map((a) => a.ops[0]?.kind)).toEqual(["create_view", "bookmark"]);
    await settle();
  });

  it("\"Save as view\" leaves it unticked and bookmarks nothing", async () => {
    window.location.hash = "#/search?q=launch";
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["search.saveView"] }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("checkbox", { name: en["search.bookmarkIt"] })).not.toBeChecked();
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Launch");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.applied.map((a) => a.ops[0]?.kind)).toEqual(["create_view"]);
    });
    await settle();
  });
});
