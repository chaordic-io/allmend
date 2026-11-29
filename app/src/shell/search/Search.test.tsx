import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import { OffsetMap } from "../../core/spans";
import type { NotePath, PlainDate, RankedHit, TaskRow, VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createFakeCore, detailOf, keyOf, refOf, task, VAULT, type FakeInit } from "../../test/fakeCore";
import { folder } from "../../test/fakeFolders";
import { present, ready, renderApp } from "../../test/render";
import { RECENT_LIMIT, rememberNote } from "../notes/recent";
import { QUICK_OPEN_LIMIT } from "./QuickOpen";
import { SEARCH_FIELD_ID } from "./SearchPage";

const note = (path: string, title: string) => ({ vault: VAULT.id, path: path as NotePath, title });

/** A hit as the core gives it: `marked` are the words of `snippet` it highlights (as UTF-8 bytes). */
function hit(kind: "note" | "task", path: string, title: string, snippet: string, marked: readonly string[] = [], extra: Partial<RankedHit> = {}): RankedHit {
  const map = new OffsetMap(snippet);
  const highlights = marked.map((word) => {
    const at = snippet.indexOf(word);
    return { start: map.toByte(at), end: map.toByte(at + word.length) };
  });
  return { kind, vault: VAULT.id, path: path as NotePath, line: 1, title, snippet, highlights, score: 1, task: null, ...extra };
}

function taskHit(row: TaskRow, snippet: string, marked: readonly string[]): RankedHit {
  return hit("task", row.path, row.title, snippet, marked, { line: row.line, task: row });
}

const SECOND: VaultSummary = { id: "v-work" as VaultId, name: "Work", location: { kind: "folder", path: "/home/me/Work" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"] };

function setup(init: FakeInit = {}) {
  return renderApp({ core: createFakeCore({ vaults: [VAULT], ...init }) });
}

const press = (key: string, extra: { shift?: boolean } = {}) => {
  fireEvent.keyDown(window, { key, code: `Key${key.toUpperCase()}`, ctrlKey: true, shiftKey: extra.shift ?? false });
};

const options = () => screen.getAllByRole("option");

/** The search page's own field (the sidebar has one of the same name). */
const pageField = () => {
  const field = present(document.getElementById(SEARCH_FIELD_ID));
  expect(field).toHaveAccessibleName(en["search.field"]);
  return field;
};

describe("R-3.6.54: quick open", () => {
  it("opens with Mod+O; with the field empty the recent notes come first, then the others", async () => {
    rememberNote(VAULT.id, "Ideas.md");
    setup({ noteList: [note("Alpha.md", "Alpha"), note("Beta.md", "Beta"), note("Ideas.md", "Ideas")] });
    await ready();
    press("o");
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("combobox", { name: en["quickOpen.title"] })).toHaveFocus();
    await waitFor(() => {
      expect(options().map((o) => o.querySelector(".quick-open__title")?.textContent)).toEqual(["Ideas", "Alpha", "Beta"]);
    });
    expect(within(dialog).getByRole("group", { name: en["notes.recent"] })).toHaveTextContent("Ideas");
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
  });

  it("with the field empty asks the core for its first notes only, and reads the recent ones by path", async () => {
    const many = Array.from({ length: 60 }, (_, i) => note(`n${String(i).padStart(2, "0")}.md`, `Note ${String(i)}`));
    rememberNote(VAULT.id, "n59.md");
    rememberNote(VAULT.id, "gone.md");
    const { core } = setup({ noteList: many });
    await ready();
    const listNotes = vi.spyOn(core, "listNotes");
    const readNote = vi.spyOn(core, "readNote");
    press("o");
    await waitFor(() => {
      expect(options()).toHaveLength(QUICK_OPEN_LIMIT);
    });
    // The recent note far beyond the first rows comes first; a gone one is left out.
    expect(options().map((o) => o.querySelector(".quick-open__title")?.textContent).slice(0, 3)).toEqual(["Note 59", "Note 0", "Note 1"]);
    expect(listNotes).toHaveBeenCalled();
    for (const [, limit] of listNotes.mock.calls) expect(limit).toBe(QUICK_OPEN_LIMIT + RECENT_LIMIT);
    expect(readNote.mock.calls.map(([, path]) => path).sort()).toEqual(["gone.md", "n59.md"]);
  });

  it("searches titles and paths through ranked search as you type, and Enter opens the selected note", async () => {
    const { core } = setup({
      noteList: [note("Alpha.md", "Alpha")],
      ranked: { plan: [hit("note", "work/Plan.md", "Plan", "Plan"), hit("note", "Planning.md", "Planning", "Planning")] },
    });
    await ready();
    press("o");
    await userEvent.type(await screen.findByRole("combobox"), "plan");
    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    expect(core.searched.at(-1)).toEqual({ scope: { kind: "all" }, request: { text: "plan", kind: "notes", titles: true, limit: 20, locale: "en-US" } });
    expect(options()[0]).toHaveTextContent("work/Plan.md");
    await userEvent.keyboard("{Enter}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(window.location.hash).toBe("#/notes/work/Plan.md");
  });

  it("Enter pressed before the typed text's hits arrive opens the first of them, not the list shown before", async () => {
    // Regression (the search e2e journey): with the field still "empty" (the text not settled),
    // the list showed every note and Enter opened its first row (AGENTS.md) instead of the match.
    setup({
      noteList: [note("AGENTS.md", "Working in this vault"), note("Landing page.md", "Landing page")],
      ranked: { landing: [hit("note", "Landing page.md", "Landing page", "Landing page")] },
    });
    await ready();
    press("o");
    const field = await screen.findByRole("combobox");
    await waitFor(() => {
      expect(options()[0]).toHaveTextContent("AGENTS.md");
    });
    fireEvent.change(field, { target: { value: "landing" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Landing%20page.md");
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Enter pressed while a settled text's hits are listed opens the new text's match, not the earlier first hit", async () => {
    // Regression: with "lan" settled and listed, "land" + Enter (at once, or after the pause
    // but before the search answered) opened "Land use", the first hit of "lan".
    for (const wait of [false, true]) {
      const { core, unmount } = setup({
        ranked: {
          lan: [hit("note", "Land use.md", "Land use", "Land use"), hit("note", "Landing.md", "Landing", "Landing")],
          land: [hit("note", "Landing.md", "Landing", "Landing")],
        },
      });
      await ready();
      press("o");
      const field = await screen.findByRole("combobox");
      fireEvent.change(field, { target: { value: "lan" } });
      await waitFor(() => {
        expect(options()[0]).toHaveTextContent("Land use.md");
      });
      const search = core.search.bind(core);
      let release = (): void => undefined;
      const held = new Promise<void>((resolve) => {
        release = resolve;
      });
      const spy = vi.spyOn(core, "search").mockImplementation(async (scope, request) => {
        await held;
        return search(scope, request);
      });
      fireEvent.change(field, { target: { value: "land" } });
      if (wait) {
        // The pause is over and the search for "land" is under way; the list still shows "lan".
        await waitFor(() => {
          expect(spy).toHaveBeenCalled();
        });
        expect(options()[0]).toHaveTextContent("Land use.md");
      }
      fireEvent.keyDown(field, { key: "Enter" });
      expect(screen.getByRole("dialog")).toBeInTheDocument();
      release();
      await waitFor(() => {
        expect(window.location.hash).toBe("#/notes/Landing.md");
      });
      expect(screen.queryByRole("dialog")).toBeNull();
      unmount();
      window.location.hash = "";
    }
  });

  it("an Enter that found no match is spent: a later change that brings a match opens nothing", async () => {
    const { core } = setup();
    await ready();
    press("o");
    const field = await screen.findByRole("combobox");
    fireEvent.change(field, { target: { value: "xyz" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(await screen.findByText(en["quickOpen.empty"])).toBeInTheDocument();
    const before = window.location.hash;
    // A sync or an agent adds a match; the dialog shows it and stays open.
    core.data.ranked["xyz"] = [hit("note", "xyz.md", "xyz", "xyz")];
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["xyz.md" as NotePath] });
    });
    await waitFor(() => {
      expect(options()[0]).toHaveTextContent("xyz.md");
    });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(window.location.hash).toBe(before);
  });

  it("moves the selection with the arrow keys, round the ends; Mod+Enter opens it as Enter does (one note pane)", async () => {
    setup({ noteList: [note("A.md", "A"), note("B.md", "B"), note("C.md", "C")] });
    await ready();
    press("o");
    const field = await screen.findByRole("combobox");
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(options()[2]).toHaveAttribute("aria-selected", "true");
    expect(field).toHaveAttribute("aria-activedescendant", options()[2]?.id);
    await userEvent.keyboard("{ArrowDown}");
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowUp}");
    expect(options()[2]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(window.location.hash).toBe("#/notes/C.md");
  });

  it("says when no note matches, and is in the command palette", async () => {
    setup({ noteList: [note("A.md", "A")] });
    await ready();
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), en["command.quickOpen"].slice(0, 6));
    await userEvent.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("combobox", { name: en["quickOpen.title"] })).toBeInTheDocument();
    await userEvent.type(within(dialog).getByRole("combobox"), "zzz");
    expect(await within(dialog).findByText(en["quickOpen.empty"])).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("names each note's vault when several are open, and opens it in its own vault", async () => {
    const other = { vault: SECOND.id, path: "Plan.md" as NotePath, title: "Plan" };
    setup({ vaults: [VAULT, SECOND], noteList: [other] });
    await ready();
    press("o");
    await waitFor(() => {
      expect(options()[0]).toHaveTextContent("Work · Plan.md");
    });
    await userEvent.keyboard("{Enter}");
    expect(window.location.hash).toBe("#/notes/Plan.md?vault=v-work");
  });
});

describe("R-3.6.55: the search page", () => {
  const pickCms = task("Pick a CMS", { path: "projects/Web/index.md" as NotePath, line: 5, due: "2026-12-01" as PlainDate });
  const ranked = {
    "größe café": [
      hit("note", "Reise/Größe.md", "Größe", "Die Größe vom Café in München", ["Größe", "Café"], { line: 7 }),
      taskHit(pickCms, "Ask the café about the größe", ["café", "größe"]),
    ],
  };

  async function openSearch(init: FakeInit = {}) {
    const view = setup({ ranked, ...init });
    await ready();
    press("f", { shift: true });
    const field = await waitFor(() => pageField());
    await waitFor(() => {
      expect(field).toHaveFocus();
    });
    return { ...view, field };
  }

  /** Searches, then opens "Save as view"'s dialog. */
  async function saveDialog() {
    const { core, field } = await openSearch();
    await userEvent.type(field, "größe café");
    await screen.findByRole("region", { name: en["nav.notes"] });
    await userEvent.click(screen.getByRole("button", { name: en["search.saveView"] }));
    const dialog = await screen.findByRole("dialog", { name: en["search.saveViewTitle"] });
    return { core, dialog };
  }

  it("opens with Mod+Shift+F, searches as you type and groups the hits Notes, Tasks", async () => {
    const { core, field } = await openSearch();
    expect(screen.getByRole("heading", { level: 1, name: en["search.title"] })).toBeInTheDocument();
    expect(screen.getByText(en["search.emptyTitle"])).toBeInTheDocument();
    await userEvent.type(field, "größe café");
    const notes = await screen.findByRole("region", { name: en["nav.notes"] });
    const tasks = screen.getByRole("region", { name: en["sidebar.tasks"] });
    expect(core.searched.at(-1)?.request).toEqual({ text: "größe café", kind: "all", status: "open", folder: null, project: null, limit: 50, locale: "en-US" });
    // The matched words, at the characters the core's byte spans name, after non-ASCII text.
    expect([...notes.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["Größe", "Café"]);
    expect([...tasks.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["café", "größe"]);
    // A task hit is a task row: its checkbox and chips.
    expect(within(tasks).getByRole("checkbox", { name: en["task.complete"].replace("{title}", "Pick a CMS") })).toBeInTheDocument();
    expect(tasks.querySelector(".chip--due")).not.toBeNull();
    // The field's text is in the address, so going back finds the search again.
    await waitFor(() => {
      expect(window.location.hash).toBe("#/search?q=gr%C3%B6%C3%9Fe%20caf%C3%A9");
    });
  });

  it("R-3.6.67: keeps the task hits in rank order, never nested, each subtask naming its parent", async () => {
    const trip = { path: "Trip.md" as NotePath };
    const plan = task("Plan the offsite", { ...trip, line: 3, progress: { done: 0, total: 1 } });
    const agenda = task("Draft the offsite agenda", { ...trip, line: 4, depth: 1, parent: { line: plan.line, id: plan.id, title: plan.title, status: "open" } });
    const flights = task("Book offsite flights", { path: "Travel.md" as NotePath, line: 2 });
    const hits = [agenda, flights, plan].map((row) => taskHit(row, row.title, ["offsite"]));
    const { field } = await openSearch({ ranked: { offsite: hits } });
    await userEvent.type(field, "offsite");
    const tasks = await screen.findByRole("region", { name: en["sidebar.tasks"] });
    await within(tasks).findByText("Plan the offsite");
    const rows = within(tasks).getAllByRole("treeitem");
    expect(rows.map((r) => r.querySelector(".task__title-text")?.textContent)).toEqual(["Draft the offsite agenda", "Book offsite flights", "Plan the offsite"]);
    for (const row of rows) expect(row).toHaveAttribute("aria-level", "1");
    expect(within(present(rows[0])).getByText(en["task.inParent"].replace("{title}", "Plan the offsite"))).toBeInTheDocument();
  });

  it("opens a note hit at its line and a task hit's details", async () => {
    const detail = detailOf(pickCms);
    const { field } = await openSearch({ details: { [keyOf(refOf(pickCms))]: detail } });
    await userEvent.type(field, "größe café");
    const link = await screen.findByRole("link", { name: "Größe" });
    expect(link).toHaveAttribute("href", "#/notes/Reise/Gr%C3%B6%C3%9Fe.md?line=7");
    await userEvent.click(screen.getByRole("button", { name: en["task.openDetails"].replace("{title}", "Pick a CMS") }));
    expect(await screen.findByRole("button", { name: en["detail.close"] })).toBeInTheDocument();
    await userEvent.click(link);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Reise/Gr%C3%B6%C3%9Fe.md?line=7");
    });
  });

  it("sends the kind, status and folder or project filters with the request", async () => {
    const { core, field } = await openSearch({
      projects: [{ vault: VAULT.id, key: "web", title: "Website", path: "projects/Web/index.md" as NotePath, open_tasks: 1, status: "active", folder: "projects/Web", index: "projects/Web/index.md" as NotePath }],
      folders: [folder(VAULT.id, "", [], ["Reise"]), folder(VAULT.id, "Reise", ["Größe"])],
    });
    await userEvent.type(field, "größe café");
    await screen.findByRole("region", { name: en["nav.notes"] });
    await userEvent.click(screen.getByRole("radio", { name: en["search.kind.tasks"] }));
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ kind: "tasks", status: "open" });
    });
    expect(screen.queryByRole("region", { name: en["nav.notes"] })).toBeNull();
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] }));
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ status: "done" });
    });
    const place = screen.getByRole("combobox", { name: en["search.place"] });
    await userEvent.selectOptions(place, "Website");
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ project: "web", folder: null });
    });
    await userEvent.selectOptions(place, "Reise");
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ project: null, folder: "Reise" });
    });
    // Notes only: the status toggle is for tasks, and goes.
    await userEvent.click(screen.getByRole("radio", { name: en["search.kind.notes"] }));
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ kind: "notes", status: null });
    });
    expect(screen.queryByRole("radiogroup", { name: en["tasks.status.label"] })).toBeNull();
    // One vault open: no vault filter.
    expect(screen.queryByRole("combobox", { name: en["search.vault"] })).toBeNull();
  });

  it("offers a vault filter when several vaults are open, which sets the scope", async () => {
    const { core, field } = await openSearch({ vaults: [VAULT, SECOND] });
    await userEvent.type(field, "größe café");
    await waitFor(() => {
      expect(core.searched.at(-1)?.scope).toEqual({ kind: "all" });
    });
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["search.vault"] }), "Work");
    await waitFor(() => {
      expect(core.searched.at(-1)?.scope).toEqual({ kind: "vault", vault: SECOND.id });
    });
  });

  it("says when nothing is found, with the words searched", async () => {
    const { field } = await openSearch({ rankedWords: { "zebra #work": ["zebra"], "#work": [] } });
    await userEvent.type(field, "zebra #work");
    expect(await screen.findByText("No hits for “zebra”")).toHaveAttribute("role", "status");
    await userEvent.clear(field);
    await userEvent.type(field, "#work");
    expect(await screen.findByText(en["search.noHitsFiltered"])).toBeInTheDocument();
  });

  it("says how many more hits there were than shown", async () => {
    const many = Array.from({ length: 60 }, (_, i) => hit("note", `n${String(i)}.md`, `Note ${String(i)}`, "x"));
    const { field } = await openSearch({ ranked: { x: many } });
    await userEvent.type(field, "x");
    expect(await screen.findByText("The best 50 of 60 hits")).toBeInTheDocument();
  });

  it("Save as view asks for a name, makes the view through the core and shows it", async () => {
    const { core, dialog } = await saveDialog();
    expect(dialog).toHaveTextContent("größe café");
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Café trip");
    await userEvent.click(within(dialog).getByRole("button", { name: en["notes.save"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: VAULT.id, ops: [{ kind: "create_view", name: "Café trip", query: "größe café" }] });
    });
    expect(await screen.findByText("View “Café trip” saved")).toBeInTheDocument();
    await waitFor(() => {
      expect(window.location.hash).toBe("#/views/views/Caf%C3%A9%20trip.md");
    });
    // The Views place lists it.
    act(() => {
      window.location.hash = "#/views";
    });
    expect(await screen.findByRole("link", { name: "Café trip" })).toBeInTheDocument();
  });

  it("Save as view says why the core refused: a query that doesn't parse, a name in use", async () => {
    const { core, dialog } = await saveDialog();
    const name = within(dialog).getByRole("textbox", { name: en["notes.name"] });
    await userEvent.type(name, "Trip");
    core.failNext("applyOps", new CoreError("invalid", "the query does not parse", "query"));
    await userEvent.click(within(dialog).getByRole("button", { name: en["notes.save"] }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["search.viewInvalid"]);
    core.failNext("applyOps", new CoreError("conflict", "exists"));
    await userEvent.click(within(dialog).getByRole("button", { name: en["notes.save"] }));
    await waitFor(() => {
      expect(within(dialog).getByRole("alert")).toHaveTextContent(en["search.viewExists"]);
    });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("opens from the sidebar's field with what was typed, and from the command palette", async () => {
    const { core } = setup({ ranked });
    await ready();
    const sidebarField = present(document.querySelector<HTMLInputElement>(".sidebar__search-field"));
    expect(sidebarField).toHaveAccessibleName(en["search.field"]);
    expect(sidebarField).toHaveAttribute("aria-keyshortcuts", "Control+Shift+F");
    await userEvent.type(sidebarField, "größe café{Enter}");
    await waitFor(() => {
      expect(pageField()).toHaveValue("größe café");
    });
    expect(sidebarField).toHaveValue("");
    await waitFor(() => {
      expect(core.searched.at(-1)?.request.text).toBe("größe café");
    });
    act(() => {
      window.location.hash = "#/today";
    });
    await screen.findByRole("heading", { level: 1, name: en["nav.today"] });
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), en["search.title"]);
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByRole("heading", { level: 1, name: en["search.title"] })).toBeInTheDocument();
  });

  describe("the field and the address (06 \"Search page\": going back finds the search again)", () => {
    const sidebarField = () => present(document.querySelector<HTMLInputElement>(".sidebar__search-field"));
    const ADDRESS = "#/search?q=gr%C3%B6%C3%9Fe%20caf%C3%A9";

    it("starts from the address: the field holds its words and they are searched", async () => {
      window.location.hash = ADDRESS;
      const { core } = setup({ ranked });
      await ready();
      await waitFor(() => {
        expect(pageField()).toHaveValue("größe café");
      });
      await screen.findByRole("link", { name: "Größe" });
      expect(core.searched.at(-1)?.request.text).toBe("größe café");
    });

    it("going back from a hit finds the search again", async () => {
      const { field } = await openSearch();
      await userEvent.type(field, "größe café");
      await waitFor(() => {
        expect(window.location.hash).toBe(ADDRESS);
      });
      await userEvent.click(await screen.findByRole("link", { name: "Größe" }));
      await waitFor(() => {
        expect(window.location.hash).toMatch(/^#\/notes\//);
      });
      act(() => {
        window.history.back();
      });
      await waitFor(() => {
        expect(pageField()).toHaveValue("größe café");
      });
      expect(window.location.hash).toBe(ADDRESS);
    });

    it("takes the sidebar field's words while the page is open, also words it showed before", async () => {
      const view = setup({ ranked });
      await ready();
      await userEvent.type(sidebarField(), "größe café{Enter}");
      await waitFor(() => {
        expect(pageField()).toHaveValue("größe café");
      });
      await userEvent.clear(pageField());
      await userEvent.type(pageField(), "other");
      await waitFor(() => {
        expect(window.location.hash).toBe("#/search?q=other");
      });
      await userEvent.type(sidebarField(), "größe café{Enter}");
      await waitFor(() => {
        expect(pageField()).toHaveValue("größe café");
      });
      await waitFor(() => {
        expect(view.core.searched.at(-1)?.request.text).toBe("größe café");
      });
      expect(window.location.hash).toBe(ADDRESS);
    });

    it("follows the address the sidebar's empty field opens", async () => {
      const { field } = await openSearch();
      await userEvent.type(field, "abc");
      await waitFor(() => {
        expect(window.location.hash).toBe("#/search?q=abc");
      });
      await userEvent.type(sidebarField(), "{Enter}");
      await waitFor(() => {
        expect(window.location.hash).toBe("#/search");
      });
      await waitFor(() => {
        expect(pageField()).toHaveValue("");
      });
    });

    it("keeps what is typed while the app re-renders: a space at the end stays", async () => {
      const { field } = await openSearch();
      await userEvent.type(field, "größe café ");
      await waitFor(() => {
        expect(window.location.hash).toBe(ADDRESS);
      });
      // A task hit's checkbox makes a change, which reloads the app's lists.
      await userEvent.click(await screen.findByRole("checkbox", { name: en["task.complete"].replace("{title}", "Pick a CMS") }));
      await waitFor(() => {
        expect(screen.getByRole("checkbox", { name: en["task.complete"].replace("{title}", "Pick a CMS") })).toBeInTheDocument();
      });
      expect(pageField()).toHaveValue("größe café ");
    });
  });
});
