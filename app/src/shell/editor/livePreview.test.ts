import type { LinkSpecData } from "./linkChips";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { linkOf, livePreview, setSpecs, type LivePreviewHooks } from "./livePreview";

describe("R-3.6.19: query widgets", () => {
  it("are cleaned up when their block goes, also after CodeMirror reused their DOM for an equal widget", () => {
    const live = new Set<number>();
    let next = 0;
    const hooks: LivePreviewHooks = {
      onToggleTask: () => undefined,
      chipLabel: () => "",
      checkboxLabel: () => "",
      renderEmbed: () => () => undefined, renderDiagram: () => () => undefined, codeLabels: { language: "Code language", plain: "Plain text" }, onOpenLink: () => undefined,
  chipView: (spec: LinkSpecData) => ({ kind: "note" as const, text: spec.text ?? spec.link.target, check: null, marks: [], label: spec.link.target }),
      renderQuery: () => {
        next += 1;
        const id = next;
        live.add(id);
        return () => live.delete(id);
      },
    };
    const block = "```query\nis:open\n```";
    const text = `a\n\n${block}\n\nb`;
    const from = text.indexOf("```");
    const spec = (at: number) => ({ type: "query" as const, from: at, to: at + block.length, query: "is:open" });
    const parent = document.createElement("div");
    document.body.append(parent);
    const view = new EditorView({
      parent,
      state: EditorState.create({ doc: text, selection: EditorSelection.cursor(0), extensions: [livePreview(hooks, [spec(from)])] }),
    });
    expect(live.size).toBe(1);
    // One change over the block's surroundings: CodeMirror rebuilds the region and reuses the
    // widget's DOM for the new, equal widget.
    const replaced = `x\n\n${block}\n\ny`;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: replaced }, effects: setSpecs.of([spec(replaced.indexOf("```"))]) });
    view.dispatch({ effects: setSpecs.of([spec(replaced.indexOf("```"))]) });
    // The block goes.
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "x\n\ny" }, effects: setSpecs.of([]) });
    expect(live.size).toBe(0);
    view.destroy();
    parent.remove();
  });
});

describe("R-3.6.19: links carry what the core needs to resolve them", () => {
  const element = (data: Record<string, string>) => {
    const el = document.createElement("span");
    Object.assign(el.dataset, data);
    return el;
  };

  it("reads back the link the core parsed", () => {
    expect(linkOf(element({ target: "Plan", kind: "note", syntax: "wiki" }))).toEqual({ target: "Plan", kind: "note", syntax: "wiki" });
    expect(linkOf(element({ target: "../a.md", kind: "embed", syntax: "markdown" }))).toEqual({ target: "../a.md", kind: "embed", syntax: "markdown" });
  });

  it("is null for a mark that is not a link the core parsed", () => {
    expect(linkOf(element({ target: "work" }))).toBeNull();
    expect(linkOf(element({ target: "Plan", kind: "nonsense", syntax: "wiki" }))).toBeNull();
    expect(linkOf(element({ target: "Plan", kind: "note", syntax: "nonsense" }))).toBeNull();
  });

  it("marks a link's element with its kind and syntax", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const hooks: LivePreviewHooks = { onToggleTask: () => undefined, chipLabel: () => "", checkboxLabel: () => "", renderQuery: () => () => undefined, renderEmbed: () => () => undefined, renderDiagram: () => () => undefined, codeLabels: { language: "Code language", plain: "Plain text" }, onOpenLink: () => undefined, chipView: (spec: LinkSpecData) => ({ kind: "note" as const, text: spec.text ?? spec.link.target, check: null, marks: [], label: spec.link.target }) };
    const spec = { type: "mark" as const, from: 7, to: 15, cls: "cm-link", target: "Plan", link: { kind: "note" as const, syntax: "wiki" as const, target: "Plan" } };
    const view = new EditorView({
      state: EditorState.create({ doc: "x\n\nSee [[Plan]] here", selection: EditorSelection.cursor(0), extensions: livePreview(hooks, [spec]) }),
      parent,
    });
    const mark = parent.querySelector<HTMLElement>(".cm-link");
    if (mark === null) throw new Error("no link mark");
    expect(linkOf(mark)).toEqual({ target: "Plan", kind: "note", syntax: "wiki" });
    view.destroy();
    parent.remove();
  });
});

describe("R-3.6.19: done tasks", () => {
  it("are struck through although the hidden list marker starts where the task's mark does", () => {
    const parent = document.createElement("div");
    document.body.append(parent);
    const hooks: LivePreviewHooks = { onToggleTask: () => undefined, chipLabel: () => "", checkboxLabel: () => "", renderQuery: () => () => undefined, renderEmbed: () => () => undefined, renderDiagram: () => () => undefined, codeLabels: { language: "Code language", plain: "Plain text" }, onOpenLink: () => undefined, chipView: (spec: LinkSpecData) => ({ kind: "note" as const, text: spec.text ?? spec.link.target, check: null, marks: [], label: spec.link.target }) };
    const text = "a\n- [x] Ship it";
    const line = 2;
    const specs = [
      { type: "hide" as const, from: line, to: line + 2 },
      { type: "checkbox" as const, from: line + 2, to: line + 5, checked: true, task: 0 },
      { type: "mark" as const, from: line, to: text.length, cls: "cm-task-done" },
    ];
    // The cursor is on the other line, so the marker is replaced.
    const view = new EditorView({ state: EditorState.create({ doc: text, selection: EditorSelection.cursor(0), extensions: livePreview(hooks, specs) }), parent });
    expect(view.dom.querySelector(".cm-task-done")?.textContent).toContain("Ship it");
    view.destroy();
    parent.remove();
  });
});
