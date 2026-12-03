// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's side of "Link to…" (R-3.6.98): what the picker is asked for at the selection, and
// the link put in place of it, checked against the core's parse of the result.
import { EditorSelection, EditorState } from "@codemirror/state";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { OffsetMap } from "../../core/spans";
import type { LinkTo, NotePath, TaskId } from "../../core/types";
import { coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { VAULT } from "../../test/fakeCore";
import { linkText, writeLink, type PickerRow } from "../links/pickerRows";
import { ParseModel } from "./formatting";
import { linkInsertSpec, linkRequest } from "./linkPick";

const FROM = "notes/Here.md" as NotePath;

function at(text: string, from: number, to = from) {
  const state = EditorState.create({ doc: text, selection: EditorSelection.range(from, to) });
  const parsed = coreParse(FROM, text);
  return { state, model: new ParseModel(parsed, state), parsed };
}

describe("R-3.6.98: what Mod+K asks the picker for", () => {
  it("the selection and its text", () => {
    const { state, model, parsed } = at("Read the plan today\n", 5, 13);
    expect(linkRequest(state, model, parsed)).toEqual({ from: 5, to: 13, original: "the plan", text: "the plan", onLink: false, inTableCell: false });
  });

  it("on a link: the whole link, with its own text, to change or remove", () => {
    const text = "See [[Plan|the plan]] now\n";
    const { state, model, parsed } = at(text, 8);
    expect(linkRequest(state, model, parsed)).toEqual({ from: 4, to: 21, original: "[[Plan|the plan]]", text: "the plan", onLink: true, inTableCell: false });
    const web = at("See [docs](https://example.com) now\n", 6);
    expect(linkRequest(web.state, web.model, web.parsed)).toMatchObject({ from: 4, to: 31, text: "docs", onLink: true });
  });

  it("in a table's cell: written without text (R-3.6.65)", () => {
    const text = "| Name | Link |\n| --- | --- |\n| Ana | see |\n";
    const { state, model, parsed } = at(text, 38, 41);
    expect(linkRequest(state, model, parsed)).toMatchObject({ text: "see", inTableCell: true });
    const outside = at(`${text}\nprose\n`, text.length + 2);
    expect(linkRequest(outside.state, outside.model, outside.parsed).inTableCell).toBe(false);
  });
});

describe("R-3.6.98: the link put in", () => {
  it("replaces what the picker was asked for, the cursor after it, as one edit", () => {
    const { state, model, parsed } = at("Read the plan today\n", 5, 13);
    const request = linkRequest(state, model, parsed);
    const tr = state.update(linkInsertSpec(state, request, "[[Plan|the plan]]"));
    expect(tr.newDoc.toString()).toBe("Read [[Plan|the plan]] today\n");
    expect(tr.newSelection.main.head).toBe(22);
    expect(tr.isUserEvent("input")).toBe(true);
  });

  it("goes in at the selection, over nothing else, when that text changed meanwhile", () => {
    const { state, model, parsed } = at("Read the plan today\n", 5, 13);
    const request = linkRequest(state, model, parsed);
    const changed = state.update({ changes: { from: 0, to: 13, insert: "Skip it" }, selection: EditorSelection.cursor(7) }).state;
    expect(changed.update(linkInsertSpec(changed, request, "[[Plan]]")).newDoc.toString()).toBe("Skip it[[Plan]] today\n");
  });

  it("at a bare cursor, goes in where the cursor moved to when text was added before it meanwhile", () => {
    // Regression (review): the empty range always counted as kept, so the link went in at the
    // old offset, inside other text.
    const { state, model, parsed } = at("Read the plan today\n", 5);
    const request = linkRequest(state, model, parsed);
    const changed = state.update({ changes: { from: 0, insert: "New line\n" } }).state;
    expect(changed.selection.main.head).toBe(14);
    expect(changed.update(linkInsertSpec(changed, request, "[[Plan]]")).newDoc.toString()).toBe("New line\nRead [[Plan]]the plan today\n");
  });
});

// Prose with no markup of its own (no brackets, list or heading markers), so the only link is
// the one put in; letters outside ASCII and outside the BMP test the UTF-8/UTF-16 offsets.
const word = fc.string({ unit: fc.constantFrom("a", "b", "c", "X", "Y", "Z", "é", "😀", ",", ".", ":", ";", "?"), minLength: 1, maxLength: 6 });
const prose = fc.array(fc.array(word, { maxLength: 6 }).map((words) => words.join(" ")), { minLength: 1, maxLength: 5 }).map((lines) => `${lines.join("\n")}\n`);
const PICKS: readonly { readonly row: PickerRow; readonly kind: "note" | "task"; readonly target: string }[] = [
  { row: { kind: "note", path: "Landing page.md" as NotePath, title: "Landing page" }, kind: "note", target: "Landing page" },
  { row: { kind: "project", path: "projects/Garden/Garden.md" as NotePath, title: "Garden" }, kind: "note", target: "Garden" },
  { row: { kind: "task", task: { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 3, id: "t-ab12" as TaskId }, title: "Pay", status: "open" }, kind: "task", target: "t-ab12" },
];

/** `i` moved off the middle of a surrogate pair. */
const whole = (text: string, i: number) => (i > 0 && i < text.length && /[\uDC00-\uDFFF]/u.test(text.charAt(i)) ? i - 1 : i);

describe("R-3.6.98: inserting a picked link (property)", () => {
  it("changes only the selected range, and the new link, as the core parses it, points at what was picked", async () => {
    const core = createDemoCore();
    await fc.assert(
      fc.asyncProperty(prose, fc.nat(), fc.nat(), fc.constantFrom(...PICKS), async (text, a, b, pick) => {
        let from = whole(text, Math.min(a, b) % (text.length + 1));
        let to = whole(text, Math.max(from, Math.max(a, b) % (text.length + 1)));
        // One line: a line break can't be a link's text (refused, tested in pickerRows.test.ts).
        const nl = text.indexOf("\n", from);
        if (nl !== -1 && nl < to) to = nl;
        from = Math.min(from, to);
        const { state, model, parsed } = at(text, from, to);
        const request = linkRequest(state, model, parsed);
        const own = linkText(request.text);
        const link = await writeLink(core, VAULT.id, FROM, pick.row, own, request.inTableCell);
        const after = state.update(linkInsertSpec(state, request, link)).newDoc.toString();
        expect(after.slice(0, from)).toBe(text.slice(0, from));
        expect(after.slice(from + link.length)).toBe(text.slice(to));
        expect(after.slice(from, from + link.length)).toBe(link);
        const links = coreParse(FROM, after).links;
        expect(links).toHaveLength(1);
        const [found] = links;
        const map = new OffsetMap(after);
        expect(found === undefined ? null : map.range(found.span)).toEqual({ from, to: from + link.length });
        expect(found).toMatchObject({ kind: pick.kind, target: pick.target, text: own === null ? null : own.trim() });
      }),
      { numRuns: 150 },
    );
  });

  it("writes the picked link's target as the core gives it (LinkTo)", async () => {
    const core = createDemoCore();
    const asked: LinkTo[] = [];
    const linkFor = core.linkFor.bind(core);
    core.linkFor = (vault, from, to, text, cell) => {
      asked.push(to);
      return linkFor(vault, from, to, text, cell);
    };
    await writeLink(core, VAULT.id, FROM, PICKS[0]?.row ?? { kind: "web", address: "https://example.com" }, null, false);
    expect(asked).toEqual([{ kind: "note", path: "Landing page.md" }]);
  });
});
