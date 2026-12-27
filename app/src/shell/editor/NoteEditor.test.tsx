// SPDX-License-Identifier: AGPL-3.0-or-later
import { cssRule } from "../../test/css";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { acceptCompletion, moveCompletionSelection, startCompletion } from "@codemirror/autocomplete";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, TaskId, VaultId } from "../../core/types";
import { App } from "../../App";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, demoConflict, PROJECT_PATH, websiteNote, withAgents } from "../../test/demoData";
import { detailOf, keyOf, noteEmbed, okResult, refOf, task, VAULT, vaultSummary } from "../../test/fakeCore";
import { coreParse } from "../../test/coreParse";
import { acceptPick, menuLabels, typeAtEnd } from "../../test/editor";
import { NoteBuilder } from "../../test/noteBuilder";
import { createFakePlatform, present, renderApp, type FakePlatform } from "../../test/render";
import { settle } from "../../test/settle";
import { ERROR_MESSAGES } from "../errors";
import { freshModel } from "./editorFormat";
import { linkContext } from "../linkContext";
import { contextCommands } from "../contextCommands";
import { LINK_DRAG } from "../links/copyLink";
import { PROJECT_ASK_REST_MS, SAVE_DELAY_MS } from "./NoteEditor";

// The demo project is a folder whose note is its index.md (R-3.1.36,
// docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
const NOTE_HASH = "#/notes/projects/Website%20relaunch/index.md";

/** Adds `[[Nowhere]]`, a link the core can't resolve, to the open note and finds it. */
async function missingLink(editor: EditorView, root: ShadowRoot): Promise<HTMLElement> {
  act(() => {
    editor.dispatch({ changes: { from: editor.state.doc.length, insert: "\nSee [[Nowhere]].\n" }, selection: EditorSelection.cursor(0) });
  });
  return waitFor(() => {
    const found = [...root.querySelectorAll<HTMLElement>(".cm-link")].find((l) => l.dataset["target"] === "Nowhere");
    if (found === undefined) throw new Error("no link");
    return found;
  });
}

/**
 * Makes "[[Landing page]]" in the project note resolve to the second of two tasks in a daily note
 * the core can read; returns that task's line.
 */
function linkToDailyTask(core: ReturnType<typeof createDemoCore>): number {
  const daily = new NoteBuilder("daily/2026-11-25.md", "2026-11-25")
    .heading(1, "2026-11-25")
    .blank()
    .task({ title: ["Call the printer"] })
    .task({ title: ["Send the invoice"] })
    .build();
  core.data.notes["daily/2026-11-25.md"] = { ...daily, hash: "h-daily" };
  core.data.links[`v-personal|${PROJECT_PATH}|Landing page`] = { task: ["daily/2026-11-25.md" as NotePath, 1] };
  return present(daily.parsed.tasks[1]).location.line;
}

async function openNote(hash = NOTE_HASH, conflicts = false, platform: FakePlatform = createFakePlatform(), prepare: (core: ReturnType<typeof createDemoCore>) => void = () => undefined) {
  window.location.hash = hash;
  const core = createDemoCore({ conflicts });
  prepare(core);
  const view = renderApp({ core, platform });
  const host = await waitFor(
    () => {
      const el = document.querySelector<HTMLElement>(".note__editor");
      const root = el?.shadowRoot;
      if (root?.querySelector(".cm-editor") === null || root === undefined || root === null) throw new Error("editor not ready");
      return root;
    },
    { timeout: 3000 },
  );
  const editor = EditorView.findFromDOM(present(host.querySelector<HTMLElement>(".cm-editor")));
  if (editor === null) throw new Error("no editor");
  // The editor asks the core to parse its text as it opens (R-3.6.49); its answer is in.
  await waitFor(() => {
    expect(freshModel(editor.state)).not.toBeNull();
  });
  return { ...view, core, root: host, editor };
}

describe("R-3.6.19: the editor's live preview", () => {
  it("R-3.6.27: runs in a shadow root, and renders the core's spans: chips, checkboxes, hidden ids, links, tags", async () => {
    const { root } = await openNote();
    expect(screen.getByRole("heading", { level: 1, name: "Website relaunch" })).toBeInTheDocument();
    const chips = [...root.querySelectorAll(".cm-chip")].map((c) => c.textContent);
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    expect(chips).toEqual(expect.arrayContaining(["Priority: High", "@sam"]));
    expect(chips.some((c) => c.startsWith("Due "))).toBe(true);
    expect(root.querySelectorAll(".cm-checkbox")).toHaveLength(3);
    expect(root.querySelector(".cm-content")?.textContent).not.toContain("@id(");
    // A link off the cursor is a chip named by what it is (R-3.6.96; it used to show `[[Landing page]]`).
    const chip = present([...root.querySelectorAll<HTMLElement>(".cm-link-chip")].find((l) => l.dataset["target"] === "Landing page"));
    expect(chip).toHaveAttribute("role", "link");
    expect(chip.getAttribute("aria-label")).toContain("Landing page");
    expect(root.querySelector(".cm-tag")?.textContent).toBe("#web");
    expect(root.querySelector(".cm-heading-1")).not.toBeNull();
  });

  it("shows the raw source when asked", async () => {
    const { root } = await openNote();
    const toggle = screen.getByRole("button", { name: en["editor.raw"] });
    await userEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    expect(root.querySelectorAll(".cm-chip")).toHaveLength(0);
    expect(root.querySelector(".cm-content")?.textContent).toContain("@id(t-1a2b)");
  });

  it("reveals a line's syntax while the cursor is on it", async () => {
    const { root, editor } = await openNote();
    // The note's query block has drawn its list (its loading is not part of this test).
    await waitFor(() => {
      expect(root.querySelector(".cm-query")?.textContent).toContain("Draft copy");
    });
    const line = editor.state.doc.line(5);
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(line.from + 3) });
    });
    expect(line.text).toContain("Pick a CMS");
    expect(root.querySelector(".cm-content")?.textContent).toContain("@id(t-1a2b)");
    expect(root.querySelectorAll(".cm-checkbox")).toHaveLength(2);
  });

  it("toggles a task through the core when its checkbox is clicked", async () => {
    const { root, core } = await openNote();
    const box = root.querySelector<HTMLElement>(".cm-checkbox");
    if (box === null) throw new Error("no checkbox");
    expect(box).toHaveAttribute("aria-label", en["editor.complete"]);
    fireEvent.mouseDown(box);
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    });
    expect(core.applied[0]?.ops).toEqual([{ kind: "complete", task: { vault: "v-personal", path: PROJECT_PATH, line: 5, id: "t-1a2b" } }]);
    const done = root.querySelectorAll<HTMLElement>(".cm-checkbox")[2];
    if (done === undefined) throw new Error("no done checkbox");
    fireEvent.mouseDown(done);
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    expect(core.applied[1]?.ops[0]).toMatchObject({ kind: "reopen" });
  });

  it("R-3.6.15: completing a recurring task from its checkbox shows the next date, with Undo", async () => {
    const { root, core } = await openNote();
    core.result = () => okResult({ change: "c-done", next: task("Weekly review", { due: "2026-12-04" as never }) });
    const box = root.querySelector<HTMLElement>(".cm-checkbox");
    if (box === null) throw new Error("no checkbox");
    fireEvent.mouseDown(box);
    expect(await screen.findByText(en["task.completedNext"].replace("{date}", ""), { exact: false })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-done"]);
    });
  });

  it("toggles a task in a note with CRLF line endings (01: parsers accept CRLF)", async () => {
    const { root, core } = await openNote();
    const note = core.data.notes[PROJECT_PATH];
    if (note === undefined) throw new Error("no note");
    core.data.notes[PROJECT_PATH] = { ...note, text: note.text.replace(/\n/g, "\r\n") };
    const box = root.querySelector<HTMLElement>(".cm-checkbox");
    if (box === null) throw new Error("no checkbox");
    fireEvent.mouseDown(box);
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    });
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "complete", task: { id: "t-1a2b" } });
  });

  it("completes the clicked task when the save before it was merged with a line above it (R-3.10.6)", async () => {
    const { root, core, editor } = await openNote();
    // Unsaved text, and the core merges the save with an agent's line above the tasks.
    act(() => {
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: "More." } });
    });
    const original = websiteNote();
    const lines = original.text.split("\n");
    const tasksAt = lines.indexOf("## Tasks") + 1;
    const mergedText = [...lines.slice(0, tasksAt), "Agent added this line.", ...lines.slice(tasksAt)].join("\n");
    const mergedTasks = original.parsed.tasks.map((t) => ({ ...t, location: { ...t.location, line: t.location.line + 1 } }));
    const applyOps = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      const result = await applyOps(vault, ops);
      if (ops[0]?.kind === "write_note") core.data.notes[PROJECT_PATH] = { text: mergedText, parsed: { ...original.parsed, tasks: mergedTasks }, hash: "h-merged" };
      return result;
    };
    const draft = root.querySelectorAll<HTMLElement>(".cm-checkbox")[1];
    if (draft === undefined) throw new Error("no checkbox");
    fireEvent.mouseDown(draft);
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    const draftLine = mergedText.split("\n").findIndex((l) => l.includes("Draft copy")) + 1;
    expect(core.applied[1]?.ops).toEqual([{ kind: "complete", task: { vault: "v-personal", path: PROJECT_PATH, line: draftLine, id: "t-3c4d" } }]);
  });

  it("R-3.6.71: a checkbox of a task others wait on asks for an Outcome first, and Cancel completes nothing", async () => {
    const { root, core } = await openNote();
    const original = websiteNote();
    const line = original.text.split("\n").findIndex((l) => l.includes("Draft copy")) + 1;
    const ref = { vault: "v-personal" as VaultId, path: PROJECT_PATH, line, id: "t-3c4d" as TaskId };
    core.data.details[keyOf(ref)] = detailOf(task("Draft copy", { ...ref, blocking: true }), { blocks: [{ id: null, path: PROJECT_PATH, line: 1, title: "Launch", status: "open", open: true }] });
    const draft = root.querySelectorAll<HTMLElement>(".cm-checkbox")[1];
    if (draft === undefined) throw new Error("no checkbox");
    fireEvent.mouseDown(draft);
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.cancel"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(core.applied.filter((a) => a.ops.some((op) => op.kind === "complete"))).toEqual([]);
    fireEvent.mouseDown(draft);
    await userEvent.type(within(await screen.findByRole("dialog", { name: en["outcome.title"] })).getByRole("combobox"), "Shipped");
    await userEvent.click(screen.getByRole("button", { name: en["outcome.complete"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "complete", task: ref, outcome: "Shipped" }]);
    });
  });

  it("R-3.6.71: completing a task others wait on inside a query block asks for an Outcome too", async () => {
    // The query widget renders in a React root of its own: the app's dialog reaches it only
    // through the editor's widget context (OutcomeBridge).
    const blocking = (core: ReturnType<typeof createDemoCore>) => {
      for (const key of Object.keys(core.data.tasks)) {
        core.data.tasks[key] = (core.data.tasks[key] ?? []).map((r) => {
          if (!r.title.startsWith("Draft copy")) return r;
          const row = { ...r, blocking: true };
          core.data.details[keyOf(refOf(row))] = detailOf(row, { blocks: [{ id: null, path: PROJECT_PATH, line: 1, title: "Launch", status: "open", open: true }] });
          return row;
        });
      }
    };
    const { root, core } = await openNote(NOTE_HASH, false, createFakePlatform(), blocking);
    const widget = await waitFor(() => {
      const el = root.querySelector<HTMLElement>(".cm-query");
      if (el?.textContent.includes("Draft copy") !== true) throw new Error("query widget not ready");
      return el;
    });
    const before = core.applied.length;
    await userEvent.click(present(within(widget).getAllByRole("checkbox").find((c) => c.getAttribute("aria-label")?.includes("Draft copy") === true)));
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    await userEvent.type(within(dialog).getByRole("combobox"), "Shipped");
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.complete"] }));
    await waitFor(() => {
      expect(core.applied.length).toBeGreaterThan(before);
    });
    expect(core.applied.at(-1)?.ops).toEqual([expect.objectContaining({ kind: "complete", outcome: "Shipped" })]);
  });

  it("renders a query block as a live task list", async () => {
    const { root } = await openNote();
    const widget = await waitFor(() => {
      const el = root.querySelector<HTMLElement>(".cm-query");
      if (el?.textContent.includes("Draft copy") !== true) throw new Error("query widget not ready");
      return el;
    });
    expect(within(widget).getByRole("tree", { name: en["editor.queryLabel"] })).toBeInTheDocument();
  });

  it("remembers a query block's status choice for that block in that note and vault (R-3.6.45)", async () => {
    window.localStorage.clear();
    // The block's text as the core reports it: its last line break included (R-3.1.9).
    const query = "project:website due:next7d is:open\nsort: due\n";
    const widget = async (root: ShadowRoot) =>
      waitFor(() => {
        const el = root.querySelector<HTMLElement>(".cm-query");
        if (el?.textContent.includes("Draft copy") !== true) throw new Error("query widget not ready");
        return el;
      });
    const first = await openNote();
    await userEvent.click(within(await widget(first.root)).getByRole("radio", { name: en["tasks.status.done"] }));
    expect(window.localStorage.getItem(`taskStatus:block:v-personal:${PROJECT_PATH}:${query}`)).toBe("done");
    // Not under the query text alone, which a block with that text in another note would share.
    expect(window.localStorage.getItem(`taskStatus:block:${query}`)).toBeNull();
    first.unmount();
    const again = await openNote();
    await waitFor(() => {
      const block = present(again.root.querySelector<HTMLElement>(".cm-query"));
      expect(within(block).getByRole("radio", { name: en["tasks.status.done"] })).toBeChecked();
    });
    window.localStorage.clear();
  });

  it("opens at a line from the address (task `o`)", async () => {
    const { editor } = await openNote(`${NOTE_HASH}?line=7`);
    expect(editor.state.doc.lineAt(editor.state.selection.main.head).number).toBe(7);
  });

  /** Ctrl-clicks the `[[Landing page]]` link and waits for the address to become `hash`. */
  async function ctrlClickLandingPage(root: ShadowRoot, hash: string) {
    // The link is a chip (R-3.6.96): found by its target.
    const link = [...root.querySelectorAll<HTMLElement>(".cm-link")].find((l) => l.dataset["target"] === "Landing page");
    if (link === undefined) throw new Error("no link");
    fireEvent.click(link, { ctrlKey: true });
    await waitFor(() => {
      expect(window.location.hash).toBe(hash);
    });
  }

  it("opens a linked note on Ctrl-click", async () => {
    const { root, core } = await openNote();
    // R-3.2.22: the note the core resolves the link to, asked with the link as the core parsed it.
    core.data.search = [];
    await ctrlClickLandingPage(root, "#/notes/Landing%20page.md");
  });

  it("R-3.6.19: opens the note a linked task is written in at the task's line on Ctrl-click", async () => {
    // docs/decisions/2026-11-27-ctrl-click-on-a-task-link-opens-its-note-at-the-task-s-line.md:
    // before, it opened the note at its top.
    const { root, core } = await openNote();
    const line = linkToDailyTask(core);
    await ctrlClickLandingPage(root, `#/notes/daily/2026-11-25.md?line=${String(line)}`);
  });

  it("R-3.6.19: opens a linked task's note at its top when that note can't be read", async () => {
    const { root, core } = await openNote();
    core.data.links[`v-personal|${PROJECT_PATH}|Landing page`] = { task: ["daily/2026-11-25.md" as NotePath, 0] };
    await ctrlClickLandingPage(root, "#/notes/daily/2026-11-25.md");
  });

  it("stays on the note when the core resolves a link to nothing", async () => {
    const { root } = await openNote();
    const link = [...root.querySelectorAll<HTMLElement>(".cm-link")].find((l) => l.dataset["target"] === "Q1 review");
    if (link === undefined) throw new Error("no link");
    const before = window.location.hash;
    fireEvent.click(link, { ctrlKey: true });
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(window.location.hash).toBe(before);
  });

  /** Puts `text` at the note's end and waits for the core's parse to mark its link `written`. */
  async function linkInNote(editor: EditorView, root: ShadowRoot, text: string, written: string): Promise<HTMLElement> {
    act(() => {
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: `\n${text}\n` }, selection: EditorSelection.cursor(0) });
    });
    return waitFor(() => {
      const link = [...root.querySelectorAll<HTMLElement>(".cm-link[data-kind='external']")].find((l) => l.dataset["target"] === written);
      if (link === undefined) throw new Error(`no link to ${written}`);
      return link;
    });
  }

  it("R-3.6.19: opens a web address in the browser on Ctrl- or Cmd-click, and nothing on a plain click", async () => {
    // docs/decisions/2026-11-28-second-morning-answers-attachments-capture-history-vault-purge-tables.md:
    // before, a web address opened nothing.
    const platform = createFakePlatform();
    const { root, editor } = await openNote(NOTE_HASH, false, platform);
    const before = window.location.hash;
    const link = await linkInNote(editor, root, "See [the docs](https://example.com/docs).", "https://example.com/docs");
    fireEvent.click(link);
    expect(platform.openedLinks).toEqual([]);
    fireEvent.click(link, { ctrlKey: true });
    fireEvent.click(link, { metaKey: true });
    expect(platform.openedLinks).toEqual(["https://example.com/docs", "https://example.com/docs"]);
    expect(window.location.hash).toBe(before);
  });

  it("R-3.6.19: says a link the core can't resolve isn't in this vault on Ctrl-click, and opens nothing", async () => {
    // Review question app-ui#1 (docs/decisions/2026-11-28-afternoon-answers-editor-missing-links-vault-restore-verification-pairs.md):
    // before, the editor opened nothing and said nothing.
    const { root, editor } = await openNote();
    const before = window.location.hash;
    fireEvent.click(await missingLink(editor, root), { ctrlKey: true });
    expect(await screen.findByText("“Nowhere” isn’t in this vault")).toBeInTheDocument();
    expect(window.location.hash).toBe(before);
  });

  it("R-3.6.5, R-3.6.19: the missing-link toast, the chips, code blocks and the text's name follow a language change made while the note is open", async () => {
    // Regression: the editor kept the texts of the language it was made in, so the toast, the
    // chips drawn after an edit and the text's accessible name stayed in English after switching
    // to German, or until the chosen catalogue had loaded.
    const { root, editor, rerender, core, platform } = await openNote();
    rerender(<App core={core} platform={platform} keyboard="other" languages={["de-DE"]} />);
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("de-DE");
    });
    expect(EditorView.findFromDOM(present(root.querySelector<HTMLElement>(".cm-editor")))).toBe(editor);
    await waitFor(() => {
      expect(root.querySelector(".cm-content")).toHaveAttribute("aria-label", de["editor.label"].replace("{title}", "Website relaunch"));
    });
    fireEvent.click(await missingLink(editor, root), { ctrlKey: true });
    expect(await screen.findByText(de["task.linkMissing"].replace("{target}", "Nowhere"))).toBeInTheDocument();
    // The edit redraws the chips: in German, with the German date format.
    await waitFor(() => {
      const chips = [...root.querySelectorAll(".cm-chip")].map((c) => c.textContent);
      expect(chips).toContain("Priorität: hoch");
      expect(chips.some((c) => c.startsWith("Fällig "))).toBe(true);
    });
    // A code block drawn after the switch labels its language picker in German too.
    act(() => {
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: "\n```\nplain\n```\n" }, selection: EditorSelection.cursor(0) });
    });
    await waitFor(() => {
      const select = present(root.querySelector<HTMLSelectElement>(".cm-codeblock__language"));
      expect(select).toHaveAttribute("aria-label", de["editor.codeLanguage"]);
      expect(select.options[0]?.textContent).toBe(de["editor.codePlain"]);
    });
  });

  it("R-3.6.19: opens nothing for a web link of another scheme (mailto:)", async () => {
    const platform = createFakePlatform();
    const { root, editor } = await openNote(NOTE_HASH, false, platform);
    const before = window.location.hash;
    const link = await linkInNote(editor, root, "Write [Sam](mailto:sam@example.com).", "mailto:sam@example.com");
    fireEvent.click(link, { ctrlKey: true });
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(platform.openedLinks).toEqual([]);
    expect(window.location.hash).toBe(before);
  });

  it("R-3.6.19: says so when the browser can't open a web address, as a task title's link does", async () => {
    const platform = createFakePlatform();
    platform.openWebLink = () => Promise.reject(new CoreError("invalid", "refused", "url"));
    const { root, editor } = await openNote(NOTE_HASH, false, platform);
    const link = await linkInNote(editor, root, "See [the docs](https://example.com/docs).", "https://example.com/docs");
    fireEvent.click(link, { ctrlKey: true });
    const text = en["task.openLinkFailed"].replace("{target}", "https://example.com/docs").replace("{reason}", en[ERROR_MESSAGES.invalid]);
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it("R-3.6.27: doesn't take q for quick capture while typing in the editor", async () => {
    const { root } = await openNote();
    const content = root.querySelector<HTMLElement>(".cm-content");
    if (content === null) throw new Error("no content");
    fireEvent.keyDown(content, { key: "q", code: "KeyQ", bubbles: true, composed: true });
    expect(screen.queryByRole("dialog", { name: en["capture.title"] })).toBeNull();
  });
});

describe("R-3.6.20: saving and outside changes", () => {
  it("saves after a pause in typing, against the hash it read", async () => {
    const { editor, core } = await openNote();
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "Hello " } });
    });
    await waitFor(
      () => {
        expect(core.applied).toHaveLength(1);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "write_note", path: PROJECT_PATH, expected: "h-0", text: `Hello ${websiteNote().text}` });
  });

  it("keeps the text and says so when a save fails", async () => {
    const { editor, core } = await openNote();
    core.failNext("applyOps", new CoreError("io"));
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "Hi " } });
    });
    expect(await screen.findByRole("alert", {}, { timeout: SAVE_DELAY_MS + 2000 })).toHaveTextContent(en["error.io"]);
    expect(editor.state.doc.toString().startsWith("Hi ")).toBe(true);
  });

  it("merges an outside edit as one change, keeping the cursor on its text", async () => {
    const { editor, core } = await openNote();
    const original = websiteNote().text;
    const target = original.indexOf("Draft copy");
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(target) });
    });
    const inserted = "Agent added this line.\n";
    const edited = new NoteBuilder(PROJECT_PATH, "Website relaunch").paragraph("Agent added this line.").build();
    act(() => {
      core.editExternally(PROJECT_PATH, { text: inserted + original, parsed: { ...edited.parsed, path: PROJECT_PATH } });
    });
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(inserted + original);
    });
    expect(editor.state.selection.main.head).toBe(target + inserted.length);
  });

  it("R-3.1.4: edits a CRLF note as LF text and shows the core's CRLF version without adding lines", async () => {
    const lf = websiteNote().text;
    const crlf = lf.replace(/\n/g, "\r\n");
    window.location.hash = NOTE_HASH;
    const core = createDemoCore();
    core.data.notes[PROJECT_PATH] = { text: crlf, parsed: coreParse(PROJECT_PATH, crlf), hash: "h-0" };
    renderApp({ core });
    const editor = await editorShown();
    expect(editor.state.doc.toString()).toBe(lf);
    // The core keeps the file's CRLF on the lines the editor kept or edited (keep_line_endings).
    const applyOps = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      const result = await applyOps(vault, ops);
      const write = ops[0];
      if (write?.kind === "write_note") {
        const stored = write.text.replace(/\n/g, "\r\n");
        core.data.notes[PROJECT_PATH] = { text: stored, parsed: coreParse(PROJECT_PATH, stored), hash: "h-crlf" };
      }
      return result;
    };
    const at = lf.indexOf("Draft copy");
    act(() => {
      editor.dispatch({ changes: { from: at, insert: "New " } });
    });
    const edited = `${lf.slice(0, at)}New ${lf.slice(at)}`;
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    }, { timeout: SAVE_DELAY_MS + 2000 });
    // The editor sends its LF text; the line endings are the core's to keep.
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "write_note", text: edited });
    await waitFor(() => {
      expect(core.data.notes[PROJECT_PATH]?.hash).toBe("h-crlf");
    });
    // The re-read CRLF text is the editor's own: nothing changes, no line is added.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(editor.state.doc.toString()).toBe(edited);
    // An outside CRLF edit comes in as one minimal change, line for line.
    const outside = `Agent line.\r\n${edited.replace(/\n/g, "\r\n")}`;
    act(() => {
      core.editExternally(PROJECT_PATH, { text: outside, parsed: coreParse(PROJECT_PATH, outside) });
    });
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`Agent line.\n${edited}`);
    });
    expect(core.applied).toHaveLength(1);
  });

  it("R-3.1.4: decorates a CRLF note only at the editor's own offsets, also before its parse", async () => {
    // Regression: the CRLF text's offsets were used on the editor's LF text until the re-parse
    // came, so on line N every hidden marker sat N-1 characters on, hiding the user's text.
    const crlf = "# A\r\n\r\n## Second\r\n\r\ntext\r\n";
    window.location.hash = NOTE_HASH;
    const core = createDemoCore();
    core.data.notes[PROJECT_PATH] = { text: crlf, parsed: coreParse(PROJECT_PATH, crlf), hash: "h-0" };
    // The parse of the editor's text never comes, so only what the editor had decorates it.
    core.parseNote = () => new Promise(() => undefined);
    renderApp({ core });
    const editor = await editorShown();
    const lines = () => [...editor.contentDOM.querySelectorAll(".cm-line")].map((line) => line.textContent);
    expect(lines()).toContain("## Second");
    const outside = `Agent.\r\n${crlf}`;
    act(() => {
      core.editExternally(PROJECT_PATH, { text: outside, parsed: coreParse(PROJECT_PATH, outside) });
    });
    await waitFor(() => {
      expect(lines()[0]).toBe("Agent.");
    });
    expect(lines()).toContain("## Second");
  });

  it("saves pending edits first when the file changes outside", async () => {
    const { editor, core } = await openNote();
    typeAtStart(editor, "Mine ");
    changeOutside(core);
    await expectOneWrite(core, "Mine ");
  });
});

type Opened = Awaited<ReturnType<typeof openNote>>;

/** The note's editor once it is shown, whether or not the core has parsed its text yet. */
function editorShown(): Promise<EditorView> {
  return waitFor(() => {
    const el = document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-editor");
    const view = el === null || el === undefined ? null : EditorView.findFromDOM(el);
    if (view === null) throw new Error("editor not ready");
    return view;
  });
}

function typeAtStart(editor: Opened["editor"], text: string) {
  act(() => {
    editor.dispatch({ changes: { from: 0, insert: text } });
  });
}

function changeOutside(core: Opened["core"]) {
  act(() => {
    core.emit({ kind: "vaultChanged", vault: "v-personal" as never, paths: [PROJECT_PATH] });
  });
}

/** Waits for the one save, which writes `prefix` before the note's text. */
async function expectOneWrite(core: Opened["core"], prefix: string) {
  await waitFor(() => {
    expect(core.applied).toHaveLength(1);
  });
  expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "write_note", text: `${prefix}${websiteNote().text}` });
}

/** Opens the note and types `Keep ` into it while saving fails, until the error shows. */
async function failedSave() {
  const opened = await openNote();
  opened.core.failNext("applyOps", new CoreError("io"));
  typeAtStart(opened.editor, "Keep ");
  await screen.findByRole("alert", {}, { timeout: SAVE_DELAY_MS + 2000 });
  return opened;
}

describe("E13: unsaved text is never lost", () => {
  it("R-3.6.20: a checkbox clicked while text is unsaved saves the text first, then toggles the task on its new line", async () => {
    const { editor, core, root } = await openNote();
    const original = websiteNote();
    // The fake can't parse: after the save, the stored note's parse is the old one moved one line down.
    core.result = (ops) => {
      const write = ops.find((op) => op.kind === "write_note");
      if (write !== undefined) {
        const moved = original.parsed.tasks.map((task) => ({ ...task, location: { ...task.location, line: task.location.line + 1 } }));
        core.data.notes[PROJECT_PATH] = { text: write.text, parsed: { ...original.parsed, tasks: moved }, hash: "h-saved" };
      }
      return okResult();
    };
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "buy milk\n" } });
    });
    const box = root.querySelector<HTMLElement>(".cm-checkbox");
    if (box === null) throw new Error("no checkbox");
    fireEvent.mouseDown(box);
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "write_note", text: `buy milk\n${original.text}` });
    expect(core.applied[1]?.ops).toEqual([{ kind: "complete", task: { vault: "v-personal", path: PROJECT_PATH, line: 6, id: "t-1a2b" } }]);
    await waitFor(() => {
      expect(editor.state.doc.toString().startsWith("buy milk\n")).toBe(true);
    });
  });

  it("R-3.10.6: a save merged with an outside edit while typing goes on keeps the outside edit", async () => {
    const { editor, core } = await openNote();
    const original = websiteNote().text;
    core.result = (ops) => {
      const write = ops.find((op) => op.kind === "write_note");
      if (write !== undefined && core.applied.length === 1) {
        // The core merged an agent's line in; the user types on before the save's re-read.
        core.data.notes[PROJECT_PATH] = { text: `${write.text}Agent line\n`, parsed: websiteNote().parsed, hash: "h-merged" };
        editor.dispatch({ changes: { from: 0, insert: "x" } });
        return okResult({ files: [{ path: PROJECT_PATH, hash: "h-merged" as never }] });
      }
      return okResult();
    };
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "A " } });
    });
    await waitFor(
      () => {
        expect(core.applied).toHaveLength(2);
      },
      { timeout: 2 * SAVE_DELAY_MS + 3000 },
    );
    // The next save still names the version the editor was built from, so the core merges
    // again and keeps the agent's line.
    expect(core.applied[0]?.ops[0]).toMatchObject({ expected: "h-0", text: `A ${original}` });
    expect(core.applied[1]?.ops[0]).toMatchObject({ expected: "h-0", text: `xA ${original}` });
  });

  it("a failed save is retried when the note is left", async () => {
    const { core } = await failedSave();
    expect(core.applied).toHaveLength(0);
    act(() => {
      window.location.hash = "#/today";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await expectOneWrite(core, "Keep ");
  });

  it("a failed save is merged, not replaced, when the note changes outside", async () => {
    const { editor, core } = await failedSave();
    changeOutside(core);
    await expectOneWrite(core, "Keep ");
    expect(editor.state.doc.toString().startsWith("Keep ")).toBe(true);
  });
});

/** Holds back `core.readNote` answers from when `hold()` is called until `release()`. */
function holdReads(core: Opened["core"]) {
  const read = core.readNote.bind(core);
  let gate: Promise<void> | null = null;
  let open: () => void = () => undefined;
  core.readNote = async (vault, path) => {
    const waiting = gate;
    if (waiting !== null) await waiting;
    return read(vault, path);
  };
  return {
    hold: () => {
      gate = new Promise((resolve) => {
        open = resolve;
      });
    },
    release: async () => {
      gate = null;
      await act(async () => {
        open();
        await Promise.resolve();
      });
    },
  };
}

describe("E13: typing while the note is re-read", () => {
  it("keeps a keystroke typed while a checkbox toggle runs, and saves it", async () => {
    const { editor, core, root } = await openNote();
    const reads = holdReads(core);
    core.result = (ops) => {
      // The toggle's own re-read is held back, so the user types before it answers.
      if (ops.some((op) => op.kind === "complete")) reads.hold();
      return okResult();
    };
    fireEvent.mouseDown(present(root.querySelector<HTMLElement>(".cm-checkbox")));
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    });
    typeAtStart(editor, "X");
    await reads.release();
    expect(editor.state.doc.toString()).toBe(`X${websiteNote().text}`);
    await waitFor(
      () => {
        expect(core.applied).toHaveLength(2);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    expect(core.applied[1]?.ops[0]).toMatchObject({ kind: "write_note", text: `X${websiteNote().text}` });
  });

  it("keeps a keystroke typed while an outside change is read, and saves it", async () => {
    const { editor, core } = await openNote();
    const reads = holdReads(core);
    reads.hold();
    changeOutside(core);
    typeAtStart(editor, "Y");
    await reads.release();
    expect(editor.state.doc.toString()).toBe(`Y${websiteNote().text}`);
    await expectOneWrite(core, "Y");
  });
});

describe("E13: a note left with text that couldn't be saved", () => {
  it("says so in a toast, and puts the text back when the note is opened again", async () => {
    const { core } = await failedSave();
    // The save on leaving fails too.
    core.failNext("applyOps", new CoreError("io"));
    act(() => {
      window.location.hash = "#/today";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    expect(
      await screen.findByText(en["editor.leftUnsaved"].replace("{title}", "Website relaunch").replace("{reason}", en["error.io"])),
    ).toBeInTheDocument();
    expect(core.applied).toHaveLength(0);
    act(() => {
      window.location.hash = NOTE_HASH;
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    const host = await waitFor(() => present(document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-editor")));
    const editor = present(EditorView.findFromDOM(host));
    expect(editor.state.doc.toString()).toBe(`Keep ${websiteNote().text}`);
    // It is saved as an edit, against the version it was made from.
    await waitFor(
      () => {
        expect(core.applied).toHaveLength(1);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    expect(core.applied[0]?.ops[0]).toMatchObject({ kind: "write_note", expected: "h-0", text: `Keep ${websiteNote().text}` });
  });
});

describe("R-3.6.22: the backlinks panel and conflicts on a note", () => {
  it("lists what links here, open tasks first", async () => {
    await openNote();
    const panel = screen.getByRole("complementary", { name: en["detail.backlinks"] });
    expect(within(panel).getAllByRole("link").map((a) => a.textContent)).toEqual(["Daily 25 Nov", "Ask Sam for the logo files"]);
  });

  it("shows this note's conflict cards above the text", async () => {
    const core = createDemoCore({ conflicts: true });
    const conflict = core.data.conflicts[0];
    if (conflict === undefined) throw new Error("demo conflict");
    core.data.conflicts = [{ ...conflict, path: PROJECT_PATH }];
    window.location.hash = NOTE_HASH;
    renderApp({ core });
    expect(await screen.findByRole("article", { name: "Conflict in Meeting notes" })).toBeInTheDocument();
  });

  it("shows no card of another vault's note at the same path, and ignores that vault's changes", async () => {
    const { core, editor } = await openNote();
    const conflict = (await core.listConflicts({ kind: "all" }))[0];
    expect(conflict).toBeUndefined();
    await act(async () => {
      core.data.conflicts = [{ ...demoConflict(), vault: "v-team" as VaultId, path: PROJECT_PATH }];
      core.emit({ kind: "vaultChanged", vault: "v-team" as VaultId, paths: [PROJECT_PATH] });
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole("article", { name: /Conflict/ })).toBeNull();
    // Unsaved text is saved at once on a change of this note, but not for the other vault's.
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "Hello " } });
    });
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-team" as VaultId, paths: [PROJECT_PATH] });
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(core.applied).toHaveLength(0);
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-personal" as VaultId, paths: [PROJECT_PATH] });
    });
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    });
  });

  it("says when the note doesn't exist", async () => {
    window.location.hash = "#/notes/Missing.md";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByText(en["editor.notFound"])).toBeInTheDocument();
  });
});

describe("R-3.6.21: [[ autocomplete", () => {
  it("finds the link being typed before the cursor", () => {
    expect(linkContext("See [[Land")).toEqual({ query: "Land", tasks: false, offset: 6 });
    expect(linkContext("Do [[@Pick")).toEqual({ query: "Pick", tasks: true, offset: 5 });
    expect(linkContext("Done [[x]] and more")).toBeNull();
    expect(linkContext("no link")).toBeNull();
  });

  it("R-3.2.22: offers only the notes of this note's vault, where the link resolves", async () => {
    const { editor, core, root } = await openNote();
    core.data.vaults = [...core.data.vaults, vaultSummary("v-team", "Team")];
    core.data.search = [
      { kind: "notes", vault: "v-personal" as VaultId, path: "Meeting agenda.md" as NotePath, label: "Meeting agenda", insert: "Meeting agenda" },
      { kind: "notes", vault: "v-team" as VaultId, path: "Meeting notes.md" as NotePath, label: "Meeting notes", insert: "Meeting notes" },
    ];
    const end = editor.state.doc.length;
    act(() => {
      editor.dispatch({ changes: { from: end, insert: "\n[[Meet" }, selection: EditorSelection.cursor(end + 7) });
      startCompletion(editor);
    });
    await waitFor(() => {
      expect([...root.querySelectorAll(".cm-completionLabel")].map((l) => l.textContent)).toEqual(["Meeting agenda"]);
    });
  });

  it("R-3.2.24: asks from this note, so the note is not offered as a link to itself, its headings and tasks are", async () => {
    // docs/decisions/2026-12-08-link-suggestions-put-title-matches-first-and-leave-out-the-n.md
    const { editor, core, root } = await openNote();
    const end = editor.state.doc.length;
    act(() => {
      editor.dispatch({ changes: { from: end, insert: "\n[[Website" }, selection: EditorSelection.cursor(end + 10) });
      startCompletion(editor);
    });
    await waitFor(() => {
      expect([...root.querySelectorAll(".cm-completionLabel")].map((l) => l.textContent)).toEqual(["Website relaunch › Tasks"]);
    });
    expect(core.suggested.at(-1)).toEqual({ scope: { kind: "vault", vault: "v-personal" }, text: "Website", kinds: ["notes", "headings"], from: PROJECT_PATH });
  });

  it("asks for the suggestions 20 ms after the key, well before CodeMirror's default 100 ms (R-3.6.21, R-3.6.154)", async () => {
    // Regression: CodeMirror's default waited 100 ms after each key before asking, the most of
    // the 124-132 ms a key took to show its suggestions in the release builds.
    const { editor, core } = await openNote();
    const suggest = vi.spyOn(core, "suggest");
    const end = editor.state.doc.length;
    const asked = core.suggested.length;
    act(() => {
      editor.dispatch({ changes: { from: end, insert: "\n[[Web" }, selection: EditorSelection.cursor(end + 6), userEvent: "input.type" });
    });
    // A timer due 50 ms on runs after one due 20 ms on, and before one due 100 ms on.
    await act(async () => {
      await new Promise((r) => setTimeout(r, 50));
    });
    expect(core.suggested.slice(asked).map((s) => s.text)).toEqual(["Web"]);
    // Only the best 50 come over from the core (LINK_SUGGESTIONS).
    expect(suggest.mock.calls.at(-1)?.[4]).toBe(50);
  });

  describe("a task without an @id (R-3.6.21, R-3.10.38)", () => {
    const at = { vault: "v-personal" as VaultId, path: "Inbox.md" as NotePath, line: 3, id: null };
    const idless = { kind: "tasks" as const, vault: at.vault, path: at.path, label: "Pick a date", insert: "", task: at };

    /** `ensure_id` gives the task the id `t-pick`. */
    const givesId = (c: ReturnType<typeof createDemoCore>) => {
      c.result = (ops) => (ops[0]?.kind === "ensure_id" ? okResult({ task: { ...at, id: "t-pick" as TaskId } }) : okResult());
    };

    /** Opens the note, types `[[@Pick` on a new last line and waits for the suggestion. */
    async function typeTaskLink(prepare: Parameters<typeof openNote>[3] = () => undefined) {
      const opened = await openNote(NOTE_HASH, false, createFakePlatform(), prepare);
      opened.core.data.search = [idless];
      const end = opened.editor.state.doc.length;
      act(() => {
        opened.editor.dispatch({ changes: { from: end, insert: "\n[[@Pick" }, selection: EditorSelection.cursor(end + 8) });
        startCompletion(opened.editor);
      });
      await waitFor(() => {
        expect([...opened.root.querySelectorAll(".cm-completionLabel")].map((l) => l.textContent)).toEqual(["Pick a date"]);
      });
      // CodeMirror takes no accept within its interaction delay (75 ms) of showing the list. The
      // wait is inside act: a list's load the opened note started can land in it, and outside act
      // it logged an act warning from TaskList (a full gate on 2026-12-22, under load).
      await act(() => new Promise((done) => setTimeout(done, 100)));
      return { ...opened, end };
    }

    it("is given an id when picked, and linked by it with the cursor after the link", async () => {
      const { editor, core, end } = await typeTaskLink(givesId);
      act(() => {
        acceptCompletion(editor);
      });
      await waitFor(() => {
        expect(editor.state.doc.sliceString(end)).toBe("\n[[@t-pick]]");
      });
      expect(core.applied.map((a) => a.ops)).toContainEqual([{ kind: "ensure_id", task: at }]);
      expect(editor.state.selection.main.head).toBe(editor.state.doc.length);
    });

    it("keeps what was typed while the id was being given", async () => {
      const { editor, core, end } = await typeTaskLink(givesId);
      act(() => {
        acceptCompletion(editor);
        editor.dispatch({ changes: { from: editor.state.doc.length, insert: " x" } });
      });
      await waitFor(() => {
        expect(core.applied.map((a) => a.ops)).toContainEqual([{ kind: "ensure_id", task: at }]);
      });
      await settle();
      expect(editor.state.doc.sliceString(end)).toBe("\n[[@Pick x");
    });

    it("says why in the language shown now when the id can't be given, and leaves the text alone", async () => {
      // Regression: the toast was worded with the language the editor was made in.
      const { editor, core, end, rerender, platform } = await typeTaskLink();
      rerender(<App core={core} platform={platform} keyboard="other" languages={["de-DE"]} />);
      await waitFor(() => {
        expect(document.documentElement.lang).toBe("de-DE");
      });
      // The lists' reload in the new language lands inside act, not in the gap before the next act.
      await settle();
      core.failNext("applyOps", new CoreError("conflict"));
      act(() => {
        acceptCompletion(editor);
      });
      expect(await screen.findByText(de[ERROR_MESSAGES.conflict])).toBeInTheDocument();
      expect(editor.state.doc.sliceString(end)).toBe("\n[[@Pick");
    });
  });
});

// Regression (2026-11-30): at 390 px the title bar never wrapped, so a note's title was squeezed
// beside Attach and Source to a few letters per line ("We / bsit / e …"). The bar wraps, and the
// title keeps room for whole words; shell.e2e.ts measures it laid out.
describe("the note's title bar on a narrow screen", () => {
  it("wraps its buttons below a title that keeps room for whole words", () => {
    expect(cssRule(".note__bar")).toContain("flex-wrap: wrap;");
    const title = cssRule(".note__title");
    expect(title).toContain("flex: 1 1 12rem;");
    expect(title).toContain("overflow-wrap: break-word;");
  });
});

describe("R-3.6.84: an open note says who edited it last", () => {
  it("shows the last change under the title once the note is ready", async () => {
    const { container } = await openNote(NOTE_HASH, false, createFakePlatform(), withAgents);
    // The project note's newest change is Claude's (the demo's agents), by its display name.
    const line = await within(container).findByText("Last edited by Claude (agent) 4 minutes ago");
    expect(line.closest(".note__edited")?.querySelector(".agent-mark")).not.toBeNull();
  });

  it("shows nothing while the note is still loading", async () => {
    window.location.hash = NOTE_HASH;
    const core = createDemoCore();
    withAgents(core);
    // The note never arrives.
    core.readNote = () => new Promise(() => undefined);
    const { container } = renderApp({ core });
    expect(await screen.findByText(en["list.loading"])).toBeInTheDocument();
    await settle();
    expect(container.querySelector(".note__edited")).toBeNull();
  });
});

describe("R-3.6.97: the preview card", () => {
  const chipOf = (root: ShadowRoot, target: string) => present([...root.querySelectorAll<HTMLElement>(".cm-link-chip")].find((c) => c.dataset["target"] === target));
  const cardName = (target: string) => en["link.card.label"].replace("{target}", target);
  /** Hovers the chip until its card shows (after 400 ms). */
  const hover = async (root: ShadowRoot, target: string) => {
    fireEvent.mouseOver(chipOf(root, target));
    return screen.findByRole("group", { name: cardName(target) }, { timeout: 2000 });
  };

  it("shows a note's title, folder and first lines after a pause on its chip, stays while the pointer is on it, and Open opens it", async () => {
    const { root, core } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      c.data.linkPreviews["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", folder: "web", lines: [[{ kind: "text", text: "Hero, pricing and " }, { kind: "link", text: "FAQ" }]] };
    });
    core.data.search = [];
    const card = await hover(root, "Landing page");
    expect(card).toHaveTextContent("Landing page");
    expect(card).toHaveTextContent("web");
    expect(card).toHaveTextContent("Hero, pricing and FAQ");
    // The pointer moves off the chip onto the card: it stays (WCAG 1.4.13).
    fireEvent.mouseOut(chipOf(root, "Landing page"));
    fireEvent.mouseEnter(card);
    await act(() => new Promise((resolve) => setTimeout(resolve, 500)));
    expect(card).toBeInTheDocument();
    // Its button is the pointer's: it takes no focus.
    const open = within(card).getByRole("button", { name: en["link.card.open"] });
    expect(open).toHaveAttribute("tabindex", "-1");
    fireEvent.click(open);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Landing%20page.md");
    });
  });

  it("asks for the chips' states again on a new revision, and redraws them (R-3.6.96)", async () => {
    const { root, core } = await openNote();
    await waitFor(() => {
      expect(chipOf(root, "Landing page")).toHaveClass("cm-link-chip--missing");
    });
    const linkStates = vi.spyOn(core, "linkStates");
    // Made elsewhere meanwhile: the note now exists.
    core.data.linkStates["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", heading_found: null };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-personal" as VaultId, paths: ["Landing page.md" as NotePath] });
    });
    await waitFor(() => {
      expect(chipOf(root, "Landing page")).toHaveClass("cm-link-chip--note");
    });
    expect(linkStates).toHaveBeenCalled();
  });

  it("goes when the pointer leaves the chip, and on Escape", async () => {
    const { root, editor } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      c.data.linkPreviews["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", folder: null, lines: [] };
    });
    const card = await hover(root, "Landing page");
    fireEvent.mouseOut(chipOf(root, "Landing page"));
    await waitFor(() => {
      expect(card).not.toBeInTheDocument();
    });
    await hover(root, "Landing page");
    editor.focus();
    fireEvent.keyDown(editor.contentDOM, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: cardName("Landing page") })).toBeNull();
    });
  });

  it("a task's card: its state, title, due, status and note, with Open note; a web link's address with Open in browser; a missing link says so", async () => {
    let row = task("Placeholder");
    const { root } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      row = present(Object.values(c.data.tasks).flat().find((r) => r.due !== null && r.status === "open"));
      c.data.linkPreviews["Landing page"] = { kind: "task", task: detailOf({ ...row, status_name: "In review" }) };
      c.data.linkPreviews["Q1 review"] = { kind: "web", address: "https://example.org/q1" };
    });
    const taskCard = await hover(root, "Landing page");
    expect(taskCard).toHaveTextContent(row.title);
    expect(taskCard).toHaveTextContent("In review");
    expect(taskCard.querySelector(".chip--due")).not.toBeNull();
    expect(taskCard).toHaveTextContent(row.note_title);
    expect(within(taskCard).getByRole("button", { name: en["detail.openNote"] })).toBeInTheDocument();
    fireEvent.mouseOut(chipOf(root, "Landing page"));
    const webCard = await hover(root, "Q1 review");
    expect(webCard).toHaveTextContent("https://example.org/q1");
    expect(within(webCard).getByRole("button", { name: en["link.card.openBrowser"] })).toBeInTheDocument();
    // Nothing is fetched for it: the card shows only what the core said.
    expect(webCard.querySelector("img, iframe")).toBeNull();
    fireEvent.mouseOut(chipOf(root, "Q1 review"));
    await waitFor(() => {
      expect(webCard).not.toBeInTheDocument();
    });
  });

  it("says a link that points nowhere isn't in this vault", async () => {
    const { root } = await openNote();
    const card = await hover(root, "Landing page");
    expect(card).toHaveTextContent("Missing link: “Landing page” isn’t in this vault");
  });

  it("Mod+Enter opens the link at the cursor", async () => {
    const { editor, core } = await openNote();
    core.data.search = [];
    const at = editor.state.doc.toString().indexOf("[[Landing page]]");
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(at + 3) });
    });
    editor.focus();
    fireEvent.keyDown(editor.contentDOM, { key: "Enter", ctrlKey: true });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Landing%20page.md");
    });
  });
});

describe("R-3.6.97, R-3.6.107: a place's card opens it in a new tab or to the side", () => {
  const chipOf = (root: ShadowRoot, target: string) => present([...root.querySelectorAll<HTMLElement>(".cm-link-chip")].find((c) => c.dataset["target"] === target));
  const hover = async (root: ShadowRoot, target: string) => {
    fireEvent.mouseOver(chipOf(root, target));
    return screen.findByRole("group", { name: en["link.card.label"].replace("{target}", target) }, { timeout: 2000 });
  };
  const buttons = (card: HTMLElement) => within(card).getAllByRole("button").map((b) => b.textContent);
  const tabTitles = (list: HTMLElement) => within(list).getAllByRole("tab").map((tab) => tab.getAttribute("title"));
  const landing = (c: ReturnType<typeof createDemoCore>) => {
    c.data.linkPreviews["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", folder: null, lines: [] };
  };

  it("a note's card: Open, Open in new tab, Open to the side, Copy link, in the tree menu's words; none takes focus", async () => {
    const { root } = await openNote(NOTE_HASH, false, createFakePlatform(), landing);
    const card = await hover(root, "Landing page");
    expect(buttons(card)).toEqual([en["link.card.open"], en["tabs.openInNew"], en["tabs.openBeside"], en["link.copy"]]);
    for (const button of within(card).getAllByRole("button")) expect(button).toHaveAttribute("tabindex", "-1");
  });

  it("a card taller than assumed (three rows of buttons) goes above a link it would run off the window below", async () => {
    // Regression (review): a card was placed for 250 px whatever its height, so its last row of
    // buttons fell outside the window. The window is 768 px high; the link has 264 px below it.
    const rect = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
      if (this.classList.contains("link-card")) return new DOMRect(0, 0, 320, 340);
      if (this.classList.contains("cm-link-chip")) return new DOMRect(100, 480, 80, 20);
      // Anything else measures nothing, as jsdom draws nothing.
      return new DOMRect();
    });
    try {
      expect(window.innerHeight).toBe(768);
      const { root } = await openNote(NOTE_HASH, false, createFakePlatform(), landing);
      const card = await hover(root, "Landing page");
      await waitFor(() => {
        expect(card.style.bottom).toBe("292px");
      });
      expect(card.style.top).toBe("");
    } finally {
      rect.mockRestore();
    }
  });

  it("Open in new tab opens the linked note in a new tab right of the shown one, shown, and closes the card", async () => {
    const { root } = await openNote(NOTE_HASH, false, createFakePlatform(), landing);
    const card = await hover(root, "Landing page");
    fireEvent.click(within(card).getByRole("button", { name: en["tabs.openInNew"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Landing%20page.md");
    });
    const strip = await screen.findByRole("tablist", { name: en["tabs.label"] });
    await waitFor(() => {
      expect(tabTitles(strip)).toEqual(["Website relaunch", "Landing page"]);
    });
    expect(within(strip).getByRole("tab", { name: "Landing page" })).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByRole("group", { name: en["link.card.label"].replace("{target}", "Landing page") })).toBeNull();
    await settle();
  });

  it("Open to the side opens it in a second pane where the window has room", async () => {
    const { root } = await openNote(NOTE_HASH, false, createFakePlatform(), landing);
    const card = await hover(root, "Landing page");
    fireEvent.click(within(card).getByRole("button", { name: en["tabs.openBeside"] }));
    const right = await screen.findByRole("region", { name: en["pane.right"] });
    await waitFor(() => {
      expect(tabTitles(within(right).getByRole("tablist"))).toEqual(["Landing page"]);
    });
    expect(tabTitles(within(screen.getByRole("region", { name: en["pane.left"] })).getByRole("tablist"))).toEqual(["Website relaunch"]);
    await settle();
  });

  it("a linked task's card opens its note at the task's line in a new tab", async () => {
    let row = task("Placeholder");
    const { root, core } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      row = present(Object.values(c.data.tasks).flat().find((r) => r.due !== null && r.status === "open"));
      c.data.linkPreviews["Landing page"] = { kind: "task", task: detailOf(row) };
    });
    const line = linkToDailyTask(core);
    const card = await hover(root, "Landing page");
    // In a note, where no details panel is: "Open note", then the two, then "Copy link".
    expect(buttons(card)).toEqual([en["detail.openNote"], en["tabs.openInNew"], en["tabs.openBeside"], en["link.copy"]]);
    fireEvent.click(within(card).getByRole("button", { name: en["tabs.openInNew"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe(`#/notes/daily/2026-11-25.md?line=${String(line)}`);
    });
    expect(tabTitles(await screen.findByRole("tablist", { name: en["tabs.label"] }))).toHaveLength(2);
    await settle();
  });

  it("a web link's card and an other file's card have no tab choices; a PDF's opens as its page in a new tab", async () => {
    const { root, core } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      c.data.linkPreviews["Q1 review"] = { kind: "web", address: "https://example.org/q1" };
      c.data.linkPreviews["Landing page"] = { kind: "file", path: "files/brief.zip" as NotePath, file_kind: "other" };
    });
    const web = await hover(root, "Q1 review");
    expect(buttons(web)).toEqual([en["link.card.openBrowser"]]);
    fireEvent.mouseOut(chipOf(root, "Q1 review"));
    await waitFor(() => {
      expect(web).not.toBeInTheDocument();
    });
    const other = await hover(root, "Landing page");
    expect(buttons(other)).toEqual([en["link.card.open"]]);
    fireEvent.mouseOut(chipOf(root, "Landing page"));
    await waitFor(() => {
      expect(other).not.toBeInTheDocument();
    });
    core.data.linkPreviews["Q1 review"] = { kind: "file", path: "files/brief.pdf" as NotePath, file_kind: "pdf" };
    core.data.links[`v-personal|${PROJECT_PATH}|Q1 review`] = { file: "files/brief.pdf" as NotePath };
    const pdf = await hover(root, "Q1 review");
    expect(buttons(pdf)).toEqual([en["link.card.open"], en["tabs.openInNew"], en["tabs.openBeside"]]);
    fireEvent.click(within(pdf).getByRole("button", { name: en["tabs.openInNew"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/files/brief.pdf");
    });
    await settle();
  });

  it("says so, and opens nothing, when the core resolves the link to nothing by then", async () => {
    const { root, core } = await openNote(NOTE_HASH, false, createFakePlatform(), landing);
    const card = await hover(root, "Landing page");
    // The note went meanwhile: the core now resolves the link to nothing.
    core.data.links = {};
    fireEvent.click(within(card).getByRole("button", { name: en["tabs.openBeside"] }));
    expect(await screen.findByText(en["task.linkMissing"].replace("{target}", "Landing page"))).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: en["pane.right"] })).toBeNull();
    expect(window.location.hash).toBe(NOTE_HASH);
    await settle();
  });

  it("the one field lists Open link in new tab and Open link to the side while the cursor is on a link to a place", async () => {
    // The chip's state says the link is to a note: a link the core resolves to nothing is no place (R-3.6.97).
    const { editor } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      c.data.linkStates["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", heading_found: null };
    });
    const command = (id: string) => contextCommands().find((c) => c.id === id);
    expect(command("open-link-in-new-tab")).toBeUndefined();
    const at = editor.state.doc.toString().indexOf("[[Landing page]]");
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(at + 3) });
    });
    await waitFor(() => {
      expect(command("open-link-in-new-tab")?.label).toBe(en["link.openInNewTab"]);
    });
    expect(command("open-link-beside")?.label).toBe(en["link.openBeside"]);
    act(() => {
      present(command("open-link-beside")).run();
    });
    const right = await screen.findByRole("region", { name: en["pane.right"] });
    await waitFor(() => {
      expect(tabTitles(within(right).getByRole("tablist"))).toEqual(["Landing page"]);
    });
    // Off the link they go.
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(0) });
    });
    await waitFor(() => {
      expect(command("open-link-in-new-tab")).toBeUndefined();
    });
    await settle();
  });

  it("the one field lists no link commands on a web link, a file that opens in the system's app, or a link to nothing", async () => {
    const { editor } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      c.data.linkStates["Landing page"] = { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page", heading_found: null };
      c.data.linkStates["files/brief.zip"] = { kind: "file", path: "files/brief.zip" as NotePath, file_kind: "other" };
    });
    const listed = () => contextCommands().some((c) => c.id === "open-link-in-new-tab" || c.id === "open-link-beside");
    act(() => {
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: "\nSee [the docs](https://example.com/docs), [[files/brief.zip]], ![[budget.xlsx]], [[Nowhere]].\n" } });
    });
    const text = () => editor.state.doc.toString();
    /** Puts the cursor inside `written`, and waits until the chips' states are in and the one field follows. */
    const rest = async (written: string, expected: boolean) => {
      act(() => {
        editor.dispatch({ selection: EditorSelection.cursor(text().indexOf(written) + 3) });
      });
      await waitFor(() => {
        expect(listed()).toBe(expected);
      });
    };
    // A link to a place lists them, so the others' absence is not the states still coming.
    await rest("[[Landing page]]", true);
    await rest("https://example.com/docs", false);
    await rest("[[Landing page]]", true);
    await rest("[[files/brief.zip]]", false);
    await rest("[[Landing page]]", true);
    await rest("![[budget.xlsx]]", false);
    await rest("[[Landing page]]", true);
    await rest("[[Nowhere]]", false);
    await settle();
  });
});

describe("R-3.6.99: the \"/\" menu", () => {
  const accept = acceptPick;
  /** Waits until the editor's text is saved, so no save lands while the test types in a dialog. */
  const saved = async (core: ReturnType<typeof createDemoCore>, editor: EditorView) => {
    await waitFor(
      () => {
        expect(core.data.notes[PROJECT_PATH]?.text).toBe(editor.state.doc.toString());
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
  };
  const labels = menuLabels;

  it("opens on a \"/\" at a line's start with every item, filters as you type, and runs the picked one in place of the \"/\"", async () => {
    const { root, editor } = await openNote();
    const before = editor.state.doc.toString();
    typeAtEnd(editor, "/");
    // R-3.6.99 as amended by R-3.6.102 (docs/proposals/notes-round.md step 2): Math after Diagram;
    // and by R-3.6.104 (step 5): Template last.
    await waitFor(() => {
      expect(labels(root)).toEqual(["Link…", "Link to a task…", "Task", "Heading 1", "Heading 2", "Heading 3", "Bulleted list", "Numbered list", "Quote", "Code block", "Diagram", "Math", "Table", "Date", "Template"]);
    });
    typeAtEnd(editor, "merm", false);
    await waitFor(() => {
      expect(labels(root)).toEqual(["Diagram"]);
    });
    await accept(editor);
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`${before}\n\`\`\`mermaid\n\n\`\`\``);
    });
  });

  it("leaves prose as typed: mid-word, a filter matching nothing, and a space close it", async () => {
    const { root, editor } = await openNote();
    const before = editor.state.doc.toString();
    typeAtEnd(editor, "and/or");
    typeAtEnd(editor, "/zzz");
    typeAtEnd(editor, "a / b");
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(labels(root)).toEqual([]);
    expect(editor.state.doc.toString()).toBe(`${before}\nand/or\n/zzz\na / b`);
  });

  it("stays shut in code", async () => {
    const { root, editor } = await openNote();
    typeAtEnd(editor, "```");
    typeAtEnd(editor, "/");
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(labels(root)).toEqual([]);
  });

  it("\"Link…\" opens the link picker in place of the \"/\"", async () => {
    const { root, editor } = await openNote();
    const before = editor.state.doc.toString();
    typeAtEnd(editor, "/");
    await waitFor(() => {
      expect(labels(root)[0]).toBe("Link…");
    });
    await accept(editor);
    expect(await screen.findByRole("dialog", { name: en["link.picker.title"] })).toBeInTheDocument();
    expect(editor.state.doc.toString()).toBe(`${before}\n`);
  });

  it("\"Link to a task…\" types `[[@` and opens the task suggestions", async () => {
    const { root, editor } = await openNote();
    const before = editor.state.doc.toString();
    typeAtEnd(editor, "/");
    await waitFor(() => {
      expect(labels(root)[1]).toBe("Link to a task…");
    });
    // CodeMirror takes a move 75 ms after the list shows (its `interactionDelay`).
    await act(() => new Promise((resolve) => setTimeout(resolve, 100)));
    act(() => {
      expect(moveCompletionSelection(true)(editor)).toBe(true);
    });
    await accept(editor);
    expect(editor.state.doc.toString()).toBe(`${before}\n[[@`);
    await waitFor(() => {
      expect(labels(root)).toContain("Pick a CMS");
    });
  });

  /** Types "/templ" at the end of the note, picks "Template" and waits for its picker; `template` expands to `text`. */
  const templatePicker = async (template: NotePath, text: string, cursor: number | null) => {
    const { root, editor, core } = await openNote(NOTE_HASH, false, createFakePlatform(), (c) => {
      c.data.templates = [{ vault: VAULT.id, path: template, title: "Meeting" }];
      c.data.templateTexts = { [template]: { text, cursor } };
    });
    const templateText = vi.spyOn(core, "templateText");
    const before = editor.state.doc.toString();
    typeAtEnd(editor, "/templ");
    await waitFor(() => {
      expect(labels(root)).toEqual(["Template"]);
    });
    await accept(editor);
    const dialog = await screen.findByRole("dialog", { name: en["template.insertTitle"] });
    return { editor, core, before, dialog, templateText };
  };

  it("\"Template\" picks a template and inserts the core's text for this note in place of the \"/\", the cursor where `{{cursor}}` was (R-3.6.104)", async () => {
    const template = "templates/Meeting.md" as NotePath;
    // `{{cursor}}` after non-ASCII text: the core's byte offset (13) is 10 UTF-16 units here.
    const text = "Agenda für ✓ \n- [ ] Notes\n";
    const { editor, core, before, dialog, templateText } = await templatePicker(template, text, new TextEncoder().encode("Agenda für ✓ ").length);
    await userEvent.click(await within(dialog).findByRole("option", { name: /Meeting/u }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`${before}\n${text}`);
    });
    expect(templateText).toHaveBeenCalledWith(VAULT.id, template, PROJECT_PATH);
    expect(editor.state.selection.main.head).toBe(before.length + 1 + "Agenda für ✓ ".length);
    expect(editor.hasFocus).toBe(true);
    await saved(core, editor);
  });

  it("\"Template\" inserts where the \"/\" was moved to by a change made while its picker was open (R-3.6.104)", async () => {
    const template = "templates/Meeting.md" as NotePath;
    const { editor, core, before, dialog } = await templatePicker(template, "Agenda", null);
    // An outside change (an agent's write, the other pane) lands above the "/" meanwhile.
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "Intro\n" } });
    });
    await userEvent.click(await within(dialog).findByRole("option", { name: /Meeting/u }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`Intro\n${before}\nAgenda`);
    });
    await saved(core, editor);
  });

  /** Types "Due: /date" on a new line, picks "Date" and waits for its dialog; the text before. */
  const dateOffTask = async () => {
    const opened = await openNote();
    const { root, editor, core } = opened;
    const before = editor.state.doc.toString();
    typeAtEnd(editor, "Due: /date");
    await waitFor(() => {
      expect(labels(root)).toEqual(["Date"]);
    });
    await accept(editor);
    await saved(core, editor);
    const dialog = await screen.findByRole("dialog", { name: en["slash.dateTitle"] });
    // Its date order loads as it opens (useTypedDateOrder): in before it is used.
    await settle();
    return { ...opened, before, dialog };
  };

  it("/date writes the picked date as YYYY-MM-DD off a task's line", async () => {
    const { editor, core, before, dialog } = await dateOffTask();
    fireEvent.change(within(dialog).getByLabelText(en["slash.dateTitle"]), { target: { value: "2026-12-24" } });
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueSave"] }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`${before}\nDue: 2026-12-24`);
    });
    await saved(core, editor);
  });

  it("/date writes the date where the \"/\" was moved to by a change made while its dialog was open", async () => {
    const { editor, core, before, dialog } = await dateOffTask();
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "Intro\n" } });
    });
    fireEvent.change(within(dialog).getByLabelText(en["slash.dateTitle"]), { target: { value: "2026-12-24" } });
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueSave"] }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`Intro\n${before}\nDue: 2026-12-24`);
    });
    await saved(core, editor);
  });

  it("/date off a task's line offers no \"No due date\": there is nothing to clear", async () => {
    const { editor, core, before, dialog } = await dateOffTask();
    // Regression (review): the task's "No due date" button showed here and did nothing.
    expect(within(dialog).queryByRole("button", { name: en["task.dueClear"] })).toBeNull();
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(editor.hasFocus).toBe(true);
    expect(editor.state.doc.toString()).toBe(`${before}\nDue: `);
    await saved(core, editor);
  });

  /** The fake can't parse a written note (fakeCore `write_note`): its reads get the real core's parse. */
  const parsedReads = (core: ReturnType<typeof createDemoCore>) => {
    const read = core.readNote.bind(core);
    vi.spyOn(core, "readNote").mockImplementation(async (vault, path) => {
      const doc = await read(vault, path);
      return { ...doc, parsed: coreParse(path, doc.text) };
    });
  };
  /** Types " /date" at the end of the note's first task's line and picks "Date"; its line. */
  const dateOnTask = async (root: ShadowRoot, editor: EditorView) => {
    const line = editor.state.doc.toString().split("\n").findIndex((l) => l.startsWith("- [ ] ")) + 1;
    const at = editor.state.doc.line(line).to;
    act(() => {
      editor.dispatch({ changes: { from: at, insert: " /" }, selection: EditorSelection.cursor(at + 2), userEvent: "input.type" });
    });
    for (const ch of "date") {
      act(() => {
        const pos = editor.state.selection.main.head;
        editor.dispatch({ changes: { from: pos, insert: ch }, selection: EditorSelection.cursor(pos + 1), userEvent: "input.type" });
      });
    }
    await waitFor(() => {
      expect(labels(root)).toEqual(["Date"]);
    });
    await accept(editor);
    return line;
  };

  it("/date on a task's line opens on its due date, and \"No due date\" clears it", async () => {
    const { root, editor, core } = await openNote();
    parsedReads(core);
    const line = await dateOnTask(root, editor);
    const dialog = await screen.findByRole("dialog", { name: en["task.dueTitle"] });
    await settle();
    // Regression (review): it opened empty, and its "No due date" cleared nothing.
    expect(within(dialog).getByLabelText<HTMLInputElement>(en["task.dueTitle"]).value).not.toBe("");
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueClear"] }));
    await waitFor(() => {
      expect(core.applied.flatMap((a) => a.ops).find((op) => op.kind === "set_due")).toMatchObject({ kind: "set_due", due: null, task: { line } });
    });
    expect(editor.hasFocus).toBe(true);
  });

  it("/date on a task's line sets its due date through the core", async () => {
    const { root, editor, core } = await openNote();
    // The dialog opens once the saved note is read back.
    parsedReads(core);
    const line = await dateOnTask(root, editor);
    await saved(core, editor);
    // The fake can't parse a written note (fakeCore `write_note`): it gets the real core's parse.
    const stored = present(core.data.notes[PROJECT_PATH]);
    core.data.notes[PROJECT_PATH] = { ...stored, parsed: coreParse(PROJECT_PATH, stored.text) };
    const dialog = await screen.findByRole("dialog", { name: en["task.dueTitle"] });
    // Its date order loads as it opens (useTypedDateOrder): in before it is used.
    await settle();
    fireEvent.change(within(dialog).getByLabelText(en["task.dueTitle"]), { target: { value: "2026-12-24" } });
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueSave"] }));
    await waitFor(() => {
      expect(core.applied.flatMap((a) => a.ops).find((op) => op.kind === "set_due")).toMatchObject({ kind: "set_due", due: "2026-12-24", task: { line } });
    });
  });
});

describe("R-3.6.100: Copy link and drag to link", () => {
  it("copies the note's link from its … menu and says so", async () => {
    const user = userEvent.setup();
    await openNote();
    await user.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
    await user.click(screen.getByRole("menuitem", { name: en["link.copy"] }));
    expect(await screen.findByText(en["link.copied"])).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe("[[index]]");
  });

  it("says the link couldn't be copied when the core can't write it, never that it was", async () => {
    const user = userEvent.setup();
    const { core } = await openNote();
    core.failNext("linkFor", new CoreError("io"));
    await user.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
    await user.click(screen.getByRole("menuitem", { name: en["link.copy"] }));
    expect(await screen.findByText(en["link.copyFailed"])).toBeInTheDocument();
    expect(screen.queryByText(en["link.copied"])).toBeNull();
  });

  it("says the link couldn't be copied where there is no clipboard (outside a secure context)", async () => {
    const user = userEvent.setup();
    await openNote();
    const clipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true });
    try {
      await user.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
      await user.click(screen.getByRole("menuitem", { name: en["link.copy"] }));
      expect(await screen.findByText(en["link.copyFailed"])).toBeInTheDocument();
      expect(screen.queryByText(en["link.copied"])).toBeNull();
    } finally {
      if (clipboard === undefined) Reflect.deleteProperty(navigator, "clipboard");
      else Object.defineProperty(navigator, "clipboard", clipboard);
    }
  });

  /** A drop onto the note's text, of a note or task dragged to be linked. */
  const dropLink = (editor: EditorView, source: object) => {
    const raw = JSON.stringify(source);
    const dataTransfer = { types: [LINK_DRAG], files: [], dropEffect: "none", getData: (type: string) => (type === LINK_DRAG ? raw : "") };
    act(() => {
      fireEvent.dragOver(editor.contentDOM, { dataTransfer });
      fireEvent.drop(editor.contentDOM, { dataTransfer });
    });
    return dataTransfer;
  };

  it("links a note dropped onto the text where it lands, moving nothing", async () => {
    const { editor, core } = await openNote();
    const end = editor.state.doc.length;
    // jsdom lays nothing out: the drop lands at the text's end, as a browser would measure it.
    vi.spyOn(editor, "posAtCoords").mockReturnValue(end);
    const data = dropLink(editor, { kind: "note", vault: "v-personal", path: "Plans/Q1 plan.md" });
    expect(data.dropEffect).toBe("link");
    await waitFor(() => {
      expect(editor.state.doc.toString().slice(end)).toBe("[[Q1 plan]]");
    });
    // Nothing moved: no op but the save of the text.
    expect(core.applied.flatMap((a) => a.ops).filter((op) => op.kind !== "write_note")).toEqual([]);
  });

  it("puts the link at the cursor when the text changed while the core wrote it", async () => {
    const { editor, core } = await openNote();
    vi.spyOn(editor, "posAtCoords").mockReturnValue(editor.state.doc.length);
    let write: (link: string) => void = () => undefined;
    vi.spyOn(core, "linkFor").mockReturnValue(
      new Promise((resolve) => {
        write = resolve;
      }),
    );
    dropLink(editor, { kind: "note", vault: "v-personal", path: "Plans/Q1 plan.md" });
    // Typed on meanwhile: the drop point may be inside other text now.
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "See " }, selection: EditorSelection.cursor(4), userEvent: "input.type" });
    });
    await act(async () => {
      write("[[Q1 plan]]");
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(editor.state.doc.toString().startsWith("See [[Q1 plan]]")).toBe(true);
    });
  });

  it("gives a dropped task without an id one, and a new revision so it shows everywhere", async () => {
    const { editor, core } = await openNote();
    vi.spyOn(editor, "posAtCoords").mockReturnValue(editor.state.doc.length);
    const at = { vault: "v-personal" as VaultId, path: "Inbox.md" as NotePath, line: 3, id: null };
    core.result = () => ({ ...okResult(), task: { ...at, id: "t-9z9z" as TaskId } });
    // The backlinks are asked for again on each revision.
    await settle();
    const backlinks = vi.spyOn(core, "backlinks");
    dropLink(editor, { kind: "task", task: at });
    await waitFor(() => {
      expect(editor.state.doc.toString().endsWith("[[@t-9z9z]]")).toBe(true);
    });
    // Regression (review): the drop gave the id but no new revision.
    await waitFor(() => {
      expect(backlinks).toHaveBeenCalled();
    });
  });

  it("says a note from another vault can't be linked here, and changes nothing", async () => {
    const { editor } = await openNote();
    const before = editor.state.doc.toString();
    dropLink(editor, { kind: "note", vault: "v-team", path: "Elsewhere.md" });
    expect(await screen.findByText(en["link.otherVault"])).toBeInTheDocument();
    expect(editor.state.doc.toString()).toBe(before);
  });
});

describe("R-3.6.106: note embeds in the editor", () => {
  const EMBEDS = "# Embeds\n\nIntro\n\n![[Plan#Goals]]\n\nSee ![[Plan]] inline.\n\nEnd\n";
  const open = () =>
    openNote("#/notes/Embeds.md", false, createFakePlatform(), (c) => {
      c.data.notes["Embeds.md"] = { text: EMBEDS, parsed: coreParse("Embeds.md", EMBEDS), hash: "h-embeds" };
      c.data.embeds["Plan#Goals"] = noteEmbed("Plan.md", "Plan", "Ship it.\n", { heading: "Goals", line: 8, start_line: 10 });
      c.data.linkStates["Plan"] = { kind: "note", path: "Plan.md" as NotePath, title: "Plan", heading_found: null };
    });
  const group = (root: ShadowRoot) => [...root.querySelectorAll<HTMLElement>("[role=group]")].find((g) => g.getAttribute("aria-label") === en["embed.label"].replace("{title}", "Plan › Goals"));

  it("draws an embed alone on its line as the section, read-only, and one in a sentence as a chip", async () => {
    const { root } = await open();
    await waitFor(() => {
      expect(group(root)?.textContent).toContain("Ship it.");
    });
    const chip = present([...root.querySelectorAll<HTMLElement>(".cm-link-chip:not(.note-embed__title)")].find((c) => c.dataset["kind"] === "embed"));
    expect(chip).toHaveAttribute("aria-label", en["link.chip.note"].replace("{text}", "Plan"));
    // Nothing in the drawn note is the editor's text.
    expect(present(group(root)).closest("[contenteditable=false]")).not.toBeNull();
  });

  it("opens the note at the section's heading from Open", async () => {
    const { root } = await open();
    const frame = await waitFor(() => present(group(root)));
    const button = present([...frame.querySelectorAll("button")].find((b) => b.textContent === en["embed.open"]));
    fireEvent.click(button);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Plan.md?line=8");
    });
  });

  it("shows the link's preview card on a pause over its header (R-3.6.97)", async () => {
    const { root, core } = await open();
    core.data.linkPreviews["Plan"] = { kind: "note", path: "Plan.md" as NotePath, title: "Plan", folder: null, lines: [[{ kind: "text", text: "The plan's first line" }]] };
    const frame = await waitFor(() => present(group(root)));
    fireEvent.mouseOver(present(frame.querySelector(".note-embed__title")));
    const card = await screen.findByRole("group", { name: en["link.card.label"].replace("{target}", "Plan") }, { timeout: 2000 });
    expect(card).toHaveTextContent("The plan's first line");
  });

  it("follows its note: a new revision asks again and draws the new text", async () => {
    const { root, core } = await open();
    await waitFor(() => {
      expect(group(root)?.textContent).toContain("Ship it.");
    });
    core.data.embeds["Plan#Goals"] = noteEmbed("Plan.md", "Plan", "Ship it twice.\n", { heading: "Goals", line: 8 });
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-personal" as VaultId, paths: ["Plan.md" as NotePath] });
    });
    await waitFor(() => {
      expect(group(root)?.textContent).toContain("Ship it twice.");
    });
  });
});

describe("§Q6: a @project(key) naming no project asks when the cursor leaves its line", () => {
  // docs/proposals/open-vaults-and-unknown-projects.md §Q6 (owner, 2026-12-26: "Ask on leaving the
  // line"), §Q8 (the name asked, prefilled with the key, which the project keeps).
  const PATH = "Errands.md" as NotePath;
  const TEXT = "# Errands\n\n- [ ] Call Bob @project(acme)\n- [ ] Fix the site @project(website)\nSome text\n";
  const openErrands = () =>
    openNote("#/notes/Errands.md", false, createFakePlatform(), (core) => {
      core.data.notes[PATH] = { text: TEXT, parsed: coreParse(PATH, TEXT), hash: "h-errands" };
    });
  const moveTo = (editor: EditorView, line: number) => {
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(editor.state.doc.line(line).from + 2) });
    });
  };
  const ACME = "Create project “acme”?";

  it("asks nothing for a token naming a project, nor while the cursor stays on the line", async () => {
    const { editor, core } = await openErrands();
    moveTo(editor, 4);
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(editor.state.doc.line(4).from + 5) });
    });
    moveTo(editor, 5);
    await settle();
    expect(screen.queryByRole("dialog", { name: ACME })).toBeNull();
    expect(core.applied).toHaveLength(0);
  });

  it("waits for the note to rest: Enter and typing on neither loses the text nor answers the question (review app-ui-editor#2)", async () => {
    const { editor, core } = await openErrands();
    moveTo(editor, 3);
    // Enter at the end of the token's line, then typing on at once, a space included.
    act(() => {
      const end = editor.state.doc.line(3).to;
      editor.dispatch({ changes: { from: end, insert: "\n" }, selection: EditorSelection.cursor(end + 1) });
    });
    await settle();
    for (const ch of "- [ ] Buy milk ") {
      act(() => {
        const at = editor.state.selection.main.head;
        editor.dispatch({ changes: { from: at, insert: ch }, selection: EditorSelection.cursor(at + 1) });
      });
      await settle();
      expect(screen.queryByRole("dialog", { name: ACME })).toBeNull();
    }
    expect(editor.state.doc.line(4).text).toBe("- [ ] Buy milk ");
    // At rest, it asks; nothing was made meanwhile.
    expect(await screen.findByRole("dialog", { name: ACME })).toBeInTheDocument();
    expect(core.applied.flatMap((a) => a.ops).filter((op) => op.kind === "create_project")).toEqual([]);
  });

  it("asks nothing once the cursor is back on the line before the note rests", async () => {
    const { editor } = await openErrands();
    moveTo(editor, 3);
    moveTo(editor, 5);
    moveTo(editor, 3);
    await new Promise((resolve) => setTimeout(resolve, PROJECT_ASK_REST_MS + 100));
    await settle();
    expect(screen.queryByRole("dialog", { name: ACME })).toBeNull();
  });

  it("Don't add a project takes the token off that task through the core, and the line isn't asked about again", async () => {
    const { editor, core } = await openErrands();
    moveTo(editor, 3);
    moveTo(editor, 5);
    const asked = await screen.findByRole("dialog", { name: ACME });
    expect(within(asked).getByRole("textbox", { name: en["project.createName"] })).toHaveValue("acme");
    await userEvent.click(within(asked).getByRole("button", { name: en["project.createNo"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([{ kind: "update_task", task: { vault: VAULT.id, path: PATH, line: 3, id: null }, changes: [{ kind: "remove", key: "project" }] }]);
    });
    moveTo(editor, 3);
    moveTo(editor, 5);
    await settle();
    expect(screen.queryByRole("dialog", { name: ACME })).toBeNull();
  });

  it("Create project makes it under the name given, keeping the token's value as its key; Cancel asks again only once the line changes", async () => {
    const { editor, core } = await openErrands();
    moveTo(editor, 3);
    moveTo(editor, 1);
    const asked = await screen.findByRole("dialog", { name: ACME });
    await userEvent.click(within(asked).getByRole("button", { name: en["capture.cancel"] }));
    moveTo(editor, 3);
    moveTo(editor, 1);
    await settle();
    expect(screen.queryByRole("dialog", { name: ACME })).toBeNull();
    // The line changed: asked again.
    act(() => {
      const line = editor.state.doc.line(3);
      editor.dispatch({ changes: { from: line.to, insert: " today" }, selection: EditorSelection.cursor(line.to + 6) });
    });
    moveTo(editor, 1);
    const again = await screen.findByRole("dialog", { name: ACME });
    const name = within(again).getByRole("textbox", { name: en["project.createName"] });
    await userEvent.clear(name);
    await userEvent.type(name, "Acme Inc.");
    await userEvent.click(within(again).getByRole("button", { name: en["project.createYes"] }));
    await waitFor(() => {
      expect(core.applied.flatMap((a) => a.ops)).toContainEqual({ kind: "create_project", name: "Acme Inc.", folder: "", key: "acme" });
    });
    expect(core.data.projects.find((p) => p.title === "Acme Inc.")?.key).toBe("acme");
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "Acme Inc."))).toBeInTheDocument();
  });
});
