// SPDX-License-Identifier: AGPL-3.0-or-later
// Search through the real core (R-3.2.29): the one field (R-3.6.54), the search page and Save as
// view (R-3.6.55, R-3.10.23), and find and replace in the open note (R-3.6.56).
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

// docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md
test("R-3.6.54: Mod+O opens the one field, which finds a note by its title; Enter opens it", async ({ launch }) => {
  const { app } = await launch();
  await app.waitFor({ role: "heading", name: "Today" });
  await app.press(`${MOD}+o`);
  await app.waitFor({ role: "dialog", name: "Search or type a command" });
  await app.type({ role: "combobox", name: "Search or type a command" }, "landing");
  await app.waitFor({ role: "option", name: /^Landing page/ });
  // The last row searches everywhere.
  await app.waitFor({ role: "option", name: "Search everywhere for “landing”" });
  await app.press("Enter");
  await app.waitFor({ role: "textbox", name: "Text of Landing page" });
  expect(await app.hash()).toBe("#/notes/Landing%20page.md");
  expect(await app.exists({ role: "dialog", name: "Search or type a command" })).toBe(false);
});

test("R-3.6.55, R-3.10.23: search a word, see the hits, then Save as view writes the view", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.waitFor({ role: "heading", name: "Today" });
  // The one field's last row, "Search everywhere" (R-3.6.54, R-3.6.55), opens the search page
  // with the text typed.
  await app.click({ role: "button", name: "Search or type a command" });
  await app.type({ role: "combobox", name: "Search or type a command" }, "passport");
  await app.click({ role: "option", name: "Search everywhere for “passport”" });
  await app.waitFor({ role: "heading", name: "Search" });
  await app.waitFor({ role: "region", name: "Tasks" });
  await app.waitForText(/Renew passport/);
  await expect.poll(() => app.hash()).toBe("#/search?q=passport");
  await app.click({ role: "button", name: "Save as view" });
  await app.waitFor({ role: "dialog", name: "Save search as view" });
  await app.type({ role: "textbox", name: "Name" }, "Passport");
  await app.click({ role: "button", name: "Save" });
  await expect.poll(() => vault.readIfThere("views/Passport.md"), { timeout: 10_000 }).toBe("# Passport\n\n```query\npassport\n```\n");
  await app.waitFor({ role: "heading", name: "Passport" });
});

test("R-3.6.56: Mod+F finds in the note, and Replace all writes the file", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press(`${MOD}+f`);
  // "new landing" is in the text once (the heading has "Landing page" too).
  await app.type({ role: "textbox", name: "Find" }, "new landing");
  await app.waitForText(/^1 match$|^1 of 1$/);
  await app.type({ role: "textbox", name: "Replace with" }, "new home");
  await app.click({ role: "button", name: "Replace all" });
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toBe("# Landing page\n\nDesign notes for the new home page.\n");
  // An ordinary edit: the editor's undo takes it back, and that is saved too.
  await app.click({ role: "textbox", name: "Text of Landing page" });
  await app.press(`${MOD}+z`);
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toBe("# Landing page\n\nDesign notes for the new landing page.\n");
});
