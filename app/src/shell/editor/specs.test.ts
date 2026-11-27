import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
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

  it("shows a plain list item's marker as a bullet, and marks fences and quote markers as syntax", () => {
    const { text, parsed } = note();
    // Synthetic spans on the paragraph line (plain ASCII there, so bytes equal units).
    const p = new TextEncoder().encode(text.slice(0, text.indexOf("See"))).length;
    const withMore = {
      ...parsed,
      list_items: [{ line: 2, last_line: 2, line_span: { start: p, end: p + 3 }, span: { start: p, end: p + 3 }, parent: null, task: null, marker_span: { start: p, end: p + 1 } }],
      code_blocks: [{ fenced: true, info: "sh", line: 2, last_line: 2, span: { start: p, end: p + 3 }, content_span: { start: p, end: p }, fence_spans: [{ start: p + 1, end: p + 2 }] }],
      quote_markers: [{ start: p + 2, end: p + 3 }],
    };
    const types = buildSpecs(withMore, text).map((s) => s.type);
    expect(types).toContain("bullet");
    expect(buildSpecs(withMore, text).filter((s) => s.type === "mark" && s.cls === "cm-syntax")).toHaveLength(2);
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
      code_blocks: [...parsed.code_blocks, { fenced: true, info: "sh", line: 1, last_line: 2, span: { start: 0, end: text.indexOf("\n", text.indexOf("\n") + 1) + 1 }, content_span: { start: 0, end: 0 } }],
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
    // Away: 2 checkboxes, 1 chip, the query widget; the heading marker, 2 list markers and the id are hidden.
    expect(count(away)).toEqual({ widgets: 4, replaced: 4 });
    // On the task's line its marker, checkbox, chip and id show as text.
    expect(count(onTask)).toEqual({ widgets: 2, replaced: 2 });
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

  it("shows the text off the cursor's line, the target and brackets hidden; as typed on it", () => {
    const { text, parsed } = linked();
    const doc = `${text}end`;
    const shown = (cursor: number) => {
      const state = EditorState.create({ doc, selection: EditorSelection.cursor(cursor) });
      const hidden: string[] = [];
      decorate(state, buildSpecs(parsed, text), false, hooks).between(0, doc.length, (from, to, deco) => {
        const spec = deco.spec as { widget?: unknown; class?: string };
        if (spec.widget === undefined && from < to && spec.class === undefined) hidden.push(doc.slice(from, to));
      });
      return hidden;
    };
    // Off the line: `[[Landing page|` and `]]` go, the text stays (a plain link is untouched).
    expect(shown(doc.length)).toEqual(["[[Landing page|", "]]"]);
    // On the line: nothing is hidden.
    expect(shown(0)).toEqual([]);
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
