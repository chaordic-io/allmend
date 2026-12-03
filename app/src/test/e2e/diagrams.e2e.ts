// SPDX-License-Identifier: AGPL-3.0-or-later
// Mermaid diagrams through the real core and the production build's content security policy
// (R-3.6.48): a typed block shows as the diagram once the cursor leaves it, a click shows its code
// for editing, and a diagram written to try script runs none.
import { MOD, openNoteAtEnd, showNotes } from "./app";
import { expect, test } from "./fixtures";

/** The diagram images in the editor (inside its shadow root): each one's decoded width. */
const DIAGRAM_WIDTHS = `
  const root = document.querySelector(".note__editor").shadowRoot;
  return [...root.querySelectorAll(".cm-diagram img")].map((img) => (img.complete ? img.naturalWidth : 0));
`;

/**
 * Records every content security policy refusal in the page from now on (an element's refusal
 * bubbles out of the editor's shadow root to the document).
 */
const WATCH_POLICY = `
  window.__refused = [];
  document.addEventListener("securitypolicyviolation", (e) => window.__refused.push(e.effectiveDirective + ": " + (e.sample || e.blockedURI)), true);
  return true;
`;
const REFUSED = "return window.__refused;";

test("R-3.6.48: type a Mermaid block, see the diagram, click it to edit the code", async ({ launch }) => {
  const { app, vault, consoleErrors } = await launch();
  await app.evaluate(WATCH_POLICY);
  await openNoteAtEnd(app, "Landing page");
  const editor = { role: "textbox", name: "Text of Landing page" };
  await app.press("Enter");
  for (const line of ["```mermaid", "graph TD", 'A["Write the copy"] --> B["Ship it"]', "```"]) {
    await app.type(editor, line);
    await app.press("Enter");
  }
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain('```mermaid\ngraph TD\nA["Write the copy"] --> B["Ship it"]\n```');
  // Off the block, it is the diagram: an image drawn under the policy, with its labels measured.
  await app.press(`${MOD}+Home`);
  await app.waitFor({ role: "img", name: "Diagram" }, 30_000);
  await expect.poll(async () => (await app.evaluate<number[]>(DIAGRAM_WIDTHS))[0] ?? 0, { timeout: 10_000 }).toBeGreaterThan(50);
  // Drawn under the policy without a refusal: Mermaid's inline styles never meet it (diagramStyles.ts).
  expect(await app.evaluate<string[]>(REFUSED)).toEqual([]);
  expect(consoleErrors).toEqual([]);
  // A click shows the code, where it is edited in place.
  await app.click({ role: "img", name: "Diagram" });
  await app.waitForText('A["Write the copy"] --> B["Ship it"]');
  expect(await app.exists({ role: "img", name: "Diagram" })).toBe(false);
  await app.press("ArrowDown");
  await app.press("ArrowDown");
  await app.press("End");
  await app.press("Enter");
  await app.type(editor, 'B --> C["Celebrate"]');
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain('B["Ship it"]\nB --> C["Celebrate"]\n```');
  await app.press(`${MOD}+Home`);
  await app.waitFor({ role: "img", name: "Diagram" }, 30_000);
  expect(await app.evaluate<string[]>(REFUSED)).toEqual([]);
  expect(consoleErrors).toEqual([]);
});

test("R-3.6.48: a diagram that tries to run script runs none; a broken one shows its error", async ({ launch }) => {
  const { app, vault } = await launch();
  const note = [
    "# Diagrams",
    "",
    "```mermaid",
    "graph TD",
    '  A["<script>window.pwned = true</script>"] --> B["<img src=x onerror=window.pwned=true>"]',
    '  click A "javascript:window.pwned = true"',
    "  click B call pwn()",
    "```",
    "",
    "```mermaid",
    "graph TD",
    "  A -->",
    "```",
    "",
    "End",
    "",
  ].join("\n");
  await vault.writeBytes("Diagrams.md", Buffer.from(note).toString("base64"));
  await app.evaluate("window.pwn = () => { window.pwned = true; }; return true;");
  await showNotes(app);
  await app.click({ role: "treeitem", name: "Diagrams" });
  await app.waitFor({ role: "img", name: "Diagram" }, 30_000);
  await app.waitForText(/This diagram can.t be drawn/, 30_000);
  // The image is all there is: clicking it shows the code and nothing else happens.
  await app.click({ role: "img", name: "Diagram" });
  await app.waitForText("click B call pwn()");
  expect(await app.evaluate<boolean>("return window.pwned === true;")).toBe(false);
});
