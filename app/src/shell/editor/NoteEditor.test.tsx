import { cssRule } from "../../test/css";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { startCompletion } from "@codemirror/autocomplete";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, TaskId, VaultId } from "../../core/types";
import { App } from "../../App";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, demoConflict, PROJECT_PATH, websiteNote, withAgents } from "../../test/demoData";
import { detailOf, keyOf, okResult, refOf, task } from "../../test/fakeCore";
import { coreParse } from "../../test/coreParse";
import { NoteBuilder } from "../../test/noteBuilder";
import { createFakePlatform, present, renderApp, type FakePlatform } from "../../test/render";
import { settle } from "../../test/settle";
import { ERROR_MESSAGES } from "../errors";
import { freshModel } from "./editorFormat";
import { linkContext } from "../linkContext";
import { SAVE_DELAY_MS } from "./NoteEditor";

// The demo project is a folder whose note is its index.md (R-3.1.36,
// docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
const NOTE_HASH = "#/notes/projects/Website%20relaunch/index.md";

/** Adds `[[Nowhere]]`, a link the core can't resolve, to the open note and finds it. */
async function missingLink(editor: EditorView, root: ShadowRoot): Promise<HTMLElement> {
  act(() => {
    editor.dispatch({ changes: { from: editor.state.doc.length, insert: "\nSee [[Nowhere]].\n" }, selection: EditorSelection.cursor(0) });
  });
  return waitFor(() => {
    const found = [...root.querySelectorAll<HTMLElement>(".cm-link")].find((l) => l.textContent === "[[Nowhere]]");
    if (found === undefined) throw new Error("no link");
    return found;
  });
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
    expect([...root.querySelectorAll(".cm-link")].map((l) => l.textContent)).toContain("[[Landing page]]");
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
    core.data.details[keyOf(ref)] = detailOf(task("Draft copy", { ...ref, blocking: true }), { blocks: [{ id: null, path: PROJECT_PATH, line: 1, title: "Launch", status: "open" }] });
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
          core.data.details[keyOf(refOf(row))] = detailOf(row, { blocks: [{ id: null, path: PROJECT_PATH, line: 1, title: "Launch", status: "open" }] });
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
    const link = [...root.querySelectorAll<HTMLElement>(".cm-link")].find((l) => l.textContent === "[[Landing page]]");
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
    const daily = new NoteBuilder("daily/2026-11-25.md", "2026-11-25")
      .heading(1, "2026-11-25")
      .blank()
      .task({ title: ["Call the printer"] })
      .task({ title: ["Send the invoice"] })
      .build();
    core.data.notes["daily/2026-11-25.md"] = { ...daily, hash: "h-daily" };
    const line = present(daily.parsed.tasks[1]).location.line;
    core.data.links[`v-personal|${PROJECT_PATH}|Landing page`] = { task: ["daily/2026-11-25.md" as NotePath, 1] };
    await ctrlClickLandingPage(root, `#/notes/daily/2026-11-25.md?line=${String(line)}`);
  });

  it("R-3.6.19: opens a linked task's note at its top when that note can't be read", async () => {
    const { root, core } = await openNote();
    core.data.links[`v-personal|${PROJECT_PATH}|Landing page`] = { task: ["daily/2026-11-25.md" as NotePath, 0] };
    await ctrlClickLandingPage(root, "#/notes/daily/2026-11-25.md");
  });

  it("stays on the note when the core resolves a link to nothing", async () => {
    const { root } = await openNote();
    const link = [...root.querySelectorAll<HTMLElement>(".cm-link")].find((l) => l.textContent === "[[Q1 review]]");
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
    core.data.vaults = [...core.data.vaults, { id: "v-team" as VaultId, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"] }];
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
