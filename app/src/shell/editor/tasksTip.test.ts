// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.136: the "Make into tasks" tip's triggers in the editor (docs/proposals/list-to-tasks.md
// §3.2, §5): it is asked for once a selection that takes in list items has been still for 400 ms,
// for the items it would make tasks (nested ones counted), placed off the selection; typing,
// moving the selection, a pointer held down in the text or leaving the text hides it; Escape
// dismisses it for that selection; Alt+Enter runs it; never in a read-only editor, a code block
// or a table, and only on the core's parse of the text as it is.
import { EditorSelection, EditorState, type Extension } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { coreParse } from "../../test/coreParse";
import { parseField, setParse } from "./editorFormat";
import { tasksTip, TIP_DELAY_MS, type TasksTipHooks } from "./tasksTip";

beforeEach(() => {
  vi.useFakeTimers();
  onTestFinished(() => {
    vi.useRealTimers();
  });
});

const LIST = "Shopping\n- milk\n  1. oat\n- eggs\n\nAfter.\n";

/** An editor with the tip's triggers whose text the core parses after every change, unless `parse` is false. */
function setup(text = LIST, extra: Extension = [], parse = true) {
  let shown = false;
  const hooks = {
    show: vi.fn(() => {
      shown = true;
    }),
    hide: vi.fn(() => {
      shown = false;
    }),
    shown: () => shown,
    run: vi.fn(),
  } satisfies TasksTipHooks;
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({ doc: text, extensions: [parseField, tasksTip(hooks), extra] }),
    dispatchTransactions: (trs, v) => {
      v.update(trs);
      if (parse && trs.some((tr) => tr.docChanged)) v.dispatch({ effects: setParse.of(coreParse("a.md", v.state.doc.toString())) });
    },
  });
  view.dispatch({ effects: setParse.of(coreParse("a.md", text)) });
  onTestFinished(() => {
    view.destroy();
  });
  view.focus();
  // jsdom lays nothing out: a position's box is made up, as a browser would measure it.
  vi.spyOn(view, "coordsAtPos").mockImplementation((pos) => ({ left: pos, right: pos + 1, top: pos * 10, bottom: pos * 10 + 8 }));
  return { view, hooks };
}

const select = (view: EditorView, from: number, to: number) => {
  view.dispatch({ selection: EditorSelection.range(from, to) });
};
const key = (view: EditorView, k: string, alt = false) => runScopeHandlers(view, new KeyboardEvent("keydown", { key: k, altKey: alt }), "editor");

describe("R-3.6.136: the Make into tasks tip", () => {
  it("is asked for 400 ms after a selection over list items settles, counting nested items, placed off the selection", () => {
    const { view, hooks } = setup();
    const from = LIST.indexOf("- milk");
    const to = LIST.indexOf("eggs") + 4;
    select(view, from, to);
    vi.advanceTimersByTime(TIP_DELAY_MS - 1);
    expect(hooks.show).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    // "milk", the nested "oat" and "eggs".
    expect(hooks.show).toHaveBeenCalledWith({ left: to, top: from * 10, bottom: to * 10 + 8 }, 3);
  });

  it("isn't asked for a cursor, a selection with no list item, or one of tasks only", () => {
    const { view, hooks } = setup("Text\n- [ ] done already\n");
    view.dispatch({ selection: EditorSelection.cursor(7) });
    vi.advanceTimersByTime(TIP_DELAY_MS);
    select(view, 0, 4);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    select(view, 5, 23);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).not.toHaveBeenCalled();
  });

  it("hides as the text is typed in or the selection moves, and comes back once a new selection settles", () => {
    const { view, hooks } = setup();
    select(view, LIST.indexOf("- milk"), LIST.indexOf("- eggs"));
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
    view.dispatch({ changes: { from: LIST.length, insert: "x" } });
    expect(hooks.hide).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(2);
    select(view, LIST.indexOf("- eggs"), LIST.indexOf("- eggs") + 3);
    expect(hooks.hide).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenLastCalledWith(expect.anything(), 1);
  });

  it("is dismissed by Escape for that selection only; Escape does what it did when no tip shows", () => {
    const { view, hooks } = setup();
    expect(key(view, "Escape")).toBe(false);
    const from = LIST.indexOf("- milk");
    select(view, from, from + 6);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(key(view, "Escape")).toBe(true);
    expect(hooks.hide).toHaveBeenCalled();
    // The same selection again: no tip.
    select(view, from, from + 6);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
    // Another selection: it comes back.
    select(view, from, from + 5);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(2);
  });

  it("runs on Alt+Enter while it shows, and Alt+Enter does nothing of its own otherwise", () => {
    const { view, hooks } = setup();
    expect(key(view, "Enter", true)).toBe(false);
    select(view, LIST.indexOf("- milk"), LIST.indexOf("- eggs"));
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(key(view, "Enter", true)).toBe(true);
    expect(hooks.hide).toHaveBeenCalled();
    expect(hooks.run).toHaveBeenCalledWith(view);
  });

  it("never shows in a code block or a table", () => {
    const code = "```\n- a\n- b\n```\n\n| - a | b |\n| --- | --- |\n| - c | d |\n";
    const { view, hooks } = setup(code);
    select(view, 4, 11);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    select(view, code.indexOf("| - a"), code.length - 1);
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).not.toHaveBeenCalled();
  });

  it("never shows in a read-only editor", () => {
    const { view, hooks } = setup(LIST, EditorState.readOnly.of(true));
    select(view, LIST.indexOf("- milk"), LIST.indexOf("- eggs"));
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).not.toHaveBeenCalled();
  });

  it("waits while a pointer is held down in the text (a drag selecting, a selection handle on a touch screen), then settles", () => {
    const { view, hooks } = setup();
    view.contentDOM.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    select(view, LIST.indexOf("- milk"), LIST.indexOf("- eggs"));
    vi.advanceTimersByTime(TIP_DELAY_MS * 3);
    expect(hooks.show).not.toHaveBeenCalled();
    window.dispatchEvent(new Event("pointerup"));
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
  });

  it("waits for the core's parse of the text as it is now", () => {
    const { view, hooks } = setup(LIST, [], false);
    view.dispatch({ changes: { from: 0, insert: "- new\n" }, selection: EditorSelection.range(0, 5) });
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).not.toHaveBeenCalled();
    view.dispatch({ effects: setParse.of(coreParse("a.md", view.state.doc.toString())) });
    expect(hooks.show).toHaveBeenCalledWith(expect.anything(), 1);
  });

  it("hides when the text loses the focus, and follows a scroll", () => {
    const { view, hooks } = setup();
    select(view, LIST.indexOf("- milk"), LIST.indexOf("- eggs"));
    vi.advanceTimersByTime(TIP_DELAY_MS);
    window.dispatchEvent(new Event("scroll"));
    expect(hooks.show).toHaveBeenCalledTimes(2);
    view.contentDOM.blur();
    // CodeMirror reads the focus change on its next update.
    view.dispatch({});
    expect(hooks.hide).toHaveBeenCalled();
  });

  it("hides when a scroll takes the selection out of the rendered text", () => {
    const { view, hooks } = setup();
    select(view, LIST.indexOf("- milk"), LIST.indexOf("- eggs"));
    vi.advanceTimersByTime(TIP_DELAY_MS);
    expect(hooks.show).toHaveBeenCalledTimes(1);
    // CodeMirror has no box for a position outside the viewport it renders.
    vi.spyOn(view, "coordsAtPos").mockReturnValue(null);
    window.dispatchEvent(new Event("scroll"));
    expect(hooks.hide).toHaveBeenCalled();
    expect(hooks.show).toHaveBeenCalledTimes(1);
  });
});
