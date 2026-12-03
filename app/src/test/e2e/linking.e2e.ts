// SPDX-License-Identifier: AGPL-3.0-or-later
// Friendlier linking through the real core (docs/proposals/friendlier-linking.md; R-3.6.96 to
// R-3.6.99): Mod+K links the selected text to a note the core names, the link reads as a chip with
// a preview card on hover, and "/" offers the editor's actions without changing prose. "Copy link"
// and drag (R-3.6.100) are covered by the component tests: neither the clipboard nor an HTML drag
// can be driven alike through WebDriver and Playwright.
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

const editor = { role: "textbox", name: "Text of Landing page" } as const;

test("R-3.6.98, R-3.6.96, R-3.6.97: Mod+K links the selection to a note; it reads as a chip with a preview card", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.type(editor, "See the notes");
  for (let i = 0; i < 5; i += 1) await app.press("Shift+ArrowLeft");
  await app.press(`${MOD}+k`);
  const picker = { role: "combobox", name: "Link to…" } as const;
  await app.waitFor(picker, 15_000);
  // The visual check (R-3.6.96–98): the picker, then the chip and its card, in the report.
  const shot = async (name: string) => {
    await testInfo.attach(name, { body: await app.screenshot(), contentType: "image/png" });
  };
  // The field starts with the selection, selected: typing replaces it.
  await app.type(picker, "Meeting");
  await app.waitFor({ role: "option", name: /Meeting notes/ }, 15_000);
  await shot("picker");
  await app.press("Enter");
  // The core writes the link; the selected text stays its text.
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\nSee the [[Meeting notes|notes]]");
  // Off the link it reads as a chip, named by what it is.
  await app.press("Enter");
  const chip = { role: "link", name: "Note: notes" } as const;
  await app.waitFor(chip, 15_000);
  await app.hover(chip);
  await app.waitFor({ role: "group", name: "Preview of “Meeting notes”" }, 15_000);
  await app.waitForText("Send the agenda to the team by Friday", 15_000);
  await shot("chip and card");
});

test("R-3.6.99: \"/\" offers the editor's actions at a line's start, and leaves prose as typed", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.type(editor, "/quo");
  await app.waitFor({ role: "option", name: "Quote" }, 15_000);
  await testInfo.attach("slash menu", { body: await app.screenshot(), contentType: "image/png" });
  // CodeMirror takes a pick 75 ms after its list shows (`interactionDelay`), so an Enter typed
  // ahead of the list can't pick by accident: a person reads the list first.
  await new Promise((resolve) => setTimeout(resolve, 150));
  await app.press("Enter");
  await app.type(editor, "Ship it");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\n> Ship it");
  // Mid-word a "/" is text, and no menu opens.
  await app.press("Enter");
  await app.press("Enter");
  await app.type(editor, "and/or");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("\nand/or");
  expect(await app.exists({ role: "option", name: "Quote" })).toBe(false);
});
