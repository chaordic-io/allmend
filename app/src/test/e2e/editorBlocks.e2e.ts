// The live view's blocks and the toolbar's line formats through the real core (R-3.6.50,
// R-3.6.51, R-3.6.53): the cursor lands after a marker the toolbar puts in, numbered items keep
// their numbers, quotes and code blocks show as such off the cursor's line, and the code block
// button and the language picker write plain markdown.
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

const editor = { role: "textbox", name: "Text of Landing page" };

/** Texts of the elements matching `selector` in the editor's shadow root. */
const textsOf = (selector: string) => `
  const root = document.querySelector(".note__editor").shadowRoot;
  return [...root.querySelectorAll(${JSON.stringify(selector)})].map((el) => el.textContent);
`;

test("R-3.6.50: Heading 1 on an empty line, then typing, writes # Title", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.click({ role: "button", name: /^Heading level/ });
  await app.click({ role: "menuitemradio", name: "Heading 1" });
  await app.type(editor, "Title");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toMatch(/\n# Title\n?$/);
});

test("R-3.6.51: 1. one, Enter, two writes 1. one and 2. two, both shown with their numbers", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.type(editor, "1. one");
  await app.press("Enter");
  await app.type(editor, "two");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("1. one\n2. two");
  await app.press(`${MOD}+Home`);
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-list-number")), { timeout: 10_000 }).toEqual(["1.", "2."]);
});

test("R-3.6.53: a quote shows as a quote off its line; the file keeps > quoted", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.type(editor, "> quoted");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\n> quoted");
  await app.press(`${MOD}+Home`);
  // The line is a quote, and its `>` is hidden.
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-quote")), { timeout: 10_000 }).toEqual(["quoted"]);
});

test("R-3.6.53: a typed fenced block closes on Enter and shows as a code block off its lines", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.type(editor, "```js");
  // Exactly three backticks, and Enter puts the closing fence in.
  await app.press("Enter");
  await app.type(editor, "let a = 1;");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\n```js\nlet a = 1;\n```");
  await app.press(`${MOD}+Home`);
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-codeblock code")), { timeout: 10_000 }).toEqual(["let a = 1;"]);
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-codeblock .tok-keyword")), { timeout: 10_000 }).toEqual(["let"]);
});

test("R-3.6.53: the Code block button puts a whole block in; picking Mermaid makes it a diagram", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.click({ role: "button", name: /^Code block/ });
  await app.type(editor, "graph TD");
  await app.press("Enter");
  await app.type(editor, "A --> B");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\n```\ngraph TD\nA --> B\n```");
  await app.press(`${MOD}+Home`);
  await app.select({ role: "combobox", name: "Code language" }, "Mermaid");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\n```mermaid\ngraph TD\nA --> B\n```");
  await app.waitFor({ role: "img", name: "Diagram" }, 30_000);
});

test("R-3.6.65, R-3.6.66: Insert table writes the skeleton; off the cursor it draws a grid, on it the source", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.click({ role: "button", name: "Insert table" });
  // The cursor is in the first header cell.
  await app.type(editor, "Name");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toMatch(/\n\| Name \| {2}\|\n\| --- \| --- \|\n\| {2}\| {2}\|\n?$/);
  await app.press(`${MOD}+Home`);
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-table thead th")), { timeout: 10_000 }).toEqual(["Name", ""]);
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-table tbody td")), { timeout: 10_000 }).toEqual(["", ""]);
  // A press in a cell shows the table's source, the cursor in that cell's text.
  await app.evaluate<null>(`
    const root = document.querySelector(".note__editor").shadowRoot;
    root.querySelector(".cm-table thead th").dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    return null;
  `);
  await expect.poll(() => app.evaluate<string[]>(textsOf(".cm-table")), { timeout: 10_000 }).toEqual([]);
  await app.type(editor, "s");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\n| Names |  |\n| --- | --- |\n");
});
