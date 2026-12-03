// SPDX-License-Identifier: AGPL-3.0-or-later
// People and agents in task lists through the real core (docs/proposals/agent-collaboration.md
// steps 1 to 5): nested subtasks (R-3.6.67), the "Assigned to" choice (R-3.6.68), blockers
// (R-3.6.69), claims (R-3.6.70), the decision handoff's Outcome (R-3.6.71) and overwrites in the
// Changes feed (R-3.6.72). The people list (docs/proposals/people-and-agents-list.md step 6): an
// agent connected is in the Assignees combobox at once and assigned by typing part of its name
// (R-3.6.124, R-3.6.122), a typed name added as a collaborator from the picker and listed in
// Settings → People (R-3.6.123), and `@agent:claude` in capture assigning the agent (R-3.7.9).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { shot } from "./app";
import { expect, test, type Launched, type LaunchOptions } from "./fixtures";

const NESTED =
  "- [ ] Plan the team offsite @assign(sam)\n  - [x] Book the venue @done(2026-11-20)\n  - [ ] Draft the agenda @assign(agent:claude)\n  - [ ] Send the invites\n";

/** The app on the Inbox, with a parent and its subtasks written into it from outside. */
async function withNested(launch: (options?: LaunchOptions) => Promise<Launched>): Promise<Launched> {
  const launched = await launch();
  const { app, vault } = launched;
  await app.click({ role: "link", name: "Inbox" });
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}${NESTED}`);
  await app.waitForText("Draft the agenda", 15_000);
  return launched;
}

test("R-3.6.67: a parent shows 2/3 when its subtasks are done, and folds and unfolds them; R-3.2.41: a ticked parent takes them with it", async ({ launch }) => {
  const { app, vault } = await withNested(launch);
  await app.waitForText("1 of 3 subtasks done");
  // Ticking a subtask counts on the parent; the parent's own line stays open.
  await app.click({ role: "checkbox", name: "Complete “Send the invites”" });
  await app.waitForText("2 of 3 subtasks done");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^ {2}- \[x\] Send the invites/m);
  expect(await vault.read("Inbox.md")).toMatch(/^- \[ \] Plan the team offsite/m);
  await app.click({ role: "button", name: "Hide subtasks of “Plan the team offsite”" });
  await expect.poll(() => app.exists({ role: "treeitem", name: /Draft the agenda/ })).toBe(false);
  await app.click({ role: "button", name: "Show subtasks of “Plan the team offsite”" });
  await app.waitFor({ role: "treeitem", name: /Draft the agenda/ });
  // A ticked subtask stays in To do, ticked, under its open parent (R-3.2.41).
  await app.waitFor({ role: "checkbox", name: "Reopen “Send the invites”" });
  await app.waitFor({ role: "checkbox", name: "Reopen “Book the venue”" });
  // Ticking the parent takes its subtasks out of To do with it; their lines stay as they are.
  await app.click({ role: "checkbox", name: "Complete “Plan the team offsite”" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Plan the team offsite/m);
  await expect.poll(() => app.exists({ role: "treeitem", name: /Draft the agenda/ })).toBe(false);
  expect(await app.exists({ role: "treeitem", name: /Send the invites/ })).toBe(false);
  expect(await vault.read("Inbox.md")).toMatch(/^ {2}- \[ \] Draft the agenda/m);
});

test("R-3.6.68: Assigned to narrows a list to an agent's tasks, and back to everyone", async ({ launch }) => {
  const { app } = await withNested(launch);
  await app.select({ role: "combobox", name: "Assigned to" }, "claude (agent)");
  await expect.poll(() => app.exists({ role: "treeitem", name: /Buy a birthday present for Mia/ })).toBe(false);
  await app.waitFor({ role: "treeitem", name: /Draft the agenda/ });
  // Its parent is not in the list: the subtask names it.
  await app.waitForText("in: Plan the team offsite");
  await app.select({ role: "combobox", name: "Assigned to" }, "Anyone");
  await app.waitFor({ role: "treeitem", name: /Buy a birthday present for Mia/ });
});

/** How many "Blocked by …" chips the page shows, and the detail panel's blocker states (neither has a role of its own). */
const BLOCKED_CHIPS = "return document.querySelectorAll('.chip--blocked').length;";
const BLOCKER_STATES = "return Array.from(document.querySelectorAll('.blocker__state'), (e) => e.textContent);";

test("R-3.6.69: Add blocker… blocks a task until its blocker is done, writing @blocked-by", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  // Neither task has an @id: adding the blocker gives it one (R-3.10.29).
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Publish the launch post\n- [ ] Approve the launch copy\n`);
  await app.waitForText("Approve the launch copy", 15_000);
  // A row's actions show on hover, focus or selection (R-3.6.47); this row is none of them yet.
  await app.hover({ role: "treeitem", name: /Publish the launch post/ });
  await app.click({ role: "button", name: "Details of “Publish the launch post”" });
  await app.click({ role: "button", name: "Add blocker…" });
  await app.type({ role: "combobox", name: "Search tasks" }, "approve launch");
  await app.click({ role: "option", name: /^Approve the launch copy/ });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Publish the launch post.*@blocked-by\(t-[0-9a-z]+\)/m);
  // The row's chip, and the panel's list with the blocker open.
  await app.waitForText("Blocked by Approve the launch copy");
  await app.waitFor({ role: "button", name: "Approve the launch copy", within: { role: "list", name: "Blocked by" } });
  await expect.poll(() => app.evaluate<string[]>(BLOCKER_STATES)).toEqual(["Open"]);
  // Completing the blocker clears the chip with no write to the blocked task (R-3.2.34).
  // An open task waits on it, so the tick asks "What was decided?" first; Skip completes it with
  // no Outcome (R-3.6.71; the Outcome itself is the R-3.6.71 journey below).
  await app.click({ role: "checkbox", name: "Complete “Approve the launch copy”" });
  await app.click({ role: "button", name: "Skip", within: { role: "dialog", name: "What was decided?" } });
  await expect.poll(() => app.exists({ role: "dialog", name: "What was decided?" })).toBe(false);
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Approve the launch copy.*\n(?! {2}Outcome:)/m);
  await expect.poll(() => app.evaluate<number>(BLOCKED_CHIPS)).toBe(0);
  await expect.poll(() => app.evaluate<string[]>(BLOCKER_STATES)).toEqual(["Done"]);
  expect(await vault.read("Inbox.md")).toMatch(/^- \[ \] Publish the launch post.*@blocked-by\(t-[0-9a-z]+\)/m);
});

/**
 * The first "Blocked by …" chip in a list narrowed to 360px: whether it stays inside its row and
 * whether its text is cut with an ellipsis rather than passing the chip's edge.
 */
const NARROW_BLOCKED_CHIP = `
  const tree = document.querySelector('[role="tree"]');
  tree.style.width = "360px";
  tree.style.maxWidth = "360px";
  const chip = document.querySelector(".chip--blocked");
  const row = chip.closest('[role="treeitem"]');
  const text = chip.querySelector(".chip__text");
  const c = chip.getBoundingClientRect();
  const r = row.getBoundingClientRect();
  const problems = [];
  if (c.left < r.left - 0.5 || c.right > r.right + 0.5) problems.push("the chip passes its row's edge: " + [c.left, c.right] + " outside " + [r.left, r.right]);
  if (r.right > tree.getBoundingClientRect().right + 0.5) problems.push("the row passes the list's edge");
  if (text.getBoundingClientRect().right > c.right + 0.5) problems.push("the chip's text passes the chip's edge");
  if (!(text.scrollWidth > text.clientWidth)) problems.push("the long title is not cut: " + text.scrollWidth + " <= " + text.clientWidth);
  return problems;
`;

test("R-3.6.69: a blocker's long title ends in an ellipsis inside a narrow row", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  const long = `Agree the venue contract ${"with every supplier and the catering team ".repeat(3)}before Friday`.slice(0, 120);
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Print the badges @blocked-by(t-longb1)\n- [ ] ${long} @id(t-longb1)\n`);
  await app.waitForText(`Blocked by ${long}`, 15_000);
  expect(await app.evaluate<string[]>(NARROW_BLOCKED_CHIP)).toEqual([]);
});

/** The hold chips the page shows ("Taken by …", "Stale"; no role of their own), by their visible text. */
const HOLD_CHIPS = "return Array.from(document.querySelectorAll('.chip--held .chip__text'), (e) => e.textContent);";

test("R-3.6.70: a task an agent claimed shows who took it, and Release claim frees it", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  // The claim as `allmend claim <id> --as agent:claude` writes it (R-3.10.30), written into
  // the note from outside: no journey runs the CLI yet.
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Write the release notes @status(In progress) @assign(agent:claude) @id(t-relnotes)\n`);
  await app.waitForText("Write the release notes", 15_000);
  await expect.poll(() => app.evaluate<string[]>(HOLD_CHIPS)).toEqual(["Taken by claude"]);
  // A row's actions show on hover, focus or selection (R-3.6.47).
  await app.hover({ role: "treeitem", name: /Write the release notes/ });
  await app.click({ role: "button", name: "More for “Write the release notes”" });
  await app.click({ role: "menuitem", name: "Release claim" });
  // Released: the claim status leaves the line, and the chip goes.
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Write the release notes(?!.*@status\(In progress\)).*@id\(t-relnotes\)/m);
  await expect.poll(() => app.evaluate<string[]>(HOLD_CHIPS)).toEqual([]);
});

test("R-3.6.71: completing the question asks for an Outcome, and the waiting task's details show it", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  // An agent's question, as the guide says to ask (R-3.3.80): its own task blocked by it, the
  // options as subtasks, one of them ticked.
  await vault.write(
    "Inbox.md",
    `${await vault.read("Inbox.md")}- [ ] Set up the CMS @assign(agent:claude) @blocked-by(t-cms0q1)\n- [ ] Which CMS should we use? @id(t-cms0q1)\n  - [ ] Contentful\n  - [x] Sanity\n`,
  );
  await app.waitForText("Which CMS should we use?", 15_000);
  await app.click({ role: "checkbox", name: "Complete “Which CMS should we use?”" });
  // Pre-filled with the ticked option; typed on, then Complete.
  await app.waitFor({ role: "combobox", name: "Outcome", within: { role: "dialog", name: "What was decided?" } });
  await app.type({ role: "combobox", name: "Outcome" }, ", the agency knows it");
  await app.click({ role: "button", name: "Complete", within: { role: "dialog", name: "What was decided?" } });
  // One change: the question done and its Outcome under it (R-3.1.71).
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Which CMS should we use\?.*@id\(t-cms0q1\)\n {2}Outcome: Sanity, the agency knows it\n {2}- \[ \] Contentful$/m);
  // The waiting task's details show the answer under its blocker (R-3.10.31).
  await app.hover({ role: "treeitem", name: /Set up the CMS/ });
  await app.click({ role: "button", name: "Details of “Set up the CMS”" });
  await app.waitForText("Outcome: Sanity, the agency knows it");
  await app.waitForText("Chosen: Sanity");
});

test("R-3.6.72: another app's write over a change of a minute ago is flagged, and Restore keeps both", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitForText("Buy a birthday present for Mia", 15_000);
  const before = await vault.read("Inbox.md");
  // The person ticks a task in the app...
  await app.click({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Buy a birthday present for Mia/m);
  // ...and another program writes the note from its copy before that, adding a line.
  await vault.write("Inbox.md", `${before}- [ ] Added by another app\n`);
  await app.waitForText("Added by another app", 15_000);
  await app.click({ role: "link", name: "Changes" });
  // `changes.overwrote.author` words authors for their mid-sentence place ("by this app").
  await app.waitForText(/^Another app’s write replaced a change by this app from /, 15_000);
  await app.click({ role: "button", name: /^Restore: Another app’s write replaced a change by this app/ });
  // Both kept: the tick is back beside the other app's line (R-3.10.32, E13).
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Buy a birthday present for Mia/m);
  expect(await vault.read("Inbox.md")).toMatch(/^- \[ \] Added by another app$/m);
  await app.waitForText("Restored");
});

/** The detail panel of the Inbox task `title`, opened from its row. */
async function detailsOf(app: Launched["app"], title: string) {
  await app.click({ role: "link", name: "Inbox" });
  await app.waitForText(title, 15_000);
  await app.hover({ role: "treeitem", name: new RegExp(title) });
  await app.click({ role: "button", name: `Details of “${title}”` });
  const panel = { role: "complementary", name: title } as const;
  await app.waitFor(panel, 15_000);
  return { role: "combobox", name: "Assigned to", within: panel } as const;
}

test("R-3.6.124, R-3.6.122: an agent (connected, on desktop) is in the Assignees combobox at once, and typing “cla” assigns it", async ({ launch }, testInfo) => {
  const desktop = testInfo.project.name === "desktop";
  // The desktop connects through the real engine, in a home folder of the journey's own; the web
  // build connects no agent (R-3.6.78), so there the agent's table is written as Connect writes it.
  const home = desktop ? mkdtempSync(join(tmpdir(), "allmend-e2e-home-")) : undefined;
  try {
    const { app, vault } = await launch(home === undefined ? {} : { home });
    if (desktop) {
      const dialog = { role: "dialog", name: "Connect an agent" } as const;
      await app.click({ role: "link", name: "Settings" });
      await app.waitFor({ role: "region", name: "Agents" });
      await app.click({ role: "button", name: "Connect an agent" });
      await app.waitFor(dialog);
      await app.click({ role: "button", name: /^Claude Code/, within: dialog });
      await app.click({ role: "button", name: /^Copy setup/, within: dialog });
      await app.waitFor({ role: "heading", name: "Name and access", within: dialog });
      await app.waitForText("Tasks assigned to @agent:claude go to this agent.");
      await app.click({ role: "button", name: "Next", within: dialog });
      // Copy setup shown: the agent is recorded with its product name (R-3.6.124, §Q7 (a)).
      await expect.poll(() => vault.read(".allmend/config.toml"), { timeout: 15_000 }).toContain('[agents.claude]\nlabel = "Claude Code"\n');
      await app.press("Escape");
    } else {
      // The browser's vault keeps its settings out of reach of a journey: the agent is one a task
      // is assigned to already, listed by its name.
      await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Draft the agenda @assign(agent:claude)\n`);
    }
    const field = await detailsOf(app, "Buy a birthday present for Mia");
    await app.type(field, "cla");
    await app.waitFor({ role: "option", name: desktop ? "Claude Code (agent)" : "claude (agent)" }, 15_000);
    await shot(app, testInfo, "assignee combobox");
    await app.press("Enter");
    await expect.poll(() => vault.read("Inbox.md"), { timeout: 15_000 }).toMatch(/^- \[ \] Buy a birthday present for Mia @assign\(agent:claude\)/m);
    await app.waitFor({ role: "button", name: "Remove @agent:claude" }, 15_000);
  } finally {
    if (home !== undefined) rmSync(home, { recursive: true, force: true });
  }
});

test("R-3.6.122, R-3.6.123: a typed name is added as a collaborator from the picker, assigned, and listed in Settings → People", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const field = await detailsOf(app, "Buy a birthday present for Mia");
  await app.type(field, "Lee Chen");
  const add = { role: "option", name: "Add “Lee Chen” as a collaborator (@lee-chen)" } as const;
  await app.waitFor(add, 15_000);
  await shot(app, testInfo, "add as collaborator");
  await app.click(add);
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 15_000 }).toMatch(/^- \[ \] Buy a birthday present for Mia @assign\(lee-chen\)/m);
  // The vault file, one entry per line, written by the core (R-3.1.82).
  expect(await vault.read(".allmend/members.json")).toBe('{\n  "version": 1,\n  "members": [\n    {"handle": "lee-chen", "name": "Lee Chen", "kind": "person"}\n  ]\n}\n');
  await app.click({ role: "link", name: "Settings" });
  const people = { role: "region", name: "People" } as const;
  await app.waitFor(people, 15_000);
  await app.waitForText("Collaborators are names to assign tasks to. They don’t get access to this vault.");
  await app.waitFor({ role: "button", name: "Edit the name of Lee Chen" }, 15_000);
  await app.waitForText(/^@lee-chen · 1 open task$/);
  await app.evaluate("document.querySelector('.people__vault')?.scrollIntoView({ block: 'center' }); return true;");
  await shot(app, testInfo, "settings people");
});

test("R-3.7.9: @agent:claude in quick capture assigns the agent and leaves the title", async ({ launch }) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "button", name: "Add task" });
  await app.type({ role: "combobox", name: "New task" }, "Draft shortlist @agent:claude @sam");
  // The preview reads it as an assignee (the chip), as the saved line does.
  await app.waitFor({ role: "button", name: "Keep “@agent:claude” as text (Assignee)" }, 15_000);
  await app.press("Enter");
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 15_000 }).toMatch(/^- \[ \] Draft shortlist @assign\(agent:claude\) @assign\(sam\)/m);
});
