// Agent scorecards through the real core (docs/proposals/agent-scorecards.md §5): an agent claims
// and finishes two tasks with the real CLI, a person undoes one completion in the Changes feed,
// and the agent's card says so in its track record (R-3.6.132); the Insights page's People and
// agents tab lists the agent in its comparison (R-3.6.133).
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
  // The agent takes and finishes both, as an agent does without MCP (R-3.3.92).
  const cli = (...args: string[]) => execFileSync(cliBinary, [...args, "--as", "agent:scout", "--vault", root], { encoding: "utf8" });
  for (const id of ["t-chlg", "t-rdme"]) {
    cli("claim", id);
    cli("done", id);
  }
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Tidy the README/m);

  // A person undoes the newest completion in the Changes feed.
  await app.click({ role: "link", name: "Changes" });
  await app.waitForText("Completed “Tidy the README”", 15_000);
  // The newest entry's own Undo ("Undo: <what it did>"), not the group's "Undo all changes by
  // scout since …" above it.
  await app.click({ role: "button", name: /^Undo: / });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Tidy the README/m);

  // The card's track record: two taken and finished, too few to say, one change undone and one
  // task reopened by someone else, and its line reworked (counts so far; the rates wait for their days).
  await app.click({ role: "link", name: /^Agents/ });
  const card = { role: "article", name: "scout (agent)" } as const;
  await app.waitFor(card, 15_000);
  await app.waitFor({ role: "region", name: "Track record (last 30 days)", within: card }, 15_000);
  await app.waitForText("Took 2 tasks and finished 2 (too few to say).", 15_000);
  // R-3.2.43: the undo also changed a line the agent added, so that line counts as reworked too.
  await app.waitForText("Afterwards, by someone else: 1 change undone, 1 task reopened, and 1 line reworked.", 15_000);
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
});
