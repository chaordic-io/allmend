// SPDX-License-Identifier: AGPL-3.0-or-later
// The "Make into tasks" tip's triggers in the editor (R-3.6.136; docs/proposals/list-to-tasks.md
// §3.2): once a selection that takes in list items has been still for 400 ms (no typing, no
// pointer held down), the tip is asked for, anchored at the selection so it never covers it;
// typing, moving the selection, a press in the text or leaving the text hides it; Escape dismisses
// it for that selection; Alt+Enter runs it. Never in a read-only editor, nor with the selection in
// a code block or a table. The tip itself is React's (on the anchored popover, ../ui/AnchoredPopover.tsx);
// this only says when, where and for how many items.
import { type EditorState, type Extension, Prec } from "@codemirror/state";
import { EditorView, keymap, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import type { ParsedNote } from "../../core/types";
import type { Anchor } from "../ui/AnchoredPopover";
import { freshModel, freshParse, setParse } from "./editorFormat";
import { tasksToMake } from "./formatting";

/** How long a selection is still before the tip shows (proposal §3.2, convention). */
export const TIP_DELAY_MS = 400;

export interface TasksTipHooks {
  /** Show the tip (or move it) at `anchor`, for `count` items. */
  readonly show: (anchor: Anchor, count: number) => void;
  /** Hide it. */
  readonly hide: () => void;
  /** Whether it is showing now (it also closes itself, on a press elsewhere). */
  readonly shown: () => boolean;
  /** Run "Make into tasks" on the editor's selection (Alt+Enter). */
  readonly run: (view: EditorView) => void;
}

/** Whether `line` is in a code block or a table, as the core parsed the text. */
function inCodeOrTable(parsed: ParsedNote, line: number): boolean {
  const within = (block: { readonly line: number; readonly last_line: number }) => block.line <= line && line <= block.last_line;
  return parsed.code_blocks.some(within) || (parsed.blocks ?? []).some((block) => block.kind === "table" && within(block));
}

/** How many items the tip would make tasks for the selection in `state`: 0 for no tip, null until the core has parsed the text. */
export function tipCount(state: EditorState): number | null {
  const sel = state.selection.main;
  if (sel.empty || state.readOnly || !state.facet(EditorView.editable)) return 0;
  const parsed = freshParse(state);
  const model = freshModel(state);
  if (parsed === null || model === null) return null;
  if ([sel.anchor, sel.head].some((pos) => inCodeOrTable(parsed, state.doc.lineAt(pos).number))) return 0;
  return tasksToMake(state, model).length;
}

/** The tip's triggers, with `hooks` from the editor's host. */
export function tasksTip(hooks: TasksTipHooks): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      timer: ReturnType<typeof setTimeout> | null = null;
      /** The selection Escape dismissed the tip for: it comes back only for another one. */
      dismissed: { readonly anchor: number; readonly head: number } | null = null;
      /** A pointer is held down in the text (a drag selecting): the selection isn't settled. */
      pressed = false;
      /** The delay passed before the core parsed the text: the tip is asked for once it has. */
      waiting = false;
      readonly view: EditorView;
      readonly release = () => {
        if (!this.pressed) return;
        this.pressed = false;
        this.schedule();
      };
      readonly scrolled = () => {
        if (hooks.shown()) this.evaluate();
      };
      constructor(view: EditorView) {
        this.view = view;
        window.addEventListener("pointerup", this.release, true);
        window.addEventListener("pointercancel", this.release, true);
        window.addEventListener("scroll", this.scrolled, { capture: true, passive: true });
      }
      update(u: ViewUpdate) {
        const sel = u.state.selection.main;
        if (this.dismissed !== null && (u.docChanged || this.dismissed.anchor !== sel.anchor || this.dismissed.head !== sel.head)) this.dismissed = null;
        if (u.docChanged || u.selectionSet || (u.focusChanged && !u.view.hasFocus)) {
          this.hide();
          this.schedule();
          return;
        }
        if (u.focusChanged) this.schedule();
        else if (this.waiting && u.transactions.some((tr) => tr.effects.some((e) => e.is(setParse)))) this.evaluate();
      }
      hide() {
        this.waiting = false;
        if (hooks.shown()) hooks.hide();
      }
      dismiss() {
        const sel = this.view.state.selection.main;
        this.dismissed = { anchor: sel.anchor, head: sel.head };
        this.clear();
        this.hide();
      }
      schedule() {
        this.clear();
        if (this.pressed || this.view.state.selection.main.empty) return;
        this.timer = setTimeout(() => {
          this.timer = null;
          this.evaluate();
        }, TIP_DELAY_MS);
      }
      evaluate() {
        this.waiting = false;
        const { state } = this.view;
        const sel = state.selection.main;
        if (!this.view.hasFocus || this.pressed || (this.dismissed?.anchor === sel.anchor && this.dismissed.head === sel.head)) return;
        const count = tipCount(state);
        if (count === null) {
          this.waiting = true;
          return;
        }
        if (count === 0) {
          this.hide();
          return;
        }
        // Above the selection's first line or below its last, so it never covers the selection.
        const start = this.view.coordsAtPos(sel.from, 1);
        const end = this.view.coordsAtPos(sel.to, -1);
        if (start === null || end === null) {
          this.hide();
          return;
        }
        hooks.show({ left: end.left, top: start.top, bottom: end.bottom }, count);
      }
      clear() {
        if (this.timer !== null) clearTimeout(this.timer);
        this.timer = null;
      }
      destroy() {
        this.clear();
        window.removeEventListener("pointerup", this.release, true);
        window.removeEventListener("pointercancel", this.release, true);
        window.removeEventListener("scroll", this.scrolled, { capture: true });
      }
    },
    {
      eventHandlers: {
        pointerdown() {
          this.pressed = true;
          this.clear();
          this.hide();
        },
      },
    },
  );
  const keys = Prec.highest(
    keymap.of([
      {
        key: "Escape",
        run: (view) => {
          if (!hooks.shown()) return false;
          view.plugin(plugin)?.dismiss();
          return true;
        },
      },
      {
        key: "Alt-Enter",
        run: (view) => {
          if (!hooks.shown()) return false;
          view.plugin(plugin)?.hide();
          hooks.run(view);
          return true;
        },
      },
    ]),
  );
  return [plugin, keys];
}
