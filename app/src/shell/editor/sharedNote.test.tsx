// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.109: one document per note. The same note in two panes is one document (one save path,
// one revision): what is typed in one shows in the other and is saved once. A tab's editor that
// goes (the tab shown no more, or closed) saves its unsaved text first, never drops it (E13).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { undo } from "@codemirror/commands";
import type { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { Op } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH, websiteNote } from "../../test/demoData";
import type { FakeCore } from "../../test/fakeCore";
import { noteEditors } from "../../test/noteEditors";
import { renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import * as L from "../layout/layout";
import { LAYOUT_KEY } from "../layout/useLayout";
import { freshModel } from "./editorFormat";
import { searchPanelOpen } from "./findPanel";
import { SAVE_DELAY_MS } from "./sharedNote";
import { keptTabs } from "../layout/Workspace";

// These pin what happens when a tab's editor goes (R-3.6.109): a tab shown no longer unmounts the
// ones before it (R-3.6.154, kept tabs), so here a pane keeps only the shown tab drawn, as it
// does once more tabs were shown than it keeps.
beforeEach(() => {
  keptTabs.count = 1;
});
afterEach(() => {
  keptTabs.count = 4;
});

const NOTE: L.Tab["route"] = { section: "notes", path: PROJECT_PATH };

/** The note editors on the page, once `count` are made and parsed. */
async function editors(count: number): Promise<EditorView[]> {
  const views = await noteEditors(count);
  await waitFor(() => {
    for (const view of views) expect(freshModel(view.state)).not.toBeNull();
  });
  await settle();
  return views;
}

async function start(layout: L.Layout, core: FakeCore = createDemoCore()) {
  window.localStorage.setItem(LAYOUT_KEY, L.serializeLayout(layout));
  window.location.hash = "";
  renderApp({ core });
  // The first page, and the loads it started, before anything is typed.
  await screen.findAllByRole("heading", { level: 1 });
  await settle();
  return core;
}

const writes = (core: FakeCore) => core.applied.flatMap((a) => a.ops).filter((op): op is Extract<Op, { kind: "write_note" }> => op.kind === "write_note");

function type(view: EditorView, text: string, at = 0) {
  act(() => {
    view.dispatch({ changes: { from: at, insert: text } });
  });
}

describe("R-3.6.109: the same note in two panes", () => {
  it("is one document: typed in one, shown in the other, saved once", async () => {
    const core = await start(L.openBeside(L.initialLayout(NOTE), NOTE, true));
    const [left, right] = await editors(2);
    if (left === undefined || right === undefined) throw new Error("two editors");
    type(left, "Left ");
    expect(right.state.doc.toString()).toBe(left.state.doc.toString());
    type(right, "Right ", right.state.doc.length);
    expect(left.state.doc.toString()).toBe(right.state.doc.toString());
    await waitFor(
      () => {
        expect(writes(core)).toHaveLength(1);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    expect(writes(core)[0]).toMatchObject({ expected: "h-0", text: `Left ${websiteNote().text}Right ` });
    await settle();
    expect(writes(core)).toHaveLength(1);
    // The next save expects the version the first one made: no conflict with itself.
    type(right, "Again ");
    await waitFor(
      () => {
        expect(writes(core)).toHaveLength(2);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    expect(writes(core)[1]?.expected).not.toBe("h-0");
    expect(left.state.doc.toString().startsWith("Again Left ")).toBe(true);
    await settle();
  });

  it("keeps the other pane's editor, and its unsaved text, when one of them closes", async () => {
    const core = await start(L.openBeside(L.openTab(L.initialLayout({ section: "today" }), NOTE), NOTE, true));
    const [left, right] = await editors(2);
    if (left === undefined || right === undefined) throw new Error("two editors");
    type(left, "Kept ");
    // The left pane shows Today: its editor goes, the right one stays with the text.
    await userEvent.click(within(screen.getByRole("tablist", { name: en["tabs.labelLeft"] })).getByRole("tab", { name: en["nav.today"] }));
    await editors(1);
    expect(right.state.doc.toString().startsWith("Kept ")).toBe(true);
    await waitFor(
      () => {
        expect(writes(core).map((w) => w.text.slice(0, 5))).toEqual(["Kept "]);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    await settle();
  });
});

describe("R-3.6.109: each pane keeps its own undo history", () => {
  it("undoes in one pane only what was typed there", async () => {
    await start(L.openBeside(L.initialLayout(NOTE), NOTE, true));
    const [left, right] = await editors(2);
    if (left === undefined || right === undefined) throw new Error("two editors");
    type(left, "Left ");
    type(right, "Right ", right.state.doc.length);
    // Undone as often as it can be: the right pane's history holds its own typing only.
    act(() => {
      while (undo(right));
    });
    expect(right.state.doc.toString()).toBe(`Left ${websiteNote().text}`);
    expect(left.state.doc.toString()).toBe(`Left ${websiteNote().text}`);
    await settle();
  });
});

describe("R-3.6.107: page-wide keys act on the active pane's note", () => {
  it("opens find with Mod+F from the page in the active pane's editor only", async () => {
    await start(L.openBeside(L.initialLayout(NOTE), NOTE, true));
    const [left, right] = await editors(2);
    if (left === undefined || right === undefined) throw new Error("two editors");
    fireEvent.pointerDown(screen.getByRole("region", { name: en["pane.left"] }));
    fireEvent.keyDown(document.body, { key: "f", code: "KeyF", ctrlKey: true });
    expect(searchPanelOpen(left.state)).toBe(true);
    expect(searchPanelOpen(right.state)).toBe(false);
    await settle();
  });
});

/** The ways a tab's editor goes while it holds unsaved text. */
const LEAVINGS = [
  ["another tab shown", async () => userEvent.click(screen.getByRole("tab", { name: en["nav.today"] }))],
  ["the tab closed", async () => userEvent.click(screen.getByRole("button", { name: en["tabs.close"].replace("{title}", "Website relaunch") }))],
  [
    "the tab closed from the keyboard",
    async () => {
      act(() => {
        screen.getByRole("tab", { name: "Website relaunch" }).focus();
      });
      await userEvent.keyboard("{Delete}");
    },
  ],
  ["Ctrl+Tab", async () => userEvent.keyboard("{Control>}{Tab}{/Control}")],
] as const;

/** Types `text`, then shows another tab while the save fails: the text is kept, and a toast says so. */
async function leaveUnsaved(core: FakeCore, view: EditorView, text: string) {
  core.failNext("applyOps", new CoreError("io"));
  type(view, text);
  await userEvent.click(screen.getByRole("tab", { name: en["nav.today"] }));
  expect(await screen.findByText(en["editor.leftUnsaved"].replace("{title}", "Website relaunch").replace("{reason}", en["error.io"]))).toBeInTheDocument();
}

describe("R-3.6.109, R-3.6.154: a kept tab's unsaved text (the pane keeps its last tabs drawn)", () => {
  /** The note shown after Today, typed in, with the pane keeping its default number of tabs. */
  async function typedInKept() {
    keptTabs.count = 4;
    const sections = ["inbox", "upcoming", "views", "projects"] as const;
    let layout = L.initialLayout({ section: "today" });
    for (const section of sections) layout = L.openTab(layout, { section });
    const core = await start(L.openTab(layout, NOTE));
    const [view] = await editors(1);
    if (view === undefined) throw new Error("an editor");
    // When each write was asked for.
    const at: number[] = [];
    const apply = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      at.push(Date.now());
      return apply(vault, ops);
    };
    const typed = Date.now();
    type(view, "Typed ");
    await settle();
    return { core, at, typed };
  }
  const show = async (name: string) => {
    await userEvent.click(screen.getByRole("tab", { name }));
  };

  it("saves it from the hidden, kept editor after the pause in the typing", async () => {
    const { core } = await typedInKept();
    await show(en["nav.today"]);
    // Kept, hidden: the editor is still there, and its save still goes.
    expect(document.querySelector(".note__editor")).not.toBeNull();
    await waitFor(
      () => {
        expect(writes(core).map((w) => w.text)).toEqual([`Typed ${websiteNote().text}`]);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    await settle();
  });

  it("saves it at once when a fifth tab shown drops the kept editor before its save", async () => {
    const { core, at, typed } = await typedInKept();
    for (const name of [en["nav.inbox"], en["nav.upcoming"], en["nav.views"], en["nav.projects"]]) fireEvent.click(screen.getByRole("tab", { name }));
    const dropped = Date.now();
    expect(document.querySelector(".note__editor")).toBeNull();
    await waitFor(
      () => {
        expect(writes(core).map((w) => w.text)).toEqual([`Typed ${websiteNote().text}`]);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    // Written as the editor went, not by the pause's timer (which would wait SAVE_DELAY_MS from the typing).
    expect(dropped - typed).toBeLessThan(SAVE_DELAY_MS);
    expect((at[0] ?? Infinity) - typed).toBeLessThan(SAVE_DELAY_MS);
    await settle();
  });
});

describe("R-3.6.109: an inactive tab's unsaved text is saved, not lost", () => {
  it.each(LEAVINGS)("when its editor goes by %s", async (_name, leave) => {
    const core = await start(L.openTab(L.initialLayout({ section: "today" }), NOTE));
    const [view] = await editors(1);
    if (view === undefined) throw new Error("an editor");
    await waitFor(() => {
      expect(screen.getByRole("tab", { name: "Website relaunch" })).toBeInTheDocument();
    });
    type(view, "Typed ");
    await leave();
    await waitFor(() => {
      expect(writes(core).map((w) => w.text)).toEqual([`Typed ${websiteNote().text}`]);
    });
    await settle();
    expect(screen.queryByText(/couldn’t be saved/i)).toBeNull();
  });

  it("shows the saved text when the tab is shown again before its save has landed", async () => {
    const core = await start(L.openTab(L.initialLayout({ section: "today" }), NOTE));
    const [view] = await editors(1);
    if (view === undefined) throw new Error("an editor");
    // The save is held until the tab is shown again.
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const apply = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      await held;
      return apply(vault, ops);
    };
    type(view, "Early ");
    await userEvent.click(screen.getByRole("tab", { name: en["nav.today"] }));
    await userEvent.click(screen.getByRole("tab", { name: "Website relaunch" }));
    release();
    const [again] = await editors(1);
    expect(again?.state.doc.toString()).toBe(`Early ${websiteNote().text}`);
    expect(writes(core)).toHaveLength(1);
  });

  it("keeps the text when the save fails as the editor goes, and saves it when the tab is shown again", async () => {
    const core = await start(L.openTab(L.initialLayout({ section: "today" }), NOTE));
    const [view] = await editors(1);
    if (view === undefined) throw new Error("an editor");
    await leaveUnsaved(core, view, "Failed ");
    fireEvent.click(screen.getByRole("tab", { name: "Website relaunch" }));
    const [again] = await editors(1);
    expect(again?.state.doc.toString()).toBe(`Failed ${websiteNote().text}`);
    await waitFor(
      () => {
        expect(writes(core).at(-1)?.text).toBe(`Failed ${websiteNote().text}`);
      },
      { timeout: SAVE_DELAY_MS + 2000 },
    );
    await settle();
  });

  it("keeps the kept text when the tab is shown and left again before the note has been read", async () => {
    const core = await start(L.openTab(L.initialLayout({ section: "today" }), NOTE));
    const [view] = await editors(1);
    if (view === undefined) throw new Error("an editor");
    await leaveUnsaved(core, view, "Kept ");
    // The note's read is held while the tab is shown and left again (E13).
    let release: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const read = core.readNote.bind(core);
    core.readNote = async (vault, path) => {
      await held;
      return read(vault, path);
    };
    fireEvent.click(screen.getByRole("tab", { name: "Website relaunch" }));
    await settle();
    fireEvent.click(screen.getByRole("tab", { name: en["nav.today"] }));
    await settle();
    release();
    await settle();
    core.readNote = read;
    fireEvent.click(screen.getByRole("tab", { name: "Website relaunch" }));
    const [again] = await editors(1);
    expect(again?.state.doc.toString()).toBe(`Kept ${websiteNote().text}`);
    await settle();
  });
});
