// SPDX-License-Identifier: AGPL-3.0-or-later
// Bring your own sync (docs/proposals/bring-your-own-sync.md step 6): a vault a sync tool left
// conflict copies in shows each as a card, whose Merge, Keep this and Keep the copy do what they
// say on disk and are undone by Undo (R-3.1.86, R-3.6.142); a vault with another computer's
// state in `.allmend/local` shows the notice once (R-3.3.116, R-3.6.141).
// Desktop only: the web build's vault is in the browser, where no sync tool or other computer
// reaches it (its core lists no copies and has no notice).
import type { AppDriver, Target } from "./app";
import { expect, test, type VaultFiles } from "./fixtures";

const MEETING_COPY = "Meeting notes (Sam's conflicted copy 2026-12-03).md";
const MEETING_OTHER = "# Meeting notes\n\n- [ ] Book the room for Friday\n";
const LANDING_COPY = "Landing page.sync-conflict-20261203-101500-ABCDEF7.md";
const LANDING_OTHER = "# Landing page\n\nDesign notes for the new landing page, from the laptop.\n";

const card = (note: string) => ({ role: "article", name: `Two versions of ${note}` }) as const;
const inCard = (note: string, name: string): Target => ({ role: "button", name, within: card(note) });

/** Waits until `path` holds `text` (null: until it is gone). */
async function expectFile(vault: VaultFiles, path: string, text: string | null): Promise<void> {
  await expect.poll(() => vault.readIfThere(path), { message: `${path} on disk`, timeout: 15_000 }).toBe(text);
}

/** Clicks the toast's Undo once the toast saying `done` is up. */
async function undo(app: AppDriver, done: string): Promise<void> {
  await app.waitForText(done, 15_000);
  await app.click({ role: "button", name: "Undo" });
  await app.waitForText("Change undone.", 15_000);
}

test("R-3.6.142: conflict copies from Dropbox and Syncthing are cards whose choices do what they say and are undone", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the web build's vault is in no folder a sync tool reaches");
  const { app, vault } = await launch({ files: { [MEETING_COPY]: MEETING_OTHER, [LANDING_COPY]: LANDING_OTHER } });
  const meeting = await vault.read("Meeting notes.md");
  const landing = await vault.read("Landing page.md");
  // The copies are counted as conflicts and listed on the conflicts page, not as notes. The
  // count also holds the fixture's callout in "Meeting notes" (R-3.6.24: every open conflict,
  // callouts and copies together; vault.e2e.ts's "1 conflict"): two copies make 3.
  await app.click({ role: "link", name: "3 conflicts" });
  await app.waitFor(card("Meeting notes"), 15_000);
  await app.waitFor(card("Landing page"));
  await app.waitFor({ role: "button", name: "Keep the copy", within: card("Landing page") });

  // Keep this: the note stays, the copy goes; Undo brings the copy back.
  await app.click(inCard("Meeting notes", "Keep this"));
  await expectFile(vault, MEETING_COPY, null);
  expect(await vault.read("Meeting notes.md")).toBe(meeting);
  await undo(app, "Kept this version of Meeting notes.");
  await expectFile(vault, MEETING_COPY, MEETING_OTHER);

  // Merge: the note keeps the text of both, the copy goes; Undo puts both back.
  await app.click(inCard("Meeting notes", "Merge"));
  await expectFile(vault, MEETING_COPY, null);
  const merged = await vault.read("Meeting notes.md");
  expect(merged).toContain("Send the agenda to the team by Friday");
  expect(merged).toContain("Book the room for Friday");
  await undo(app, "Merged the two versions of Meeting notes.");
  await expectFile(vault, "Meeting notes.md", meeting);
  await expectFile(vault, MEETING_COPY, MEETING_OTHER);

  // Keep the copy (Syncthing's): the note becomes the copy, the copy goes; Undo puts both back.
  await app.click(inCard("Landing page", "Keep the copy"));
  await expectFile(vault, LANDING_COPY, null);
  await expectFile(vault, "Landing page.md", LANDING_OTHER);
  await undo(app, "Kept the other version of Landing page.");
  await expectFile(vault, "Landing page.md", landing);
  await expectFile(vault, LANDING_COPY, LANDING_OTHER);
  // Both cards are back, nothing chosen.
  await app.waitFor(card("Landing page"), 15_000);
  await app.waitFor(card("Meeting notes"));
});

test("R-3.6.141: another computer's state in the vault shows the notice once, until dismissed", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the web build's vault is in no folder another computer reaches");
  const { app, vault } = await launch({ files: { ".allmend/local/device.json": '{"device":"fedcba9876543210fedcba9876543210"}\n' } });
  const notice = { role: "region", name: /^Sync notice for / } as const;
  await app.waitFor(notice, 15_000);
  // Worded "syncs with another app" since decision 2026-12-11-the-sync-notice-says-allmend-works-with-icloud-drive-onedriv.
  await app.waitFor({ role: "heading", name: /syncs with another app$/, within: notice });
  await app.waitForText(/Allmend found another computer’s own files for this vault/);
  // The vault is this computer's now (R-3.3.116): its own device, not the other one.
  const stamp = await vault.read(".allmend/local/device.json");
  expect(stamp).not.toContain("fedcba9876543210fedcba9876543210");
  await app.click({ role: "button", name: "Got it", within: notice });
  await expect.poll(() => app.exists(notice), { timeout: 10_000 }).toBe(false);
  // Remembered for this device in the vault's per-computer folder: not shown again.
  await expect.poll(() => vault.readIfThere(".allmend/local/sync-notice.json"), { timeout: 10_000 }).not.toBeNull();
  await app.reload();
  await app.waitFor({ role: "navigation", name: /.+/ }, 30_000);
  await app.waitFor({ role: "heading", name: /.+/ }, 30_000);
  expect(await app.exists(notice)).toBe(false);
});
