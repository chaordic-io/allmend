// Version history through the real core (docs/proposals/version-history.md §5, step 5): a note
// edited three times shows its versions in History; one is viewed, compared with the current text
// and restored, and the restore undone (R-3.6.112, R-3.10.41); a deleted note comes back from
// Recently deleted (R-3.6.115); an agent's edits made through the real CLI are undone together
// from the Changes feed, and that undo undone (R-3.6.114, R-3.10.42). Each journey attaches
// screenshots for the visual check.
import { execFileSync } from "node:child_process";
import type { TestInfo } from "@playwright/test";
import { openNoteAtEnd, showNotes, type AppDriver } from "./app";
import { cliBinary, expect, test } from "./fixtures";

/** Attaches the window as it looks now to the report, for the visual check. */
async function shot(app: AppDriver, testInfo: TestInfo, name: string): Promise<void> {
  await testInfo.attach(name, { body: await app.screenshot(), contentType: "image/png" });
}

test("R-3.6.112, R-3.10.41: view, compare and restore an earlier version, then undo the restore", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const editor = { role: "textbox", name: "Text of Landing page" } as const;
  await openNoteAtEnd(app, "Landing page");
  // Three edits, each saved before the next.
  for (const line of ["First addition", "Second addition", "Third addition"]) {
    await app.type(editor, `\n${line}`);
    await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain(line);
  }
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "History" });
  const panel = { role: "complementary", name: "History of “Landing page”" } as const;
  await app.waitFor(panel, 15_000);
  // One sitting of this app's saves: the newest shown, the earlier ones behind the disclosure.
  await app.click({ role: "button", name: /^Show \d+ earlier changes?$/, within: panel });
  await shot(app, testInfo, "history panel");
  // The oldest version listed is the first edit's.
  await app.evaluate<boolean>("const views = [...document.querySelectorAll('aside.history button')].filter((b) => b.textContent === 'View'); views[views.length - 1].click(); return true;");
  const dialog = { role: "dialog", name: /^Version from / } as const;
  await app.waitFor(dialog, 15_000);
  await app.waitForText("First addition");
  expect(await app.evaluate<string>("return document.querySelector('[role=dialog] .history__view')?.textContent ?? '';")).not.toContain("Third addition");
  await app.click({ role: "button", name: "Compare with current", within: dialog });
  await app.waitForText("Only in the current text");
  await expect.poll(() => app.evaluate<string>("return document.querySelector('[role=dialog] .history__compare')?.textContent ?? '';")).toContain("Third addition");
  await shot(app, testInfo, "compare with current");
  await app.click({ role: "button", name: "Restore this version", within: dialog });
  await app.click({ role: "button", name: "Restore", within: { role: "dialog", name: /^Restore the version from / } });
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).not.toContain("Third addition");
  const restored = await vault.read("Landing page.md");
  expect(restored).not.toContain("Second addition");
  await app.waitForText(/^Restored the version from /);
  // The restore is a change of its own: the toast's Undo takes it back.
  await app.click({ role: "button", name: "Undo" });
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("Third addition");
});

test("R-3.6.115, R-3.10.41: a deleted note comes back from Recently deleted", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const before = await vault.read("Meeting notes.md");
  await showNotes(app);
  await app.click({ role: "button", name: "Actions for Meeting notes" });
  await app.click({ role: "menuitem", name: "Delete" });
  await app.click({ role: "button", name: "Delete", within: { role: "dialog", name: "Delete “Meeting notes”?" } });
  await expect.poll(() => vault.readIfThere("Meeting notes.md"), { timeout: 10_000 }).toBeNull();
  await app.click({ role: "link", name: "Recently deleted" });
  await app.waitFor({ role: "heading", name: "Recently deleted" }, 15_000);
  await app.waitFor({ role: "button", name: "Restore “Meeting notes”" }, 15_000);
  await shot(app, testInfo, "recently deleted");
  await app.click({ role: "button", name: "Restore “Meeting notes”" });
  await expect.poll(() => app.hash(), { timeout: 15_000 }).toBe("#/notes/Meeting%20notes.md");
  await expect.poll(() => vault.readIfThere("Meeting notes.md"), { timeout: 10_000 }).toBe(before);
  await app.waitFor({ role: "textbox", name: "Text of Meeting notes" }, 15_000);
});

test("R-3.6.114, R-3.10.42: an agent's edits through the CLI are undone together, and that undo undone", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the CLI writes the vault's folder");
  const { app, vault } = await launch();
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  const landing = await vault.read("Landing page.md");
  const meeting = await vault.read("Meeting notes.md");
  // The agent works as one without MCP does (R-3.3.84).
  for (const [note, text] of [["Landing page", "Scout drafted this line."], ["Meeting notes", "Scout added an agenda item."]] as const)
    execFileSync(cliBinary, ["note", "append", note, text, "--as", "agent:scout", "--vault", root], { encoding: "utf8" });
  await expect.poll(() => vault.read("Meeting notes.md")).toContain("Scout added an agenda item.");

  await app.click({ role: "link", name: /^Changes/ });
  const undoAll = { role: "button", name: /^Undo all changes by scout \(agent\) since / } as const;
  await app.waitFor(undoAll, 20_000);
  await app.click(undoAll);
  const dialog = { role: "dialog", name: "Undo changes by scout (agent)" } as const;
  await app.waitFor(dialog, 15_000);
  // The dry run first: what will be undone.
  await app.waitForText(/^2 changes in 2 files since .* will be undone\.$/, 15_000);
  expect(await vault.read("Landing page.md")).toContain("Scout drafted this line.");
  await shot(app, testInfo, "bulk undo dry run");
  await app.click({ role: "button", name: "Undo 2 changes", within: dialog });
  await app.waitForText("Undid 2 changes.", 15_000);
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toBe(landing);
  await expect.poll(() => vault.read("Meeting notes.md"), { timeout: 10_000 }).toBe(meeting);
  await shot(app, testInfo, "bulk undo done");
  // Undo of the whole bulk undo puts the agent's lines back.
  await app.click({ role: "button", name: "Undo", within: dialog });
  await app.waitForText("Put back 2 changes.", 15_000);
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("Scout drafted this line.");
  await expect.poll(() => vault.read("Meeting notes.md"), { timeout: 10_000 }).toContain("Scout added an agenda item.");
  await app.click({ role: "button", name: "Close", within: dialog });
});
