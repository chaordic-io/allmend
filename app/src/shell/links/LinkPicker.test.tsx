// SPDX-License-Identifier: AGPL-3.0-or-later
// "Link to…" in a note's text (R-3.6.98; docs/proposals/friendlier-linking.md §3.4): Mod+K and the
// toolbar's Link button open the picker at the selection; what is picked goes in as the core
// writes it. The fake core answers `parseNote` with the real core's parse.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, RankedHit, TaskId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { formatHash } from "../../routing/routes";
import { coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { openedEditor } from "../../test/editor";
import { okResult, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { renderApp } from "../../test/render";
import { pickerPlace } from "./LinkPicker";

const DRAFT = "projects/Website relaunch/Draft.md" as NotePath;
const fill = (key: keyof typeof en, name: string, value: string) => en[key].replace(`{${name}}`, value);

/** A note hit as the one field's ranked search gives it. */
const noteHit = (path: string, title: string): RankedHit => ({ kind: "note", vault: VAULT.id, path: path as NotePath, line: 1, title, snippet: title, highlights: [], score: 1, task: null, page: null, more_pages: [] });

async function openDraft(text: string, prepare: (core: FakeCore) => void = () => undefined) {
  const core = createDemoCore({ conflicts: false });
  core.data.notes[DRAFT] = { text, parsed: coreParse(DRAFT, text), hash: "h-draft" };
  prepare(core);
  window.location.hash = formatHash({ section: "notes", path: DRAFT });
  renderApp({ core });
  const { editor } = await openedEditor();
  return { core, editor };
}

function selectIn(editor: EditorView, from: number, to = from) {
  act(() => {
    editor.dispatch({ selection: EditorSelection.range(from, to) });
  });
}

function pressModK(editor: EditorView) {
  act(() => {
    fireEvent(editor.contentDOM, new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true, cancelable: true }));
  });
}

const picker = () => screen.findByRole("dialog", { name: en["link.picker.title"] });
const field = (dialog: HTMLElement) => within(dialog).getByRole("combobox", { name: en["link.picker.title"] });

/** Opens the picker in a note and types "Hero copy", until its "Create note" row is offered. */
async function offeringCreate() {
  const { editor, core } = await openDraft("x\n");
  selectIn(editor, 1);
  pressModK(editor);
  const dialog = await picker();
  await userEvent.type(field(dialog), "Hero copy");
  await within(dialog).findByRole("option", { name: fill("link.picker.create", "title", "Hero copy") });
  return { editor, core, dialog };
}

describe("R-3.6.98: “Link to…” in a note's text", () => {
  it("opens on Mod+K at the selection, and the picked note goes in with the selected text as its text", async () => {
    const { editor } = await openDraft("Read the plan today\n", (core) => {
      core.data.ranked["the plan"] = [noteHit("Landing page.md", "Landing page")];
    });
    selectIn(editor, 5, 13);
    pressModK(editor);
    const dialog = await picker();
    // Mod+K in the text is the link key, not the one field (R-3.6.50).
    expect(screen.queryByRole("dialog", { name: en["palette.title"] })).toBeNull();
    const combo = field(dialog);
    expect(combo).toHaveFocus();
    // The selection is searched first.
    expect(combo).toHaveValue("the plan");
    const option = await within(dialog).findByRole("option", { name: /Landing page/ });
    expect(combo).toHaveAttribute("aria-activedescendant", option.id);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("Read [[Landing page|the plan]] today\n");
    });
    expect(screen.queryByRole("dialog", { name: en["link.picker.title"] })).toBeNull();
    expect(editor.hasFocus).toBe(true);
    expect(editor.state.selection.main.head).toBe("Read [[Landing page|the plan]]".length);
  });

  it("lists notes, projects and tasks in labelled groups, moved through with the arrow keys", async () => {
    const plan = task("Plan the launch", { id: "t-plan" as TaskId });
    const done = task("Plan the offsite", { status: "done", id: "t-off" as TaskId });
    const { editor } = await openDraft("x\n", (core) => {
      core.data.ranked["web"] = [noteHit("Web notes.md", "Web notes"), { ...noteHit(plan.path, plan.title), kind: "task", line: plan.line, task: plan }, { ...noteHit(done.path, done.title), kind: "task", line: done.line, task: done }];
    });
    selectIn(editor, 1);
    pressModK(editor);
    const dialog = await picker();
    await userEvent.type(field(dialog), "web");
    // Once the typed text's rows are in: its "Create note" is the last row.
    await within(dialog).findByRole("option", { name: fill("link.picker.create", "title", "web") });
    const notes = within(dialog).getByRole("group", { name: en["nav.notes"] });
    expect(within(notes).getAllByRole("option").map((o) => o.textContent)).toEqual(["Web notesWeb notes.md"]);
    expect(within(within(dialog).getByRole("group", { name: en["nav.projects"] })).getByRole("option")).toHaveTextContent("Website relaunch");
    const tasks = within(within(dialog).getByRole("group", { name: en["sidebar.tasks"] })).getAllByRole("option");
    // Open first, then done; a done task says so.
    expect(tasks[0]).toHaveTextContent("Plan the launch");
    expect(tasks[1]).toHaveTextContent(`Plan the offsite, ${en["link.chip.done"]}`);
    const options = within(dialog).getAllByRole("option");
    expect(options.at(-1)).toHaveTextContent(fill("link.picker.create", "title", "web"));
    const combo = field(dialog);
    expect(combo).toHaveAttribute("aria-activedescendant", options[0]?.id);
    await userEvent.keyboard("{ArrowDown}");
    expect(combo).toHaveAttribute("aria-activedescendant", options[1]?.id);
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(combo).toHaveAttribute("aria-activedescendant", options.at(-1)?.id);
  });

  // Tab too (regression, review: it moved focus out of the picker to nowhere useful).
  it.each(["{Escape}", "{Tab}"])("closes on Escape, the cursor and the selection back in the text as they were (%s)", async (key) => {
    const { editor } = await openDraft("Read the plan today\n");
    selectIn(editor, 5, 13);
    pressModK(editor);
    await picker();
    await userEvent.keyboard(key);
    expect(screen.queryByRole("dialog", { name: en["link.picker.title"] })).toBeNull();
    expect(editor.hasFocus).toBe(true);
    expect(editor.state.selection.main).toMatchObject({ from: 5, to: 13 });
    expect(editor.state.doc.toString()).toBe("Read the plan today\n");
  });

  it("opens from the toolbar's Link button too; a picked task without an id gets one", async () => {
    const pay = task("Pay the rent", { path: "Inbox.md" as NotePath, line: 3, id: null });
    const { editor, core } = await openDraft("x\n", (core) => {
      core.data.ranked["pay"] = [{ ...noteHit(pay.path, pay.title), kind: "task", line: 3, task: pay }];
      core.result = () => okResult({ task: { vault: VAULT.id, path: pay.path, line: 3, id: "t-pay1" as TaskId } });
    });
    selectIn(editor, 1);
    await userEvent.click(screen.getByRole("button", { name: en["format.link"] }));
    const dialog = await picker();
    await userEvent.type(field(dialog), "pay");
    await userEvent.click(await within(dialog).findByRole("option", { name: /Pay the rent/ }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("x[[@t-pay1]]\n");
    });
    expect(core.applied.some((a) => a.ops[0]?.kind === "ensure_id")).toBe(true);
  });

  it("“Create note” makes the note in the folder of the note being edited and links it", async () => {
    const { editor, core } = await offeringCreate();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("x[[Hero copy]]\n");
    });
    expect(core.applied.flatMap((a) => a.ops)).toContainEqual({ kind: "create_note", folder: "projects/Website relaunch", name: "Hero copy" });
  });

  it("links a typed web address, the selected text as its text", async () => {
    const { editor } = await openDraft("See docs\n");
    selectIn(editor, 4, 8);
    pressModK(editor);
    const dialog = await picker();
    await userEvent.clear(field(dialog));
    await userEvent.type(field(dialog), "https://example.com/docs");
    await within(dialog).findByRole("option", { name: fill("link.picker.web", "address", "https://example.com/docs") });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("See [docs](https://example.com/docs)\n");
    });
  });

  it("says why a selection with a bracket can't be a link's text, and inserts nothing", async () => {
    const { editor, core } = await openDraft("a [b c\n", (core) => {
      core.data.ranked["[b"] = [noteHit("Landing page.md", "Landing page")];
    });
    selectIn(editor, 2, 4);
    pressModK(editor);
    const dialog = await picker();
    expect(await within(dialog).findByText(en["link.picker.badText"])).toBeInTheDocument();
    expect(field(dialog)).toHaveAccessibleDescription(en["link.picker.badText"]);
    await userEvent.click(await within(dialog).findByRole("option", { name: /Landing page/ }));
    await userEvent.keyboard("{Enter}");
    expect(editor.state.doc.toString()).toBe("a [b c\n");
    expect(core.applied.filter((a) => a.ops[0]?.kind !== "write_note")).toEqual([]);
  });

  it("in a table's cell writes the link without text, and says so", async () => {
    const text = "| Name | Link |\n| --- | --- |\n| Ana | see |\n";
    const { editor } = await openDraft(text, (core) => {
      core.data.ranked["see"] = [noteHit("Landing page.md", "Landing page")];
    });
    selectIn(editor, 38, 41);
    pressModK(editor);
    const dialog = await picker();
    expect(within(dialog).getByText(en["link.picker.tableCell"])).toBeInTheDocument();
    await within(dialog).findByRole("option", { name: /Landing page/ });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("| Name | Link |\n| --- | --- |\n| Ana | [[Landing page]] |\n");
    });
  });
});

describe("R-3.6.98: the picker's keys, presses and failures", () => {
  it("Enter pressed before the typed text's rows come picks the first of them once they do", async () => {
    const { editor } = await openDraft("x\n", (core) => {
      core.data.ranked["landing"] = [noteHit("Landing page.md", "Landing page")];
    });
    selectIn(editor, 1);
    pressModK(editor);
    const dialog = await picker();
    await userEvent.type(field(dialog), "landing{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("x[[Landing page]]\n");
    });
  });

  it("says why the link couldn't be made, inserts nothing and stays open", async () => {
    const { editor, core, dialog } = await offeringCreate();
    core.failNext("applyOps", new CoreError("conflict"));
    await userEvent.keyboard("{Enter}");
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    expect(editor.state.doc.toString()).toBe("x\n");
    expect(screen.getByRole("dialog", { name: en["link.picker.title"] })).toBe(dialog);
    expect(field(dialog)).toHaveFocus();
  });

  it("a press inside it, off its rows, leaves it open; a click outside closes it, focus staying where it went", async () => {
    // Regression (review): a press on its note closed it with the typed text.
    const text = "| Name | Link |\n| --- | --- |\n| Ana | see |\n";
    const { editor } = await openDraft(text);
    selectIn(editor, 38, 41);
    pressModK(editor);
    const dialog = await picker();
    await userEvent.click(within(dialog).getByText(en["link.picker.tableCell"]));
    expect(screen.getByRole("dialog", { name: en["link.picker.title"] })).toBe(dialog);
    expect(field(dialog)).toHaveFocus();
    await userEvent.click(document.body);
    expect(screen.queryByRole("dialog", { name: en["link.picker.title"] })).toBeNull();
    expect(editor.hasFocus).toBe(false);
    expect(editor.state.doc.toString()).toBe(text);
  });
});

describe("R-3.6.98: on a link, “Change link…” and “Remove link”", () => {
  it("places the two-item menu by its own height: below a link with room for it, where the whole picker would flip above", () => {
    // Regression: the menu used the picker's 440px and opened above a link in a window's lower half.
    const anchor = { left: 100, top: 480, bottom: 500 };
    const viewport = { width: 1000, height: 800 };
    expect(pickerPlace("menu", anchor, viewport)).toEqual({ left: 100, top: 504 });
    expect(pickerPlace("pick", anchor, viewport)).toEqual({ left: 100, bottom: 324 });
  });

  it("opens the menu below a link in the window's lower half, and the picker from it above", async () => {
    // Regression: LinkPicker placed the menu with the picker's 440px, flipping it above the link.
    const { editor } = await openDraft("See [[Plan|the plan]] now\n");
    const height = window.innerHeight;
    const anchor = { left: 100, right: 100, top: height - 300, bottom: height - 280 };
    vi.spyOn(editor, "coordsAtPos").mockReturnValue(anchor);
    selectIn(editor, 8);
    pressModK(editor);
    const menu = await screen.findByRole("menu", { name: en["format.link"] });
    expect(menu.classList).toContain("link-picker__menu");
    expect(menu.style.top).toBe(`${String(anchor.bottom + 4)}px`);
    expect(menu.style.bottom).toBe("");
    await userEvent.click(within(menu).getByRole("menuitem", { name: en["link.picker.change"] }));
    const dialog = await picker();
    const placed = dialog.closest<HTMLElement>("[style]") ?? dialog;
    expect(placed.style.bottom).toBe(`${String(height - anchor.top + 4)}px`);
    expect(placed.style.top).toBe("");
  });

  it("removes the link and keeps its text", async () => {
    const { editor } = await openDraft("See [[Plan|the plan]] now\n");
    selectIn(editor, 8);
    pressModK(editor);
    const menu = await screen.findByRole("menu", { name: en["format.link"] });
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent)).toEqual([en["link.picker.change"], en["link.picker.remove"]]);
    await userEvent.click(within(menu).getByRole("menuitem", { name: en["link.picker.remove"] }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("See the plan now\n");
    });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("changes where it points, keeping its text", async () => {
    const { editor } = await openDraft("See [[Plan|the plan]] now\n", (core) => {
      core.data.ranked["the plan"] = [noteHit("Landing page.md", "Landing page")];
    });
    selectIn(editor, 8);
    await userEvent.click(screen.getByRole("button", { name: en["format.link"] }));
    const menu = await screen.findByRole("menu", { name: en["format.link"] });
    await userEvent.click(within(menu).getByRole("menuitem", { name: en["link.picker.change"] }));
    const dialog = await picker();
    await within(dialog).findByRole("option", { name: /Landing page/ });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("See [[Landing page|the plan]] now\n");
    });
  });

  it("closes on Escape, changing nothing", async () => {
    const { editor } = await openDraft("See [[Plan|the plan]] now\n");
    selectIn(editor, 8);
    pressModK(editor);
    await screen.findByRole("menu", { name: en["format.link"] });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("menu")).toBeNull();
    });
    expect(editor.hasFocus).toBe(true);
    expect(editor.state.doc.toString()).toBe("See [[Plan|the plan]] now\n");
  });
});
