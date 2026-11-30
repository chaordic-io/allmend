import type { LinkSpecData } from "./linkChips";
import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { NoteBuilder } from "../../test/noteBuilder";
import { decorate, type LivePreviewHooks } from "./livePreview";
import { buildSpecs, taskId } from "./specs";

const note = () =>
  new NoteBuilder("Plan.md", "Plan")
    .heading(1, "Café ☕ plan")
    .paragraph("See ", { link: "Landing page" }, " and ", { tag: "work" })
    .task({ title: ["Draft 🎉 copy"], tokens: [["due", "2026-11-28"], ["id", "t-1"]] })
    .task({ title: ["Done one"], status: "done" })
    .query("is:open")
    .build();

const hooks: LivePreviewHooks = {
  onToggleTask: () => undefined,
  chipLabel: (token) => `chip:${token.key}`,
  renderQuery: () => () => undefined,
  checkboxLabel: () => "box",
  renderEmbed: () => () => undefined, renderDiagram: () => () => undefined,
  codeLabels: { language: "Code language", plain: "Plain text" },
  onOpenLink: () => undefined,
  chipView: (spec: LinkSpecData) => ({ kind: "note" as const, text: spec.text ?? spec.link.target, check: null, marks: [], label: spec.link.target }),
};

describe("R-3.6.19: live preview from the core's spans", () => {
  it("places every element where the core's byte spans point, past multi-byte text", () => {
    const { text, parsed } = note();
    const specs = buildSpecs(parsed, text);
    const slice = (from: number, to: number) => text.slice(from, to);
    const of = (type: string) => specs.filter((s) => s.type === type);
    expect(of("line").map((s) => (s.type === "line" ? s.cls : ""))).toEqual(["cm-heading cm-heading-1"]);
    expect(of("mark").map((s) => (s.type === "line" ? "" : slice(s.from, s.to)))).toEqual(["- [x] Done one", "[[Landing page]]", "#work"]);
    expect(of("checkbox").map((s) => (s.type === "line" ? "" : slice(s.from, s.to)))).toEqual(["[ ]", "[x]"]);
    expect(of("chip").map((s) => (s.type === "line" ? "" : slice(s.from, s.to)))).toEqual(["@due(2026-11-28)"]);
    // R-3.1.58 marker spans: the heading's `# ` and the tasks' `- ` are hidden, as is `@id`.
    expect(of("hide").map((s) => (s.type === "line" ? "" : slice(s.from, s.to)))).toEqual(["# ", "- ", "- ", "@id(t-1)"]);
    const query = of("query")[0];
    expect(query?.type === "query" ? slice(query.from, query.to) : "").toBe("```query\nis:open\n```");
    expect(taskId(parsed, 0)).toBe("t-1");
    expect(taskId(parsed, 1)).toBeNull();
    expect(taskId(parsed, 9)).toBeNull();
  });

  it("shows a plain list item's marker as a bullet, marks fences as syntax and hides quote markers", () => {
    const { text, parsed } = note();
    // Synthetic spans on the paragraph line (plain ASCII there, so bytes equal units).
    const p = new TextEncoder().encode(text.slice(0, text.indexOf("See"))).length;
    const withMore = {
      ...parsed,
      list_items: [{ line: 2, last_line: 2, line_span: { start: p, end: p + 3 }, span: { start: p, end: p + 3 }, parent: null, task: null, marker_span: { start: p, end: p + 1 } }],
      code_blocks: [{ fenced: true, info: "sh", line: 2, last_line: 2, span: { start: p, end: p + 3 }, content_span: { start: p, end: p }, code: "", fence_spans: [{ start: p + 1, end: p + 2 }] }],
      quote_markers: [{ start: p + 2, end: p + 3 }],
    };
    const types = buildSpecs(withMore, text).map((s) => s.type);
    expect(types).toContain("bullet");
    // The fence is syntax; a quote's `>` hides off the cursor's line since quotes render as quotes
    // (R-3.6.53, docs/decisions/2026-11-27-the-live-view-renders-quotes-rules-and-code-blocks.md).
    expect(buildSpecs(withMore, text).filter((s) => s.type === "mark" && s.cls === "cm-syntax")).toHaveLength(1);
    const delims = (n: typeof withMore) => buildSpecs(n, text).filter((s) => s.type === "delim").length;
    expect(delims(withMore) - delims({ ...withMore, quote_markers: [] })).toBe(1);
    const away = EditorState.create({ doc: text, selection: EditorSelection.cursor(text.length) });
    let bullets = 0;
    const u = text.indexOf("See");
    decorate(away, buildSpecs(withMore, text), false, hooks).between(u, u + 1, (_f, _t, deco) => {
      if ((deco.spec as { widget?: unknown }).widget !== undefined) bullets += 1;
    });
    expect(bullets).toBe(1);
  });

  it("styles frontmatter and plain code blocks by line", () => {
    const { text, parsed } = note();
    const withMore = {
      ...parsed,
      frontmatter: { span: { start: 0, end: 2 }, yaml_span: { start: 0, end: 0 }, fields: {}, keys: [], error: null },
      code_blocks: [...parsed.code_blocks, { fenced: true, info: "sh", line: 1, last_line: 2, span: { start: 0, end: text.indexOf("\n", text.indexOf("\n") + 1) + 1 }, content_span: { start: 0, end: 0 }, code: "" }],
    };
    const lines = buildSpecs(withMore, text).flatMap((s) => (s.type === "line" ? [s.cls] : []));
    expect(lines).toEqual(["cm-frontmatter", "cm-heading cm-heading-1", "cm-code", "cm-code"]);
  });

  it("reveals the syntax on the cursor's line and renders it everywhere else", () => {
    const { text, parsed } = note();
    const specs = buildSpecs(parsed, text);
    const taskLine = text.indexOf("- [ ]");
    // On the paragraph line, which has nothing to reveal.
    const away = EditorState.create({ doc: text, selection: EditorSelection.cursor(text.indexOf("See")) });
    const onTask = EditorState.create({ doc: text, selection: EditorSelection.cursor(taskLine + 2) });
    const count = (state: EditorState, raw = false) => {
      let widgets = 0;
      let replaced = 0;
      decorate(state, specs, raw, hooks).between(0, text.length, (_from, _to, deco) => {
        const spec = deco.spec as { widget?: unknown; class?: string; attributes?: unknown; isLine?: boolean };
        if (spec.widget !== undefined) widgets += 1;
        else if (spec.class === undefined && spec.attributes === undefined && spec.isLine !== true) replaced += 1;
      });
      return { widgets, replaced };
    };
    // Away: 2 checkboxes, 1 chip, the query widget and the link's chip (R-3.6.96: a link off the
    // cursor is a chip; decision 2026-11-30-linking-is-made-friendlier-…); the heading marker, 2
    // list markers and the id are hidden.
    expect(count(away)).toEqual({ widgets: 5, replaced: 4 });
    // On the task's line its marker, checkbox, chip and id show as text; the link on another line
    // stays a chip (R-3.6.96: only the link the cursor is in or beside unfolds).
    expect(count(onTask)).toEqual({ widgets: 3, replaced: 2 });
    // Raw source: nothing.
    expect(count(away, true)).toEqual({ widgets: 0, replaced: 0 });
  });

  it("ignores specs past the end of a shorter document", () => {
    const { text, parsed } = note();
    const short = EditorState.create({ doc: text.slice(0, 5) });
    // The heading's line style and its hidden `# `; nothing past the end.
    expect(decorate(short, buildSpecs(parsed, text), false, hooks).size).toBe(2);
  });
});

describe("R-3.6.36: embeds of files", () => {
  const embeds = () =>
    new NoteBuilder("Board.md", "Board").paragraph("A ", { embed: "attachments/a b.png" }, " B ", { embed: "Plan" }, " C ", { link: "attachments/r.pdf" }).build();

  it("become an embed widget only for a file that is not a note, with the file name as alt text", () => {
    const { text, parsed } = embeds();
    const specs = buildSpecs(parsed, text).flatMap((s) => (s.type === "embed" ? [[text.slice(s.from, s.to), s.alt, s.link.target]] : []));
    expect(specs).toEqual([["![[attachments/a b.png]]", "a b.png", "attachments/a b.png"]]);
  });

  it("are replaced by the widget off the cursor's line and show as typed on it", () => {
    const { text, parsed } = embeds();
    const doc = `${text}end`;
    const widgetsAt = (cursor: number) => {
      const found: unknown[] = [];
      decorate(EditorState.create({ doc, selection: EditorSelection.cursor(cursor) }), buildSpecs(parsed, text), false, hooks).between(0, doc.length, (_f, _t, deco) => {
        const { widget } = deco.spec as { widget?: object };
        if (widget?.constructor.name === "EmbedWidget") found.push(widget);
      });
      return found.length;
    };
    expect(widgetsAt(doc.length)).toBe(1);
    expect(widgetsAt(2)).toBe(0);
  });
});

describe("R-3.1.23: a wiki link's text after `|`", () => {
  const linked = () => new NoteBuilder("Plan.md", "Plan").paragraph("See ", { link: "Landing page", text: "the landing ✨ page" }, " or ", { link: "Plain" }).build();

  it("R-3.6.96: shows each link as a chip with its text, unfolding only the link the cursor is in or beside", () => {
    // Before R-3.6.96 (decision 2026-11-30-linking-is-made-friendlier-…) the brackets and target
    // were hidden and the text stayed; now the whole link is a chip off the cursor.
    const { text, parsed } = linked();
    const doc = `${text}end`;
    const chips = (cursor: number) => {
      const state = EditorState.create({ doc, selection: EditorSelection.cursor(cursor) });
      const out: string[] = [];
      decorate(state, buildSpecs(parsed, text), false, hooks).between(0, doc.length, (from, to, deco) => {
        const spec = deco.spec as { widget?: { view?: { text: string } } };
        if (spec.widget?.view !== undefined) out.push(`${doc.slice(from, to)} → ${spec.widget.view.text}`);
      });
      return out;
    };
    // Off both links: each is a chip, the first showing its own text.
    expect(chips(doc.length)).toEqual(["[[Landing page|the landing ✨ page]] → the landing ✨ page", "[[Plain]] → Plain"]);
    // Inside the first link, or at its edge, only it unfolds; the other on the same line stays a chip.
    const start = text.indexOf("[[Landing");
    expect(chips(start + 3)).toEqual(["[[Plain]] → Plain"]);
    expect(chips(start)).toEqual(["[[Plain]] → Plain"]);
    // Before it, not touching it: both are chips.
    expect(chips(0)).toHaveLength(2);
  });

  it("keeps the whole link marked with its target, so a click still opens the note", () => {
    const { text, parsed } = linked();
    const marks = buildSpecs(parsed, text).filter((s) => s.type === "mark" && s.cls === "cm-link");
    expect(marks.map((s) => (s.type === "mark" ? [text.slice(s.from, s.to), s.target] : []))).toEqual([
      ["[[Landing page|the landing ✨ page]]", "Landing page"],
      ["[[Plain]]", "Plain"],
    ]);
  });
});

describe("R-3.6.51: a numbered item shows its number, not a bullet", () => {
  /** What the live preview shows for each list marker in `text`, off the cursor's lines. */
  const markers = (text: string) => {
    const specs = buildSpecs(coreParse("a.md", text), text);
    const away = EditorState.create({ doc: `${text}\n`, selection: EditorSelection.cursor(text.length + 1) });
    const shown: string[] = [];
    decorate(away, specs, false, hooks).between(0, text.length, (from, to, deco) => {
      const spec = deco.spec as { widget?: unknown; class?: string };
      if (spec.widget !== undefined && from !== to) shown.push(`bullet:${text.slice(from, to)}`);
      else if (spec.class === "cm-list-number") shown.push(`number:${text.slice(from, to)}`);
    });
    return shown;
  };

  it("keeps `1.` and `2.`, the `)` style and nested numbers as typed", () => {
    expect(markers("1. one\n2. two")).toEqual(["number:1.", "number:2."]);
    expect(markers("1) one\n2) two")).toEqual(["number:1)", "number:2)"]);
    expect(markers("1. one\n   1. inner\n2. two")).toEqual(["number:1.", "number:1.", "number:2."]);
  });

  it("still shows a bullet's marker as a dot, also under a number", () => {
    expect(markers("- a\n* b")).toEqual(["bullet:-", "bullet:*"]);
    expect(markers("1. one\n   - inner")).toEqual(["number:1.", "bullet:-"]);
  });
});

describe("R-3.6.53: quotes, rules and code blocks render as blocks", () => {
  const specsOf = (text: string) => buildSpecs(coreParse("a.md", text), text);
  /** Each line's classes, by line number. */
  const lineClasses = (text: string) => {
    const starts = [0, ...[...text.matchAll(/\n/g)].map((m) => m.index + 1)];
    return specsOf(text)
      .flatMap((s) => (s.type === "line" ? [`${String(starts.indexOf(s.from) + 1)}:${s.cls}`] : []))
      .sort();
  };

  it("marks every line of a quote by its depth, lazy lines and nested quotes included", () => {
    expect(lineClasses("> one\nlazy\n> > inner\n\nafter\n")).toEqual(["1:cm-quote cm-quote-1", "2:cm-quote cm-quote-1", "3:cm-quote cm-quote-2"]);
    // A list in a quote is both.
    const text = "> - item\n> 1. two\n";
    expect(lineClasses(text)).toEqual(["1:cm-quote cm-quote-1", "2:cm-quote cm-quote-1"]);
    expect(specsOf(text).filter((s) => s.type === "bullet" || (s.type === "mark" && s.cls === "cm-list-number"))).toHaveLength(2);
  });

  it("hides each `>` with the space after it", () => {
    const text = "> > inner\n";
    const hidden = specsOf(text).flatMap((s) => (s.type === "delim" ? [text.slice(s.from, s.to)] : []));
    expect(hidden).toEqual(["> ", "> "]);
  });

  it("keeps a conflict callout a quote, its text as written", () => {
    const text = "> [!conflict]\n> mine\n";
    expect(lineClasses(text)).toEqual(["1:cm-quote cm-quote-1", "2:cm-quote cm-quote-1"]);
  });

  it("draws a thematic break as a rule, its text hidden", () => {
    const text = "a\n\n---\n\nb\n";
    expect(lineClasses(text)).toEqual(["3:cm-rule"]);
    const rule = specsOf(text).find((s) => s.type === "delim");
    expect(rule?.type === "delim" ? text.slice(rule.from, rule.to) : "").toBe("---");
  });

  it("gives a fenced block its code, language and where its info string starts", () => {
    const text = "x\n\n```TypeScript extra\nconst a = 1;\n```\n";
    const block = specsOf(text).find((s) => s.type === "codeblock");
    expect(block).toMatchObject({ type: "codeblock", code: "const a = 1;", language: "typescript", infoFrom: 3 });
    if (block?.type === "codeblock") expect(text.slice(block.from, block.to)).toBe("```TypeScript extra\nconst a = 1;\n```");
    expect(lineClasses(text)).toEqual(["3:cm-code", "4:cm-code", "5:cm-code"]);
  });

  it("gives a block without a language, a `~~~` one and an indented one no language", () => {
    expect(specsOf("~~~\nplain\n~~~\n").find((s) => s.type === "codeblock")).toMatchObject({ code: "plain", language: null, infoFrom: 3 });
    expect(specsOf("para\n\n    indented\n").find((s) => s.type === "codeblock")).toMatchObject({ language: null, infoFrom: null });
  });

  it("leaves query and Mermaid blocks to their own widgets", () => {
    expect(specsOf("```query\nis:open\n```\n").some((s) => s.type === "codeblock")).toBe(false);
    expect(specsOf("```mermaid\ngraph TD\n```\n").some((s) => s.type === "codeblock")).toBe(false);
  });
});
