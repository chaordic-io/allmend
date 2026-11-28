// The toolbar's and the list keys' edits (R-3.6.50, R-3.6.51), on the real core's parse of
// each text (../../test/coreParse.ts). `‸` marks the cursor, `«…»` a selection.
import { EditorSelection, EditorState, type TransactionSpec } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { closeFence, continueList, formatState, indentItem, ParseModel, PLAIN, setHeading, toggleCodeBlock, toggleInline, toggleLink, toggleList, toggleQuote } from "./formatting";

function at(marked: string): EditorState {
  const cursor = marked.indexOf("‸");
  if (cursor !== -1) return EditorState.create({ doc: marked.replace("‸", ""), selection: EditorSelection.cursor(cursor) });
  const from = marked.indexOf("«");
  const to = marked.indexOf("»") - 1;
  return EditorState.create({ doc: marked.replace("«", "").replace("»", ""), selection: EditorSelection.range(from, to) });
}

const model = (state: EditorState) => new ParseModel(coreParse("a.md", state.doc.toString()), state);

/** The text after the edit, with the cursor (or selection) marked. */
function after(state: EditorState, spec: TransactionSpec | null): string {
  if (spec === null) return "(default)";
  const next = state.update(spec).state;
  const { from, to } = next.selection.main;
  const text = next.doc.toString();
  return from === to ? `${text.slice(0, from)}‸${text.slice(from)}` : `${text.slice(0, from)}«${text.slice(from, to)}»${text.slice(to)}`;
}

const run = (marked: string, f: (s: EditorState, m: ParseModel) => TransactionSpec | null) => {
  const state = at(marked);
  return after(state, f(state, model(state)));
};

describe("R-3.6.50: inline styles toggle on the selection", () => {
  it("wraps a selection, without the spaces around it, and keeps it selected", () => {
    expect(run("a «word »b\n", (s, m) => toggleInline(s, m, "strong"))).toBe("a **«word»** b\n");
    expect(run("«x»\n", (s, m) => toggleInline(s, m, "emphasis"))).toBe("*«x»*\n");
    expect(run("«x»\n", (s, m) => toggleInline(s, m, "strikethrough"))).toBe("~~«x»~~\n");
    expect(run("«x»\n", (s, m) => toggleInline(s, m, "code"))).toBe("`«x»`\n");
  });

  it("wraps each line of a selection over lines", () => {
    expect(run("«one\n\ntwo»\n", (s, m) => toggleInline(s, m, "strong"))).toBe("**«one**\n\n**two»**\n");
  });

  it("puts the cursor between a new pair when nothing is selected", () => {
    expect(run("a ‸\n", (s, m) => toggleInline(s, m, "strong"))).toBe("a **‸**\n");
  });

  it("takes a style away when the selection is in it, as the core parsed it", () => {
    expect(run("a **bo‸ld** b\n", (s, m) => toggleInline(s, m, "strong"))).toBe("a bo‸ld b\n");
    expect(run("a ~~«gone»~~\n", (s, m) => toggleInline(s, m, "strikethrough"))).toBe("a «gone»\n");
    expect(run("`co‸de`\n", (s, m) => toggleInline(s, m, "code"))).toBe("co‸de\n");
    // Italic inside bold: only the italic goes.
    expect(run("***b‸i***\n", (s, m) => toggleInline(s, m, "emphasis"))).toBe("**b‸i**\n");
  });

  it("makes a link, and takes one away keeping its text", () => {
    expect(run("see «docs»\n", toggleLink)).toBe("see [docs](‸)\n");
    expect(run("see ‸\n", toggleLink)).toBe("see [‸]()\n");
    expect(run("see [do‸cs](https://x.org)\n", toggleLink)).toBe("see docs‸\n");
    expect(run("see [[No‸te]]\n", toggleLink)).toBe("see Note‸\n");
    expect(run("see [[No‸te|the plan]]\n", toggleLink)).toBe("see the plan‸\n");
  });
});

describe("R-3.6.50: headings, lists and quotes apply to the selected lines", () => {
  it("sets, changes and removes a heading", () => {
    expect(run("Ti‸tle\n", (s, m) => setHeading(s, m, 1))).toBe("# Ti‸tle\n");
    expect(run("## Ti‸tle\n", (s, m) => setHeading(s, m, 3))).toBe("### Ti‸tle\n");
    expect(run("## Ti‸tle\n", (s, m) => setHeading(s, m, 0))).toBe("Ti‸tle\n");
    // The shortcut toggles: the same level again makes plain text.
    expect(run("## Ti‸tle\n", (s, m) => setHeading(s, m, 2, true))).toBe("Ti‸tle\n");
    expect(run("> quo‸ted\n", (s, m) => setHeading(s, m, 2))).toBe("> ## quo‸ted\n");
    expect(run("- it‸em\n", (s, m) => setHeading(s, m, 2))).toBe("- ## it‸em\n");
    expect(run("- [ ] ta‸sk\n", (s, m) => setHeading(s, m, 2))).toBe("- [ ] ta‸sk\n");
  });

  it("turns a setext heading into a `#` one", () => {
    expect(run("Ti‸tle\n===\n\nnext\n", (s, m) => setHeading(s, m, 2))).toBe("## Ti‸tle\n\nnext\n");
    expect(run("Ti‸tle\n---\n", (s, m) => setHeading(s, m, 0))).toBe("Ti‸tle\n");
  });

  it("takes a setext heading's underline, selected with it, as part of the heading", () => {
    // Regression: the underline line also got the `#` run, inside the range that removed it,
    // which gave `## Title## `; and the toggle never saw the heading's level.
    const text = (marked: string, f: (s: EditorState, m: ParseModel) => TransactionSpec) => {
      const state = at(marked);
      return state.update(f(state, model(state))).state.doc.toString();
    };
    expect(text("«Title\n=====»\n\nbody\n", (s, m) => setHeading(s, m, 2))).toBe("## Title\n\nbody\n");
    expect(text("«Title\n=====»\n", (s, m) => setHeading(s, m, 1, true))).toBe("Title\n");
    expect(text("Title\n==‸===\n", (s, m) => setHeading(s, m, 3))).toBe("### Title\n");
    const state = at("«Title\n-----»\n");
    expect(formatState(state, model(state)).heading).toBe(2);
  });

  it("makes lines bullets, numbers or tasks, and back", () => {
    expect(run("«one\ntwo»\n", (s, m) => toggleList(s, m, "bullet"))).toBe("- «one\n- two»\n");
    expect(run("«one\ntwo»\n", (s, m) => toggleList(s, m, "ordered"))).toBe("1. «one\n2. two»\n");
    expect(run("«one\n\ntwo»\n", (s, m) => toggleList(s, m, "task"))).toBe("- [ ] «one\n\n- [ ] two»\n");
    expect(run("- «one\n- two»\n", (s, m) => toggleList(s, m, "bullet"))).toBe("«one\ntwo»\n");
    expect(run("* on‸e\n", (s, m) => toggleList(s, m, "task"))).toBe("* [ ] on‸e\n");
    expect(run("- [x] do‸ne\n", (s, m) => toggleList(s, m, "ordered"))).toBe("1. do‸ne\n");
    expect(run("- [ ] ta‸sk\n", (s, m) => toggleList(s, m, "task"))).toBe("ta‸sk\n");
    expect(run("  ind‸ented\n", (s, m) => toggleList(s, m, "bullet"))).toBe("  - ind‸ented\n");
  });

  it("quotes lines and unquotes them", () => {
    expect(run("«a\nb»\n", toggleQuote)).toBe("> «a\n> b»\n");
    expect(run("> «a\n> b»\n", toggleQuote)).toBe("«a\nb»\n");
    expect(run("> > de‸ep\n", toggleQuote)).toBe("> de‸ep\n");
  });
});

describe("R-3.6.50: after a line format the cursor stays on the same text", () => {
  it("goes after a marker put in at the cursor (an empty line, the line's start)", () => {
    expect(run("‸\n", (s, m) => setHeading(s, m, 1))).toBe("# ‸\n");
    expect(run("‸Title\n", (s, m) => setHeading(s, m, 2))).toBe("## ‸Title\n");
    expect(run("‸\n", (s, m) => toggleList(s, m, "bullet"))).toBe("- ‸\n");
    expect(run("‸item\n", (s, m) => toggleList(s, m, "ordered"))).toBe("1. ‸item\n");
    expect(run("‸\n", (s, m) => toggleList(s, m, "task"))).toBe("- [ ] ‸\n");
    expect(run("‸said\n", toggleQuote)).toBe("> ‸said\n");
    expect(run("  ‸x\n", (s, m) => toggleList(s, m, "bullet"))).toBe("  - ‸x\n");
  });

  it("stays at the end of the line's text", () => {
    expect(run("Title‸\n", (s, m) => setHeading(s, m, 1))).toBe("# Title‸\n");
    expect(run("item‸\n", (s, m) => toggleList(s, m, "bullet"))).toBe("- item‸\n");
  });

  it("moves to where the text starts when the marker it was in is replaced or taken away", () => {
    expect(run("#‸# Title\n", (s, m) => setHeading(s, m, 1))).toBe("# ‸Title\n");
    expect(run("‸## Title\n", (s, m) => setHeading(s, m, 0))).toBe("‸Title\n");
    expect(run("- ‸item\n", (s, m) => toggleList(s, m, "bullet"))).toBe("‸item\n");
    expect(run("‸- item\n", (s, m) => toggleList(s, m, "ordered"))).toBe("1. ‸item\n");
    expect(run("> ‸said\n", toggleQuote)).toBe("‸said\n");
    expect(run("- [ ] ta‸sk\n", (s, m) => toggleList(s, m, "task"))).toBe("ta‸sk\n");
  });

  it("keeps a selection over lines on the same text", () => {
    expect(run("«one\ntwo»\n", (s, m) => toggleList(s, m, "bullet"))).toBe("- «one\n- two»\n");
    expect(run("«one\ntwo»\n", (s, m) => setHeading(s, m, 3))).toBe("### «one\n### two»\n");
    expect(run("«one\ntwo»\n", toggleQuote)).toBe("> «one\n> two»\n");
    expect(run("«- one\n- two»\n", (s, m) => toggleList(s, m, "bullet"))).toBe("«one\ntwo»\n");
    expect(run("«1. one\n2. two»\n", (s, m) => toggleList(s, m, "task"))).toBe("- [ ] «one\n- [ ] two»\n");
  });

  it("puts the cursor inside new inline markers, and keeps a selection inside them", () => {
    expect(run("‸\n", (s, m) => toggleInline(s, m, "strong"))).toBe("**‸**\n");
    expect(run("‸\n", (s, m) => toggleInline(s, m, "emphasis"))).toBe("*‸*\n");
    expect(run("‸\n", (s, m) => toggleInline(s, m, "strikethrough"))).toBe("~~‸~~\n");
    expect(run("‸\n", (s, m) => toggleInline(s, m, "code"))).toBe("`‸`\n");
    expect(run("‸\n", toggleLink)).toBe("[‸]()\n");
    expect(run("«one\ntwo»\n", (s, m) => toggleInline(s, m, "code"))).toBe("`«one`\n`two»`\n");
    expect(run("**«bold»**\n", (s, m) => toggleInline(s, m, "strong"))).toBe("«bold»\n");
  });
});

describe("R-3.6.50: pressed buttons follow the core's parse", () => {
  const state = (marked: string) => {
    const s = at(marked);
    return formatState(s, model(s));
  };

  it("shows nothing pressed on plain text", () => {
    expect(state("pla‸in\n")).toEqual(PLAIN);
  });

  it("shows the heading level, the styles and the link the cursor is in", () => {
    expect(state("## A **b‸** c\n")).toMatchObject({ heading: 2, strong: true, emphasis: false });
    expect(state("*a* ~~b‸~~ `c`\n")).toMatchObject({ strikethrough: true, emphasis: false, code: false });
    expect(state("`c‸`\n")).toMatchObject({ code: true });
    expect(state("[[No‸te]]\n")).toMatchObject({ link: true });
    // A cursor right after a style is not in it.
    expect(state("**b**‸\n")).toMatchObject({ strong: false });
  });

  it("shows a list kind or a quote when every selected line has it", () => {
    expect(state("- «a\n- b»\n")).toMatchObject({ bullet: true, task: false });
    expect(state("- «a\n- [ ] b»\n")).toMatchObject({ bullet: false, task: false });
    expect(state("1. a‸\n")).toMatchObject({ ordered: true });
    expect(state("- [x] a‸\n")).toMatchObject({ task: true });
    expect(state("> a‸\n")).toMatchObject({ quote: true });
  });
});

describe("R-3.6.51: Enter continues lists and tasks", () => {
  const enter = (marked: string) => run(marked, continueList);

  it("continues a bullet with the same marker", () => {
    expect(enter("- item‸\n")).toBe("- item\n- ‸\n");
    expect(enter("* item‸\n")).toBe("* item\n* ‸\n");
  });

  it("continues a numbered list with the next number, moving the numbers after it on", () => {
    expect(enter("1. item‸\n")).toBe("1. item\n2. ‸\n");
    expect(enter("1. a‸\n2. b\n3. c\n")).toBe("1. a\n2. ‸\n3. b\n4. c\n");
    expect(enter("3) a‸\n")).toBe("3) a\n4) ‸\n");
  });

  it("continues a task, open or done, with an open one", () => {
    expect(enter("- [ ] task‸\n")).toBe("- [ ] task\n- [ ] ‸\n");
    expect(enter("- [x] done‸\n")).toBe("- [x] done\n- [ ] ‸\n");
    expect(enter("- [ ] buy milk @due(2026-11-28)‸\n")).toBe("- [ ] buy milk @due(2026-11-28)\n- [ ] ‸\n");
  });

  it("ends the list on an empty item: its marker goes, the line stays", () => {
    expect(enter("- a\n- ‸\n")).toBe("- a\n‸\n");
    expect(enter("1. a\n2. ‸\n")).toBe("1. a\n‸\n");
    expect(enter("- [ ] a\n- [ ] ‸\n")).toBe("- [ ] a\n‸\n");
  });

  it("keeps the indentation and the quote markers", () => {
    expect(enter("- a\n  - b‸\n")).toBe("- a\n  - b\n  - ‸\n");
    expect(enter("> - quoted‸\n")).toBe("> - quoted\n> - ‸\n");
  });

  it("moves the text after the cursor to the new item", () => {
    expect(enter("- one‸two\n")).toBe("- one\n- ‸two\n");
  });

  it("leaves Enter alone off a list item or before its text", () => {
    expect(enter("plain‸\n")).toBe("(default)");
    expect(enter("‸- item\n")).toBe("(default)");
  });
});

describe("R-3.6.51: Tab and Shift+Tab indent list items", () => {
  it("moves an item in under the item before it, with the lines under it", () => {
    expect(run("- a\n- b‸\n  - c\n", (s, m) => indentItem(s, m, false))).toBe("- a\n  - b‸\n    - c\n");
    expect(run("1. a\n2. b‸\n", (s, m) => indentItem(s, m, false))).toBe("1. a\n   2. b‸\n");
  });

  it("moves an item out to its parent's indentation", () => {
    expect(run("- a\n  - b‸\n", (s, m) => indentItem(s, m, true))).toBe("- a\n- b‸\n");
    expect(run("- a\n  - b‸\n    - c\n", (s, m) => indentItem(s, m, true))).toBe("- a\n- b‸\n  - c\n");
  });

  it("indents with a tab in a note indented with tabs", () => {
    expect(run("- a\n\t- b\n\t- c‸\n", (s, m) => indentItem(s, m, false))).toBe("- a\n\t- b\n\t\t- c‸\n");
    expect(run("- a\n\t- b‸\n", (s, m) => indentItem(s, m, true))).toBe("- a\n- b‸\n");
  });

  it("does nothing where an item can't move, and leaves Tab alone off a list", () => {
    expect(run("- a‸\n", (s, m) => indentItem(s, m, false))).toBe("- a‸\n");
    expect(run("- a‸\n", (s, m) => indentItem(s, m, true))).toBe("- a‸\n");
    expect(run("plain‸\n", (s, m) => indentItem(s, m, false))).toBe("(default)");
  });
});

describe("R-3.6.50, R-3.6.53: the code block button and closing fences", () => {
  it("puts a whole block in with the cursor on its empty line", () => {
    expect(run("‸\n", toggleCodeBlock)).toBe("```\n‸\n```\n");
    expect(run("text‸\n", toggleCodeBlock)).toBe("text\n```\n‸\n```\n");
  });

  it("wraps the selected lines, keeping them selected", () => {
    expect(run("«one\ntwo»\n", toggleCodeBlock)).toBe("```\n«one\ntwo»\n```\n");
    expect(run("a «b»\n", toggleCodeBlock)).toBe("```\n«a b»\n```\n");
  });

  it("wraps selected lines holding a fenced block in a longer fence, so the block stays inside", () => {
    // Regression: a three-backtick fence paired up with the selected block's own fences.
    expect(run("«a\n```js\nx\n```\nb»\n", toggleCodeBlock)).toBe("````\n«a\n```js\nx\n```\nb»\n````\n");
    expect(run("«a\n`````\nx\n`````»\n", toggleCodeBlock)).toBe("``````\n«a\n`````\nx\n`````»\n``````\n");
    // A `~~~` block cannot close a backtick fence.
    expect(run("«a\n~~~\nx\n~~~»\n", toggleCodeBlock)).toBe("```\n«a\n~~~\nx\n~~~»\n```\n");
    // Regression: backtick lines inside a selected `~~~` block are code, yet would close the new fence.
    expect(run("«a\n~~~\n```\n~~~»\n", toggleCodeBlock)).toBe("````\n«a\n~~~\n```\n~~~»\n````\n");
    expect(run("«a\n~~~\n`````\n~~~»\n", toggleCodeBlock)).toBe("``````\n«a\n~~~\n`````\n~~~»\n``````\n");
  });

  it("takes the fences away in a block, keeping the code and the cursor on it", () => {
    expect(run("```js\nco‸de\n```\n", toggleCodeBlock)).toBe("co‸de\n");
    expect(run("```\nco‸de\n", toggleCodeBlock)).toBe("co‸de\n");
  });

  it("keeps the list item when its fence opens it, its first code line moving up into it", () => {
    // Regression: the whole opening line went, the item's marker with it.
    expect(run("- ```js\n  co‸de\n  ```\n", toggleCodeBlock)).toBe("- co‸de\n");
    expect(run("1. ```\n   a‸\n   b\n   ```\n", toggleCodeBlock)).toBe("1. a‸\n   b\n");
    expect(run("> - ```\n>   co‸de\n>   ```\n", toggleCodeBlock)).toBe("> - co‸de\n");
  });

  it("shows the button pressed in a fenced block", () => {
    const state = at("```\nco‸de\n```\n");
    expect(formatState(state, model(state)).codeBlock).toBe(true);
    const plain = at("co‸de\n");
    expect(formatState(plain, model(plain)).codeBlock).toBe(false);
  });

  it("closes a new fence on Enter, a language after it or not, the cursor between", () => {
    expect(run("```‸", closeFence)).toBe("```\n‸\n```");
    expect(run("```python‸\n", closeFence)).toBe("```python\n‸\n```\n");
    expect(run("~~~~‸\n", closeFence)).toBe("~~~~\n‸\n~~~~\n");
    expect(run("> ```‸\n", closeFence)).toBe("> ```\n> ‸\n> ```\n");
  });

  it("closes a fence that opens a list item in the item's text, never repeating its marker", () => {
    // Regression: the marker went onto both new lines, making two new items.
    expect(run("- ```‸", closeFence)).toBe("- ```\n  ‸\n  ```");
    expect(run("1. ```‸\n", closeFence)).toBe("1. ```\n   ‸\n   ```\n");
    expect(run("> - ```js‸\n", closeFence)).toBe("> - ```js\n>   ‸\n>   ```\n");
  });

  it("leaves Enter alone in a closed block, with code after it, or off the fence's end", () => {
    expect(run("```‸\ncode\n```\n", closeFence)).toBe("(default)");
    expect(run("```‸\ncode\n", closeFence)).toBe("(default)");
    expect(run("``‸`\n", closeFence)).toBe("(default)");
    expect(run("plain‸\n", closeFence)).toBe("(default)");
  });
});
