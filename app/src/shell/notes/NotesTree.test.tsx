import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { folder } from "../../test/fakeFolders";
import { NoteBuilder } from "../../test/noteBuilder";
import { present, renderApp, toggleOf } from "../../test/render";

// 06 "Notes tree" (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).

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
    await userEvent.type(screen.getByRole("searchbox", { name: en["notes.filter"] }), "2026");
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
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"] }];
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
    const change = core.applied.length;
    await userEvent.click(within(present(toast.parentElement)).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toHaveLength(1);
    });
    expect(core.applied).toHaveLength(change);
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
    await userEvent.type(screen.getByRole("searchbox", { name: en["notes.filter"] }), "q1 REVIEW");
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

describe("R-3.6.1, R-3.6.43: projects in the sidebar and on their page", () => {
  // In the Tasks tab, with "New project" as the "+" beside Projects rather than a row of the
  // list (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
  it("lists the project folders under Projects, and makes a new one with the + beside it", async () => {
    at("#/projects");
    const { core } = renderApp({ core: createDemoCore({ conflicts: false }) });
    const list = await screen.findByRole("list", { name: en["nav.projects"] });
    expect(within(list).getAllByRole("link").map((l) => l.textContent)).toEqual(["Website relaunch", "Garden"]);
    // The list's only buttons are each project's "…" menu (R-3.6.61,
    // docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md); "+" is beside the heading.
    expect(within(list).getAllByRole("button").map((b) => b.getAttribute("aria-label"))).toEqual(["Website relaunch", "Garden"].map((title) => en["project.menu"].replace("{title}", title)));
    const add = within(present(document.getElementById("sidebar"))).getByRole("button", { name: en["project.new"] });
    expect(add).toHaveAttribute("title", en["project.new"]);
    await userEvent.click(add);
    // R-3.6.43: a name and a folder, the vault's root selected (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
    const dialog = screen.getByRole("dialog");
    const folder = within(dialog).getByRole("combobox", { name: en["project.folder"] });
    await within(folder).findByRole("option", { name: "Work" });
    expect(folder).toHaveValue("");
    expect(within(folder).getAllByRole("option").map((o) => o.textContent)).toEqual([en["notes.topLevel"], "Work", "daily", "projects", "projects/Website relaunch", "projects/Website relaunch/Research"]);
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Kitchen{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_project", name: "Kitchen", folder: "" }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/projects/kitchen");
    });
  });

  it("makes a new project in the folder picked instead of the root (R-3.6.43)", async () => {
    at("#/projects");
    const { core } = renderApp({ core: createDemoCore({ conflicts: false }) });
    await screen.findByRole("list", { name: en["nav.projects"] });
    await userEvent.click(within(present(document.getElementById("sidebar"))).getByRole("button", { name: en["project.new"] }));
    const dialog = screen.getByRole("dialog");
    const folder = within(dialog).getByRole("combobox", { name: en["project.folder"] });
    await within(folder).findByRole("option", { name: "Work" });
    await userEvent.selectOptions(folder, "Work");
    const save = within(dialog).getByRole("button", { name: en["notes.save"] });
    expect(save).toBeDisabled();
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Shed");
    await userEvent.click(save);
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_project", name: "Shed", folder: "Work" }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/projects/shed");
    });
  });

  it("shows a project's folder in its Notes tab", async () => {
    at("#/projects/website?tab=notes");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    const tree = await screen.findByRole("tree", { name: "Website relaunch" });
    await within(tree).findByRole("treeitem", { name: "Research" });
    // Notes by file name: the project's index.md is "index" (R-3.6.41).
    expect(names(tree)).toEqual(["Research", "Design notes", "index"]);
    await userEvent.click(item(tree, "Design notes"));
    expect(window.location.hash).toBe("#/notes/projects/Website%20relaunch/Design%20notes.md");
  });
});
