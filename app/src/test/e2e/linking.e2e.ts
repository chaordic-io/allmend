// SPDX-License-Identifier: AGPL-3.0-or-later
// Friendlier linking through the real core (docs/proposals/friendlier-linking.md; R-3.6.96 to
// R-3.6.99): Mod+K links the selected text to a note the core names, the link reads as a chip with
// a preview card on hover, and "/" offers the editor's actions without changing prose. "Copy link"
// and drag (R-3.6.100) are covered by the component tests: neither the clipboard nor an HTML drag
// can be driven alike through WebDriver and Playwright. A note link's card opens the note in a new
// tab and to the side (R-3.6.107).
import { keep, MOD, openNote, openNoteAtEnd } from "./app";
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
  // The root note, by its path: a new vault also has the starter template
  // templates/Meeting notes.md (R-3.3.3, R-3.1.88), so the list's order decides nothing.
  const rootNote = { role: "option", name: /^Meeting notes\s*Meeting notes\.md$/u } as const;
  await app.waitFor(rootNote, 15_000);
  await shot("picker");
  await app.click(rootNote);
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

test("R-3.6.97, R-3.6.107: a note link's preview card opens the note in a new tab, then to the side", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  // Room for two panes: 1,100 px beside the sidebar.
  await app.resize(1440, 900);
  // Written as an outside program would; the web client takes it in within a few seconds (R-3.12.2).
  await vault.write("Link hub.md", "# Link hub\n\nSee [[Meeting notes]] for the agenda.\n");
  await openNote(app, "Link hub");
  const chip = { role: "link", name: "Note: Meeting notes" } as const;
  const card = { role: "group", name: "Preview of “Meeting notes”" } as const;
  await app.waitFor(chip, 15_000);
  await app.hover(chip);
  await app.waitFor(card, 15_000);
  await testInfo.attach("card with tab choices", { body: await app.screenshot(), contentType: "image/png" });
  await app.click({ role: "button", name: "Open in new tab", within: card });
  // A new tab right of the shown one, shown; the note it came from stays in its tab.
  const strip = { role: "tablist", name: "Tabs" } as const;
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes" }, 15_000);
  await app.waitFor({ role: "tab", name: "Link hub", within: strip }, 15_000);
  await app.waitFor({ role: "tab", name: "Meeting notes", within: strip });
  await expect.poll(() => app.hash(), { timeout: 10_000 }).toBe("#/notes/Meeting%20notes.md");
  // Back to the first tab, and the same link to the side: a second pane.
  await app.click({ role: "tab", name: "Link hub", within: strip });
  await app.waitFor({ role: "textbox", name: "Text of Link hub" }, 15_000);
  await app.waitFor(chip, 15_000);
  await app.hover(chip);
  await app.waitFor(card, 15_000);
  await app.click({ role: "button", name: "Open to the side", within: card });
  const right = { role: "region", name: "Right pane" } as const;
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes", within: right }, 15_000);
  await app.waitFor({ role: "textbox", name: "Text of Link hub", within: { role: "region", name: "Left pane" } });
  await testInfo.attach("opened to the side", { body: await app.screenshot(), contentType: "image/png" });
});

test("R-3.6.96, R-3.6.166: a section link whose heading is gone is a missing link; Linked from leaves out a note's own links", async ({ launch }, testInfo) => {
  const { app } = await launch({
    files: {
      "Plan.md": "# Plan\n\nSee [[#Budget]] and [[Plan#Budget]].\n\n## Budget\n\nTen.\n",
      "Reading.md": "# Reading\n\nThe [[Plan#Budget]] and the [[Plan#Timeline]].\n",
    },
  });
  await openNote(app, "Reading");
  // The heading is there: a note chip. It isn't: a missing link, named for what is missing.
  await app.waitFor({ role: "link", name: "Note: Plan › Budget" }, 15_000);
  await app.waitFor({ role: "link", name: "Missing link: “Timeline” isn’t in “Plan”" }, 15_000);
  await keep(app, testInfo, "section link missing");
  // Plan's "Linked from": Reading once for its line with two links, not Plan's own links to its
  // heading.
  await openNote(app, "Plan");
  const linkedFrom = () =>
    app.evaluate<string[]>(
      `const h = [...document.querySelectorAll("h2.note__side-title")].find((e) => e.textContent === "Linked from" && (typeof e.checkVisibility !== "function" || e.checkVisibility())); return h === undefined ? [] : [...h.closest("aside").querySelectorAll("li > a")].map((a) => a.textContent);`,
    );
  await expect.poll(linkedFrom, { timeout: 15_000 }).toEqual(["Reading"]);
  await keep(app, testInfo, "linked from");
});
