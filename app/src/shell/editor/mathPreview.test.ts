// SPDX-License-Identifier: AGPL-3.0-or-later
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { liveEditor } from "../../test/liveEditor";
import { previewCost } from "../../test/frameCost";
import { NO_HOOKS } from "../../test/previewHooks";
import { withinBudget } from "../../test/timing";
import { printLayout } from "../print/layout";
import type { LivePreviewHooks } from "./livePreview";
import { buildSpecs, type DecoSpec } from "./specs";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) {
    view.dom.parentElement?.remove();
    view.destroy();
  }
});

/** Hooks that record each formula drawn, and each one taken down. */
function recording() {
  const drawn: string[] = [];
  const gone: string[] = [];
  const hooks: LivePreviewHooks = {
    ...NO_HOOKS,
    renderMath: (container, tex, _source, display) => {
      drawn.push(`${display ? "D" : "I"}:${tex}`);
      container.textContent = `[${tex}]`;
      return () => gone.push(tex);
    },
  };
  return { drawn, gone, hooks };
}

const mathSpecs = (text: string) => buildSpecs(coreParse("a.md", text), text).filter((s): s is Extract<DecoSpec, { type: "math" }> => s.type === "math");
const content = (view: EditorView) => view.contentDOM.textContent;

describe("R-3.6.102: formulas in the live preview", () => {
  it("come from the core's math spans: display math alone on its lines is a block, the rest is in the line", () => {
    const text = "Euler $e^{i\\pi}$ here.\n\n$$\n\\int x\n$$\n\nand a $$y$$ inline\n";
    expect(mathSpecs(text).map(({ from, to, tex, source, display, block }) => ({ text: text.slice(from, to), tex, source, display, block }))).toEqual([
      { text: "$e^{i\\pi}$", tex: "e^{i\\pi}", source: "$e^{i\\pi}$", display: false, block: false },
      { text: "$$\n\\int x\n$$", tex: "\n\\int x\n", source: "$$\n\\int x\n$$", display: true, block: true },
      { text: "$$y$$", tex: "y", source: "$$y$$", display: true, block: false },
    ]);
    // Prices stay text (R-3.1.73).
    expect(mathSpecs("It costs $20–$30, or US$5.\n")).toEqual([]);
    // Indented display math alone on its line is still a block, its line's indentation included.
    expect(mathSpecs("  $$x$$  \n").map((s) => [s.block, s.from, s.to])).toEqual([[true, 0, 9]]);
    // In a quote the TeX is the core's, without the lines' `> ` markers (R-3.1.73).
    const quoted = mathSpecs("> $$\n> \\sum x\n> $$\n");
    expect(quoted).toHaveLength(1);
    expect(quoted[0]?.tex).not.toContain(">");
    expect(quoted[0]?.tex).toContain("\\sum x");
  });

  it("draw off the cursor: a formula in the line shows its source while the cursor is in or beside it", () => {
    const { drawn, hooks } = recording();
    const text = "Area $\\pi r^2$ of it.\nNext line\n";
    const view = liveEditor(views, text, text.length, hooks);
    expect(drawn).toEqual(["I:\\pi r^2"]);
    expect(content(view)).toContain("Area [\\pi r^2] of it.");
    expect(content(view)).not.toContain("$\\pi");
    // On its line but away from it, it stays drawn; beside it, it unfolds, as a link's chip does.
    view.dispatch({ selection: EditorSelection.cursor(1) });
    expect(content(view)).toContain("[\\pi r^2]");
    view.dispatch({ selection: EditorSelection.cursor(text.indexOf("$")) });
    expect(content(view)).toContain("$\\pi r^2$");
    expect(view.contentDOM.querySelector(".cm-math")).toBeNull();
    expect(view.contentDOM.querySelector(".cm-math-source")?.textContent).toBe("$\\pi r^2$");
  });

  it("draw a block in place of its lines, its source on the cursor's lines, centred", () => {
    const { drawn, hooks } = recording();
    const text = "Before\n$$\nE = mc^2\n$$\nAfter\n";
    const view = liveEditor(views, text, 0, hooks);
    expect(drawn).toEqual(["D:\nE = mc^2\n"]);
    const block = view.contentDOM.querySelector(".cm-math--block");
    expect(block?.tagName).toBe("DIV");
    expect(content(view)).not.toContain("mc^2$$");
    view.dispatch({ selection: EditorSelection.cursor(text.indexOf("E =")) });
    expect(view.contentDOM.querySelector(".cm-math--block")).toBeNull();
    expect(content(view)).toContain("E = mc^2");
    // A press on a drawn block puts the cursor in it.
    view.dispatch({ selection: EditorSelection.cursor(0) });
    const drawnBlock = view.contentDOM.querySelector(".cm-math--block");
    drawnBlock?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(view.state.doc.lineAt(view.state.selection.main.head).number).toBe(2);
  });

  it("are drawn once per changed formula: an edit elsewhere keeps them (equal by source)", () => {
    const { drawn, gone, hooks } = recording();
    const text = "$a$ and $b$\n\nText\n";
    const view = liveEditor(views, text, text.length, hooks);
    expect(drawn).toEqual(["I:a", "I:b"]);
    view.dispatch({ changes: { from: text.length, insert: "more\n" } });
    expect(drawn).toEqual(["I:a", "I:b"]);
    view.dispatch({ changes: { from: text.indexOf("b$"), to: text.indexOf("b$") + 1, insert: "c" }, selection: EditorSelection.cursor(view.state.doc.length) });
    expect(drawn).toEqual(["I:a", "I:b", "I:c"]);
    expect(gone).toEqual(["b"]);
  });

  it("print draws them as on screen: a formula in its line, a block as a block (R-3.6.52)", () => {
    const text = "Area $x^2$.\n\n$$\ny\n$$\n";
    const items = printLayout(text, buildSpecs(coreParse("a.md", text), text));
    expect(items[0]).toEqual({ kind: "line", classes: [], parts: [{ kind: "text", text: "Area ", classes: [] }, { kind: "math", tex: "x^2", source: "$x^2$", display: false }, { kind: "text", text: ".", classes: [] }] });
    expect(items[2]).toEqual({ kind: "block", block: { kind: "math", tex: "\ny\n", source: "$$\ny\n$$" } });
  });

  it("in a table's cell, draw in the grid (R-3.6.65)", () => {
    const { drawn, hooks } = recording();
    const text = "| a | b |\n|---|---|\n| $x$ | y |\n\nEnd\n";
    const view = liveEditor(views, text, text.length, hooks);
    expect(drawn).toEqual(["I:x"]);
    expect(view.contentDOM.querySelector(".cm-table td .cm-math")?.textContent).toBe("[x]");
  });

  // R-3.6.102: a note with many formulas stays within the live preview's budget (R-3.6.49: one
  // frame, 16 ms): the specs of a note with 500 formulas, and the decorations for a cursor move, are
  // made well within it (about 1 ms here). The median of 15 runs after a warm-up decides, so one
  // slow run (a GC pause, a busy CI machine) does not. Checked through withinBudget, so CI only
  // reports it (decision 2026-12-12-ci-reports-the-typescript-timing-tests-times-too).
  it("keep a note with 500 formulas within one frame per update", () => {
    const lines: string[] = [];
    for (let i = 0; i < 500; i += 1) {
      lines.push(i % 5 === 0 ? `$$\n\\sum_{k=0}^{${String(i)}} k^2\n$$` : `Line ${String(i)} with $x_{${String(i)}}^2 + y$ and $5 in prose.`);
    }
    const text = `# Formulas\n\n${lines.join("\n\n")}\n`;
    const parsed = coreParse("a.md", text);
    expect(parsed.math?.length).toBe(500);
    const view = liveEditor(views, "x", 1);
    const { specs, build, decorations } = previewCost(view, text, parsed);
    expect(specs.filter((s) => s.type === "math")).toHaveLength(500);
    withinBudget("a note with 500 formulas (median of 15)", build + decorations, 16, `specs ${build.toFixed(2)} ms, decorations ${decorations.toFixed(2)} ms`);
  });
});
