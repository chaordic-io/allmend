// R-3.6.53: a code block in the live preview, drawn from the core's parse, highlighted for its
// language, with the language picker that rewrites only the opening fence's info string.
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { CODE_LANGUAGES, highlighted, highlightRuns, languageOf, pickerChoice } from "./codeHighlight";
import { NO_HOOKS } from "../../test/previewHooks";
import { livePreview, setSpecs } from "./livePreview";
import { buildSpecs } from "./specs";

const hooks = NO_HOOKS;

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
});

/** An editor with the cursor at the end, off the block's lines, re-parsed by the core on every change. */
function editor(text: string): EditorView {
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({
    parent,
    state: EditorState.create({ doc: text, selection: EditorSelection.cursor(text.length), extensions: livePreview(hooks, buildSpecs(coreParse("a.md", text), text)) }),
    dispatchTransactions: (trs, v) => {
      v.update(trs);
      if (trs.some((tr) => tr.docChanged)) {
        const next = v.state.doc.toString();
        v.dispatch({ effects: setSpecs.of(buildSpecs(coreParse("a.md", next), next)) });
      }
    },
  });
  views.push(view);
  return view;
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

describe("R-3.6.53: code blocks", () => {
  it("reads the language from the info string's first word", () => {
    expect(languageOf("Rust ignore")).toBe("rust");
    expect(languageOf("  ")).toBeNull();
    expect(languageOf(null)).toBeNull();
    expect(highlighted("ts")).toBe(true);
    expect(highlighted("brainfuck")).toBe(false);
    expect(highlighted("constructor")).toBe(false);
    // Every language offered in the picker but Mermaid (a diagram) is highlighted.
    for (const [id] of CODE_LANGUAGES) if (id !== "mermaid") expect(highlighted(id), id).toBe(true);
  });

  it("highlights the code's own language and leaves an unknown one plain", async () => {
    const runs = await highlightRuns("const a = 'x'; // note", "javascript");
    expect(runs?.map((r) => r.text).join("")).toBe("const a = 'x'; // note");
    expect(runs?.find((r) => r.text === "const")?.cls).toContain("tok-keyword");
    expect(runs?.find((r) => r.text === "'x'")?.cls).toContain("tok-string");
    expect(runs?.find((r) => r.text === "// note")?.cls).toContain("tok-comment");
    const shell = await highlightRuns("echo hi # c", "bash");
    expect(shell?.some((r) => r.cls.includes("tok-comment"))).toBe(true);
    expect(await highlightRuns("x", "cobol")).toBeNull();
    expect(await highlightRuns("x", null)).toBeNull();
  });

  it("draws the block off the cursor's lines with its code kept as spaced, highlighted", async () => {
    const view = editor("```python\ndef f():\n    return 1\n```\n\nafter");
    const block = view.dom.querySelector(".cm-codeblock");
    expect(block?.querySelector("pre code")?.textContent).toBe("def f():\n    return 1");
    // The fences are not shown as text there.
    expect(view.contentDOM.textContent).not.toContain("```");
    await settle();
    expect(block?.querySelector(".tok-keyword")?.textContent).toBe("def");
  });

  it("shows the code as typed on the cursor's lines", () => {
    const view = editor("```\ncode\n```\n");
    view.dispatch({ selection: { anchor: 5 } });
    expect(view.dom.querySelector(".cm-codeblock")).toBeNull();
    expect(view.contentDOM.textContent).toContain("```");
  });

  it("offers the languages, Mermaid and plain text, set to the block's own", () => {
    const view = editor("```rust\nfn main() {}\n```\n\nafter");
    const picker = view.dom.querySelector<HTMLSelectElement>(".cm-codeblock__language");
    expect(picker?.getAttribute("aria-label")).toBe("Code language");
    expect(picker?.value).toBe("rust");
    const names = [...(picker?.options ?? [])].map((o) => o.textContent);
    expect(names[0]).toBe("Plain text");
    expect(names).toEqual(expect.arrayContaining(["Rust", "Mermaid", "TypeScript"]));
    // A language not offered is kept, as written, so the picker never shows another one.
    const other = editor("```cobol\nX\n```\n\nafter").dom.querySelector<HTMLSelectElement>(".cm-codeblock__language");
    expect(other?.value).toBe("cobol");
    // A language written another way is shown as the language it is.
    expect(editor("```ts\nlet a;\n```\n\nafter").dom.querySelector<HTMLSelectElement>(".cm-codeblock__language")?.value).toBe("typescript");
    expect(pickerChoice("sh")).toBe("bash");
    expect(pickerChoice(null)).toBe("");
  });

  it("rewrites only the opening fence's info string when a language is picked", () => {
    const text = "intro\n\n```js extra\nlet a;\n```\n\nafter";
    const view = editor(text);
    const picker = view.dom.querySelector<HTMLSelectElement>(".cm-codeblock__language");
    if (picker === null) throw new Error("no picker");
    picker.value = "mermaid";
    picker.dispatchEvent(new Event("change"));
    expect(view.state.doc.toString()).toBe("intro\n\n```mermaid\nlet a;\n```\n\nafter");
    // Now a Mermaid block: the core's parse makes it a diagram, not a code block.
    expect(view.dom.querySelector(".cm-codeblock")).toBeNull();
  });

  it("makes a block plain text by emptying its info string", () => {
    const view = editor("~~~yaml\na: 1\n~~~\n\nafter");
    const picker = view.dom.querySelector<HTMLSelectElement>(".cm-codeblock__language");
    if (picker === null) throw new Error("no picker");
    picker.value = "";
    picker.dispatchEvent(new Event("change"));
    expect(view.state.doc.toString()).toBe("~~~\na: 1\n~~~\n\nafter");
  });

  it("shows `Mermaid` in another case as written, so picking Mermaid makes it a diagram (R-3.6.48)", () => {
    expect(languageOf("Mermaid x")).toBe("Mermaid");
    const view = editor("```Mermaid\ngraph TD\n```\n\nafter");
    // Only `mermaid` makes a diagram; this block is code, and its picker does not claim Mermaid.
    expect(view.dom.querySelector(".cm-codeblock")).not.toBeNull();
    const picker = view.dom.querySelector<HTMLSelectElement>(".cm-codeblock__language");
    if (picker === null) throw new Error("no picker");
    expect(picker.value).toBe("Mermaid");
    picker.value = "mermaid";
    picker.dispatchEvent(new Event("change"));
    expect(view.state.doc.toString()).toBe("```mermaid\ngraph TD\n```\n\nafter");
    expect(view.dom.querySelector(".cm-codeblock")).toBeNull();
  });

  it("shows a nested block's code without its lines' indentation or `>` markers", () => {
    // Regression: the widget sliced the content span, which holds the later lines' prefixes.
    const code = (text: string) => editor(`${text}\n\nafter`).dom.querySelector(".cm-codeblock__pre code")?.textContent;
    expect(code("para\n\n    a\n    b")).toBe("a\nb");
    expect(code("> ```py\n> a\n>   b\n> ```")).toBe("a\n  b");
    expect(code("- ```\n  x\n  y\n  ```")).toBe("x\ny");
  });

  it("gives an indented block no picker", () => {
    const view = editor("para\n\n    indented\n\nafter");
    expect(view.dom.querySelector(".cm-codeblock")).not.toBeNull();
    expect(view.dom.querySelector(".cm-codeblock__language")).toBeNull();
  });
});
