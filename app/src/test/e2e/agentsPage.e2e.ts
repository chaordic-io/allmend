// The Agents page through the real core (R-3.6.82, R-3.6.83; docs/proposals/agents-in-the-app.md
// §3.3, step 4): an agent claims a task with the real `allmend claim --as agent:<name>`, which
// writes the claim and notes its presence (R-3.3.87); its card shows the task under Working on and
// when it was last used; "See its changes" opens the Changes feed filtered to it.
// Desktop only: the web build's vault is in the browser, where no CLI reaches it.
import { execFileSync } from "node:child_process";
import { cliBinary, expect, test } from "./fixtures";

test("R-3.6.82, R-3.6.83: an agent's claim through the CLI shows on its card, and its changes in the feed", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the CLI writes the vault's folder");
  const { app, vault } = await launch();
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await app.click({ role: "link", name: "Inbox" });
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}- [ ] Draft the launch post @assign(agent:scout) @id(t-launch)\n`);
  await app.waitForText("Draft the launch post", 15_000);
  // The agent takes it as an agent does without MCP (R-3.3.84, R-3.3.87).
  execFileSync(cliBinary, ["claim", "t-launch", "--as", "agent:scout", "--vault", root], { encoding: "utf8" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Draft the launch post.*@status\(In progress\)/m);

  await app.click({ role: "link", name: /^Agents/ });
  const card = { role: "article", name: "scout (agent)" } as const;
  await app.waitFor(card, 15_000);
  await app.waitFor({ role: "region", name: "Working on", within: card });
  await app.waitFor({ role: "link", name: "Draft the launch post", within: card });
  // Presence: the CLI noted it a moment ago, through no MCP client.
  await app.waitForText(/Last used (now|\d+ minutes? ago)/);

  await app.click({ role: "link", name: "See its changes", within: card });
  await app.waitFor({ role: "heading", name: "Changes" });
  await expect.poll(() => app.evaluate<string>("return document.querySelector('.filters select')?.value ?? '';")).toBe("agent:scout");
  // Only the agent's own change is listed: one group, headed by it.
  await expect.poll(() => app.evaluate<string[]>("return Array.from(document.querySelectorAll('.change-group__title > span:first-child'), (e) => e.textContent);")).toEqual(["scout (agent)"]);
});
