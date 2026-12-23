// SPDX-License-Identifier: AGPL-3.0-or-later
// The live session's bridge (R-3.6.176; docs/proposals/app-sync.md §3.15, §5): an outside change
// during a session is in the session's text after it is taken in, and so in the file after the
// session's next write; nothing either side added is ever dropped.
import { ChangeSet, Text } from "@codemirror/state";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { bridge, textDiff } from "./liveText";

const apply = (text: string, changes: ChangeSet) => changes.apply(Text.of(text.split("\n"))).toString();

/** Random edits of a text: each a position, a length to delete and what to insert, from `alphabet`. */
function edits(alphabet: string) {
  return fc.array(fc.record({ at: fc.nat(), del: fc.nat({ max: 6 }), ins: fc.string({ unit: fc.constantFrom(...alphabet.split("")), maxLength: 5 }) }), { maxLength: 6 });
}

/** The edits applied one after another to `text`, as one change set. */
function changesOf(text: string, list: readonly { at: number; del: number; ins: string }[]): ChangeSet {
  let set = ChangeSet.empty(text.length);
  let doc = text;
  for (const e of list) {
    const from = doc.length === 0 ? 0 : e.at % (doc.length + 1);
    const to = Math.min(doc.length, from + e.del);
    const step = ChangeSet.of([{ from, to, insert: e.ins }], doc.length);
    doc = apply(doc, step);
    set = set.compose(step);
  }
  return set;
}

const count = (text: string, ch: string) => text.split(ch).length - 1;

const base = fc.string({ unit: fc.constantFrom("a", "b", "c", "\n", " "), maxLength: 60 });

describe("textDiff", () => {
  it("turns one text into the other", () => {
    fc.assert(
      fc.property(base, base, (before, after) => {
        expect(apply(before, textDiff(before, after))).toBe(after);
      }),
      { numRuns: 500 },
    );
  });

  it("keeps unchanged lines out of the change", () => {
    const diff = textDiff("one\ntwo\nthree\nfour\n", "one\n2\nthree\nfour!\n");
    const touched: [number, number][] = [];
    diff.iterChanges((from, to) => touched.push([from, to]));
    // "two" replaced, and the "!" added after "four": nothing else.
    expect(touched).toEqual([
      [4, 7],
      [18, 18],
    ]);
  });

  it("takes a very different text as one replacement", () => {
    const before = Array.from({ length: 2500 }, (_, i) => `a${String(i)}\n`).join("");
    const after = Array.from({ length: 2500 }, (_, i) => `b${String(i)}\n`).join("");
    expect(apply(before, textDiff(before, after))).toBe(after);
  });
});

describe("R-3.6.176: the bridge never loses an edit", () => {
  it("keeps every character the outside change and the session added, and both sides agree", () => {
    fc.assert(
      fc.property(base, edits("XY"), edits("PQ"), (text, outsideEdits, sessionEdits) => {
        const outside = apply(text, changesOf(text, outsideEdits));
        const since = changesOf(text, sessionEdits);
        const session = apply(text, since);
        const { apply: taken, since: after } = bridge(text, outside, since);
        const result = apply(session, taken);
        // The session's text with the outside change is the file's text with the session's edits.
        expect(apply(outside, after)).toBe(result);
        // Every character either side added is there (the base has none of them).
        for (const ch of ["X", "Y"]) expect(count(result, ch)).toBe(count(outside, ch));
        for (const ch of ["P", "Q"]) expect(count(result, ch)).toBe(count(session, ch));
      }),
      { numRuns: 1000 },
    );
  });

  it("takes in a change on another line exactly", () => {
    const text = "# Plan\n\n- [ ] Book the room\n- [ ] Order lunch\n";
    const outside = text.replace("Order lunch", "Order lunch for 12");
    const since = ChangeSet.of([{ from: 23, insert: "big " }], text.length);
    const { apply: taken } = bridge(text, outside, since);
    expect(apply(apply(text, since), taken)).toBe("# Plan\n\n- [ ] Book the big room\n- [ ] Order lunch for 12\n");
  });

  it("puts a line added from outside before what is typed at the same place, keeping both lines whole", () => {
    // Someone types a new last line while an agent adds a task at the end of the file: the task
    // never runs on after the typed words (found by coEditing.e2e.ts).
    const text = "# Plan\n\n- [ ] Book the room\n";
    const outside = `${text}- [ ] Send the invites\n`;
    const since = ChangeSet.of([{ from: text.length, insert: "- [ ] Order lunch" }], text.length);
    const { apply: taken, since: after } = bridge(text, outside, since);
    const result = apply(apply(text, since), taken);
    expect(result).toBe("# Plan\n\n- [ ] Book the room\n- [ ] Send the invites\n- [ ] Order lunch");
    expect(apply(outside, after)).toBe(result);
  });
});
