// SPDX-License-Identifier: AGPL-3.0-or-later
// "Make into tasks" (R-3.6.136; docs/proposals/list-to-tasks.md §3.1, §5), on the real core's
// parse of each text (../../test/coreParse.ts): only `[ ] ` goes in, where a selected item's text
// starts, and every item nested under it at every depth becomes a task too, a subtask of the one
// above it (R-3.2.41) as the core's parse says. `‸` marks the cursor, `«…»` a selection.
import { history, undo } from "@codemirror/commands";
import { EditorSelection, EditorState, type Transaction } from "@codemirror/state";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { after, at, model } from "../../test/marked";
import { makeIntoTasks, ParseModel, tasksToMake } from "./formatting";

/** The text after "Make into tasks", the selection marked; the text unchanged when nothing is made a task. */
function run(marked: string): string {
  const state = at(marked);
  return after(state, makeIntoTasks(state, model(state)) ?? {});
}

/** The tasks of `text` as the core parses them: line, status, title, and the line of the task above. */
function tasks(text: string) {
  const parsed = coreParse("a.md", text);
  return parsed.tasks.map((task) => ({
    line: task.location.line,
    status: task.status,
    title: task.title,
    parent: task.parent === null ? null : (parsed.tasks[task.parent]?.location.line ?? -1),
  }));
}

describe("R-3.6.136: Make into tasks", () => {
  it("makes bullets with -, * and + open tasks, keeping their markers and the selection on the same text", () => {
    expect(run("«- milk\n* eggs\n+ tea»\n")).toBe("«- [ ] milk\n* [ ] eggs\n+ [ ] tea»\n");
    // A selection starting at an item's text stays on it.
    expect(run("- «milk»\n")).toBe("- [ ] «milk»\n");
  });

  it("keeps a numbered item's number and delimiter (§Q4 (a)): such an item with a checkbox is a task (R-3.1.11)", () => {
    const after = run("«1. call Anna\n2) book room»\n");
    expect(after).toBe("«1. [ ] call Anna\n2) [ ] book room»\n");
    expect(tasks(after.replace(/[«»]/gu, "")).map((t) => t.title)).toEqual(["call Anna", "book room"]);
  });

  it("acts on the cursor's item, as the toolbar acts on the cursor's line (R-3.6.50)", () => {
    expect(run("- a\n- b‸\n- c\n")).toBe("- a\n- [ ] b‸\n- c\n");
  });

  it("makes a three-level outline of bullets and numbers a task tree from its top line alone (§Q-a, §3.1)", () => {
    const text = "Notes\n«- plan»\n  1. venue\n     - call hall\n     - ask Bob\n  2. food\n- next\n";
    const after = run(text).replace(/[«»]/gu, "");
    expect(after).toBe("Notes\n- [ ] plan\n  1. [ ] venue\n     - [ ] call hall\n     - [ ] ask Bob\n  2. [ ] food\n- next\n");
    expect(tasks(after)).toEqual([
      { line: 2, status: "open", title: "plan", parent: null },
      { line: 3, status: "open", title: "venue", parent: 2 },
      { line: 4, status: "open", title: "call hall", parent: 3 },
      { line: 5, status: "open", title: "ask Bob", parent: 3 },
      { line: 6, status: "open", title: "food", parent: 2 },
    ]);
  });

  it("takes in a selection's items when the selection is only partly in them, and not the parent of a selected nested item", () => {
    expect(run("- a\n  - b«x\n  - c»y\n- d\n")).toBe("- a\n  - [ ] b«x\n  - [ ] c»y\n- d\n");
  });

  it("keeps tasks as they are, done or open, and makes their plain children tasks", () => {
    const after = run("«- [x] done»\n  - child\n- [ ] open\n").replace(/[«»]/gu, "");
    expect(after).toBe("- [x] done\n  - [ ] child\n- [ ] open\n");
    expect(tasks(after)).toEqual([
      { line: 1, status: "done", title: "done", parent: null },
      { line: 2, status: "open", title: "child", parent: 1 },
      { line: 3, status: "open", title: "open", parent: null },
    ]);
  });

  it("takes in a parent when its own text is selected, never through its blank lines alone", () => {
    expect(run("1. milk\n\t1. [x] a\n«\n\n\t- b»\n")).toBe("1. milk\n\t1. [x] a\n«\n\n\t- [ ] b»\n");
    expect(run("- top\n  - kid\n\n  more of ‸top\n")).toBe("- [ ] top\n  - [ ] kid\n\n  more of ‸top\n");
  });

  it("leaves continuation lines, blank lines and plain lines alone", () => {
    expect(run("«Intro\n\n- first\n  more of first\n\n- second\n\nOutro»\n")).toBe("«Intro\n\n- [ ] first\n  more of first\n\n- [ ] second\n\nOutro»\n");
  });

  it("skips quoted items, which can't be tasks (R-3.1.11), and items that start on another item's line", () => {
    expect(tasksToMake(at("«> - a\n> - b»\n"), model(at("«> - a\n> - b»\n")))).toEqual([]);
    expect(run("«> - a\n- b»\n")).toBe("«> - a\n- [ ] b»\n");
    expect(run("«- - a»\n")).toBe("«- - a»\n");
  });

  it("skips empty items and items whose first line is a heading, code, a quote or a rule", () => {
    expect(run("«-\n- \n- # Head\n- ```js\n  x\n  ```\n- > q\n- ***\n- text»\n")).toBe("«-\n- \n- # Head\n- ```js\n  x\n  ```\n- > q\n- ***\n- [ ] text»\n");
  });

  it("keeps the spaces after the marker, and a tab", () => {
    expect(run("«-   wide\n-\ttabbed»\n")).toBe("«-   [ ] wide\n-\t[ ] tabbed»\n");
  });

  it("puts the checkbox after the first space when more than four follow the marker, so the line is a task", () => {
    expect(run("«-     x»\n")).toBe("«- [ ]     x»\n");
    expect(run("«1.      y\n- z»\n")).toBe("«1. [ ]      y\n- [ ] z»\n");
    expect(tasks("- [ ]     x\n").map((t) => t.title)).toEqual(["x"]);
    expect(tasks("1. [ ]      y\n").length).toBe(1);
  });

  it("leaves an item starting with indented code alone when a line below it would become part of its text", () => {
    // Regression (fast-check counterexample): `   2) milk` is nested in the first item; with
    // `[ ] ` there it would be a line of the first item's paragraph, not a task.
    expect(run("«-     milk\n   2) milk»\n")).toBe("«-     milk\n   2) [ ] milk»\n");
    expect(tasks("-     milk\n   2) [ ] milk\n").length).toBe(1);
    expect(run("«-     milk\ntext»\n")).toBe("«-     milk\ntext»\n");
  });

  it("does nothing off a list", () => {
    const state = at("«just text»\n");
    expect(makeIntoTasks(state, model(state))).toBeNull();
  });

  it("is one undo step of its own, apart from the typing before it", () => {
    let state = EditorState.create({ doc: "- a\n  - b\n- c\n", extensions: [history()] });
    const dispatch = (tr: Transaction) => {
      state = tr.state;
    };
    dispatch(state.update({ changes: { from: 3, insert: "x" }, selection: EditorSelection.range(0, 15), userEvent: "input.type" }));
    expect(state.doc.toString()).toBe("- ax\n  - b\n- c\n");
    const spec = makeIntoTasks(state, model(state));
    expect(spec).not.toBeNull();
    dispatch(state.update({ ...spec, userEvent: "input.format" }));
    expect(state.doc.toString()).toBe("- [ ] ax\n  - [ ] b\n- [ ] c\n");
    undo({ state, dispatch });
    expect(state.doc.toString()).toBe("- ax\n  - b\n- c\n");
  });
});

// ---- Properties --------------------------------------------------------------------------------

const indent = fc.constantFrom("", "", "  ", "   ", "    ", "\t");
const marker = fc.constantFrom("-", "*", "+", "1.", "2)", "10.", "");
const gap = fc.constantFrom(" ", " ", "  ", "    ", "     ", "\t", "");
const box = fc.constantFrom("", "", "", "[ ] ", "[x] ", "[-] ", "[y] ");
const body = fc.constantFrom("milk", "call Anna", "", "# h", "```", "---", "***", "> q", "| a | b |", "@due(2026-12-03) x", "- inner");
const line = fc.tuple(fc.constantFrom("", "", "> "), indent, marker, gap, box, body).map(([quote, ind, m, g, b, t]) => (m === "" ? `${quote}${ind}${t}` : `${quote}${ind}${m}${g}${b}${t}`));
const doc = fc.array(fc.oneof(line, fc.constant("")), { minLength: 1, maxLength: 12 }).map((lines) => `${lines.join("\n")}\n`);

/** A document and a selection in it. */
const docAndSelection = doc.chain((text) => fc.tuple(fc.constant(text), fc.nat({ max: text.length }), fc.nat({ max: text.length })));

describe("R-3.6.136: Make into tasks, for any text and selection", () => {
  it("only puts `[ ] ` in, where an item's text starts; taking those out gives the text back; each changed line is a task; nothing above the selection or below what it takes in changes", () => {
    fc.assert(
      fc.property(docAndSelection, ([text, a, b]) => {
        const state = EditorState.create({ doc: text, selection: EditorSelection.range(a, b) });
        const before = coreParse("a.md", text);
        const parse = new ParseModel(before, state);
        const spec = makeIntoTasks(state, parse);
        if (spec === null) return;
        const tr = state.update(spec);
        const inserted: number[] = [];
        tr.changes.iterChanges((fromA, toA, _fromB, _toB, insert) => {
          expect(toA).toBe(fromA);
          expect(insert.toString()).toBe("[ ] ");
          inserted.push(fromA);
        });
        // Each goes after a list marker and the spaces after it, at a line's start (no quote).
        for (const pos of inserted) {
          const l = state.doc.lineAt(pos);
          expect(l.text.slice(0, pos - l.from)).toMatch(/^[ \t]*([-*+]|\d{1,9}[.)])[ \t]{1,4}$/u);
        }
        const after = tr.state.doc.toString();
        // Taking the insertions out gives the original text back.
        expect(removeInsertions(after, inserted)).toBe(text);
        // Every changed line is a task now; the tasks there were stay, in their state.
        const parsed = coreParse("a.md", after);
        const taskLines = new Set(parsed.tasks.map((t) => t.location.line));
        const changed = inserted.map((pos) => state.doc.lineAt(pos).number);
        for (const n of changed) expect(taskLines.has(n)).toBe(true);
        expect(parsed.tasks.length).toBe(before.tasks.length + inserted.length);
        for (const task of before.tasks) expect(parsed.tasks.find((t) => t.location.line === task.location.line)?.status).toBe(task.status);
        // Only the selected lines and the lines of the items they are in or start (their subtrees).
        const first = state.doc.lineAt(state.selection.main.from).number;
        const last = state.doc.lineAt(state.selection.main.to).number;
        const touched = parse.items.filter((i) => i.line <= last && i.lastLine >= first);
        for (const n of changed) expect((first <= n && n <= last) || touched.some((i) => i.line <= n && n <= i.lastLine)).toBe(true);
        // Done once, there is nothing left to make a task.
        const again = tr.state;
        expect(makeIntoTasks(again, new ParseModel(parsed, again))).toBeNull();
      }),
      { numRuns: 300 },
    );
  });
});

/** `after` with the 4 characters inserted at each of `positions` (offsets in the text before, ascending) taken out. */
function removeInsertions(after: string, positions: readonly number[]): string {
  let out = "";
  let from = 0;
  positions.forEach((pos, k) => {
    const at = pos + k * 4;
    out += after.slice(from, at);
    from = at + 4;
  });
  return out + after.slice(from);
}
