// SPDX-License-Identifier: AGPL-3.0-or-later
// Starter templates through the real core (docs/proposals/starter-templates.md §4): a vault the
// app creates holds the eight starter templates in the app's language (R-3.3.3, R-3.1.88), the
// template picker lists them (R-3.6.104), and a note made from Meeting notes has today's date and
// an action due in a week, which Upcoming lists (R-3.1.76). Screenshots go to the report for the
// visual check.
import { localDay, openTemplatePicker, shot, showTasks, TEMPLATE_PICKER } from "./app";
import { expect, test } from "./fixtures";

const STARTERS = ["Meeting notes", "Daily note", "Project brief", "Agent task brief", "Decision record", "Weekly review", "1:1 notes", "Research note"];

test("R-3.3.3, R-3.1.88, R-3.6.104: a new vault lists the starter templates; Meeting notes gives today's date and an action due in a week, in Upcoming", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  // The fixture folder held no vault: the app made one, with the starters (R-3.3.3).
  await expect.poll(() => vault.readIfThere("templates/Meeting notes.md"), { timeout: 15_000 }).toContain("# Meeting notes\n");
  // The starters are written one after another, Meeting notes first and 1:1 notes seventh
  // (crates/vault-core/src/vault/starter.rs): under load the later ones can still be on their way.
  await expect.poll(() => vault.readIfThere("templates/1-1 notes.md"), { timeout: 15_000 }).toContain("# 1:1 notes\n");
  await openTemplatePicker(app);
  const picker = TEMPLATE_PICKER;
  for (const name of STARTERS) await app.waitFor({ role: "option", name: new RegExp(`^${name}`, "u"), within: picker }, 15_000);
  await shot(app, testInfo, "the starter templates in the picker");
  await app.type({ role: "combobox", name: "Find a template", within: picker }, "meeting notes");
  await app.waitFor({ role: "option", name: /^Meeting notes/u, within: picker }, 15_000);
  await app.press("Enter");
  await app.type({ role: "textbox", name: "Name" }, "Kick-off");
  await app.press("Enter");
  await expect.poll(() => vault.readIfThere("Kick-off.md"), { timeout: 10_000 }).toContain(`# Kick-off\n\nDate: ${localDay()} `);
  const text = await vault.read("Kick-off.md");
  expect(text).toContain(`\n## Action items\n- [ ] … @due(${localDay(7)})\n`);
  expect(text).not.toContain("{{");
  await expect.poll(() => app.hash(), { timeout: 10_000 }).toBe("#/notes/Kick-off.md");
  await shot(app, testInfo, "a note from Meeting notes");
  // Its action is a task of the vault (the template's own is not, R-3.1.75): Upcoming lists it.
  await showTasks(app);
  await app.click({ role: "link", name: "Upcoming" });
  await app.waitFor({ role: "heading", name: "Upcoming" });
  await app.waitFor({ role: "button", name: "Edit “…”" }, 15_000);
  await expect.poll(() => app.evaluate<number>("return [...document.querySelectorAll('[role=treeitem] .task__title-edit')].filter((b) => b.getAttribute('aria-label') === 'Edit “…”').length;")).toBe(1);
  await shot(app, testInfo, "the action in Upcoming");
});
