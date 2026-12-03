// SPDX-License-Identifier: AGPL-3.0-or-later
// Formatting and lists in the note editor through the real core (R-3.6.49 to R-3.6.51): the
// toolbar's Bold writes `**text**` to the file, and Enter on a task starts the next task.
import { openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

test("R-3.6.50: select text, press Bold, and the file has **text**", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  const editor = { role: "textbox", name: "Text of Landing page" };
  await app.press("Enter");
  await app.type(editor, "make this bold");
  for (let i = 0; i < 4; i += 1) await app.press("Shift+ArrowLeft");
  await app.click({ role: "button", name: "Bold" });
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\nmake this **bold**");
});

test("R-3.6.51: type a task, press Enter, and the next line starts - [ ]", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  const editor = { role: "textbox", name: "Text of Landing page" };
  await app.press("Enter");
  await app.type(editor, "- [ ] first task");
  await app.press("Enter");
  await app.type(editor, "second task");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("- [ ] first task\n- [ ] second task");
  // Enter on the empty task after it ends the list.
  await app.press("Enter");
  await app.press("Enter");
  await app.type(editor, "after the list");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("- [ ] second task\nafter the list");
});
