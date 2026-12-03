// SPDX-License-Identifier: AGPL-3.0-or-later
// "Give this to an agent" through the real core (R-3.6.85; docs/proposals/agents-in-the-app.md
// §3.3, context-packs.md §3.6): a task is given to an agent from its "…" menu with a note pinned
// to its context; the file then has the assignment, an `@id` and the `Context:` list in one
// change (`set_context`, R-3.1.72), the ready prompt names the task, and the real
// `allmend context <id>` gives the pack with the attached note as a link, never its text
// (R-3.3.90, R-3.10.34; decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links).
// Desktop only: the web build's vault is in the browser, where no CLI reaches it.
import { execFileSync } from "node:child_process";
import { cliBinary, expect, test } from "./fixtures";

test("R-3.6.85: a task given to an agent has its assignment and Context list, and allmend context gives the pack", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the CLI reads the vault's folder");
  const { app, vault } = await launch();
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await app.click({ role: "link", name: "Inbox" });
  // An agent the vault knows (an assignee, R-3.10.33), a note the task links to, and the task.
  await vault.write("Venue options.md", "# Venue options\n\nThe town hall seats 120; the old mill seats 80.\n");
  await vault.write(
    "Inbox.md",
    `${await vault.read("Inbox.md")}- [ ] Sort the newsletter @assign(agent:scout)\n- [ ] Book the venue for the launch, see [[Venue options]]\n`,
  );
  await app.waitForText("Book the venue for the launch", 15_000);

  // A row's actions show on hover, focus or selection (R-3.6.47).
  await app.hover({ role: "treeitem", name: /Book the venue for the launch/ });
  await app.click({ role: "button", name: /^More for “Book the venue for the launch/ });
  await app.click({ role: "menuitem", name: "Give this to an agent…" });
  const dialog = { role: "dialog", name: /^Give “Book the venue for the launch/ } as const;
  await app.waitFor(dialog, 15_000);
  await app.waitForText(/ of yours · /, 15_000);
  // The linked note is proposed; pinned, it goes into the task's list.
  await app.click({ role: "button", name: "Pin Venue options to the context", within: dialog });
  await app.click({ role: "radio", name: /^scout/, within: dialog });
  await app.click({ role: "button", name: "Give", within: dialog });
  await app.waitForText(/^Given to scout\./, 15_000);

  // One change: the assignment, an `@id` and the list under the task.
  await expect
    .poll(() => vault.read("Inbox.md"))
    .toMatch(/^- \[ \] Book the venue for the launch, see \[\[Venue options\]\].*@assign\(agent:scout\).*@id\(t-[a-z0-9]+\)\n {2}Context:\n {4}- \[\[Venue options\]\]\n/m);
  const id = /Book the venue for the launch.*@id\((t-[a-z0-9]+)\)/.exec(await vault.read("Inbox.md"))?.[1];
  if (id === undefined) throw new Error("the task has an @id");
  // The ready prompt names the task by that id.
  await app.waitForText(new RegExp(`work on the task ${id}: "Book the venue for the launch`));
  await app.click({ role: "button", name: "Done", within: dialog });

  // The agent's side: the pack through the CLI, with the attached note as a link and why it is
  // there; the agent opens the note itself.
  const pack = execFileSync(cliBinary, ["context", id, "--vault", root], { encoding: "utf8" });
  expect(pack).toMatch(new RegExp(`^# Context for Book the venue for the launch.* \\(${id}\\)$`, "m"));
  expect(pack).toMatch(/^- Venue options \(Venue options\.md\) — attached by app$/m);
  expect(pack).not.toContain("The town hall seats 120");
});
