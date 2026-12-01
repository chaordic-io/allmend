// The notes round through the real core (docs/proposals/notes-round.md §5, step 8): the outline
// jumps to a heading (R-3.6.101); a formula draws as MathML and a price stays text (R-3.1.73,
// R-3.6.102); Today's note is made once (R-3.3.98, R-3.6.103); a note bookmarked from its "…"
// menu is in the Bookmarks section and the bookmarks note (R-3.3.99, R-3.6.105); a new note from a
// template has its variables filled (R-3.1.76, R-3.10.39, R-3.6.104); a note embed draws
// read-only with "Open" (R-3.10.40, R-3.6.106); two tabs and a split with the same note in both
// panes, typed in one and shown in the other, saved once (R-3.6.107, R-3.6.109); at a phone's
// width the open tabs are in the one field (R-3.6.111). Each journey attaches screenshots for the
// visual check.
import { readdirSync } from "node:fs";
import { join } from "node:path";
import type { TestInfo } from "@playwright/test";
import { MOD, openNote, showNotes, showTasks, type AppDriver } from "./app";
import { expect, test, type VaultFiles } from "./fixtures";
import { LOCATE_SOURCE, targetArgs } from "./locate";

/** The device's today as the app takes it (R-3.6.32): this machine's local date, YYYY-MM-DD. */
function localDay(offset = 0): string {
  const day = new Date();
  day.setDate(day.getDate() + offset);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${String(day.getFullYear())}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

/** Attaches the window as it looks now to the report, for the visual check. */
async function shot(app: AppDriver, testInfo: TestInfo, name: string): Promise<void> {
  await testInfo.attach(name, { body: await app.screenshot(), contentType: "image/png" });
}

/**
 * Writes a note as an outside program would and opens it from the notes tree once the app has
 * taken it in (the web client reads outside changes every few seconds, R-3.12.2).
 */
async function writeAndOpen(app: AppDriver, vault: VaultFiles, title: string, text: string): Promise<void> {
  await vault.write(`${title}.md`, text);
  await openNote(app, title);
}

/** Focuses a notes-tree row without opening it, so Shift+F10 opens that row's menu. */
const focusRow = (app: AppDriver, title: string) =>
  app.evaluate<boolean>(`const row = (${LOCATE_SOURCE}).apply(null, ${JSON.stringify(targetArgs({ role: "treeitem", name: title }))}); row.focus(); return true;`);

/** Runs one of the one field's commands by its label (R-3.6.54). */
async function runCommand(app: AppDriver, words: string, label: string): Promise<void> {
  // From its button: in a note's text Mod+K is "Link to…" (R-3.6.98).
  await app.click({ role: "button", name: "Search or type a command" });
  await app.type({ role: "combobox", name: "Search or type a command" }, `>${words}`);
  await app.click({ role: "option", name: label });
}

/** The heading the outline marks as where the view's top is (R-3.6.101). */
const CURRENT_HEADING = "return document.querySelector('.outline [aria-current=\"location\"]')?.textContent ?? null;";

test("R-3.6.101, R-3.6.50: the outline lists the note's headings, a click jumps to one, and the toolbar's Outline follows the scroll", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const filler = (word: string) => Array.from({ length: 40 }, (_, i) => `${word} line ${String(i + 1)}.`).join("\n\n");
  await writeAndOpen(app, vault, "Handbook", `# Handbook\n\n## Welcome\n\n${filler("Welcome")}\n\n## Onboarding\n\n### First week\n\n${filler("Week")}\n\n## Leaving\n\n${filler("Leaving")}\n`);
  const outline = { role: "navigation", name: "Outline" } as const;
  await app.waitFor({ role: "button", name: "First week", within: outline }, 15_000);
  await shot(app, testInfo, "outline");
  // A jump scrolls the heading to the view's top, so the outline marks it as the current one.
  await app.click({ role: "button", name: "Leaving", within: outline });
  await expect.poll(() => app.evaluate<string | null>(CURRENT_HEADING), { timeout: 10_000 }).toBe("Leaving");
  await app.click({ role: "button", name: "Onboarding", within: outline });
  await expect.poll(() => app.evaluate<string | null>(CURRENT_HEADING), { timeout: 10_000 }).toBe("Onboarding");
  await app.waitForText("Week line 1.");
  // The formatting toolbar's Outline, at its end, follows the scroll (R-3.6.50, R-3.6.101): from
  // far down the note it opens the headings under the toolbar, and a pick jumps back up.
  await app.click({ role: "button", name: "Leaving", within: outline });
  await expect.poll(() => app.evaluate<string | null>(CURRENT_HEADING), { timeout: 10_000 }).toBe("Leaving");
  const toolbar = { role: "toolbar", name: "Formatting" } as const;
  await app.click({ role: "button", name: "Outline", within: toolbar });
  await app.waitFor({ role: "button", name: "Welcome", within: toolbar });
  await shot(app, testInfo, "outline in the toolbar");
  await app.click({ role: "button", name: "Welcome", within: toolbar });
  await expect.poll(() => app.evaluate<string | null>(CURRENT_HEADING), { timeout: 10_000 }).toBe("Welcome");
  await expect.poll(() => app.exists({ role: "button", name: "Welcome", within: toolbar }), { timeout: 10_000 }).toBe(false);
});

/** The formulas the editor drew (inside its shadow root): each one's MathML, by the TeX it came from. */
const FORMULAS = `
  const root = document.querySelector(".note__editor").shadowRoot;
  return [...root.querySelectorAll(".cm-math")].map((m) => m.querySelector("math annotation")?.textContent?.trim() ?? (m.querySelector("math") ? "math" : "none"));
`;

test("R-3.1.73, R-3.6.102: a formula draws as MathML; a price range stays text", async ({ launch }, testInfo) => {
  const { app, vault, consoleErrors } = await launch();
  await writeAndOpen(app, vault, "Physics", "# Physics\n\nEnergy is $E = mc^2$ at rest.\n\nSeats cost $20–$30 each.\n\n$$\n\\int_0^1 x^2\\,dx = \\frac{1}{3}\n$$\n\nThe end.\n");
  // The cursor starts on the title, so both formulas are off its lines and drawn.
  await expect.poll(() => app.evaluate<string[]>(FORMULAS), { timeout: 15_000 }).toEqual(["E = mc^2", "\\int_0^1 x^2\\,dx = \\frac{1}{3}"]);
  await app.waitForText("Seats cost $20–$30 each.");
  // A formula typed in the editor is drawn once the cursor leaves it.
  await app.click({ role: "textbox", name: "Text of Physics" });
  await app.press(`${MOD}+End`);
  await app.type({ role: "textbox", name: "Text of Physics" }, "Area: $a^2$");
  await app.press("Enter");
  await expect.poll(() => vault.read("Physics.md"), { timeout: 10_000 }).toContain("Area: $a^2$");
  await expect.poll(async () => (await app.evaluate<string[]>(FORMULAS)).includes("a^2"), { timeout: 15_000 }).toBe(true);
  // Read before the screenshot: Playwright's WebKit screenshot adds a `<style>` of its own (to
  // sync animations), which the app's `style-src 'self'` refuses with a console error.
  expect(consoleErrors).toEqual([]);
  await shot(app, testInfo, "formula");
});

test("R-3.3.98, R-3.6.103: Today's note by its shortcut and by the Notes tab's row is one note, made once", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const day = localDay();
  const path = `daily/${day}.md`;
  expect(await vault.readIfThere(path)).toBeNull();
  await app.press(`${MOD}+Shift+D`);
  await expect.poll(() => app.hash(), { timeout: 15_000 }).toBe(`#/notes/daily/${day}.md`);
  await expect.poll(() => vault.readIfThere(path), { timeout: 10_000 }).toBe(`# ${day}\n`);
  await app.waitFor({ role: "textbox", name: `Text of ${day}` }, 15_000);
  // The row opens the same note and writes nothing.
  await showTasks(app);
  await app.click({ role: "link", name: "Inbox" });
  await expect.poll(() => app.hash()).toBe("#/inbox");
  await showNotes(app);
  await shot(app, testInfo, "today's note row");
  await app.click({ role: "button", name: "Today’s note" });
  await expect.poll(() => app.hash(), { timeout: 15_000 }).toBe(`#/notes/daily/${day}.md`);
  expect(await vault.read(path)).toBe(`# ${day}\n`);
  if (vault.root !== undefined) expect(readdirSync(join(vault.root, "daily"))).toEqual([`${day}.md`]);
});

test("R-3.3.99, R-3.6.105: bookmark a note from its … menu; it is in the Bookmarks section and Bookmarks.md", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await showNotes(app);
  await app.click({ role: "treeitem", name: "Landing page" });
  await app.waitFor({ role: "textbox", name: "Text of Landing page" }, 15_000);
  expect(await app.exists({ role: "navigation", name: "Bookmarks" })).toBe(false);
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "Bookmark" });
  const section = { role: "navigation", name: "Bookmarks" } as const;
  await app.waitFor({ role: "link", name: "Landing page", within: section }, 15_000);
  await expect.poll(() => vault.readIfThere("Bookmarks.md"), { timeout: 10_000 }).toMatch(/^- \[\[Landing page\]\]$/m);
  await shot(app, testInfo, "bookmarks");
  // A bookmark's row is as wide as a Recent row beside it: its "…" sits inside the row's end.
  const widths = await app.evaluate<number[]>(
    "return ['nav.sidebar__bookmarks .nav__subitem', 'section.sidebar__group > ul.nav__subitems > li > .nav__subitem'].map((s) => Math.round(document.querySelector(s).getBoundingClientRect().width));",
  );
  expect(widths[0]).toBe(widths[1]);
  // The bookmark opens its note from elsewhere.
  await app.click({ role: "treeitem", name: "Meeting notes" });
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes" }, 15_000);
  await app.click({ role: "link", name: "Landing page", within: section });
  await app.waitFor({ role: "textbox", name: "Text of Landing page" }, 15_000);
  // Bookmarked, the menu offers to remove it.
  await app.click({ role: "button", name: "More for this note" });
  await app.waitFor({ role: "menuitem", name: "Remove bookmark" });
  await app.press("Escape");
});

test("R-3.1.76, R-3.10.39, R-3.6.104: a new note from a template has its title and date filled in", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await vault.write("templates/Meeting.md", "# Meeting template\n\nNotes for {{title}}, held {{date}}.\n\n## Actions\n\n- [ ] Send the notes @due({{date+1d}})\n");
  await showNotes(app);
  await app.waitFor({ role: "treeitem", name: "templates" }, 20_000);
  await app.click({ role: "button", name: "New note or folder" });
  await app.click({ role: "menuitem", name: "New note from template…" });
  const picker = { role: "dialog", name: "New note from template" } as const;
  await app.waitFor(picker, 15_000);
  await app.type({ role: "combobox", name: "Find a template", within: picker }, "meet");
  await app.waitFor({ role: "option", name: /Meeting template/ }, 15_000);
  await shot(app, testInfo, "template picker");
  await app.press("Enter");
  await app.type({ role: "textbox", name: "Name" }, "Kickoff");
  await app.press("Enter");
  await expect
    .poll(() => vault.readIfThere("Kickoff.md"), { timeout: 10_000 })
    .toBe(`# Kickoff\n\nNotes for Kickoff, held ${localDay()}.\n\n## Actions\n\n- [ ] Send the notes @due(${localDay(1)})\n`);
  await expect.poll(() => app.hash(), { timeout: 10_000 }).toBe("#/notes/Kickoff.md");
  // The template is untouched, and its own task is no task (R-3.1.75).
  expect(await vault.read("templates/Meeting.md")).toContain("{{title}}");
});

test("R-3.10.40, R-3.6.106: a note embed draws the note read-only, with Open", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const text = "# Weekly\n\nBefore the embed.\n\n![[Meeting notes]]\n\nAfter the embed.\n";
  await writeAndOpen(app, vault, "Weekly", text);
  const embed = { role: "group", name: "Embedded note: Meeting notes" } as const;
  await app.waitFor(embed, 15_000);
  await app.waitForText("Send the agenda to the team by Friday", 15_000);
  // Read-only: its checkbox shows the state but is no control.
  expect(await app.exists({ role: "checkbox", name: /Send the agenda/, within: embed })).toBe(false);
  await shot(app, testInfo, "embed");
  await runCommand(app, "dark", "Use dark theme");
  await app.waitFor(embed, 15_000);
  await shot(app, testInfo, "embed dark");
  await runCommand(app, "light", "Use light theme");
  await app.click({ role: "button", name: "Open", within: embed });
  await expect.poll(() => app.hash(), { timeout: 10_000 }).toBe("#/notes/Meeting%20notes.md");
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes" }, 15_000);
  expect(await vault.read("Weekly.md")).toBe(text);
});

/** The note editor's text in the pane named `pane` (inside the editor's shadow root). */
const paneText = (pane: string) =>
  `const host = document.querySelector('[role="region"][aria-label="${pane}"] .note__editor'); return host?.shadowRoot?.querySelector(".cm-content")?.textContent ?? null;`;

/** Opens "Meeting notes", then "Landing page" in a new tab from the tree's menu (R-3.6.107). */
async function twoTabs(app: AppDriver): Promise<void> {
  await showNotes(app);
  await app.click({ role: "treeitem", name: "Meeting notes" });
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes" }, 15_000);
  await focusRow(app, "Landing page");
  await app.press("Shift+F10");
  await app.click({ role: "menuitem", name: "Open in new tab" });
  await app.waitFor({ role: "textbox", name: "Text of Landing page" }, 15_000);
}

test("R-3.6.107, R-3.6.109: two tabs, then a split with the note in both panes; typed in one, shown in the other, saved once", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  // Room for two panes: 1,100 px beside the sidebar.
  await app.resize(1440, 900);
  await twoTabs(app);
  const strip = { role: "tablist", name: "Tabs" } as const;
  await app.waitFor({ role: "tab", name: "Meeting notes", within: strip }, 15_000);
  await app.waitFor({ role: "tab", name: "Landing page", within: strip });
  await shot(app, testInfo, "tabs");
  // Mod+\ shows the shown note again beside: one document in two editors.
  await app.press(`${MOD}+\\`);
  const right = { role: "region", name: "Right pane" } as const;
  const rightEditor = { role: "textbox", name: "Text of Landing page", within: right } as const;
  await app.waitFor(rightEditor, 15_000);
  await app.waitFor({ role: "textbox", name: "Text of Landing page", within: { role: "region", name: "Left pane" } });
  // A pane is as narrow as a tablet's main area: the side panel is under the note, so the text
  // keeps the pane's width, and the outline is the formatting toolbar's Outline button (R-3.6.101).
  await app.waitFor({ role: "button", name: "Outline", within: right });
  await app.click(rightEditor);
  await app.press(`${MOD}+End`);
  await app.press("Enter");
  await app.type(rightEditor, "Typed on the right");
  await expect.poll(() => app.evaluate<string | null>(paneText("Left pane")), { timeout: 10_000 }).toContain("Typed on the right");
  // Saved once: the line is in the file once, and no conflict was made.
  const times = (text: string) => text.split("Typed on the right").length - 1;
  await expect.poll(async () => times(await vault.read("Landing page.md")), { timeout: 10_000 }).toBe(1);
  await new Promise((resolve) => setTimeout(resolve, 1_500));
  const saved = await vault.read("Landing page.md");
  expect(times(saved)).toBe(1);
  expect(saved).not.toContain("[!conflict]");
  await shot(app, testInfo, "split view");
  await runCommand(app, "dark", "Use dark theme");
  await app.waitFor(rightEditor);
  await shot(app, testInfo, "split view dark");
  await runCommand(app, "light", "Use light theme");
  // Mod+\ again joins the panes.
  await app.click(rightEditor);
  await app.press(`${MOD}+\\`);
  await expect.poll(() => app.exists(right), { timeout: 10_000 }).toBe(false);
});

test("R-3.6.111: at a phone's width there is no tab strip; the open tabs are first in the empty one field", async ({ launch }, testInfo) => {
  const { app } = await launch();
  await twoTabs(app);
  await app.waitFor({ role: "tablist", name: "Tabs" }, 15_000);
  await app.resize(390, 844);
  await app.waitFor({ role: "button", name: "Open menu" }, 15_000);
  await expect.poll(() => app.exists({ role: "tablist", name: "Tabs" }), { timeout: 10_000 }).toBe(false);
  await app.click({ role: "button", name: "Search or type a command" });
  const open = { role: "group", name: "Open tabs" } as const;
  await app.waitFor({ role: "option", name: "Meeting notes", within: open }, 15_000);
  await app.waitFor({ role: "option", name: /^Landing page/, within: open });
  await shot(app, testInfo, "phone open tabs");
  await app.click({ role: "option", name: "Meeting notes", within: open });
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes" }, 15_000);
});
