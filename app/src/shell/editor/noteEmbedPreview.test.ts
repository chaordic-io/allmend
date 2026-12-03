// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.106: note embeds in the live preview. `![[Note]]` alone on its line is a block drawn by
// the embed hook off the cursor's line, as typed on it; one inside a sentence (or a list item, a
// quote, a table) is a link chip (notes-round §Q11); a file's embed keeps its drawing (R-3.6.36).
// The drawn note is no part of the text: the cursor goes onto the embed's line, never into the
// note. A note with 50 embeds stays within the live preview's frame (R-3.6.49).
import { cursorCharRight } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { liveEditor } from "../../test/liveEditor";
import { previewCost } from "../../test/frameCost";
import { NO_HOOKS } from "../../test/previewHooks";
import { chipLinks } from "./linkChips";
import { linkAt, type LivePreviewHooks, type NoteEmbedSpec } from "./livePreview";
import { aloneOnLine, buildSpecs } from "./specs";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) {
    view.dom.parentElement?.remove();
    view.destroy();
  }
});

const specsOf = (text: string) => buildSpecs(coreParse("a.md", text), text);
const embedsOf = (text: string) => specsOf(text).filter((s): s is NoteEmbedSpec => s.type === "noteEmbed");

/** Hooks that draw each embed as a box naming it, and record what was drawn and taken down. */
function recording() {
  const drawn: string[] = [];
  const gone: string[] = [];
  const hooks: LivePreviewHooks = {
    ...NO_HOOKS,
    renderNoteEmbed: (container, spec) => {
      const name = spec.heading === null ? spec.link.target : `${spec.link.target}#${spec.heading}`;
      drawn.push(name);
      const box = document.createElement("div");
      box.className = "drawn-embed";
      box.textContent = `[${name}]`;
      container.append(box);
      return () => gone.push(name);
    },
  };
  return { drawn, gone, hooks };
}

describe("R-3.6.106: which embeds draw as notes", () => {
  it("an embed of a note alone on its line, white space around it allowed; its spec covers the line", () => {
    const text = "Intro\n![[Plan]]\n  ![[Plan#Goals|the goals]]  \r\nend\n";
    const embeds = embedsOf(text);
    expect(embeds.map((e) => [e.link.target, e.heading, e.text])).toEqual([
      ["Plan", null, null],
      ["Plan", "Goals", "the goals"],
    ]);
    // The whole line, its `\r` outside, as a block's line break is.
    expect(embeds.map((e) => text.slice(e.from, e.to))).toEqual(["![[Plan]]", "  ![[Plan#Goals|the goals]]  "]);
  });

  it("an embed inside a sentence, a list item or a quote is a link chip; a file's keeps its drawing", () => {
    const text = "See ![[Plan]] here.\n- ![[Plan]]\n> ![[Plan]]\n![[photo.png]]\n";
    const specs = specsOf(text);
    expect(specs.filter((s) => s.type === "noteEmbed")).toEqual([]);
    expect(specs.flatMap((s) => (s.type === "link" ? [s.link.kind] : []))).toEqual(["embed", "embed", "embed"]);
    expect(specs.flatMap((s) => (s.type === "embed" ? [s.link.target] : []))).toEqual(["photo.png"]);
    // Their chips' states are asked for, once per target; the file's is not.
    expect(chipLinks(coreParse("a.md", text)).map((l) => `${l.kind}:${l.target}`)).toEqual(["embed:Plan"]);
  });

  it("an embed's line right under a table is the table's row, so a link chip", () => {
    // A row needs no `|`: before the fix the line was both a table row and a note embed block,
    // and the print layout drew the table once and lost the embed (found by layout.test.ts's
    // property, seed -1626853663).
    const text = "| [[Other]] | c \\| d |\n|:--|--:|\n  ![[Plan#Goals]]  ";
    const specs = specsOf(text);
    expect(specs.filter((s) => s.type === "noteEmbed")).toEqual([]);
    expect(specs.filter((s) => s.type === "table")).toHaveLength(1);
    expect(specs.flatMap((s) => (s.type === "link" ? [s.link.target] : []))).toContain("Plan");
  });

  it("a line is alone only with nothing but white space around the link", () => {
    expect(aloneOnLine("a\n  x  \nb", 4, 5)).toEqual({ from: 2, to: 7 });
    expect(aloneOnLine("a x\n", 2, 3)).toBeNull();
    expect(aloneOnLine("x\r\n", 0, 1)).toEqual({ from: 0, to: 1 });
  });
});

describe("R-3.6.106: an embed in the live view", () => {
  it("draws the note off the cursor's line and shows the embed as typed on it", () => {
    const { drawn, gone, hooks } = recording();
    const text = "Top\n![[Plan#Goals]]\nBottom\n";
    const view = liveEditor(views, text, 0, hooks);
    expect(drawn).toEqual(["Plan#Goals"]);
    expect(view.contentDOM.querySelector(".cm-note-embed")?.getAttribute("contenteditable")).toBe("false");
    expect(view.contentDOM.textContent).not.toContain("![[Plan#Goals]]");
    view.dispatch({ selection: EditorSelection.cursor(text.indexOf("![[") + 2) });
    expect(view.contentDOM.querySelector(".cm-note-embed")).toBeNull();
    expect(view.contentDOM.textContent).toContain("![[Plan#Goals]]");
    expect(gone).toEqual(["Plan#Goals"]);
  });

  it("is no part of the text: the cursor steps from the line above onto the embed's line, then below, never into the note", () => {
    const { hooks } = recording();
    const text = "Top\n![[Plan]]\nBottom\n";
    const view = liveEditor(views, text, 3, hooks);
    const at = () => view.state.selection.main.head;
    // One step right from the end of the line above: the start of the embed's line, where the
    // embed shows as typed; the drawn note added no text and holds no position.
    cursorCharRight(view);
    expect(at()).toBe(4);
    expect(view.contentDOM.querySelector(".drawn-embed")).toBeNull();
    expect(view.state.doc.toString()).toBe(text);
    // Through the typed embed and on to the line below, where the note is drawn again.
    for (let i = 0; i < "![[Plan]]".length + 1; i += 1) cursorCharRight(view);
    expect(view.state.doc.lineAt(at()).number).toBe(3);
    expect(view.contentDOM.querySelector(".drawn-embed")).not.toBeNull();
  });

  it("takes none of the editor's events inside the drawn note but hover, for the header's card", () => {
    const { hooks } = recording();
    const view = liveEditor(views, "![[Plan]]\nBottom\n", 15, hooks);
    const host = view.contentDOM.querySelector<HTMLElement>(".cm-note-embed");
    if (host === null) throw new Error("not drawn");
    const before = view.state.selection.main.head;
    host.querySelector(".drawn-embed")?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    expect(view.state.selection.main.head).toBe(before);
  });

  it("is the link at the cursor on its line, so Mod+Enter opens its note (R-3.6.97)", () => {
    const text = "Top\n![[Plan#Goals]]\n";
    const view = liveEditor(views, text, text.indexOf("![[") + 4);
    expect(linkAt(view.state, view.state.selection.main.head)?.link).toEqual({ kind: "embed", syntax: "wiki", target: "Plan" });
    expect(linkAt(view.state, 1)).toBeNull();
  });

  // R-3.6.106, R-3.6.49: a note with 50 embeds (and the prose around them) keeps its specs and
  // decorations within one frame, 16 ms (about 1 ms here); the median of 15 runs after a warm-up
  // decides. The drawing of each embed is its own widget, made when it comes into view.
  it("keep a note with 50 embeds within one frame per update", () => {
    const lines: string[] = [];
    for (let i = 0; i < 50; i += 1) lines.push(`Paragraph ${String(i)} with [[Link ${String(i)}]] and **bold**.`, i % 2 === 0 ? `![[Note ${String(i)}]]` : `![[Note ${String(i)}#Part]]`);
    const text = `# Embeds\n\n${lines.join("\n\n")}\n`;
    const parsed = coreParse("a.md", text);
    const view = liveEditor(views, "x", 1);
    const { specs, build, decorations } = previewCost(view, text, parsed);
    expect(specs.filter((s) => s.type === "noteEmbed")).toHaveLength(50);
    expect(build + decorations, `specs ${build.toFixed(2)} ms, decorations ${decorations.toFixed(2)} ms`).toBeLessThan(16);
  });
});
