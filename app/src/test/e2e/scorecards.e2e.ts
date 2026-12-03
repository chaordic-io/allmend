// SPDX-License-Identifier: AGPL-3.0-or-later
// Agent scorecards through the real core (docs/proposals/agent-scorecards.md §5): an agent claims
// and finishes two tasks with the real CLI, a person undoes one completion in the Changes feed,
// and the agent's card says so in its track record (R-3.6.132); the Insights page's People and
// agents tab lists the agent in its comparison (R-3.6.133). The agent states its model, once with
// `--model` and once with `ALLMEND_MODEL` (R-3.3.113): the card names both models and Insights
// compares them row by row (R-3.6.134).
import { execFileSync } from "node:child_process";
import { shot } from "./app";
import { cliBinary, expect, test } from "./fixtures";

/** Opens the details summary under `selector` (a summary has no role a journey can name). */
const openDetails = (selector: string) => `document.querySelector(${JSON.stringify(`${selector} summary`)}).click(); return true;`;

test("R-3.6.132, R-3.6.133: an agent finishes two tasks, a person undoes one, and its track record says so", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the CLI writes the vault's folder");
  const { app, vault } = await launch();
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await app.click({ role: "link", name: "Inbox" });
  await vault.write(
    "Inbox.md",
    `${await vault.read("Inbox.md")}- [ ] Draft the changelog @assign(agent:scout) @id(t-chlg)\n- [ ] Tidy the README @assign(agent:scout) @id(t-rdme)\n`,
  );
  await app.waitForText("Tidy the README", 15_000);
  // The agent takes and finishes both, as an agent does without MCP (R-3.3.92), the first as
  // Opus (`--model`), the second as Sonnet (`ALLMEND_MODEL`).
  const cli = (env: NodeJS.ProcessEnv, ...args: string[]) => execFileSync(cliBinary, [...args, "--as", "agent:scout", "--vault", root], { encoding: "utf8", env: { ...process.env, ...env } });
  cli({ ALLMEND_MODEL: "" }, "claim", "t-chlg", "--model", "claude-opus-4-5");
  cli({ ALLMEND_MODEL: "" }, "done", "t-chlg", "--model", "claude-opus-4-5");
  cli({ ALLMEND_MODEL: "claude-sonnet-4-5" }, "claim", "t-rdme");
  cli({ ALLMEND_MODEL: "claude-sonnet-4-5" }, "done", "t-rdme");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Tidy the README/m);

  // A person undoes the newest completion in the Changes feed.
  await app.click({ role: "link", name: "Changes" });
  await app.waitForText("Completed “Tidy the README”", 15_000);
  // The newest entry's own Undo ("Undo: <what it did>"), not the group's "Undo all changes by
  // scout since …" above it.
  await app.click({ role: "button", name: /^Undo: / });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Tidy the README/m);

  // The card's track record: two taken and finished, too few to say, one change undone and one
  // task reopened by someone else (counts so far; the rates wait for their days).
  await app.click({ role: "link", name: /^Agents/ });
  const card = { role: "article", name: "scout (agent)" } as const;
  await app.waitFor(card, 15_000);
  await app.waitFor({ role: "region", name: "Track record (last 30 days)", within: card }, 15_000);
  await app.waitForText("Took 2 tasks and finished 2 (too few to say).", 15_000);
  // R-3.2.43: the line the undo changed back is the undo, not rework as well (product owner,
  // 2026-12-02; this journey's old "and 1 line reworked" was the rule it replaced).
  await app.waitForText("Afterwards, by someone else: 1 change undone and 1 task reopened.", 15_000);
  // R-3.6.134: the models, as the agent stated them.
  await app.waitForText("Models, as stated by the agent: claude-opus-4-5 and claude-sonnet-4-5.", 15_000);
  await app.waitForText("Cost: not reported.", 15_000);
  await shot(app, testInfo, "track record");

  // Insights → People and agents: the comparison lists the agent, with its breakdown.
  await app.click({ role: "link", name: "More in Insights" });
  const comparison = { role: "region", name: "Agents’ track record" } as const;
  await app.waitFor(comparison, 15_000);
  // The row's header is the agent's name (a table cell has no role the locator names).
  await app.waitForText("Breakdown: scout (agent)", 15_000);
  await app.waitFor({ role: "checkbox", name: "Compare on the same work" });
  await app.evaluate<boolean>(openDetails(".scorecard__breakdown"));
  await app.waitFor({ role: "img", name: /^Tasks finished per week: 2 in total/ }, 15_000);
  await shot(app, testInfo, "agents comparison");
  // Per agent and model (R-3.6.134): a row for each model, each with its own task.
  await app.select({ role: "combobox", name: "Compare", within: comparison }, "Agents and models");
  await app.waitForText("Breakdown: scout (agent), claude-opus-4-5", 15_000);
  await app.waitForText("Breakdown: scout (agent), claude-sonnet-4-5", 15_000);
  await app.waitForText("Model, as stated by the agent: claude-sonnet-4-5.", 15_000);
  await shot(app, testInfo, "agents comparison by model");
});
