// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, onTestFinished, vi } from "vitest";
import { CoreError } from "../../core/errors";
import { OffsetMap } from "../../core/spans";
import type { NotePath, PlainDate, RankedHit, TaskRow, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createFakeCore, detailOf, keyOf, refOf, task, VAULT, type FakeInit, vaultSummary } from "../../test/fakeCore";
import { folder } from "../../test/fakeFolders";
import { present, ready, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { RECENT_LIMIT, rememberNote } from "../notes/recent";
import { publishContextCommands } from "../contextCommands";
import { NOTE_LIMIT, TASK_LIMIT } from "./SearchOrCommand";
import { SEARCH_FIELD_ID } from "./SearchPage";

const note = (path: string, title: string) => ({ vault: VAULT.id, path: path as NotePath, title });

/** A hit as the core gives it: `marked` are the words of `snippet` it highlights (as UTF-8 bytes). */
function hit(kind: "note" | "task", path: string, title: string, snippet: string, marked: readonly string[] = [], extra: Partial<RankedHit> = {}): RankedHit {
  const map = new OffsetMap(snippet);
  const highlights = marked.map((word) => {
    const at = snippet.indexOf(word);
    return { start: map.toByte(at), end: map.toByte(at + word.length) };
  });
  return { kind, vault: VAULT.id, path: path as NotePath, line: 1, title, snippet, highlights, score: 1, task: null, page: null, more_pages: [], ...extra };
}

function taskHit(row: TaskRow, snippet: string, marked: readonly string[]): RankedHit {
  return hit("task", row.path, row.title, snippet, marked, { line: row.line, task: row });
}

const SECOND: VaultSummary = vaultSummary("v-work", "Work");

function setup(init: FakeInit = {}) {
  return renderApp({ core: createFakeCore({ vaults: [VAULT], ...init }) });
}

const press = (key: string, extra: { shift?: boolean } = {}) => {
  fireEvent.keyDown(window, { key, code: `Key${key.toUpperCase()}`, ctrlKey: true, shiftKey: extra.shift ?? false });
};

const options = () => screen.getAllByRole("option");

/** Opens the search page from the one field's last row, "Search everywhere" (R-3.6.54). */
async function searchEverywhere(text: string) {
  press("k");
  const field = await screen.findByRole("combobox", { name: en["palette.title"] });
  if (text !== "") await userEvent.type(field, text);
  await userEvent.click(await waitFor(() => screen.getByRole("option", { name: text === "" ? en["palette.searchPage"] : en["palette.searchEverywhere"].replace("{text}", text) })));
}

/** The search page's own field (the sidebar has one of the same name). */
const pageField = () => {
  const field = present(document.getElementById(SEARCH_FIELD_ID));
  expect(field).toHaveAccessibleName(en["search.field"]);
  return field;
};

/** The rows of one labelled group of the one field's list. */
const group = (name: string) => within(screen.getByRole("group", { name })).getAllByRole("option");
/** The note and task rows, by title. */
const hitTitles = () => options().flatMap((o) => o.querySelector(".palette__hit-title")?.textContent ?? []);
const searchRow = (text: string) => screen.getByRole("option", { name: text === "" ? en["palette.searchPage"] : en["palette.searchEverywhere"].replace("{text}", text) });

describe("R-3.6.54: the one field, “Search or type a command” (docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md)", () => {
  it("opens with Mod+O as with Mod+K; with the field empty the recent notes come first, then the others, then the commands", async () => {
    rememberNote(VAULT.id, "Ideas.md");
    setup({ noteList: [note("Alpha.md", "Alpha"), note("Beta.md", "Beta"), note("Ideas.md", "Ideas")] });
    await ready();
    press("o");
    const dialog = await screen.findByRole("dialog", { name: en["palette.title"] });
    expect(within(dialog).getByRole("combobox", { name: en["palette.title"] })).toHaveFocus();
    expect(within(dialog).getByRole("combobox")).toHaveAttribute("placeholder", en["palette.placeholder"]);
    await waitFor(() => {
      expect(hitTitles()).toEqual(["Ideas", "Alpha", "Beta"]);
    });
    expect(within(dialog).getByRole("group", { name: en["notes.recent"] })).toHaveTextContent("Ideas");
    expect(group(en["nav.notes"]).map((o) => o.querySelector(".palette__hit-title")?.textContent)).toEqual(["Alpha", "Beta"]);
    // Then the commands, and last "Search everywhere".
    expect(group(en["palette.group.navigate"])[0]).toHaveTextContent(en["nav.inbox"]);
    expect(options().at(-1)).toBe(searchRow(""));
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    // One combobox over one listbox, its rows in labelled groups (screen readers).
    expect(within(dialog).getAllByRole("combobox")).toHaveLength(1);
    expect(within(dialog).getByRole("listbox", { name: en["palette.title"] })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    press("k");
    await waitFor(() => {
      expect(hitTitles()).toEqual(["Ideas", "Alpha", "Beta"]);
    });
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
      expect(hitTitles()).toHaveLength(NOTE_LIMIT);
    });
    // The recent note far beyond the first rows comes first; a gone one is left out.
    expect(hitTitles().slice(0, 3)).toEqual(["Note 59", "Note 0", "Note 1"]);
    expect(listNotes).toHaveBeenCalled();
    for (const [, limit] of listNotes.mock.calls) expect(limit).toBe(NOTE_LIMIT + RECENT_LIMIT);
    expect(readNote.mock.calls.map(([, path]) => path).sort()).toEqual(["gone.md", "n59.md"]);
  });

  it("lists notes by title and path, then open tasks, through ranked search as you type, then the commands; Enter opens the selected note", async () => {
    const plan = task("Plan the launch", { path: "work/Launch.md" as NotePath, line: 4 });
    const { core } = setup({
      noteList: [note("Alpha.md", "Alpha")],
      ranked: { plan: [hit("note", "work/Plan.md", "Plan", "Plan"), hit("note", "Planning.md", "Planning", "Planning"), taskHit(plan, "Plan the launch", ["Plan"])] },
    });
    await ready();
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), "plan");
    await waitFor(() => {
      expect(hitTitles()).toEqual(["Plan", "Planning", "Plan the launch"]);
    });
    const requests = core.searched.filter((s) => s.request.text === "plan").map((s) => s.request);
    expect(requests).toContainEqual({ text: "plan", kind: "notes", titles: true, limit: NOTE_LIMIT, locale: "en-US" });
    expect(requests).toContainEqual({ text: "plan", kind: "tasks", status: "open", limit: TASK_LIMIT, locale: "en-US" });
    expect(group(en["nav.notes"])[0]).toHaveTextContent("work/Plan.md");
    expect(group(en["sidebar.tasks"])[0]).toHaveTextContent("work/Launch.md");
    // The rows in order: notes, tasks, then no command has "plan", and "Search everywhere" last.
    expect(options()).toHaveLength(4);
    expect(options()[3]).toBe(searchRow("plan"));
    await userEvent.keyboard("{Enter}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(window.location.hash).toBe("#/notes/work/Plan.md");
  });

  it("a task opens in its note at its line", async () => {
    const plan = task("Plan the launch", { path: "work/Launch.md" as NotePath, line: 4 });
    setup({ ranked: { launch: [taskHit(plan, "Plan the launch", ["launch"])] } });
    await ready();
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), "launch");
    await waitFor(() => {
      expect(hitTitles()).toEqual(["Plan the launch"]);
    });
    await userEvent.keyboard("{Enter}");
    expect(window.location.hash).toBe("#/notes/work/Launch.md?line=4");
  });

  it("a leading > lists the commands only: nothing is searched and there is no search row", async () => {
    const { core } = setup({ noteList: [note("Upcoming ideas.md", "Upcoming ideas")], ranked: { upcom: [hit("note", "Upcoming ideas.md", "Upcoming ideas", "Upcoming ideas")] } });
    await ready();
    press("k");
    const field = await screen.findByRole("combobox");
    await userEvent.type(field, ">upcom");
    expect(options().map((o) => o.textContent)).toEqual([en["nav.upcoming"]]);
    // Spaces around the > are fine.
    await userEvent.clear(field);
    await userEvent.type(field, " >  upcom");
    expect(options().map((o) => o.textContent)).toEqual([en["nav.upcoming"]]);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 200));
    });
    expect(core.searched).toEqual([]);
    expect(options().map((o) => o.textContent)).toEqual([en["nav.upcoming"]]);
    // Without it, the note that matches comes first.
    await userEvent.clear(field);
    await userEvent.type(field, "upcom");
    await waitFor(() => {
      expect(hitTitles()).toEqual(["Upcoming ideas"]);
    });
    expect(options()[1]).toHaveTextContent(en["nav.upcoming"]);
  });

  it("the last row, “Search everywhere”, opens the search page with the text, or empty", async () => {
    const { core } = setup();
    await ready();
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), "größe café");
    await userEvent.click(await waitFor(() => searchRow("größe café")));
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => {
      expect(pageField()).toHaveValue("größe café");
    });
    await waitFor(() => {
      expect(core.searched.at(-1)?.request).toMatchObject({ text: "größe café", kind: "all" });
    });
    act(() => {
      window.location.hash = "#/today";
    });
    await screen.findByRole("heading", { level: 1, name: en["nav.today"] });
    press("k");
    await userEvent.click(searchRow(""));
    expect(await screen.findByRole("heading", { level: 1, name: en["search.title"] })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/search");
  });

  it("Enter on a text nothing matches opens the search page with it", async () => {
    setup();
    await ready();
    press("k");
    const field = await screen.findByRole("combobox");
    await userEvent.type(field, "xyz");
    await screen.findByText(en["palette.nothing"]);
    expect(options()).toEqual([searchRow("xyz")]);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(pageField()).toHaveValue("xyz");
    });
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

  it("an Enter is spent once it has run: a later change opens nothing more", async () => {
    // Regression (an Enter that found no match stayed armed): the pending Enter runs once, when
    // the text's answer is in, and a sync that brings new hits afterwards changes nothing.
    const { core } = setup();
    await ready();
    press("k");
    const field = await screen.findByRole("combobox");
    fireEvent.change(field, { target: { value: ">zzz" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(await screen.findByText(en["palette.empty"])).toBeInTheDocument();
    const before = window.location.hash;
    core.data.ranked["zzz"] = [hit("note", "zzz.md", "zzz", "zzz")];
    fireEvent.change(field, { target: { value: "zzz" } });
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["zzz.md" as NotePath] });
    });
    await waitFor(() => {
      expect(options()[0]).toHaveTextContent("zzz.md");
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
      expect(hitTitles()).toHaveLength(3);
    });
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(options()[2]).toHaveAttribute("aria-selected", "true");
    expect(field).toHaveAttribute("aria-activedescendant", options()[2]?.id);
    await userEvent.keyboard("{ArrowUp}{ArrowUp}{ArrowUp}");
    expect(options().at(-1)).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowDown}");
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(window.location.hash).toBe("#/notes/C.md");
  });

  it("R-3.6.136: a Mod+Enter refused on an unavailable command leaves a later click opening in the shown tab", async () => {
    setup({ noteList: [note("A.md", "A")] });
    await ready();
    const tabs = () => screen.queryAllByRole("tab").length;
    const before = tabs();
    const run = vi.fn();
    act(() => {
      publishContextCommands("test", [{ id: "make-into-tasks", group: "actions", label: en["listTasks.command"], disabled: en["listTasks.noList"], run }]);
    });
    onTestFinished(() => {
      act(() => {
        publishContextCommands("test", null);
      });
    });
    press("k");
    const field = await screen.findByRole("combobox", { name: en["palette.title"] });
    await userEvent.type(field, "into tasks");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(run).not.toHaveBeenCalled();
    await userEvent.clear(field);
    await waitFor(() => {
      expect(hitTitles()).toEqual(["A"]);
    });
    await userEvent.click(present(options().find((o) => o.querySelector(".palette__hit-title")?.textContent === "A")));
    expect(window.location.hash).toBe("#/notes/A.md");
    // Opened in the shown tab, not in a new one beside it.
    expect(tabs()).toBe(before);
  });

  it("says when nothing matches, and closes on Escape", async () => {
    setup({ noteList: [note("A.md", "A")] });
    await ready();
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), "zzz");
    const dialog = screen.getByRole("dialog");
    expect(await within(dialog).findByText(en["palette.nothing"])).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("with no vault open lists the commands only, without a search row", async () => {
    const { core } = renderApp({ core: createFakeCore() });
    expect(await screen.findByText(en["vault.none.title"])).toBeInTheDocument();
    press("k");
    const field = await screen.findByRole("combobox", { name: en["palette.title"] });
    expect(field).toHaveAttribute("placeholder", en["palette.commandsPlaceholder"]);
    await userEvent.type(field, "zzz");
    expect(screen.getByText(en["palette.empty"])).toBeInTheDocument();
    expect(screen.queryAllByRole("option")).toEqual([]);
    expect(core.searched).toEqual([]);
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

  it("R-3.6.154: while a search runs, the keys typed wait for it, after the page's first answer too", async () => {
    const { core, field } = await openSearch();
    // A first search has answered: a later one runs while that answer still shows.
    fireEvent.change(field, { target: { value: "g" } });
    await waitFor(() => {
      expect(core.searched.at(-1)?.request.text).toBe("g");
    });
    await settle();
    const search = core.search.bind(core);
    const releases: (() => void)[] = [];
    const spy = vi.spyOn(core, "search").mockImplementation(async (scope, request) => {
      await new Promise<void>((resolve) => releases.push(resolve));
      return search(scope, request);
    });
    fireEvent.change(field, { target: { value: "gr" } });
    await waitFor(() => {
      expect(spy).toHaveBeenCalledTimes(1);
    });
    fireEvent.change(field, { target: { value: "grö" } });
    fireEvent.change(field, { target: { value: "größ" } });
    await settle();
    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy.mock.calls[0]?.[1].text).toBe("gr");
    releases[0]?.();
    await waitFor(() => {
      expect(spy).toHaveBeenCalledTimes(2);
    });
    expect(spy.mock.calls[1]?.[1].text).toBe("größ");
    releases[1]?.();
    await settle();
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

  it("opens from the one field's last row with what was typed, and from the Search command with its shortcut", async () => {
    const { core } = setup({ ranked });
    await ready();
    // No search field of its own in the sidebar any more: the one field opens the page.
    expect(document.querySelector(".sidebar__search-field")).toBeNull();
    await searchEverywhere("größe café");
    await waitFor(() => {
      expect(pageField()).toHaveValue("größe café");
    });
    await waitFor(() => {
      expect(core.searched.at(-1)?.request.text).toBe("größe café");
    });
    act(() => {
      window.location.hash = "#/today";
    });
    await screen.findByRole("heading", { level: 1, name: en["nav.today"] });
    press("k");
    await userEvent.type(await screen.findByRole("combobox"), `>${en["search.title"]}`);
    expect(screen.getByRole("option", { name: en["search.title"] })).toHaveTextContent("Ctrl+Shift+F");
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByRole("heading", { level: 1, name: en["search.title"] })).toBeInTheDocument();
  });

  describe("the field and the address (06 \"Search page\": going back finds the search again)", () => {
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

    it("takes the one field's words while the page is open, also words it showed before", async () => {
      const view = setup({ ranked });
      await ready();
      await searchEverywhere("größe café");
      await waitFor(() => {
        expect(pageField()).toHaveValue("größe café");
      });
      await userEvent.clear(pageField());
      await userEvent.type(pageField(), "other");
      await waitFor(() => {
        expect(window.location.hash).toBe("#/search?q=other");
      });
      await searchEverywhere("größe café");
      await waitFor(() => {
        expect(pageField()).toHaveValue("größe café");
      });
      await waitFor(() => {
        expect(view.core.searched.at(-1)?.request.text).toBe("größe café");
      });
      expect(window.location.hash).toBe(ADDRESS);
    });

    it("follows the address the one field's empty search row opens", async () => {
      const { field } = await openSearch();
      await userEvent.type(field, "abc");
      await waitFor(() => {
        expect(window.location.hash).toBe("#/search?q=abc");
      });
      await searchEverywhere("");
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
      // The row shows the tick at once (R-3.6.154, assumed 2026-12-04, not confirmed).
      await waitFor(() => {
        expect(screen.getByRole("checkbox", { name: en["task.reopen"].replace("{title}", "Pick a CMS") })).toBeInTheDocument();
      });
      expect(pageField()).toHaveValue("größe café ");
    });
  });
});
