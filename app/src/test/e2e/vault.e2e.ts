// SPDX-License-Identifier: AGPL-3.0-or-later
// Journeys through the real core: they read and write the fixture vault's files.
import { MOD, openNoteAtEnd, showNotes, showTasks, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

test("R-3.6.4, R-3.6.15: capture a recurring task, see it in Today, complete it, undo", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.press("q");
  await app.type({ role: "combobox", name: "Task" }, "Weekly review today every friday");
  await app.waitFor({ role: "group", name: "Recognized in your text" });
  await app.press("Enter");
  await app.waitForText("Added to Inbox.");
  expect(await vault.read("Inbox.md")).toMatch(/^- \[ \] Weekly review .*@every\(friday\)/m);
  await app.click({ role: "link", name: "Today" });
  await app.click({ role: "checkbox", name: "Complete “Weekly review”" });
  await app.waitForText(/Task completed\. Next: /);
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Weekly review/m);
  await app.click({ role: "button", name: "Undo" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Weekly review/m);
});

test("R-3.6.18: clicking a highlighted date in quick capture keeps it as text", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.press("q");
  await app.type({ role: "combobox", name: "Task" }, "Call about email from 21st of November");
  await app.waitFor({ role: "button", name: "Keep “from 21st of November” as text (Starts)" });
  // The highlight is drawn behind the field: click the middle of it, as a user does.
  const at = await app.evaluate<{ x: number; y: number }>(
    "var r = document.querySelector('.capture__mark').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 };",
  );
  await app.clickAt(at.x, at.y);
  await expect.poll(() => app.exists({ role: "button", name: "Keep “from 21st of November” as text (Starts)" })).toBe(false);
  await app.press("Enter");
  await app.waitForText("Added to Inbox.");
  const line = (await vault.read("Inbox.md")).split("\n").find((l) => l.includes("Call about email"));
  expect(line).toMatch(/^- \[ \] Call about email from 21st of November/);
  expect(line).not.toMatch(/@due|@start/);
});

test("R-3.6.19, R-3.6.20: open a note, type a task with a token, see it as a chip and in the file", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  // Priority by level (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
  await app.type({ role: "textbox", name: "Text of Landing page" }, "\n- [ ] Ship the hero image @p(medium)");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("- [ ] Ship the hero image @p(medium)");
  // Move the cursor off the line: the token shows as a chip.
  await app.press(`${MOD}+Home`);
  await app.waitForText("Priority: Medium");
});

test("R-3.6.14: triage a task from the Inbox into a project with p", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  // A click on the title edits it; the row's Details action opens the panel (R-3.6.14, R-3.6.47).
  await app.click({ role: "button", name: "Details of “Buy a birthday present for Mia”" });
  await app.click({ role: "button", name: "Close details" });
  await app.press("p");
  await app.click({ role: "button", name: "Website relaunch" });
  await expect.poll(async () => (await vault.read("Inbox.md")) + (await vault.read("projects/Website relaunch/index.md"))).toMatch(/Buy a birthday present for Mia.*@project\(website\)|## Tasks[\s\S]*Buy a birthday present for Mia/);
});

test("R-3.6.23: an edit shows in Changes, and Undo takes it back", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Projects" });
  await app.click({ role: "link", name: "Website relaunch" });
  await app.click({ role: "checkbox", name: "Complete “Pick a CMS #web”" });
  await expect.poll(() => vault.read("projects/Website relaunch/index.md")).toMatch(/^- \[x\] Pick a CMS/m);
  await app.click({ role: "link", name: /^Changes/ });
  await app.waitForText("Edited projects/Website relaunch/index.md");
  await app.click({ role: "button", name: "Undo: Edited projects/Website relaunch/index.md" });
  await expect.poll(() => vault.read("projects/Website relaunch/index.md")).toMatch(/^- \[ \] Pick a CMS/m);
});

// On both targets: the desktop core and the web build's (vault-wasm) list the fixture's callout
// (`Session::conflicts`) and resolve it (`Op::ResolveConflict`).
test("R-3.6.24: a conflict callout shows as a card, and Keep both resolves it", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "1 conflict" });
  await app.waitFor({ role: "article", name: "Conflict in Meeting notes" });
  await app.click({ role: "button", name: "Keep both" });
  await expect.poll(() => vault.read("Meeting notes.md")).not.toContain("[!conflict]");
  await expect.poll(() => app.exists({ role: "link", name: "1 conflict" })).toBe(false);
});

test("R-3.6.20: an outside edit (an agent writing the file) shows up without a reload", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Added by an agent\n`);
  await app.waitForText("Added by an agent", 15_000);
});

/** The task-list group headings on the page, in order (R-3.6.30). */
const groupHeadings = (app: { evaluate<T>(script: string): Promise<T> }) =>
  app.evaluate<string[]>("return [...document.querySelectorAll('.task-group__title')].map((e) => e.textContent);");

test("R-3.6.30: Upcoming starts with the overdue tasks under Overdue; By project heads tasks by project", async ({ launch }) => {
  // docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md
  const { app } = await launch();
  await app.click({ role: "link", name: "Upcoming" });
  await app.waitFor({ role: "heading", name: "Upcoming" });
  // The 2020 task is overdue whatever the date the journey runs on.
  await expect.poll(async () => (await groupHeadings(app))[0]).toBe("Overdue");
  expect(await app.evaluate<boolean>("return document.querySelector('.task-group')?.classList.contains('task-group--overdue') === true;")).toBe(true);
  expect(await app.evaluate<string>("return document.querySelector('[role=treeitem]')?.textContent ?? '';")).toContain("Renew the domain");
  await app.click({ role: "link", name: "Views" });
  await app.click({ role: "link", name: "By project" });
  await app.waitFor({ role: "heading", name: "By project" });
  await expect.poll(() => groupHeadings(app)).toEqual(["Website relaunch", "No project"]);
});

test("R-3.6.41, R-3.6.42: make a folder and a note in the tree, move the note, rename the folder; links follow", async ({ launch }) => {
  const { app, vault } = await launch();
  await showNotes(app);
  await app.click({ role: "button", name: "New note or folder" });
  await app.click({ role: "menuitem", name: "New folder" });
  await app.type({ role: "textbox", name: "Name" }, "Work");
  await app.press("Enter");
  // A new folder is a real, empty folder now, with no `index.md` (R-3.10.15; it used to write
  // `Work/index.md`): the tree shows it, open.
  await app.waitFor({ role: "treeitem", name: "Work" });
  expect(await vault.readIfThere("Work/index.md")).toBeNull();
  // Shift+F10 opens the focused row's menu.
  await app.click({ role: "treeitem", name: "Work" });
  await app.press("Shift+F10");
  await app.click({ role: "menuitem", name: "New note" });
  await app.type({ role: "textbox", name: "Name" }, "Plan");
  await app.press("Enter");
  await expect.poll(() => vault.readIfThere("Work/Plan.md")).toContain("Plan");
  await expect.poll(() => app.hash()).toBe("#/notes/Work/Plan.md");
  // An agent links to it by path.
  await vault.write("Plans.md", "# Plans\n\nSee [[Work/Plan]].\n");
  // Only a file the app has taken in gets its links rewritten: the web client takes in outside
  // changes every few seconds (R-3.12.2), so wait until the tree shows it.
  await app.waitFor({ role: "treeitem", name: "Plans" });
  await app.click({ role: "treeitem", name: "Plan" });
  await app.press("Shift+F10");
  await app.click({ role: "menuitem", name: "Move to…" });
  await app.click({ role: "button", name: "Top level" });
  await expect.poll(() => vault.readIfThere("Plan.md")).toContain("Plan");
  await expect.poll(() => vault.read("Plans.md")).not.toContain("Work/Plan");
  await app.click({ role: "button", name: "Undo" });
  await expect.poll(() => vault.readIfThere("Work/Plan.md")).toContain("Plan");
  await expect.poll(() => vault.read("Plans.md")).toContain("[[Work/Plan]]");
  await app.click({ role: "treeitem", name: "Work" });
  await app.press("F2");
  await app.press(`${MOD}+a`);
  await app.type({ role: "textbox", name: "Name" }, "Job");
  await app.press("Enter");
  await expect.poll(() => vault.readIfThere("Job/Plan.md")).toContain("Plan");
  await expect.poll(() => vault.read("Plans.md")).toMatch(/\[\[Job\/Plan(\.md)?\]\]/);
});

test("R-3.6.43: a new project from the sidebar opens its page; its Notes tab is its folder", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "button", name: "New project" });
  await app.type({ role: "textbox", name: "Name" }, "Kitchen");
  await app.press("Enter");
  await app.waitFor({ role: "heading", name: "Kitchen" });
  // At the vault's root, the dialog asking only for a name, marked (R-3.6.43; in projects/ before
  // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
  await expect.poll(() => vault.readIfThere("Kitchen/index.md")).toMatch(/^---\ntype: project\n---\n# Kitchen/);
  // The tab shares its name with the sidebar's Notes: go by its address.
  await app.evaluate("location.hash = '#/projects/kitchen?tab=notes'; return true;");
  await app.waitFor({ role: "tree", name: "Kitchen" });
  // The tree shows file names (R-3.6.41): the project's note is its index.md.
  await app.waitFor({ role: "treeitem", name: "index" });
});

test("R-3.10.22: Mark as project in a folder's menu makes it a project with its index.md; Unmark makes it plain again", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.write("Garden/Beds.md", "# Beds\n\n- [ ] Dig the beds\n");
  await showNotes(app);
  // The web client takes in outside changes every few seconds (R-3.12.2).
  await app.waitFor({ role: "treeitem", name: "Garden" });
  await app.click({ role: "treeitem", name: "Garden" });
  await app.press("Shift+F10");
  await app.click({ role: "menuitem", name: "Mark as project" });
  await expect.poll(() => vault.readIfThere("Garden/index.md")).toBe("---\ntype: project\n---\n# Garden\n");
  await app.click({ role: "button", name: "Open project “Garden”" });
  await app.waitFor({ role: "button", name: "Details of “Dig the beds”" });
  await showNotes(app);
  await app.click({ role: "treeitem", name: "Garden" });
  await app.press("Shift+F10");
  await app.click({ role: "menuitem", name: "Unmark as project" });
  await expect.poll(() => vault.readIfThere("Garden/index.md")).toBe("# Garden\n");
});

/** Opens Today's "Add task" row (R-3.6.44) and types into it. */
async function typeInTodaysAddRow(app: AppDriver, text: string): Promise<void> {
  await app.click({ role: "link", name: "Today" });
  await app.click({ role: "button", name: "Add task" });
  await app.type({ role: "combobox", name: "New task" }, text);
}

test("R-3.6.44, R-3.7.15: add a task to Today with a new #project; it shows in Today and on the project page, not in the Inbox", async ({ launch }) => {
  // "Website" would match the fixture's Website relaunch project by its key: a new name instead.
  const { app, vault } = await launch();
  await typeInTodaysAddRow(app, "Buy domain #Garage today");
  await app.waitFor({ role: "button", name: "Keep “#Garage” as text (New project)" });
  await app.waitForText("New project: Garage");
  await app.press("Enter");
  // R-3.7.15: the save asks "Create project “Garage”?" (name and folder,
  // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md);
  // Enter makes it at the vault's top level.
  await app.waitFor({ role: "dialog", name: "Create project “Garage”?" });
  await app.press("Enter");
  await app.waitForText("Project “Garage” created.");
  await expect.poll(() => vault.readIfThere("Garage/index.md")).toMatch(/^- \[ \] Buy domain .*@due\(/m);
  await app.waitFor({ role: "button", name: "Details of “Buy domain”" });
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "heading", name: "Inbox" });
  expect(await app.exists({ role: "button", name: "Details of “Buy domain”" })).toBe(false);
  await app.click({ role: "link", name: "Projects" });
  await app.click({ role: "link", name: "Garage" });
  await app.waitFor({ role: "button", name: "Details of “Buy domain”" });
});

test("R-3.6.17: edit a task's due date and priority in the detail panel; the file follows", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  // A row shows its actions on hover (R-3.6.47).
  await app.hover({ role: "checkbox", name: "Complete “Renew passport”" });
  await app.click({ role: "button", name: "Details of “Renew passport”" });
  await app.waitFor({ role: "complementary", name: "Renew passport" });
  // The app's own date field (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md): typed as a user does, ISO
  // whatever the language's order, saved when the field is left.
  await app.click({ role: "textbox", name: "Due date" });
  await app.press(`${MOD}+a`);
  await app.type({ role: "textbox", name: "Due date" }, "2027-02-01");
  await app.press("Tab");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Renew passport .*@due\(2027-02-01\)/m);
  // The levels by name (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
  await app.click({ role: "button", name: "Priority of “Renew passport”" });
  await app.click({ role: "menuitemradio", name: "Medium" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Renew passport .*@p\(medium\)/m);
});

test("R-3.6.13, R-3.6.15: a recurring task shows its rule; completing it names the next date, and the next instance is in Upcoming with its chip", async ({ launch }) => {
  const { app, vault } = await launch();
  await typeInTodaysAddRow(app, "Water plants every friday");
  await app.press("Enter");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Water plants .*@every\(friday\)/m);
  await app.waitForText("every Friday");
  await app.click({ role: "checkbox", name: "Complete “Water plants”" });
  await app.waitForText(/Task completed\. Next: /);
  await app.click({ role: "link", name: "Upcoming" });
  await app.waitFor({ role: "heading", name: "Upcoming" });
  await app.waitFor({ role: "checkbox", name: "Complete “Water plants”" });
  await app.waitForText("every Friday");
});

/** The status toggle's picked choice: native radio inputs (R-3.6.45), so `:checked`, not aria-checked.
 * In the main area: the Projects page's filter (R-3.6.60) is a radio group too. */
const CHECKED_STATUS = "return document.querySelector('main input[type=radio]:checked')?.closest('label')?.textContent ?? '';";
/** The task list's status toggle (R-3.6.45), not the Projects page's filter, which has a Done too (R-3.6.60). */
const LIST_STATUS = { role: "radiogroup", name: "Show" } as const;

test("R-3.6.45: Done lists what was completed, and the choice is kept per list", async ({ launch }) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" });
  await app.waitForText("Task completed.");
  await expect.poll(() => app.exists({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" })).toBe(false);
  await app.click({ role: "radio", name: "Done", within: LIST_STATUS });
  await app.waitFor({ role: "checkbox", name: "Reopen “Buy a birthday present for Mia”" });
  await app.click({ role: "link", name: "Today" });
  await app.waitFor({ role: "heading", name: "Today" });
  await expect.poll(() => app.evaluate<string>(CHECKED_STATUS)).toBe("To do");
  await app.click({ role: "link", name: "Inbox" });
  await expect.poll(() => app.evaluate<string>(CHECKED_STATUS)).toBe("Done");
});

test("R-3.6.13, R-3.6.14: a link in a task's title opens its note, the rest of the title edits, Mod+Enter opens the link", async ({ launch }) => {
  // docs/decisions/2026-11-28-links-in-a-task-title-open-on-a-click-the-rest-of-the-title-.md
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Read [[Landing page]] again\n`);
  await app.waitFor({ role: "link", name: "Note: Landing page" }, 15_000);
  const title = "document.querySelector('a.mark-link--open').closest('.task__title')";
  // A click on the text before the link, and on the space after the text, edits the title.
  for (const at of [
    `var r = ${title}.querySelector('.task__title-text').getBoundingClientRect(); return { x: r.left + 3, y: r.top + r.height / 2 };`,
    `var r = ${title}.getBoundingClientRect(); return { x: r.right - 4, y: r.top + r.height / 2 };`,
  ]) {
    const point = await app.evaluate<{ x: number; y: number }>(at);
    await app.clickAt(point.x, point.y);
    await app.waitFor({ role: "combobox", name: "Task title" });
    await app.press("Escape");
    await expect.poll(() => app.exists({ role: "combobox", name: "Task title" })).toBe(false);
  }
  // A click on the link opens the note instead.
  await app.click({ role: "link", name: "Note: Landing page" });
  await app.waitFor({ role: "textbox", name: "Text of Landing page" });
  expect(await app.exists({ role: "combobox", name: "Task title" })).toBe(false);
  // Back in the Inbox (the open note put the sidebar on its Notes tab), Mod+Enter on the selected
  // task opens its first link.
  await showTasks(app);
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "link", name: "Note: Landing page" });
  // Select the task by a click on its title text (edit, then Escape), not by counting rows.
  await selectAt(app, title);
  await app.press(`${MOD}+Enter`);
  await app.waitFor({ role: "textbox", name: "Text of Landing page" });
  expect(await vault.read("Inbox.md")).toContain("- [ ] Read [[Landing page]] again\n");
});

/** Selects a task row by a click on its title text (it edits the title; Escape leaves it), then
 * focuses the list, so the list's keys act on that row (.agents/WORKING.md: never count `j` presses). */
async function selectRow(app: AppDriver, title: string): Promise<void> {
  await selectAt(app, `[...document.querySelectorAll('.task')].find((r) => r.querySelector('.task__title-text')?.textContent.includes(${JSON.stringify(title)}))`);
}

/** Selects the task whose row (or title) the script expression `element` finds, as [`selectRow`]. */
async function selectAt(app: AppDriver, element: string): Promise<void> {
  const at = await app.evaluate<{ x: number; y: number }>(
    `var r = (${element}).querySelector('.task__title-text').getBoundingClientRect(); return { x: r.left + 3, y: r.top + r.height / 2 };`,
  );
  await app.clickAt(at.x, at.y);
  await app.waitFor({ role: "combobox", name: "Task title" });
  await app.press("Escape");
  await expect.poll(() => app.exists({ role: "combobox", name: "Task title" })).toBe(false);
  await app.evaluate<null>("document.querySelector('.task-list').focus(); return null;");
}

test("R-3.6.57: s opens the status menu; Blocked shows as a chip and is written to the file", async ({ launch }) => {
  // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "checkbox", name: "Complete “Renew passport”" });
  await selectRow(app, "Renew passport");
  await app.press("s");
  await app.waitFor({ role: "menu", name: "Status of “Renew passport”" });
  await app.click({ role: "menuitemradio", name: "Blocked" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Renew passport .*@status\(Blocked\)/m);
  await expect.poll(() => app.evaluate<string>("return document.querySelector('.chip--status')?.textContent ?? '';")).toContain("Blocked");
  // Ticking stays one click and clears the status (R-3.1.46).
  await app.click({ role: "checkbox", name: "Complete “Renew passport”" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Renew passport /m);
  expect(await vault.read("Inbox.md")).not.toContain("@status(");
});

test("R-3.6.59: 1 sets High priority and 1 again clears it; the file follows", async ({ launch }) => {
  // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" });
  await selectRow(app, "Buy a birthday present for Mia");
  await app.press("1");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Buy a birthday present for Mia .*@p\(high\)/m);
  await expect.poll(() => app.evaluate<boolean>("return document.querySelector('.task__check--high') !== null;")).toBe(true);
  await app.evaluate<null>("document.querySelector('.task-list').focus(); return null;");
  await app.press("1");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Buy a birthday present for Mia\s*(@id\([^)]*\))?\s*$/m);
  expect(await vault.read("Inbox.md")).not.toContain("@p(");
});

test("R-3.6.60, R-3.6.61: archive a project, keeping its tasks open; it leaves the list, the Projects page's filter brings it back, and its status menu makes it active again", async ({ launch }) => {
  // docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md;
  // the sidebar has no filter, the Projects page has one and a status menu on each row
  // (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md).
  const { app, vault } = await launch();
  await showTasks(app);
  await app.waitFor({ role: "link", name: "Website relaunch" });
  await app.hover({ role: "link", name: "Website relaunch" });
  await app.click({ role: "button", name: "Actions for project “Website relaunch”" });
  await app.click({ role: "menuitem", name: "Archive project" });
  await app.waitFor({ role: "dialog", name: "Archive “Website relaunch”?" });
  await app.waitForText("2 open tasks will be hidden.");
  await app.click({ role: "button", name: "Keep them open" });
  await expect.poll(() => vault.read("projects/Website relaunch/index.md")).toMatch(/^status: archived$/m);
  // The tasks stay open, as they were.
  expect(await vault.read("projects/Website relaunch/index.md")).toMatch(/^- \[ \] Pick a CMS/m);
  await app.waitForText("“Website relaunch” archived.");
  await expect.poll(() => app.exists({ role: "link", name: "Website relaunch" })).toBe(false);
  // The Projects page's filter brings it back, its status menu naming it Archived.
  await app.click({ role: "link", name: "Projects" });
  await app.waitFor({ role: "heading", name: "Projects" });
  await app.click({ role: "radio", name: "Archived", within: { role: "radiogroup", name: "Show projects" } });
  await app.click({ role: "button", name: "Status of “Website relaunch”: Archived" });
  await app.click({ role: "menuitemradio", name: "Active" });
  await expect.poll(() => vault.read("projects/Website relaunch/index.md")).not.toMatch(/^status: archived$/m);
  await app.waitForText("“Website relaunch” unarchived.");
  // Back in the sidebar's list.
  await app.waitFor({ role: "link", name: "Website relaunch" });
});
