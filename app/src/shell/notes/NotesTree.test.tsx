// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { ContentHash, NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import fr from "../../i18n/locales/fr-FR.json";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import { coreWasm } from "../../test/coreParse";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { vaultSummary } from "../../test/fakeCore";
import { folder } from "../../test/fakeFolders";
import { NoteBuilder } from "../../test/noteBuilder";
import { createFakePlatform, present, renderApp, spokenText, toggleOf } from "../../test/render";
import { settle } from "../../test/settle";
import { saveOpenEditors } from "../editor/openEditor";
import { revealInTree } from "./reveal";
import { keepUnsaved, takeUnsaved, type Unsaved } from "../editor/unsaved";
import type * as ToastModule from "../Toast";
import type { ToastMessage } from "../Toast";

// 06 "Notes tree" (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).

// pdf.js needs a worker and a canvas, which jsdom lacks: a PDF opened from the tree (R-3.6.63)
// gets a stand-in of three blank pages.
vi.mock("../attachments/pdf", () => ({
  openPdf: () => Promise.resolve({ pages: 3, render: () => Promise.resolve(), destroy: () => undefined }),
}));

// Every toast shown, in order: the region shows only the last of those shown at once.
const toasted = vi.hoisted(() => [] as string[]);
vi.mock("../Toast", async (importOriginal) => {
  const actual = await importOriginal<typeof ToastModule>();
  const recording = new WeakMap<(message: ToastMessage) => void, (message: ToastMessage) => void>();
  const useToast = () => {
    const show = actual.useToast();
    let record = recording.get(show);
    if (record === undefined) {
      record = (message: ToastMessage) => {
        toasted.push(message.text);
        show(message);
      };
      recording.set(show, record);
    }
    return record;
  };
  return { ...actual, useToast };
});

const at = (hash: string) => {
  window.location.hash = hash;
};

afterEach(() => {
  window.localStorage.clear();
});

async function sidebarTree(setup?: (core: ReturnType<typeof createDemoCore>) => void) {
  at("#/notes");
  const core = createDemoCore({ conflicts: false });
  setup?.(core);
  const view = renderApp({ core });
  const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
  await within(tree).findByRole("treeitem", { name: "Inbox" });
  return { ...view, tree };
}

/** Clicks the toast's Undo: the core undoes once, and nothing new is applied. */
async function undoesOnce(toast: HTMLElement, core: ReturnType<typeof createDemoCore>) {
  const change = core.applied.length;
  await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
  await waitFor(() => {
    expect(core.undone).toHaveLength(1);
  });
  expect(core.applied).toHaveLength(change);
}

/** The Website relaunch project's Notes tab: the tree of its folder. */
async function projectTree() {
  at("#/projects/website?tab=notes");
  renderApp({ core: createDemoCore({ conflicts: false }) });
  const tree = await screen.findByRole("tree", { name: "Website relaunch" });
  await within(tree).findByRole("treeitem", { name: "Research" });
  return tree;
}

const focus = (element: HTMLElement) => {
  act(() => {
    element.focus();
  });
};
const item = (tree: HTMLElement, name: string) => within(tree).getByRole("treeitem", { name });
const names = (tree: HTMLElement) => within(tree).queryAllByRole("treeitem").map((r) => r.querySelector(".tree__name")?.textContent);

describe("R-3.6.41, R-3.6.42: the notes tree in the sidebar", () => {
  // The projects folder is listed like any folder now (it was left out; docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
  it("shows the vault's folders first, then its notes, with the projects folder and without views/", async () => {
    const { tree } = await sidebarTree();
    expect(names(tree)).toEqual(["daily", "projects", "Work", "Inbox", "Landing page", "Meeting notes"]);
    expect(item(tree, "daily")).toHaveAttribute("aria-expanded", "false");
    // The Notes place points to the tree rather than listing notes again
    // (was a list of every note before the decision above).
    expect(screen.getByRole("heading", { name: en["notes.pickTitle"] })).toBeInTheDocument();
  });

  it("opens and closes a folder, remembers it on this device, and opens a note on click", async () => {
    const { tree, unmount } = await sidebarTree();
    await userEvent.click(item(tree, "daily"));
    expect(item(tree, "daily")).toHaveAttribute("aria-expanded", "true");
    expect(item(tree, "2026-11-25")).toHaveAttribute("aria-level", "2");
    await userEvent.click(item(tree, "2026-11-25"));
    expect(window.location.hash).toBe("#/notes/daily/2026-11-25.md");
    unmount();
    at("#/notes");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    const again = await screen.findByRole("tree", { name: en["nav.notes"] });
    expect(await within(again).findByRole("treeitem", { name: "2026-11-25" })).toBeInTheDocument();
    await userEvent.click(item(again, "daily"));
    expect(within(again).queryByRole("treeitem", { name: "2026-11-25" })).toBeNull();
  });

  it("moves with the arrow keys, opens with Enter, and renames with F2", async () => {
    const { tree, core } = await sidebarTree();
    focus(item(tree, "daily"));
    await userEvent.keyboard("{ArrowRight}");
    expect(item(tree, "daily")).toHaveAttribute("aria-expanded", "true");
    await userEvent.keyboard("{ArrowRight}");
    expect(item(tree, "2026-11-25")).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(item(tree, "daily")).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(item(tree, "daily")).toHaveAttribute("aria-expanded", "false");
    // Past "projects", listed since docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md.
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}");
    expect(item(tree, "Inbox")).toHaveFocus();
    expect(item(tree, "Inbox")).toHaveAttribute("tabindex", "0");
    await userEvent.keyboard("{End}");
    expect(item(tree, "Meeting notes")).toHaveFocus();
    await userEvent.keyboard("{Home}{ArrowUp}");
    expect(item(tree, "daily")).toHaveFocus();
    await userEvent.keyboard("{End}{Enter}");
    expect(window.location.hash).toBe("#/notes/Meeting%20notes.md");
    focus(item(tree, "Landing page"));
    await userEvent.keyboard("{F2}");
    const dialog = screen.getByRole("dialog", { name: "Rename “Landing page”" });
    const name = within(dialog).getByRole("textbox", { name: en["notes.name"] });
    expect(name).toHaveValue("Landing page");
    await userEvent.clear(name);
    await userEvent.type(name, "Home page{Enter}");
    // The name as typed; the core makes it portable (R-3.6.42).
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_note_as", path: "Landing page.md", name: "Home page" }]);
    // R-3.6.41, R-3.6.42: the row shows the file name, which is what Rename changes
    // (docs/decisions/2026-11-27-file-names-and-headings-change-independently.md).
    await waitFor(() => {
      expect(core.applied).toHaveLength(1);
    });
    await userEvent.click(await within(tree).findByRole("treeitem", { name: "Home page" }));
    expect(window.location.hash).toBe("#/notes/Home%20page.md");
    expect(within(tree).queryByRole("treeitem", { name: "Landing page" })).toBeNull();
  });

  it("shows notes by their file name and prefills Rename with it, not the title (R-3.6.41, R-3.6.42)", async () => {
    // The file name and the heading change independently, so the tree shows file names
    // (docs/decisions/2026-11-27-file-names-and-headings-change-independently.md, superseding
    // the shown title of docs/decisions/2026-11-27-renames-keep-project-keys-and-note-titles-new-projects-write.md,
    // which offered "Daily 25 Nov" here).
    const { tree } = await sidebarTree();
    await userEvent.click(item(tree, "daily"));
    expect(within(tree).queryByRole("treeitem", { name: "Daily 25 Nov" })).toBeNull();
    focus(item(tree, "2026-11-25"));
    await userEvent.keyboard("{F2}");
    const dialog = screen.getByRole("dialog", { name: "Rename “2026-11-25”" });
    expect(within(dialog).getByRole("textbox", { name: en["notes.name"] })).toHaveValue("2026-11-25");
  });

  it("filters notes by their file name (R-3.6.41)", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("2026");
    expect(await within(tree).findByRole("treeitem", { name: "2026-11-25" })).toBeInTheDocument();
    expect(within(tree).queryByRole("treeitem", { name: "Inbox" })).toBeNull();
  });

  it("saves the open note before renaming it from the tree, then follows it (E13)", async () => {
    const { tree, core } = await sidebarTree((c) => {
      c.data.notes["Landing page.md"] = { ...new NoteBuilder("Landing page.md", "Landing page").heading(1, "Landing page").build(), hash: "h-landing" };
    });
    at("#/notes/Landing%20page.md");
    const editor = await waitFor(() => {
      const root = document.querySelector<HTMLElement>(".note__editor")?.shadowRoot;
      const content = root?.querySelector<HTMLElement>(".cm-content");
      if (content === null || content === undefined) throw new Error("editor not ready");
      return content;
    });
    expect(item(tree, "Landing page")).toHaveAttribute("aria-current", "page");
    const view = present(EditorView.findFromDOM(editor));
    act(() => {
      view.dispatch({ changes: { from: 0, insert: "Typed. " } });
    });
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.rename"] }));
    const name = screen.getByRole("textbox", { name: en["notes.name"] });
    await userEvent.clear(name);
    await userEvent.type(name, "Home page{Enter}");
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Home%20page.md");
    });
    const kinds = core.applied.map((a) => a.ops.map((o) => (o.kind === "write_note" ? `write_note ${o.path}` : o.kind)).join());
    // The typed text is saved to the note before the rename, and nothing writes the old path after.
    expect(kinds).toEqual(["write_note Landing page.md", "rename_note_as"]);
  });

  it("moves through a row's menu with the arrow keys and closes it with Escape, as a task row's menu does", async () => {
    const { tree } = await sidebarTree();
    fireEvent.contextMenu(item(tree, "Work"));
    const menu = screen.getByRole("menu");
    const entries = within(menu).getAllByRole("menuitem");
    expect(entries[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(entries[1]).toHaveFocus();
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(entries.at(-1)).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(item(tree, "Work")).toHaveFocus();
  });

  it("marks the open note only in its own vault's tree (R-3.6.41)", async () => {
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, vaultSummary(team, "Team")];
    core.data.folders = [...core.data.folders, folder(team, "", ["Inbox"])];
    at("#/notes/Inbox.md?vault=v-personal");
    renderApp({ core });
    const personal = await screen.findByRole("tree", { name: "Personal" });
    const teamTree = screen.getByRole("tree", { name: "Team" });
    await waitFor(() => {
      expect(item(personal, "Inbox")).toHaveAttribute("aria-current", "page");
    });
    expect(item(teamTree, "Inbox")).not.toHaveAttribute("aria-current");
  });

  it("leaves a deleted open note", async () => {
    const { tree, core } = await sidebarTree();
    at("#/notes/Landing%20page.md");
    await waitFor(() => {
      expect(item(tree, "Landing page")).toHaveAttribute("aria-current", "page");
    });
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.delete"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["notes.delete"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes");
    });
    expect(core.applied.map((a) => a.ops[0]?.kind)).toEqual(["delete_note"]);
  });

  it.each([
    ["deleting", en["notes.delete"], "delete_note"],
    ["renaming", en["notes.rename"], "rename_note_as"],
  ] as const)(
    "saves the text a closed editor of a note couldn't save before %s it, so closing the window never writes the old path again (E13)",
    async (_name, action, kind) => {
      const { tree, core } = await sidebarTree();
      const vault = "v-personal" as VaultId;
      const path = "Landing page.md" as NotePath;
      // Kept as sharedNote.ts keeps it: written through the core again when tried.
      keepUnsaved(vault, path, { text: "Typed", expected: "h1" as ContentHash }, async (kept) => {
        await core.applyOps(vault, [{ kind: "write_note", vault, path, expected: kept.expected, text: kept.text }]);
      });
      fireEvent.contextMenu(item(tree, "Landing page"));
      await userEvent.click(screen.getByRole("menuitem", { name: action }));
      if (kind === "rename_note_as") {
        const name = screen.getByRole("textbox", { name: en["notes.name"] });
        await userEvent.clear(name);
        await userEvent.type(name, "Home page{Enter}");
      } else {
        await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: action }));
      }
      const kinds = () => core.applied.map((a) => a.ops.map((o) => (o.kind === "write_note" ? `write_note ${o.path}` : o.kind)).join());
      await waitFor(() => {
        expect(kinds()).toEqual(["write_note Landing page.md", kind]);
      });
      // Nothing is kept any more, so Cmd+W writes nothing to the path the note has left.
      expect(await saveOpenEditors()).toBe(true);
      expect(kinds()).toEqual(["write_note Landing page.md", kind]);
    },
  );

  it("refuses to delete a note whose kept text can't be saved, and keeps the text (E13)", async () => {
    const { tree, core } = await sidebarTree();
    const vault = "v-personal" as VaultId;
    const path = "Landing page.md" as NotePath;
    const kept: Unsaved = { text: "Typed", expected: "h1" as ContentHash };
    keepUnsaved(vault, path, kept, () => Promise.reject(new CoreError("io")));
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.delete"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["notes.delete"] }));
    expect(await screen.findByText(en["notes.failed"].replace("{name}", "Landing page").replace("{reason}", en["error.io"]))).toBeInTheDocument();
    expect(core.applied).toEqual([]);
    expect(takeUnsaved(vault, path)).toEqual(kept);
  });

  it("says once that a note whose closed editor's text can't be saved can't be deleted (E13)", async () => {
    at("#/notes/Landing%20page.md");
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    const host = await waitFor(() => present(document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-editor")), {
      timeout: 3000,
    });
    const editor = present(EditorView.findFromDOM(host));
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "Keep " } });
    });
    // The editor's last save fails as it closes: the text is kept, and its toast says so.
    core.failNext("applyOps", new CoreError("io"));
    act(() => {
      at("#/notes");
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    const leftUnsaved = en["editor.leftUnsaved"].replace("{title}", "Landing page").replace("{reason}", en["error.io"]);
    expect(await screen.findByText(leftUnsaved)).toBeInTheDocument();
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    // The kept text still can't be saved when the note is deleted: the tree's toast is the one message.
    core.failNext("applyOps", new CoreError("io"));
    toasted.length = 0;
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.delete"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["notes.delete"] }));
    expect(await screen.findByText(en["notes.failed"].replace("{name}", "Landing page").replace("{reason}", en["error.io"]))).toBeInTheDocument();
    await settle();
    expect(toasted).toEqual([en["notes.failed"].replace("{name}", "Landing page").replace("{reason}", en["error.io"])]);
    expect(core.applied).toEqual([]);
    expect(takeUnsaved("v-personal" as VaultId, "Landing page.md" as NotePath)?.text).toMatch(/^Keep /);
  });

  it("makes a new note at the top or in a folder, and opens it", async () => {
    const { tree, core } = await sidebarTree();
    await userEvent.click(screen.getByRole("button", { name: en["notes.new"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.newNote"] }));
    await userEvent.type(screen.getByRole("textbox", { name: en["notes.name"] }), "Ideas{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_note", folder: "", name: "Ideas" }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Ideas.md");
    });
    fireEvent.contextMenu(item(tree, "Work"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.newNote"] }));
    expect(screen.getByRole("dialog", { name: "New note in Work" })).toBeInTheDocument();
    await userEvent.type(screen.getByRole("textbox", { name: en["notes.name"] }), "Budget{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_note", folder: "Work", name: "Budget" }]);
    // The folder opens to show it.
    expect(await within(tree).findByRole("treeitem", { name: "Budget" })).toHaveAttribute("aria-level", "2");
  });

  it("makes a new folder from a folder's menu, open", async () => {
    const { tree, core } = await sidebarTree();
    await userEvent.click(within(item(tree, "Work")).getByRole("button", { name: "Actions for Work" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.newFolder"] }));
    const save = screen.getByRole("button", { name: en["notes.save"] });
    expect(save).toBeDisabled();
    await userEvent.type(screen.getByRole("textbox", { name: en["notes.name"] }), "Clients{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_folder", path: "Work/Clients" }]);
    // The folder is stored with its index.md and shown open; the index.md has no row of its own,
    // a click on the folder opens it (R-3.6.41, docs/spec/06-ux.md "Notes tree", assumed
    // 2026-11-27; it used to be listed as "index").
    await waitFor(() => {
      expect(item(tree, "Clients")).toHaveAttribute("aria-expanded", "true");
    });
    expect(within(tree).queryByRole("treeitem", { name: "index" })).toBeNull();
    await userEvent.click(item(tree, "Clients"));
    expect(window.location.hash).toBe("#/notes/Work/Clients/index.md");
  });

  it("opens a folder's index.md on a click or Enter and marks the folder; its chevron opens and closes it (R-3.6.41)", async () => {
    // docs/spec/06-ux.md "Notes tree" (assumed 2026-11-27, not confirmed).
    const { tree } = await sidebarTree();
    await userEvent.click(toggleOf(item(tree, "projects")));
    const website = await within(tree).findByRole("treeitem", { name: /^Website relaunch/ });
    expect(website).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(website);
    expect(window.location.hash).toBe(`#/notes/${encodeURI(PROJECT_PATH)}`);
    // The click opened the note, not the folder; the folder row is the open note's row.
    expect(website).toHaveAttribute("aria-expanded", "false");
    await waitFor(() => {
      expect(website).toHaveAttribute("aria-current", "page");
    });
    await userEvent.click(toggleOf(website));
    expect(website).toHaveAttribute("aria-expanded", "true");
    expect(within(tree).getByRole("treeitem", { name: "Design notes" })).toBeInTheDocument();
    expect(within(tree).queryByRole("treeitem", { name: "index" })).toBeNull();
    await userEvent.click(toggleOf(website));
    expect(website).toHaveAttribute("aria-expanded", "false");
    // Enter does the same as a click; the arrows still open and close it.
    at("#/notes");
    focus(website);
    await userEvent.keyboard("{ArrowRight}");
    expect(website).toHaveAttribute("aria-expanded", "true");
    await userEvent.keyboard("{Enter}");
    expect(window.location.hash).toBe(`#/notes/${encodeURI(PROJECT_PATH)}`);
    // A folder without an index.md opens and closes on a click, as before.
    await userEvent.click(item(tree, "daily"));
    expect(item(tree, "daily")).toHaveAttribute("aria-expanded", "true");
  });

  it("renames a folder, keeping what was open below it open", async () => {
    const { tree, core } = await sidebarTree();
    await userEvent.click(item(tree, "Work"));
    fireEvent.contextMenu(item(tree, "Work"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.rename"] }));
    const name = screen.getByRole("textbox", { name: en["notes.name"] });
    await userEvent.clear(name);
    await userEvent.type(name, "Job{Enter}");
    // The name as typed; the core makes it portable (R-3.6.42).
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_folder_as", from: "Work", name: "Job" }]);
    expect(await within(tree).findByRole("treeitem", { name: "Job" })).toHaveAttribute("aria-expanded", "true");
    expect(item(tree, "Q1 review")).toBeInTheDocument();
  });

  it("moves a note with Move to…, and Undo takes it back", async () => {
    const { tree, core } = await sidebarTree();
    fireEvent.contextMenu(item(tree, "Meeting notes"));
    expect(screen.queryByRole("menuitem", { name: en["notes.newNote"] })).toBeNull();
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.moveTo"] }));
    const dialog = screen.getByRole("dialog", { name: "Move “Meeting notes” to" });
    // Not where it already is.
    expect(within(dialog).queryByRole("button", { name: en["notes.topLevel"] })).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: "Work" }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_note", path: "Meeting notes.md", folder: "Work" }]);
    const toast = await screen.findByText("Moved “Meeting notes” to Work");
    await undoesOnce(toast, core);
  });

  /** Opens the moved-to "Work/Meeting notes.md" from the tree's Move to…; resolves to its editor. */
  async function moveOpenNote() {
    const view = await sidebarTree((c) => {
      // The fake core records the move without making the file: the note as it is after the move.
      c.data.notes["Work/Meeting notes.md"] = { ...new NoteBuilder("Work/Meeting notes.md", "Meeting notes").heading(1, "Meeting notes").build(), hash: "h-moved" };
    });
    at("#/notes/Meeting%20notes.md");
    await waitFor(() => {
      expect(item(view.tree, "Meeting notes")).toHaveAttribute("aria-current", "page");
    });
    fireEvent.contextMenu(item(view.tree, "Meeting notes"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.moveTo"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Work" }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Work/Meeting%20notes.md");
    });
    const editor = await openEditor();
    const toast = await screen.findByText("Moved “Meeting notes” to Work");
    return { ...view, editor, undo: within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }) };
  }

  const openEditor = () =>
    waitFor(() => {
      const content = document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-content");
      if (content === null || content === undefined) throw new Error("editor not ready");
      return content;
    });
  const writes = (core: ReturnType<typeof createDemoCore>, from: number) =>
    core.applied.slice(from).map((a) => a.ops.map((o) => (o.kind === "write_note" ? `write_note ${o.path}` : o.kind)).join());

  it("takes the open note back with Undo of its move, and the editor follows it (E13)", async () => {
    // Regression: the editor stayed on the moved-to path, a note Undo had taken away, so its next
    // save would have written that path again.
    const { core, undo } = await moveOpenNote();
    const before = core.applied.length;
    await userEvent.click(undo);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Meeting%20notes.md");
    });
    expect(core.undone).toHaveLength(1);
    expect(writes(core, before)).toEqual([]);
  });

  it("saves the open note's typed text before Undo of its move, which the core then refuses, and the editor stays (R-3.3.11, E13)", async () => {
    // R-3.3.11: a change is undone only while its file is as the change left it; the saved text
    // changed it, so the move stays and so does the editor (was: the fake undid it anyway).
    const { core, editor, undo } = await moveOpenNote();
    act(() => {
      present(EditorView.findFromDOM(editor)).dispatch({ changes: { from: 0, insert: "Typed. " } });
    });
    const before = core.applied.length;
    await userEvent.click(undo);
    expect(await screen.findByText(/^Couldn’t change “Meeting notes”/)).toBeInTheDocument();
    expect(core.undone).toEqual([]);
    // The typed text was saved where the note is; nothing was written to where it was.
    expect(writes(core, before)).toEqual(["write_note Work/Meeting notes.md"]);
    expect(window.location.hash).toBe("#/notes/Work/Meeting%20notes.md");
  });

  it("leaves the editor on a note made in a moved folder when the move is undone (E13)", async () => {
    // Regression: Undo sent the editor to daily/Work/New.md's old path, Work/New.md, where no
    // file was, since the undo moves back only the files the move moved.
    const { tree, core } = await sidebarTree((c) => {
      c.data.notes["daily/Work/New.md"] = { ...new NoteBuilder("daily/Work/New.md", "New").heading(1, "New").build(), hash: "h-new" };
    });
    fireEvent.contextMenu(item(tree, "Work"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.moveTo"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "daily" }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_folder", from: "Work", to: "daily/Work" }]);
    const toast = await screen.findByText("Moved “Work” to daily");
    at("#/notes/daily/Work/New.md");
    await openEditor();
    await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toHaveLength(1);
    });
    expect(window.location.hash).toBe("#/notes/daily/Work/New.md");
  });

  it("moves a note dropped onto a folder", async () => {
    const { tree, core } = await sidebarTree();
    const note = item(tree, "Inbox");
    expect(note).toHaveAttribute("draggable", "true");
    const data = { setData: () => undefined, effectAllowed: "", dropEffect: "" };
    fireEvent.dragStart(note, { dataTransfer: data });
    fireEvent.dragOver(item(tree, "daily"), { dataTransfer: data });
    expect(item(tree, "daily")).toHaveClass("tree__row--drop");
    fireEvent.drop(item(tree, "daily"), { dataTransfer: data });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_note", path: "Inbox.md", folder: "daily" }]);
    expect(await screen.findByText("Moved “Inbox” to daily")).toBeInTheDocument();
    // The toast shows as soon as the core has answered, but the refresh the move asked for (the
    // tree, Recent and the main area load again) lands a few tasks later. Ending the test there
    // let those loads land after the toast's wait had ended, outside act, when the machine was
    // busy: the flake of 2026-11-28 (2 failures in 224 runs, four at once; the log was the act
    // warnings of RecentNotes, NotesTree, Main and ShellBody, logged in the test's body). The
    // test waits for the refresh itself: the note has left the top level.
    await waitFor(() => {
      expect(within(tree).queryAllByRole("treeitem", { name: "Inbox" }).filter((row) => row.getAttribute("aria-level") === "1")).toEqual([]);
    });
    // A note dropped where it already is: nothing is written.
    const count = core.applied.length;
    fireEvent.dragStart(item(tree, "Landing page"), { dataTransfer: data });
    fireEvent.drop(tree, { dataTransfer: data });
    expect(core.applied).toHaveLength(count);
  });

  it("asks before deleting a folder, and Undo restores every file, newest first", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.folders = [...core.data.folders.filter((f) => f.path !== "Work"), folder(core.data.vaults[0]?.id ?? ("" as VaultId), "Work", ["Plan", "Q1 review"])];
    at("#/notes");
    renderApp({ core });
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    focus(await within(tree).findByRole("treeitem", { name: "Work" }));
    await userEvent.keyboard("{Delete}");
    const dialog = screen.getByRole("dialog", { name: "Delete “Work”?" });
    expect(dialog).toHaveTextContent(en["notes.deleteFolderBody"]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(core.applied).toEqual([]);
    focus(item(tree, "Work"));
    await userEvent.keyboard("{Delete}");
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["notes.delete"] }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "delete_folder", path: "Work" }]);
    await waitFor(() => {
      expect(within(tree).queryByRole("treeitem", { name: "Work" })).toBeNull();
    });
    const toast = screen.getByText("Deleted “Work”");
    await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toHaveLength(2);
    });
    const [first, second] = core.undone;
    expect(Number(first?.slice(2))).toBeGreaterThan(Number(second?.slice(2)));
  });

  it("marks a folder as a project and unmarks a project folder from its menu (R-3.6.43, R-3.10.22)", async () => {
    const { tree, core } = await sidebarTree();
    // A note's menu, and the "+" of the tree's top level (the vault's root), offer neither.
    fireEvent.contextMenu(item(tree, "Inbox"));
    expect(screen.queryByRole("menuitem", { name: en["notes.markProject"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(within(tree.parentElement ?? tree).getByRole("button", { name: en["notes.new"] }));
    expect(screen.queryByRole("menuitem", { name: en["notes.markProject"] })).toBeNull();
    expect(screen.queryByRole("menuitem", { name: en["notes.unmarkProject"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    // A plain folder: Mark, through its "…" too.
    await userEvent.click(within(item(tree, "Work")).getByRole("button", { name: "Actions for Work" }));
    expect(screen.queryByRole("menuitem", { name: en["notes.unmarkProject"] })).toBeNull();
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.markProject"] }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "mark_project", folder: "Work" }]);
    // Now a project: its mark opens it, and its menu offers Unmark instead.
    await within(item(tree, "Work")).findByRole("button", { name: "Open project “Work”" });
    fireEvent.contextMenu(item(tree, "Work"));
    expect(screen.queryByRole("menuitem", { name: en["notes.markProject"] })).toBeNull();
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.unmarkProject"] }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "unmark_project", folder: "Work" }]);
    await waitFor(() => {
      expect(within(item(tree, "Work")).queryByRole("button", { name: "Open project “Work”" })).toBeNull();
    });
    // A refusal is said in words.
    core.failNext("applyOps", new CoreError("invalid"));
    fireEvent.contextMenu(item(tree, "daily"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.markProject"] }));
    expect(await screen.findByText(`Couldn’t change “daily”: ${en["error.invalid"]}`)).toBeInTheDocument();
  });

  it("filters, ignoring case and accents", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("q1 REVIEW");
    expect(names(tree)).toEqual(["Work", "Q1 review"]);
    await userEvent.clear(screen.getByRole("searchbox", { name: en["notes.filter"] }));
    await userEvent.type(screen.getByRole("searchbox", { name: en["notes.filter"] }), "zzz");
    expect(await screen.findByText(en["notes.noMatch"])).toBeInTheDocument();
  });

  it("says in words why the core refused a change, and why the tree can't be listed", async () => {
    const { tree, core } = await sidebarTree();
    core.failNext("applyOps", new CoreError("conflict"));
    fireEvent.contextMenu(item(tree, "Inbox"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.delete"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["notes.delete"] }));
    expect(await screen.findByText(`Couldn’t change “Inbox”: ${en["error.conflict"]}`)).toBeInTheDocument();
    core.failNext("listFolders", new CoreError("io"));
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-personal" as VaultId, paths: [] });
    });
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
  });

  it("opens the focused row's menu with Shift+F10, focused, and closes it on Escape", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("{F10}");
    expect(screen.queryByRole("menu")).toBeNull();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(screen.getByRole("menu", { name: "Actions for Inbox" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: en["notes.rename"] })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

/**
 * Starts the filter on `later` with `letter`, which keeps several rows with `later` not the first,
 * and checks that Down, and after Escape and a fresh start Enter, focus the first kept row
 * (R-3.6.41; regression for review app-ui#3 and delta1#1).
 */
async function downAndEnterGoToFirst(tree: HTMLElement, later: string, letter: string) {
  focus(item(tree, later));
  await userEvent.keyboard(letter);
  const kept = names(tree);
  expect(kept.length).toBeGreaterThan(1);
  expect(kept).toContain(later);
  expect(kept[0]).not.toBe(later);
  await userEvent.keyboard("{ArrowDown}");
  expect(item(tree, kept[0] ?? "")).toHaveFocus();
  // Escape on the row ends it there; started again on the later row, Enter goes to the first.
  await userEvent.keyboard("{Escape}");
  focus(item(tree, later));
  await userEvent.keyboard(letter);
  expect(names(tree)).toEqual(kept);
  await userEvent.keyboard("{Enter}");
  expect(item(tree, kept[0] ?? "")).toHaveFocus();
}

describe("R-3.6.41: the tree filters by typing (docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md)", () => {
  const chipField = () => screen.getByRole("searchbox", { name: en["notes.filter"] });
  const chip = () => present(document.querySelector<HTMLElement>(".filter-chip"));

  it("has no filter field until a key is typed on a row; then a “Filtering: …” chip takes the typing", async () => {
    const { tree } = await sidebarTree();
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(document.querySelector(".filter-chip")).toBeNull();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("lan");
    expect(chip()).toHaveTextContent(en["notes.filtering"]);
    expect(chipField()).toHaveValue("lan");
    expect(chipField()).toHaveFocus();
    expect(names(tree)).toEqual(["Landing page"]);
    // The typing goes on in the chip's field.
    await userEvent.keyboard("{Backspace}{Backspace}{Backspace}meet");
    expect(names(tree)).toEqual(["Meeting notes"]);
  });

  it("q types into the filter on a row, not quick capture (R-3.6.3), and a space starts nothing", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard(" ");
    expect(document.querySelector(".filter-chip")).toBeNull();
    await userEvent.keyboard("q");
    expect(screen.queryByRole("dialog", { name: en["capture.title"] })).toBeNull();
    expect(chipField()).toHaveValue("q");
    // A space goes into a filter already started: a second word.
    await userEvent.keyboard("1 rev");
    expect(chipField()).toHaveValue("q1 rev");
    expect(names(tree)).toEqual(["Work", "Q1 review"]);
  });

  it("leaves the tree's own keys and every chord alone", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("{ArrowDown}");
    expect(item(tree, "Landing page")).toHaveFocus();
    await userEvent.keyboard("{F2}");
    expect(screen.getByRole("dialog", { name: "Rename “Landing page”" })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    focus(item(tree, "Landing page"));
    await userEvent.keyboard("{Delete}");
    expect(screen.getByRole("dialog")).toHaveTextContent("Landing page");
    await userEvent.keyboard("{Escape}");
    focus(item(tree, "Landing page"));
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(screen.getByRole("menu")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    // A chord is the app's (Mod+K opens the one field), never the filter's.
    focus(item(tree, "Landing page"));
    await userEvent.keyboard("{Control>}k{/Control}");
    expect(screen.getByRole("dialog", { name: en["palette.title"] })).toBeInTheDocument();
    expect(document.querySelector(".filter-chip")).toBeNull();
  });

  it("Escape in the chip's field ends the filter and goes back to the tree", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("zzz");
    expect(await screen.findByText(en["notes.noMatch"])).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector(".filter-chip")).toBeNull();
    const again = screen.getByRole("tree", { name: en["nav.notes"] });
    expect(names(again)).toEqual(["daily", "projects", "Work", "Inbox", "Landing page", "Meeting notes"]);
    // The row the filter was started on.
    expect(item(again, "Inbox")).toHaveFocus();
  });

  it("Escape on a row while it filters ends the filter there; Down and Enter in the field go to the first match", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("landing");
    await userEvent.keyboard("{ArrowDown}");
    expect(item(tree, "Landing page")).toHaveFocus();
    expect(chipField()).toHaveValue("landing");
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector(".filter-chip")).toBeNull();
    expect(item(tree, "Landing page")).toHaveFocus();
    expect(names(tree)).toHaveLength(6);
    // Enter in the field: the same.
    await userEvent.keyboard("meet");
    await userEvent.keyboard("{Enter}");
    expect(item(tree, "Meeting notes")).toHaveFocus();
  });

  // Regression (review app-ui#3): Down and Enter went to the row the filter was started on, the
  // tree's current row, when it still matched, not to the first row (R-3.6.41).
  it("Down and Enter in the field go to the first row when the filter keeps several, started on a later one", async () => {
    const { tree } = await sidebarTree();
    await downAndEnterGoToFirst(tree, "Meeting notes", "n");
  });

  it("the chip's clear button ends the filter", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("work");
    expect(names(tree)).toEqual(["Work", "Q1 review"]);
    await userEvent.click(screen.getByRole("button", { name: en["notes.clearFilter"] }));
    expect(document.querySelector(".filter-chip")).toBeNull();
    expect(names(tree)).toHaveLength(6);
    expect(item(tree, "Inbox")).toHaveFocus();
  });

  it("the filter icon beside the heading starts it for pointer users; an emptied filter left goes", async () => {
    const { tree } = await sidebarTree();
    await userEvent.click(screen.getByRole("button", { name: en["notes.filter"] }));
    expect(chipField()).toHaveFocus();
    expect(chipField()).toHaveValue("");
    await userEvent.keyboard("daily");
    expect(names(tree)).toEqual(["daily", "2026-11-25"]);
    await userEvent.clear(chipField());
    // Leaving the empty field takes the chip away.
    focus(item(tree, "daily"));
    expect(document.querySelector(".filter-chip")).toBeNull();
  });

  it("a project's Notes tab has the same: its chip in the tree's bar", async () => {
    const tree = await projectTree();
    expect(screen.queryByRole("searchbox", { name: en["notes.filter"] })).toBeNull();
    focus(item(tree, "Research"));
    await userEvent.keyboard("design");
    expect(chipField()).toHaveValue("design");
    expect(chip().closest(".tree__bar")).not.toBeNull();
    expect(names(tree)).toEqual(["Design notes"]);
    await userEvent.keyboard("{Escape}");
    expect(names(tree)).toEqual(["Research", "Design notes", "index"]);
  });

  // Regression (review delta1#1): the project tree's own chip went to the row the filter was
  // started on, not the first row (R-3.6.41).
  it("a project's tree: Down and Enter in its chip's field go to the first row", async () => {
    const tree = await projectTree();
    await downAndEnterGoToFirst(tree, "Design notes", "s");
  });
});

describe("R-3.6.1, R-3.6.43: projects in the sidebar and on their page", () => {
  // In the Tasks tab, with "New project" as the "+" beside Projects rather than a row of the
  // list (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
  it("lists the project folders under Projects, and makes a new one with the + beside it", async () => {
    at("#/projects");
    const { core } = renderApp({ core: createDemoCore({ conflicts: false }) });
    const list = await screen.findByRole("list", { name: en["nav.projects"] });
    // The titles, without each row's count of open tasks (R-3.6.60).
    expect(within(list).getAllByRole("link").map(spokenText)).toEqual(["Website relaunch", "Garden"]);
    // The list's only buttons are each project's "…" menu (R-3.6.61,
    // docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md); "+" is beside the heading.
    expect(within(list).getAllByRole("button").map((b) => b.getAttribute("aria-label"))).toEqual(["Website relaunch", "Garden"].map((title) => en["project.menu"].replace("{title}", title)));
    const add = within(present(document.getElementById("sidebar"))).getByRole("button", { name: en["project.new"] });
    expect(add).toHaveAttribute("title", en["project.new"]);
    await userEvent.click(add);
    // R-3.6.43: a name only, the project made at the vault's top level; no folder to choose
    // (product owner 2026-12-04, docs/decisions/2026-12-04-new-project-asks-only-for-a-name.md).
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).queryByRole("combobox")).toBeNull();
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Kitchen{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_project", name: "Kitchen", folder: "" }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/projects/kitchen");
    });
  });

  it("shows a project's folder in its Notes tab", async () => {
    const tree = await projectTree();
    // Notes by file name: the project's index.md is "index" (R-3.6.41).
    expect(names(tree)).toEqual(["Research", "Design notes", "index"]);
    await userEvent.click(item(tree, "Design notes"));
    expect(window.location.hash).toBe("#/notes/projects/Website%20relaunch/Design%20notes.md");
  });
});

describe("R-3.6.62, R-3.6.64: files in the notes tree", () => {
  const PDF = new Uint8Array([0x25, 0x50, 0x44, 0x46]);

  /** The sidebar's tree over the demo vault with files beside its notes; the platform opens files. */
  async function filesTree(languages = ["en-US"]) {
    at("#/notes");
    const core = createDemoCore({ conflicts: false });
    core.data.files = { "report.pdf": PDF, "Work/scan.png": new Uint8Array([1, 2]), "data.csv": new Uint8Array([3]), "attachments/hidden.png": new Uint8Array([4]) };
    const platform = createFakePlatform();
    const opened: string[] = [];
    platform.openFile = (_vault, path) => {
      opened.push(path);
      return Promise.resolve();
    };
    const view = renderApp({ core, platform, languages });
    const tree = await screen.findByRole("tree", { name: (languages[0] === "fr-FR" ? fr : en)["nav.notes"] });
    await within(tree).findByRole("treeitem", { name: "report.pdf" });
    return { ...view, tree, opened };
  }

  it("lists each folder's files among its notes by name, with an icon by kind, never the attachments folder", async () => {
    const { tree } = await filesTree();
    expect(names(tree)).toEqual(["daily", "projects", "Work", "data.csv", "Inbox", "Landing page", "Meeting notes", "report.pdf"]);
    expect(item(tree, "report.pdf").querySelector(".tree__icon--pdf")).not.toBeNull();
    expect(item(tree, "data.csv").querySelector(".tree__icon--other")).not.toBeNull();
    await userEvent.click(toggleOf(item(tree, "Work")));
    expect(item(tree, "scan.png").querySelector(".tree__icon--image")).not.toBeNull();
    expect(within(tree).queryByRole("treeitem", { name: "hidden.png" })).toBeNull();
  });

  it("opens a PDF or an image as a page and marks it; any other file in the system's app", async () => {
    const { tree, opened } = await filesTree();
    await userEvent.click(item(tree, "report.pdf"));
    expect(window.location.hash).toBe("#/notes/report.pdf");
    await waitFor(() => {
      expect(item(tree, "report.pdf")).toHaveAttribute("aria-current", "page");
    });
    focus(item(tree, "data.csv"));
    await userEvent.keyboard("{Enter}");
    expect(opened).toEqual(["data.csv"]);
    expect(window.location.hash).toBe("#/notes/report.pdf");
  });

  it("renames a file from its menu or with F2, the name prefilled with its extension, and the open page follows it", async () => {
    const { tree, core } = await filesTree();
    await userEvent.click(item(tree, "report.pdf"));
    fireEvent.contextMenu(item(tree, "report.pdf"));
    expect(screen.queryByRole("menuitem", { name: en["notes.addFile"] })).toBeNull();
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.rename"] }));
    const name = screen.getByRole("textbox", { name: en["notes.name"] });
    expect(name).toHaveValue("report.pdf");
    await userEvent.clear(name);
    await userEvent.type(name, "Report 2026.pdf{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_file", path: "report.pdf", name: "Report 2026.pdf" }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Report%202026.pdf");
    });
    const renamed = await within(tree).findByRole("treeitem", { name: "Report 2026.pdf" });
    focus(renamed);
    await userEvent.keyboard("{F2}");
    expect(screen.getByRole("textbox", { name: en["notes.name"] })).toHaveValue("Report 2026.pdf");
    await userEvent.keyboard("{Escape}");
  });

  it("says which link a refused rename would take over from another file (R-3.10.25)", async () => {
    // Review answer Q3 (docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md)
    // replaces the `danglingLink` refusal with `linkTakenOver`: the core refuses and names the note
    // and the link; the toast says so in words.
    const { tree, core } = await filesTree();
    core.failNext("applyOps", new CoreError("invalid", "taken over", undefined, { kind: "linkTakenOver", note: "Work/Plan.md", link: "logo.png" }));
    fireEvent.contextMenu(item(tree, "report.pdf"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.rename"] }));
    const name = screen.getByRole("textbox", { name: en["notes.name"] });
    await userEvent.clear(name);
    await userEvent.type(name, "logo.png{Enter}");
    const reason = en["error.linkTakenOver"].replace("{note}", "Plan").replace("{link}", "logo.png");
    expect(await screen.findByText(`Couldn’t change “report.pdf”: ${reason}`)).toBeInTheDocument();
    expect(within(tree).getByRole("treeitem", { name: "report.pdf" })).toBeInTheDocument();
  });

  it("moves a file with Move to… or by drag, and Undo takes it back", async () => {
    const { tree, core } = await filesTree();
    fireEvent.contextMenu(item(tree, "data.csv"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.moveTo"] }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Move “data.csv” to" })).getByRole("button", { name: "Work" }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_file", path: "data.csv", folder: "Work" }]);
    const toast = await screen.findByText("Moved “data.csv” to Work");
    await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toHaveLength(1);
    });
    // By drag, onto a folder.
    const data = { setData: () => undefined, effectAllowed: "", dropEffect: "", types: [] as string[], files: [] as File[] };
    const pdf = item(tree, "report.pdf");
    expect(pdf).toHaveAttribute("draggable", "true");
    fireEvent.dragStart(pdf, { dataTransfer: data });
    fireEvent.dragOver(item(tree, "daily"), { dataTransfer: data });
    fireEvent.drop(item(tree, "daily"), { dataTransfer: data });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_file", path: "report.pdf", folder: "daily" }]);
    expect(await screen.findByText("Moved “report.pdf” to daily")).toBeInTheDocument();
    await waitFor(() => {
      expect(within(tree).queryByRole("treeitem", { name: "report.pdf" })).toBeNull();
    });
  });

  it("asks before deleting a file, saying its links will lead nowhere, and Undo brings it back", async () => {
    const { tree, core } = await filesTree();
    focus(item(tree, "data.csv"));
    await userEvent.keyboard("{Delete}");
    const dialog = screen.getByRole("dialog", { name: "Delete “data.csv”?" });
    expect(dialog).toHaveTextContent(en["notes.deleteFileBody"]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["notes.delete"] }));
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "delete_file", path: "data.csv" }]);
    await waitFor(() => {
      expect(within(tree).queryByRole("treeitem", { name: "data.csv" })).toBeNull();
    });
    const toast = screen.getByText("Deleted “data.csv”");
    await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toHaveLength(1);
    });
  });

  it("leaves a deleted file's open page for the Notes place", async () => {
    const { tree } = await filesTree();
    await userEvent.click(item(tree, "report.pdf"));
    focus(item(tree, "report.pdf"));
    await userEvent.keyboard("{Delete}");
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["notes.delete"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes");
    });
  });

  /** The tree's hidden file picker ("Add file…"). */
  const picker = () => present(document.querySelector<HTMLInputElement>(".tree input[type=file]"));

  it("adds files picked with Add file… to the folder, refusing one over 32 MB before the core is called", async () => {
    const { tree, core } = await filesTree();
    fireEvent.contextMenu(item(tree, "Work"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.addFile"] }));
    const big = new File(["x"], "huge.zip");
    Object.defineProperty(big, "size", { value: 32 * 1024 * 1024 + 1 });
    fireEvent.change(picker(), { target: { files: [new File(["a"], "a.txt"), big] } });
    // One toast, the refusal first.
    expect(await screen.findByText("huge.zip is too large to add. Files can be up to 32 MB. Added a.txt to Work")).toBeInTheDocument();
    expect(core.added).toEqual([{ vault: core.data.vaults[0]?.id, folder: "Work", fileName: "a.txt", size: 1 }]);
    // The folder is open, showing it.
    expect(item(tree, "Work")).toHaveAttribute("aria-expanded", "true");
    expect(await within(tree).findByRole("treeitem", { name: "a.txt" })).toHaveAttribute("aria-level", "2");
  });

  it("adds files at the top level from the tree's +, and says why the core refused one", async () => {
    const { tree, core } = await filesTree();
    await userEvent.click(within(tree.parentElement ?? tree).getByRole("button", { name: en["notes.new"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.addFile"] }));
    fireEvent.change(picker(), { target: { files: [new File(["#"], "Plan.md"), new File(["x"], "data.csv"), new File(["1"], "one.txt"), new File(["2"], "two.txt")] } });
    expect(await screen.findByText(`Plan.md is a note, so it can’t be added as a file. Couldn’t add data.csv: ${en["error.conflict"]} Added 2 files to Top level`)).toBeInTheDocument();
    expect(core.added.map((a) => [a.folder, a.fileName])).toEqual([
      ["", "Plan.md"],
      ["", "data.csv"],
      ["", "one.txt"],
      ["", "two.txt"],
    ]);
    expect(new TextDecoder().decode(core.data.files["data.csv"])).not.toBe("x");
  });

  it("adds files dropped from the file manager onto a folder", async () => {
    const { tree, core } = await filesTree();
    const dropped = { types: ["Files"], files: [new File(["hello"], "notes.txt")], dropEffect: "" };
    fireEvent.dragOver(item(tree, "daily"), { dataTransfer: dropped });
    expect(item(tree, "daily")).toHaveClass("tree__row--drop");
    expect(dropped.dropEffect).toBe("copy");
    fireEvent.drop(item(tree, "daily"), { dataTransfer: dropped });
    expect(await screen.findByText("Added notes.txt to daily")).toBeInTheDocument();
    expect(core.added).toEqual([{ vault: core.data.vaults[0]?.id, folder: "daily", fileName: "notes.txt", size: 5 }]);
    expect(core.applied).toEqual([]);
  });

  /** Files from the file manager, as a drop carries them. */
  const osDrop = (...files: File[]) => ({ types: ["Files"], files, dropEffect: "" });

  it("adds files dropped onto the tree outside any folder to the top level, and moves a file dropped there to it", async () => {
    const { tree, core } = await filesTree();
    fireEvent.dragOver(tree, { dataTransfer: osDrop(new File(["t"], "top.txt")) });
    fireEvent.drop(tree, { dataTransfer: osDrop(new File(["t"], "top.txt")) });
    expect(await screen.findByText("Added top.txt to Top level")).toBeInTheDocument();
    expect(core.added.map((a) => [a.folder, a.fileName])).toEqual([["", "top.txt"]]);
    // A file row dragged out of its folder onto the tree: to the top level.
    await userEvent.click(toggleOf(item(tree, "Work")));
    const data = { setData: () => undefined, effectAllowed: "", dropEffect: "", types: [] as string[], files: [] as File[] };
    fireEvent.dragStart(item(tree, "scan.png"), { dataTransfer: data });
    fireEvent.dragOver(tree, { dataTransfer: data });
    fireEvent.drop(tree, { dataTransfer: data });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_file", path: "Work/scan.png", folder: "" }]);
    expect(await screen.findByText("Moved “scan.png” to Top level")).toBeInTheDocument();
  });

  it("takes a drop on a note or file row for the folder the row is shown in (review answer Q2)", async () => {
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md (Q2) replaces
    // the conservative answer to review question app-ui#8 (a note or file row took no drop): a
    // drop there goes to the row's folder, as its indentation shows, never to the top level.
    const { tree, core } = await filesTree();
    await userEvent.click(toggleOf(item(tree, "Work")));
    const plan = await within(tree).findByRole("treeitem", { name: "Q1 review" });
    expect(plan).toHaveAttribute("aria-level", "2");
    // Files from the file manager onto a note row and a file row inside Work: added to Work, and
    // Work is the folder highlighted.
    for (const [row, name] of [
      [plan, "onto-note.txt"],
      [item(tree, "scan.png"), "onto-file.txt"],
    ] as const) {
      const dropped = osDrop(new File(["x"], name));
      fireEvent.dragOver(row, { dataTransfer: dropped });
      expect(dropped.dropEffect).toBe("copy");
      expect(item(tree, "Work")).toHaveClass("tree__row--drop");
      expect(row).not.toHaveClass("tree__row--drop");
      fireEvent.drop(row, { dataTransfer: dropped });
      expect(await screen.findByText(`Added ${name} to Work`)).toBeInTheDocument();
    }
    expect(core.added.map((a) => [a.folder, a.fileName])).toEqual([
      ["Work", "onto-note.txt"],
      ["Work", "onto-file.txt"],
    ]);
    // A top-level note row takes files for the top level.
    fireEvent.drop(item(tree, "Inbox"), { dataTransfer: osDrop(new File(["t"], "top.txt")) });
    expect(await screen.findByText("Added top.txt to Top level")).toBeInTheDocument();
    expect(core.added.at(-1)?.folder).toBe("");
    // A row dragged onto a note row inside Work moves into Work.
    const data = { setData: () => undefined, effectAllowed: "", dropEffect: "", types: [] as string[], files: [] as File[] };
    fireEvent.dragStart(item(tree, "data.csv"), { dataTransfer: data });
    fireEvent.dragOver(plan, { dataTransfer: data });
    expect(data.dropEffect).toBe("move");
    fireEvent.drop(plan, { dataTransfer: data });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "move_file", path: "data.csv", folder: "Work" }]);
    expect(await screen.findByText("Moved “data.csv” to Work")).toBeInTheDocument();
    // A row dragged onto a row in the folder it is already in moves nothing, and the drag says so.
    const moves = core.applied.length;
    const again = { ...data, dropEffect: "" };
    fireEvent.dragStart(item(tree, "scan.png"), { dataTransfer: again });
    fireEvent.dragOver(item(tree, "Q1 review"), { dataTransfer: again });
    expect(again.dropEffect).toBe("none");
    expect(item(tree, "Work")).not.toHaveClass("tree__row--drop");
    fireEvent.drop(item(tree, "Q1 review"), { dataTransfer: again });
    await settle();
    expect(core.applied).toHaveLength(moves);
  });

  it("says a file the core finds too large is too large, and a hidden name is not a note", async () => {
    const { tree, core } = await filesTree();
    core.failNext("addFile", new CoreError("invalid", "the file is too large", "bytes"));
    fireEvent.drop(tree, { dataTransfer: osDrop(new File(["s"], "small.bin")) });
    expect(await screen.findByText("small.bin is too large to add. Files can be up to 32 MB.")).toBeInTheDocument();
    // Regression: `.env` is refused with field `file_name` too, and was said to be a note.
    fireEvent.drop(tree, { dataTransfer: osDrop(new File(["S=1"], ".env")) });
    expect(await screen.findByText(`Couldn’t add .env: ${en["error.invalid"]}`)).toBeInTheDocument();
    expect(screen.queryByText(/\.env is a note/)).toBeNull();
  });

  it("names the limit as the locale writes it (R-3.6.64)", async () => {
    // Regression: the limit was the English "32 MB" in every locale; French writes "32 Mo".
    const { tree } = await filesTree(["fr-FR"]);
    const big = new File(["x"], "énorme.zip");
    Object.defineProperty(big, "size", { value: 32 * 1024 * 1024 + 1 });
    fireEvent.drop(tree, { dataTransfer: osDrop(big) });
    expect(await screen.findByText(/^énorme\.zip est trop volumineux pour être ajouté\. La taille maximale est de 32\sMo\.$/)).toBeInTheDocument();
  });

  it("names an added file as the core named it", async () => {
    // Regression: the toast named the file as picked, while the core made the name portable.
    const { tree, core } = await filesTree();
    const add = core.addFile.bind(core);
    vi.spyOn(core, "addFile").mockImplementation(async (vault, folder, _name, bytes) => add(vault, folder, "Q3- plan-.txt", bytes));
    fireEvent.drop(item(tree, "daily"), { dataTransfer: osDrop(new File(["q"], "Q3: plan?.txt")) });
    expect(await screen.findByText("Added Q3- plan-.txt to daily")).toBeInTheDocument();
  });

  it("keeps folders opened or closed while files were being added", async () => {
    // Regression: the folder the files went to was opened from the folders open when the add
    // began, which undid what the user opened or closed meanwhile.
    const { tree, core } = await filesTree();
    const add = core.addFile.bind(core);
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.spyOn(core, "addFile").mockImplementation(async (...args) => {
      await held;
      return add(...args);
    });
    fireEvent.drop(item(tree, "daily"), { dataTransfer: osDrop(new File(["n"], "n.txt")) });
    await userEvent.click(toggleOf(item(tree, "Work")));
    expect(item(tree, "Work")).toHaveAttribute("aria-expanded", "true");
    release();
    expect(await screen.findByText("Added n.txt to daily")).toBeInTheDocument();
    expect(item(tree, "daily")).toHaveAttribute("aria-expanded", "true");
    expect(item(tree, "Work")).toHaveAttribute("aria-expanded", "true");
  });
});

describe("R-3.6.107: the tree opens notes in tabs and panes", () => {
  const strip = (name = en["tabs.label"]) => screen.getByRole("tablist", { name });
  const tabNames = (list: HTMLElement) => within(list).getAllByRole("tab").map((tab) => tab.getAttribute("title"));

  it("opens a row in a new tab with Mod+click or a middle click, and beside from its menu", async () => {
    const { tree } = await sidebarTree();
    fireEvent.click(item(tree, "Landing page"), { ctrlKey: true });
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.notes"], "Landing page"]);
    });
    fireEvent(item(tree, "Meeting notes"), new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 }));
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.notes"], "Landing page", "Meeting notes"]);
    });
    // A middle click on a folder opens its index.md in a new tab, as Mod+click does (R-3.6.41).
    await userEvent.click(toggleOf(item(tree, "projects")));
    const website = await within(tree).findByRole("treeitem", { name: /^Website relaunch/ });
    const middle = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 });
    fireEvent(website, middle);
    expect(middle.defaultPrevented).toBe(true);
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.notes"], "Landing page", "Meeting notes", "Website relaunch"]);
    });
    fireEvent.contextMenu(item(tree, "Inbox"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["tabs.openBeside"] }));
    const right = await screen.findByRole("region", { name: en["pane.right"] });
    expect(tabNames(within(right).getByRole("tablist"))).toEqual(["Inbox"]);
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["tabs.openInNew"] }));
    await waitFor(() => {
      expect(tabNames(within(right).getByRole("tablist"))).toEqual(["Inbox", "Landing page"]);
    });
    await settle();
  });

  const rightTabs = () => tabNames(within(screen.getByRole("region", { name: en["pane.right"] })).getByRole("tablist"));

  /** Renames "Landing page" to "Home page" with F2 on its row. */
  async function renameToHomePage(tree: HTMLElement): Promise<void> {
    focus(item(tree, "Landing page"));
    await userEvent.keyboard("{F2}");
    const name = within(screen.getByRole("dialog")).getByRole("textbox", { name: en["notes.name"] });
    await userEvent.clear(name);
    await userEvent.type(name, "Home page{Enter}");
  }

  it("keeps a tab on a renamed note, in whichever pane it is", async () => {
    const { tree } = await sidebarTree();
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["tabs.openBeside"] }));
    await screen.findByRole("region", { name: en["pane.right"] });
    // The left pane is shown and active; the renamed note is open in the right one.
    fireEvent.pointerDown(screen.getByRole("region", { name: en["pane.left"] }));
    await renameToHomePage(tree);
    await waitFor(() => {
      expect(rightTabs()).toEqual(["Home page"]);
    });
    expect(window.location.hash).toBe("#/notes");
    await settle();
  });

  /** "Landing page" open in the right pane with text typed and not yet saved; the left pane active. */
  async function typedInTheOtherPane() {
    const view = await sidebarTree((c) => {
      c.data.notes["Landing page.md"] = { ...new NoteBuilder("Landing page.md", "Landing page").heading(1, "Landing page").build(), hash: "h-landing" };
    });
    fireEvent.contextMenu(item(view.tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["tabs.openBeside"] }));
    const right = await screen.findByRole("region", { name: en["pane.right"] });
    const editor = await waitFor(() => {
      const content = right.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-content");
      if (content === null || content === undefined) throw new Error("editor not ready");
      return content;
    });
    act(() => {
      present(EditorView.findFromDOM(editor)).dispatch({ changes: { from: 0, insert: "Typed. " } });
    });
    fireEvent.pointerDown(screen.getByRole("region", { name: en["pane.left"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes");
    });
    return { ...view, before: view.core.applied.length };
  }

  const opsSince = (core: ReturnType<typeof createDemoCore>, from: number) =>
    core.applied.slice(from).map((a) => a.ops.map((o) => (o.kind === "write_note" ? `write_note ${o.path} ${o.text.startsWith("Typed. ") ? "typed" : "untyped"}` : o.kind)).join());

  it("saves the other pane's unsaved text before renaming its note from the tree (E13)", async () => {
    const { tree, core, before } = await typedInTheOtherPane();
    await renameToHomePage(tree);
    await waitFor(() => {
      expect(rightTabs()).toEqual(["Home page"]);
    });
    // The typed text is saved to the note before the rename, and nothing writes the old path after.
    expect(opsSince(core, before)).toEqual(["write_note Landing page.md typed", "rename_note_as"]);
    await settle();
  });

  it("saves the other pane's unsaved text before moving its note from the tree (E13)", async () => {
    const { tree, core, before } = await typedInTheOtherPane();
    fireEvent.contextMenu(item(tree, "Landing page"));
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.moveTo"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Work" }));
    expect(await screen.findByText("Moved “Landing page” to Work")).toBeInTheDocument();
    expect(opsSince(core, before)).toEqual(["write_note Landing page.md typed", "move_note"]);
    await settle();
  });

  it("sends no rename when the other pane's text can't be saved, and says why (E13)", async () => {
    const { tree, core, before } = await typedInTheOtherPane();
    core.failNext("applyOps", new CoreError("io", "disk full"));
    await renameToHomePage(tree);
    expect(await screen.findByText(/^Couldn’t change “Landing page”/)).toBeInTheDocument();
    // Only the failed save was tried: the rename was never sent, and the tab stays on the note.
    expect(opsSince(core, before)).toEqual([]);
    expect(rightTabs()).toEqual(["Landing page"]);
    await settle();
  });
});

describe("R-3.6.148: Show in notes tree", () => {
  // Regression (review, 2026-12-03): a request for a note the tree didn't draw stayed pending, and
  // the row took the focus whenever it appeared later.
  it("ends a request for a note the filter leaves out, so the row takes no focus when it shows later", async () => {
    const { tree } = await sidebarTree();
    focus(item(tree, "Inbox"));
    await userEvent.keyboard("lan");
    expect(names(tree)).toEqual(["Landing page"]);
    act(() => {
      revealInTree("v-personal", "Meeting notes.md");
    });
    await settle();
    await userEvent.keyboard("{Backspace}{Backspace}{Backspace}");
    expect(names(tree)).toContain("Meeting notes");
    await settle();
    expect(item(tree, "Meeting notes")).not.toHaveFocus();
  });

  it("is answered by the sidebar's tree, not a project page's tree of its folder", async () => {
    const tree = await projectTree();
    act(() => {
      revealInTree("v-personal", "projects/Website relaunch/Research/Competitors.md");
    });
    await settle();
    expect(item(tree, "Research")).toHaveAttribute("aria-expanded", "false");
    expect(within(tree).queryByRole("treeitem", { name: "Competitors" })).toBeNull();
  });
});

describe("R-3.6.152: long names and deep folders in the tree", () => {
  it("shortens a long name in its middle, keeping its end, with the whole name and path as its tooltip; deep levels indent less", async () => {
    const path = "Areas/Clients/Northwind/Contracts/Quarterly planning meeting 2026-12-03.md";
    const { tree } = await sidebarTree((c) => {
      c.data.notes[path] = { ...new NoteBuilder(path, "Quarterly planning").heading(1, "Quarterly planning").build(), hash: "h-deep" };
      const vault = c.data.vaults[0]?.id ?? ("" as VaultId);
      c.data.folders = [
        ...c.data.folders.map((f) => (f.vault === vault && f.path === "" ? { ...f, folders: ["Areas", ...f.folders] } : f)),
        folder(vault, "Areas", [], ["Areas/Clients"]),
        folder(vault, "Areas/Clients", [], ["Areas/Clients/Northwind"]),
        folder(vault, "Areas/Clients/Northwind", [], ["Areas/Clients/Northwind/Contracts"]),
        folder(vault, "Areas/Clients/Northwind/Contracts", ["Quarterly planning meeting 2026-12-03"]),
      ];
    });
    for (const name of ["Areas", "Clients", "Northwind", "Contracts"]) await userEvent.click(item(tree, name));
    const row = item(tree, "Quarterly planning meeting 2026-12-03");
    expect(row).toHaveAttribute("aria-level", "5");
    // The row is named by the whole name, written once out of sight; the drawing, in two parts, is
    // hidden from assistive technology (flex items' texts would be read apart).
    expect(present(row.querySelector(".tree__name"))).toHaveTextContent("Quarterly planning meeting 2026-12-03", { normalizeWhitespace: false });
    expect(row.querySelector(".tree__name")).toHaveClass("visually-hidden");
    const label = present(row.querySelector<HTMLElement>(".tree__label"));
    expect(label).toHaveAttribute("aria-hidden", "true");
    expect(label.querySelector(".tree__name-head")?.textContent).toBe("Quarterly planning meeting");
    expect(label.querySelector(".tree__name-tail")?.textContent).toBe("2026-12-03");
    // The space between the parts is drawn by the tail's margin.
    expect(label.querySelector(".tree__name-tail")).toHaveClass("tree__name-tail--spaced");
    expect(label).toHaveAttribute("title", `Quarterly planning meeting 2026-12-03\n${path}`);
    // A short name is one part.
    expect(item(tree, "Inbox").querySelector(".tree__name-tail")).toBeNull();
    expect(item(tree, "Inbox").querySelector(".tree__name-head")?.textContent).toBe("Inbox");
    // 14 px for each of the first three levels, 6 px for the fourth (R-3.6.152).
    expect(item(tree, "Areas").style.paddingInlineStart).toBe("4px");
    expect(item(tree, "Contracts").style.paddingInlineStart).toBe("46px");
    expect(row.style.paddingInlineStart).toBe("52px");
  });
});

describe("R-3.6.42: dragging a folder in the tree moves it, as Move to… does", () => {
  /** A drag's data as the browser hands it to each handler; `dropEffect` is what the tree said. */
  const dragData = () => ({ setData: () => undefined, effectAllowed: "", dropEffect: "", types: [] as string[], files: [] as File[] });
  const moveTo = (name: string) => en["notes.moved"].replace("{name}", name);
  /** Drags `row` over `onto` and drops it there; resolves to what the drag said over it. */
  const dragOnto = (row: HTMLElement, onto: HTMLElement) => {
    const data = dragData();
    fireEvent.dragStart(row, { dataTransfer: data });
    fireEvent.dragOver(onto, { dataTransfer: data });
    const said = { dropEffect: data.dropEffect, highlighted: onto.classList.contains("tree__row--drop") };
    fireEvent.drop(onto, { dataTransfer: data });
    fireEvent.dragEnd(row, { dataTransfer: data });
    return { ...said, effectAllowed: data.effectAllowed };
  };

  it("moves a folder dropped onto another folder into it, and Undo takes it back", async () => {
    const { tree, core } = await sidebarTree();
    const work = item(tree, "Work");
    expect(work).toHaveAttribute("draggable", "true");
    const said = dragOnto(work, item(tree, "daily"));
    expect(said).toEqual({ dropEffect: "move", highlighted: true, effectAllowed: "move" });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_folder", from: "Work", to: "daily/Work" }]);
    const toast = await screen.findByText(moveTo("Work").replace("{folder}", "daily"));
    await waitFor(() => {
      expect(within(tree).queryAllByRole("treeitem", { name: "Work" }).filter((row) => row.getAttribute("aria-level") === "1")).toEqual([]);
    });
    expect(item(tree, "daily")).not.toHaveClass("tree__row--drop");
    // Undo undoes each of the core's changes (one per file the move wrote), newest first.
    await undoesOnce(toast, core);
  });

  it("moves a folder dropped onto the tree outside any folder to the top level; a project's folder takes the project along", async () => {
    const { tree, core } = await sidebarTree();
    await userEvent.click(toggleOf(item(tree, "projects")));
    const said = dragOnto(await within(tree).findByRole("treeitem", { name: /^Website relaunch/ }), tree);
    expect(said.dropEffect).toBe("move");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_folder", from: "projects/Website relaunch", to: "Website relaunch" }]);
    expect(await screen.findByText(moveTo("Website relaunch").replace("{folder}", en["notes.topLevel"]))).toBeInTheDocument();
    // A project folder moved is the project renamed (R-3.10.16): the tree marks it where it is now,
    // and its mark opens the same project, by its key.
    const mark = await waitFor(() => {
      const row = within(tree).getAllByRole("treeitem", { name: /^Website relaunch/ }).find((r) => r.getAttribute("aria-level") === "1");
      return within(present(row)).getByRole("button", { name: en["notes.openProject"].replace("{name}", "Website relaunch") });
    });
    await userEvent.click(mark);
    expect(window.location.hash).toBe("#/projects/website");
    // The project's Notes tab shows its folder where it is now.
    at("#/projects/website?tab=notes");
    // (The Tasks tab's list has the project's name too: the wait is for the tab's tree.)
    const research = await waitFor(() => within(screen.getByRole("tree", { name: "Website relaunch" })).getByRole("treeitem", { name: "Research" }));
    expect(research.querySelector(".tree__label")).toHaveAttribute("title", "Research\nWebsite relaunch/Research");
  });

  it("refuses a folder dropped into itself or a folder in it, and onto the folder it is in: nothing is written and the drag says so", async () => {
    // Before, the folder row a row couldn't drop on passed the drag on to the tree's top level,
    // which said it could drop there.
    const { tree, core } = await sidebarTree();
    const toasts = toasted.length;
    await userEvent.click(toggleOf(item(tree, "projects")));
    await userEvent.click(toggleOf(await within(tree).findByRole("treeitem", { name: /^Website relaunch/ })));
    const website = item(tree, "Website relaunch");
    const research = await within(tree).findByRole("treeitem", { name: "Research" });
    const projects = item(tree, "projects");
    // Into itself, into a folder in it, and onto the folder it is in (where it is already).
    for (const [row, onto] of [
      [projects, projects],
      [projects, website],
      [projects, research],
      [website, projects],
    ] as const) {
      expect(dragOnto(row, onto)).toMatchObject({ dropEffect: "none", highlighted: false });
    }
    // A top-level folder dropped onto the top level: where it is already.
    expect(dragOnto(item(tree, "Work"), tree).dropEffect).not.toBe("move");
    // The same holds for a note onto its own folder.
    expect(dragOnto(item(tree, "Design notes"), website)).toMatchObject({ dropEffect: "none", highlighted: false });
    await settle();
    expect(core.applied).toEqual([]);
    expect(toasted.slice(toasts)).toEqual([]);
  });

  it("says why the core refused the move, with the folder's name", async () => {
    const { tree, core } = await sidebarTree();
    core.failNext("applyOps", new CoreError("conflict", "daily/Work exists"));
    dragOnto(item(tree, "Work"), item(tree, "daily"));
    expect(await screen.findByText(en["notes.failed"].replace("{name}", "Work").replace("{reason}", en["error.conflict"]))).toBeInTheDocument();
    expect(item(tree, "Work")).toHaveAttribute("aria-level", "1");
  });

  it("takes the note open in the editor along with its folder, and back with Undo (E13)", async () => {
    const { tree } = await sidebarTree((c) => {
      for (const path of ["Work/Q1 review.md", "daily/Work/Q1 review.md"]) c.data.notes[path] = { ...new NoteBuilder(path, "Q1 review").heading(1, "Q1 review").build(), hash: `h-${path}` };
    });
    // daily is open, so the folder's row is seen where it goes.
    await userEvent.click(item(tree, "daily"));
    await userEvent.click(item(tree, "Work"));
    at("#/notes/Work/Q1%20review.md");
    await waitFor(() => {
      expect(item(tree, "Q1 review")).toHaveAttribute("aria-current", "page");
    });
    dragOnto(item(tree, "Work"), item(tree, "daily"));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/daily/Work/Q1%20review.md");
    });
    // What was open below the folder stays open where it is now.
    await waitFor(() => {
      expect(item(tree, "Work")).toHaveAttribute("aria-expanded", "true");
    });
    const toast = await screen.findByText(moveTo("Work").replace("{folder}", "daily"));
    await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Work/Q1%20review.md");
    });
  });

  it("moves a folder in a project's Notes tab too", async () => {
    at("#/projects/website?tab=notes");
    const core = createDemoCore({ conflicts: false });
    const vault = core.data.vaults[0]?.id ?? ("" as VaultId);
    const project = "projects/Website relaunch";
    core.data.folders = [
      ...core.data.folders.map((f) => (f.path === project ? { ...f, folders: [...f.folders, `${project}/Drafts`] } : f)),
      folder(vault, `${project}/Drafts`, ["Sketch"]),
    ];
    renderApp({ core });
    const tree = await screen.findByRole("tree", { name: "Website relaunch" });
    const drafts = await within(tree).findByRole("treeitem", { name: "Drafts" });
    // Onto the project's own folder, the tree's top level, where it is already: nothing.
    expect(dragOnto(drafts, tree).dropEffect).not.toBe("move");
    expect(dragOnto(drafts, item(tree, "Research"))).toMatchObject({ dropEffect: "move", highlighted: true });
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "rename_folder", from: `${project}/Drafts`, to: `${project}/Research/Drafts` }]);
    expect(core.applied).toHaveLength(1);
    expect(await screen.findByText(moveTo("Drafts").replace("{folder}", "Research"))).toBeInTheDocument();
  });
});

describe("R-3.6.42, R-3.10.16: the real core takes a dragged project folder's move, and its Undo", () => {
  interface RealVault {
    applyOps(ops: readonly unknown[]): { changes: string[] };
    undo(change: string): unknown;
    listProjects(): { key: string; folder: string; title: string }[];
  }

  it("renames the project, keeping its key, and Undo puts it back", async () => {
    // The op the tree sends for the drag, as the sidebar's tree sends it over the demo vault.
    const { tree, core } = await sidebarTree();
    await userEvent.click(toggleOf(item(tree, "projects")));
    const data = { setData: () => undefined, effectAllowed: "", dropEffect: "", types: [] as string[], files: [] as File[] };
    fireEvent.dragStart(await within(tree).findByRole("treeitem", { name: /^Website relaunch/ }), { dataTransfer: data });
    fireEvent.dragOver(item(tree, "Work"), { dataTransfer: data });
    fireEvent.drop(item(tree, "Work"), { dataTransfer: data });
    const ops = present(core.applied.at(-1)).ops;
    expect(ops).toEqual([{ kind: "rename_folder", from: "projects/Website relaunch", to: "Work/Website relaunch" }]);
    await screen.findByText(en["notes.moved"].replace("{name}", "Website relaunch").replace("{folder}", "Work"));
    // The same folders in a real vault, the project made as the app makes one.
    const real = (await coreWasm().openVault("v-real", new MemoryStorage(), { init: { name: "V", timezone: "UTC" } })) as RealVault;
    real.applyOps([
      { kind: "create_folder", path: "projects" },
      { kind: "create_folder", path: "Work" },
    ]);
    real.applyOps([{ kind: "create_project", name: "Website relaunch", folder: "projects" }]);
    const [before] = real.listProjects();
    expect(before).toMatchObject({ folder: "projects/Website relaunch", title: "Website relaunch" });
    const result = real.applyOps(ops);
    expect(real.listProjects().map((p) => [p.key, p.title, p.folder])).toEqual([[before?.key, "Website relaunch", "Work/Website relaunch"]]);
    // Undo as the tree's toast does it: each change, newest first.
    for (const change of [...result.changes].reverse()) real.undo(change);
    expect(real.listProjects().map((p) => [p.key, p.folder])).toEqual([[before?.key, "projects/Website relaunch"]]);
  });
});
