import type { LinkSpecData } from "./linkChips";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { NoteBuilder } from "../../test/noteBuilder";
import { isMermaid } from "./diagramSpecs";
import { livePreview, type LivePreviewHooks } from "./livePreview";
import { buildSpecs } from "./specs";

const CODE = 'graph TD\n  A["Start"] --> B';

function editor(text: string, specs: ReturnType<typeof buildSpecs>, at: number) {
  const drawn: string[] = [];
  const cleaned: string[] = [];
  const hooks: LivePreviewHooks = {
    onToggleTask: () => undefined,
    chipLabel: () => "",
    checkboxLabel: () => "",
    renderQuery: () => () => undefined,
    renderEmbed: () => () => undefined,
    renderDiagram: (container, code) => {
      drawn.push(code);
      container.textContent = "diagram";
      return () => cleaned.push(code);
    },
    codeLabels: { language: "Code language", plain: "Plain text" },
    onOpenLink: () => undefined,
  chipView: (spec: LinkSpecData) => ({ kind: "note" as const, text: spec.text ?? spec.link.target, check: null, marks: [], label: spec.link.target }),
  };
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({ parent, state: EditorState.create({ doc: text, selection: EditorSelection.cursor(at), extensions: livePreview(hooks, specs) }) });
  return {
    view,
    drawn,
    cleaned,
    done: () => {
      view.destroy();
      parent.remove();
    },
  };
}

describe("R-3.6.48: Mermaid blocks in the live preview", () => {
  const { text, parsed } = new NoteBuilder("Plan.md", "Plan").paragraph("Intro").code("mermaid", CODE).paragraph("After").build();

  it("are the core's fenced blocks whose info string starts with `mermaid`", () => {
    const block = parsed.code_blocks[0];
    if (block === undefined) throw new Error("no block");
    expect(isMermaid(block)).toBe(true);
    expect(isMermaid({ ...block, info: "mermaid  theme=x" })).toBe(true);
    expect(isMermaid({ ...block, info: "mermaidx" })).toBe(false);
    expect(isMermaid({ ...block, info: null })).toBe(false);
    expect(isMermaid({ ...block, fenced: false })).toBe(false);
  });

  it("draw the diagram off the cursor's lines", () => {
    const e = editor(text, buildSpecs(parsed, text), 0);
    expect(e.drawn).toEqual([CODE]);
    expect(e.view.dom.querySelector(".cm-diagram")?.textContent).toBe("diagram");
    expect(e.view.dom.textContent).not.toContain("-->");
    e.done();
    expect(e.cleaned).toEqual([CODE]);
  });

  it("show the code, highlighted, with the cursor in the block", () => {
    const e = editor(text, buildSpecs(parsed, text), text.indexOf("-->"));
    expect(e.drawn).toEqual([]);
    expect(e.view.dom.querySelector(".cm-diagram")).toBeNull();
    expect(e.view.dom.querySelector(".cm-mermaid-keyword")?.textContent).toBe("graph");
    expect(e.view.dom.querySelector(".cm-mermaid-arrow")?.textContent).toBe("-->");
    expect(e.view.dom.querySelector(".cm-mermaid-string")?.textContent).toBe('"Start"');
    // Leaving the block draws it again.
    e.view.dispatch({ selection: EditorSelection.cursor(0) });
    expect(e.drawn).toEqual([CODE]);
    e.done();
  });

  it("show the code for editing after a click on the diagram", () => {
    const e = editor(text, buildSpecs(parsed, text), 0);
    const widget = e.view.dom.querySelector(".cm-diagram");
    if (widget === null) throw new Error("no diagram");
    const focus = vi.spyOn(e.view, "focus");
    widget.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(e.view.state.selection.main.head).toBe(text.indexOf("```"));
    expect(focus).toHaveBeenCalled();
    expect(e.view.dom.querySelector(".cm-diagram")).toBeNull();
    expect(e.view.dom.textContent).toContain("-->");
    e.done();
  });

  it("aren't drawn, and the library isn't loaded, for other code blocks", () => {
    const other = new NoteBuilder("Plan.md", "Plan").paragraph("Intro").code("sh", "echo hi --> x").build();
    const e = editor(other.text, buildSpecs(other.parsed, other.text), 0);
    expect(e.drawn).toEqual([]);
    expect(e.view.dom.querySelector(".cm-mermaid-arrow")).toBeNull();
    e.done();
  });
});
