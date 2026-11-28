// Search through the real core (R-3.2.29): quick open (R-3.6.54), the search page and Save as
// view (R-3.6.55, R-3.10.23), and find and replace in the open note (R-3.6.56).
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

test("R-3.6.54: Mod+O finds a note by its title and Enter opens it", async ({ launch }) => {
  const { app } = await launch();
  await app.waitFor({ role: "heading", name: "Today" });
  await app.press(`${MOD}+o`);
  await app.waitFor({ role: "dialog", name: "Open note" });
  await app.type({ role: "combobox", name: "Open note" }, "landing");
  await app.waitFor({ role: "option", name: /^Landing page/ });
  await app.press("Enter");
  await app.waitFor({ role: "textbox", name: "Text of Landing page" });
  expect(await app.hash()).toBe("#/notes/Landing%20page.md");
  expect(await app.exists({ role: "dialog", name: "Open note" })).toBe(false);
});

test("R-3.6.55, R-3.10.23: search a word, see the hits, then Save as view writes the view", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.waitFor({ role: "heading", name: "Today" });
  // The sidebar's field (R-3.6.55): Enter opens the search page with its text. (The page's own
  // field has the same name, and the driver finds the first; its typing is covered by
  // Search.test.tsx.)
  await app.type({ role: "searchbox", name: "Search notes and tasks" }, "passport");
  await app.press("Enter");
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
