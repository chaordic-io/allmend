// SPDX-License-Identifier: AGPL-3.0-or-later
// Lists → tasks through the real core (docs/proposals/list-to-tasks.md §5 "e2e"; R-3.6.136,
// R-3.2.41, R-3.6.67): a three-item list with a nested item is selected, the tip shows beside it
// and a click makes every item a task, keeping the rest of each line; the Inbox then lists them
// with the nested one as a subtask. The same from the one field's "Make into tasks", for a numbered
// list, its numbers kept. The file on disk is checked after each step. Screenshots for the visual check.
import { MOD, openNote, runCommand, shot, showTasks, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

const text = (title: string) => ({ role: "textbox", name: `Text of ${title}` }) as const;
const TIP = { role: "dialog", name: "Make into tasks" } as const;

/** The Inbox's rows: each task's title and its level in the list's tree (R-3.6.67). */
const INBOX_ROWS = `
  const tree = [...document.querySelectorAll("[role=tree]")].find((t) => t.getAttribute("aria-label") === "Inbox");
  if (!tree) return [];
  return [...tree.querySelectorAll("[role=treeitem]")].map((row) => [row.querySelector(".task__title-text")?.textContent ?? "", row.getAttribute("aria-level")]);
`;

/** Selects from the start of the note's line `first` (1-based) through the end of line `last`, with the keyboard. */
async function selectLines(app: AppDriver, title: string, first: number, last: number) {
  await app.click(text(title));
  await app.press(`${MOD}+Home`);
  for (let i = 1; i < first; i += 1) await app.press("ArrowDown");
  await app.press("Home");
  for (let i = first; i < last; i += 1) await app.press("Shift+ArrowDown");
  await app.press("Shift+End");
}

test("R-3.6.136: the tip beside a selected list makes its items tasks, the nested one a subtask", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await vault.write("Meeting.md", "# Meeting\n\nTo do:\n- book room\n  - ask Anna\n- send notes\n\nThanks.\n");
  await openNote(app, "Meeting");
  await selectLines(app, "Meeting", 4, 6);
  await app.waitFor(TIP, 10_000);
  await app.waitFor({ role: "button", name: /Make into tasks \(3\)/u, within: TIP });
  await shot(app, testInfo, "tip");
  await app.click({ role: "button", name: /Make into tasks \(3\)/u, within: TIP });
  // Only `[ ] ` goes in (the core gives each new task its @id as it saves, R-3.6.136).
  await expect
    .poll(async () => (await vault.read("Meeting.md")).replace(/ @id\([^)]*\)/gu, ""), { timeout: 10_000 })
    .toBe("# Meeting\n\nTo do:\n- [ ] book room\n  - [ ] ask Anna\n- [ ] send notes\n\nThanks.\n");
  await shot(app, testInfo, "tasks");
  // The Inbox lists them, "ask Anna" under "book room".
  await showTasks(app);
  await app.click({ role: "link", name: "Inbox" });
  await expect
    .poll(async () => (await app.evaluate<[string, string | null][]>(INBOX_ROWS)).filter(([title]) => ["book room", "ask Anna", "send notes"].includes(title)), { timeout: 15_000 })
    .toEqual([
      ["book room", "1"],
      ["ask Anna", "2"],
      ["send notes", "1"],
    ]);
  await shot(app, testInfo, "inbox");
});

test("R-3.6.136: Make into tasks from the one field keeps a numbered list's numbers; Escape dismisses the tip", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.write("Errands.md", "# Errands\n\n1. post office\n2. bakery\n   - rye bread\n");
  await openNote(app, "Errands");
  await selectLines(app, "Errands", 3, 3);
  // Escape dismisses the tip for this selection; the text and the selection stay.
  await app.waitFor(TIP, 10_000);
  await app.press("Escape");
  await expect.poll(() => app.exists(TIP)).toBe(false);
  // The line alone: its nested items come with it, from the one field's command.
  await selectLines(app, "Errands", 4, 4);
  await runCommand(app, "into tasks", "Make into tasks");
  await expect
    .poll(async () => (await vault.read("Errands.md")).replace(/ @id\([^)]*\)/gu, ""), { timeout: 10_000 })
    .toBe("# Errands\n\n1. post office\n2. [ ] bakery\n   - [ ] rye bread\n");
});
