// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: the live view keeps what it drew when an edit or a cursor move changes nothing it
// depends on (./livePreview.ts `cursorKey`, `sameSpecs`): what it shows is always what drawing
// it all again would show.
import { EditorSelection, EditorState, type Transaction, type TransactionSpec } from "@codemirror/state";
import { type DecorationSet, EditorView } from "@codemirror/view";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { NO_HOOKS } from "../../test/previewHooks";
import { decorate, livePreview, sameSpecs, setSpecs } from "./livePreview";
import { buildSpecs } from "./specs";

const NOTE = [
  "# A note",
  "",
  "Some **bold** text and a [[Linked note]] in a line, then more words.",
  "",
  "- [ ] A task @due(2026-12-10)",
  "- A bullet with _emphasis_",
  "",
  "## Second",
  "",
  "A paragraph with a [link](https://example.com) and `code`.",
  "Another line with [[Another note]] near its end.",
].join("\n");

const specsOf = (text: string) => buildSpecs(coreParse("a.md", text), text);

/** The decorations as plain records: where, and what (a class or a widget's kind). */
function drawn(set: DecorationSet, length: number): string[] {
  const out: string[] = [];
  set.between(0, length, (from, to, value) => {
    const spec = value.spec as { class?: string; widget?: object; attributes?: unknown };
    out.push(`${String(from)}-${String(to)}:${spec.class ?? spec.widget?.constructor.name ?? "replace"}`);
  });
  return out.sort();
}

function shown(state: EditorState): string[] {
  const sources = state.facet(EditorView.decorations);
  const set = sources.find((s): s is DecorationSet => typeof s !== "function");
  if (set === undefined) throw new Error("no decorations");
  return drawn(set, state.doc.length);
}

const fresh = (state: EditorState) => drawn(decorate(state, specsOf(state.doc.toString()), false, NO_HOOKS), state.doc.length);

/** As the editor does: the transaction, then the core's parse of its text. */
function step(state: EditorState, spec: TransactionSpec): EditorState {
  const tr: Transaction = state.update(spec);
  const parsed = tr.state.update({ effects: setSpecs.of(specsOf(tr.state.doc.toString())) });
  return parsed.state;
}

describe("R-3.6.154: the live view draws incrementally, as drawing it all again would", () => {
  it("typing within a line, and moving the cursor along it and across lines and links", () => {
    fc.assert(
      fc.property(
        fc.array(
          fc.oneof(
            fc.record({ kind: fc.constant("type" as const), text: fc.constantFrom("a", " ", "*", "x", "[", "]", "_") }),
            fc.record({ kind: fc.constant("move" as const), to: fc.nat() }),
            fc.record({ kind: fc.constant("back" as const) }),
          ),
          { maxLength: 25 },
        ),
        fc.nat(),
        (actions, start) => {
          let state = EditorState.create({
            doc: NOTE,
            selection: EditorSelection.cursor(start % NOTE.length),
            extensions: [livePreview(NO_HOOKS, specsOf(NOTE))],
          });
          for (const action of actions) {
            const at = state.selection.main.head;
            if (action.kind === "type") state = step(state, { changes: { from: at, insert: action.text }, selection: EditorSelection.cursor(at + 1) });
            else if (action.kind === "back") {
              if (at > 0 && state.doc.sliceString(at - 1, at) !== "\n") state = step(state, { changes: { from: at - 1, to: at }, selection: EditorSelection.cursor(at - 1) });
            } else state = state.update({ selection: EditorSelection.cursor(action.to % (state.doc.length + 1)) }).state;
            expect(shown(state)).toEqual(fresh(state));
          }
        },
      ),
      { numRuns: 60 },
    );
  });
});

describe("R-3.6.154: sameSpecs", () => {
  it("is true for the same specs, false for any field that differs", () => {
    const a = specsOf(NOTE);
    const b = specsOf(NOTE);
    expect(sameSpecs(a, b)).toBe(true);
    expect(sameSpecs(a, b.slice(1))).toBe(false);
    const moved = b.map((s, i) => (i === 2 ? { ...s, from: s.from + 1 } : s));
    expect(sameSpecs(a, moved)).toBe(false);
    const other = b.map((s, i) => (i === 3 ? { ...s, extra: 1 } : s));
    expect(sameSpecs(a, other)).toBe(false);
  });
});
