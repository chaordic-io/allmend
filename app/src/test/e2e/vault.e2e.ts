// Journeys through the real core: they read and write the fixture vault's files.
import { MOD, openNoteAtEnd, showNotes, type AppDriver } from "./app";
import { expect, needsCoreApi, test } from "./fixtures";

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

test("R-3.6.19, R-3.6.20: open a note, type a task with a token, see it as a chip and in the file", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.type({ role: "textbox", name: "Text of Landing page" }, "\n- [ ] Ship the hero image @p(2)");
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("- [ ] Ship the hero image @p(2)");
  // Move the cursor off the line: the token shows as a chip.
  await app.press(`${MOD}+Home`);
  await app.waitForText("Priority 2");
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

test("R-3.6.24: a conflict callout shows as a card, and Keep both resolves it", async ({ launch }) => {
  needsCoreApi("listing conflict callouts and resolving them (Session::conflicts, Op::ResolveConflict)");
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
  expect(await app.evaluate<string>("return document.querySelector('[role=option]')?.textContent ?? '';")).toContain("Renew the domain");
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
  await expect.poll(() => vault.readIfThere("projects/Kitchen/index.md")).toMatch(/^# Kitchen/m);
  // The tab shares its name with the sidebar's Notes: go by its address.
  await app.evaluate("location.hash = '#/projects/kitchen?tab=notes'; return true;");
  await app.waitFor({ role: "tree", name: "Kitchen" });
  await app.waitFor({ role: "treeitem", name: "Kitchen" });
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
  await app.waitForText("Project “Garage” created.");
  await expect.poll(() => vault.readIfThere("projects/Garage/index.md")).toMatch(/^- \[ \] Buy domain .*@due\(/m);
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
  await app.click({ role: "button", name: "Priority of “Renew passport”" });
  await app.click({ role: "menuitemradio", name: "Priority 2" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Renew passport .*@p\(2\)/m);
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

/** The status toggle's picked choice: native radio inputs (R-3.6.45), so `:checked`, not aria-checked. */
const CHECKED_STATUS = "return document.querySelector('input[type=radio]:checked')?.closest('label')?.textContent ?? '';";

test("R-3.6.45: Done lists what was completed, and the choice is kept per list", async ({ launch }) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" });
  await app.waitForText("Task completed.");
  await expect.poll(() => app.exists({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" })).toBe(false);
  await app.click({ role: "radio", name: "Done" });
  await app.waitFor({ role: "checkbox", name: "Reopen “Buy a birthday present for Mia”" });
  await app.click({ role: "link", name: "Today" });
  await app.waitFor({ role: "heading", name: "Today" });
  await expect.poll(() => app.evaluate<string>(CHECKED_STATUS)).toBe("To do");
  await app.click({ role: "link", name: "Inbox" });
  await expect.poll(() => app.evaluate<string>(CHECKED_STATUS)).toBe("Done");
});
