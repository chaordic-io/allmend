// SPDX-License-Identifier: AGPL-3.0-or-later
// What agents did, through the real core (docs/proposals/agents-in-the-app.md §3.5, steps 6 and 8;
// context-packs.md §3.5, L1): an agent completes a task with the real `allmend done --as`, and the
// Changes feed words it task by task (R-3.6.89), the Agents page counts it today and this week, in
// bars and in its timeline (R-3.6.91 to R-3.6.93); a read through Allmend shows on the timeline,
// and Settings turns the read log off and forgets it (R-3.6.90); the Recommended setup page opens
// from Settings and by its address (R-3.6.95).
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { cliBinary, expect, inboxTaskForAgent, test } from "./fixtures";

/** Today's UTC day, as the read log names its files (R-3.3.97). */
const utcDay = () => new Date().toISOString().slice(0, 10);

/** Opens the first card's timeline (a `<details>` whose summary the locator has no role for). */
const openTimeline = "document.querySelector('details.agent-timeline > summary')?.click(); return true;";

test("R-3.6.89, R-3.6.91 to R-3.6.93: an agent's completion through the CLI is counted, drawn and in its timeline", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the CLI writes the vault's folder");
  const { app, vault } = await launch();
  const root = await inboxTaskForAgent(app, vault, "- [ ] Ship the release notes @assign(agent:scout) @id(t-ship)", "Ship the release notes");
  // The agent claims and completes it as an agent does without MCP (R-3.3.92); an agent
  // completes only a task it has claimed (R-3.3.79,
  // docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md).
  execFileSync(cliBinary, ["claim", "t-ship", "--as", "agent:scout", "--vault", root], { encoding: "utf8" });
  execFileSync(cliBinary, ["done", "t-ship", "--as", "agent:scout", "--vault", root], { encoding: "utf8" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Ship the release notes/m);

  // The feed words what the change did to the task (R-3.6.89).
  await app.click({ role: "link", name: "Changes" });
  await app.waitForText("Completed “Ship the release notes”", 15_000);

  // The Agents page: today's band, the card's today, the bars' summary (R-3.6.91, R-3.6.93).
  await app.click({ role: "link", name: /^Agents/ });
  const card = { role: "article", name: "scout (agent)" } as const;
  await app.waitFor(card, 15_000);
  await app.waitFor({ role: "region", name: "Today" }, 15_000);
  await app.waitForText("Today scout (agent) completed 1 task and edited 1 note.", 15_000);
  await app.waitForText(/^Today: completed 1 task and edited 1 note\.$/, 15_000);
  await app.waitForText(/^Last 7 days: completed 1 task and edited 1 note\.$/, 15_000);
  // The timeline lists the change as the feed does (R-3.6.92).
  await app.evaluate<boolean>(openTimeline);
  await app.waitFor({ role: "button", name: /^Undo/, within: card }, 15_000);
  await app.waitForText("Completed “Ship the release notes”", 15_000);
});

test("R-3.6.92, R-3.6.90: a read through Allmend is on the timeline; Settings turns the log off and forgets it", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the read log is in the vault's folder on this device");
  const { app, vault } = await launch();
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Plan the offsite @assign(agent:scout) @id(t-offs)\n`);
  await vault.write("Venues.md", "# Venues\n\nThe old mill.\n");
  // One read as `allmend mcp` writes it (R-3.3.97): a note read while the agent held the task.
  const reads = join(root, ".allmend", "local", "reads");
  mkdirSync(reads, { recursive: true });
  const day = join(reads, `${utcDay()}.jsonl`);
  writeFileSync(day, `${JSON.stringify({ time: new Date().toISOString(), actor: "agent:scout", kind: "note", path: "Venues.md", task: "t-offs" })}\n`);

  await app.click({ role: "link", name: /^Agents/ });
  await app.waitFor({ role: "article", name: "scout (agent)" }, 15_000);
  await app.evaluate<boolean>(openTimeline);
  await app.waitForText("Read 1 note for “Plan the offsite”", 15_000);

  // Settings → Agents: the switch is on; off writes the device's off file (R-3.6.90).
  await app.evaluate<null>('location.hash = "#/settings"; return null;');
  const box = { role: "checkbox", name: "Keep a log of what agents read through Allmend on this device" } as const;
  await app.waitFor(box, 15_000);
  await app.click(box);
  await expect.poll(() => existsSync(join(reads, "off"))).toBe(true);
  await app.click(box);
  await expect.poll(() => existsSync(join(reads, "off"))).toBe(false);
  // Forget asks once, then says how many reads it forgot.
  await app.click({ role: "button", name: "Forget what agents read" });
  const dialog = { role: "dialog", name: "Forget what agents read?" } as const;
  await app.waitFor(dialog, 15_000);
  await app.click({ role: "button", name: "Forget", within: dialog });
  await app.waitForText("Forgot 1 read.", 15_000);
  expect(existsSync(day)).toBe(false);

  // "Why a sandbox?" opens the Recommended setup page (R-3.6.95).
  await app.click({ role: "link", name: "Why a sandbox?" });
  await app.waitFor({ role: "heading", name: "Recommended setup for agents" }, 15_000);
});

test("R-3.6.95, R-3.6.89: the Recommended setup page by its address, and the app's own completion worded in the feed", async ({ launch }) => {
  const { app } = await launch();
  await app.evaluate<null>('location.hash = "#/help/agents"; return null;');
  await app.waitFor({ role: "heading", name: "Recommended setup for agents" }, 15_000);
  await app.waitFor({ role: "heading", name: "What it protects, and what it doesn’t" });
  // The app's own write is a person's: the feed words it task by task too.
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" });
  await app.click({ role: "link", name: "Changes" });
  await app.waitForText("Completed “Buy a birthday present for Mia”", 15_000);
});
