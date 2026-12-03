// SPDX-License-Identifier: AGPL-3.0-or-later
// What the live preview costs per update, for the tests that pin it to R-3.6.49's frame (16 ms):
// a note's specs from the core's parse, and the decorations for the whole text, each the median of
// 15 runs after a warm-up, so one slow run (a GC pause, a busy CI machine) doesn't decide.
import type { EditorView } from "@codemirror/view";
import type { ParsedNote } from "../core/types";
import { decorate } from "../shell/editor/livePreview";
import { buildSpecs, type DecoSpec } from "../shell/editor/specs";
import { NO_HOOKS } from "./previewHooks";

/** The median time of `run`, in ms. */
export function medianMs(run: () => void): number {
  for (let i = 0; i < 3; i += 1) run();
  const times: number[] = [];
  for (let i = 0; i < 15; i += 1) {
    const started = performance.now();
    run();
    times.push(performance.now() - started);
  }
  times.sort((a, b) => a - b);
  return times[7] ?? Infinity;
}

/** The specs of `text` (parsed as `parsed`) and the median cost of making them and, in `view`'s state, its decorations. */
export function previewCost(view: EditorView, text: string, parsed: ParsedNote): { readonly specs: readonly DecoSpec[]; readonly build: number; readonly decorations: number } {
  let specs: readonly DecoSpec[] = [];
  const build = medianMs(() => {
    specs = buildSpecs(parsed, text);
  });
  const state = view.state.update({ changes: { from: 0, to: view.state.doc.length, insert: text } }).state;
  const decorations = medianMs(() => {
    decorate(state, specs, false, NO_HOOKS);
  });
  return { specs, build, decorations };
}
