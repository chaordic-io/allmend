// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.149 (docs/proposals/vault-menu.md §3): the vault menu through the real shell: the chosen
// vault held from place to place, a closed vault
// reopens from Open recent, Open folder asks before a plain folder becomes a vault, and a recent
// vault that can't be reached is shown so and never made a vault again. Desktop only: the web
// keeps no recent vaults (R-3.6.29), and its picker can't be answered without a person.
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { keep, showNotes, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** A vault's entry in Open recent: its name, then its folder (never "Close “<name>”", which has no path). */
const recentEntry = (root: string) => ({ role: "menuitem", name: new RegExp(`/.*${escape(basename(root))}$`) });

/** Opens the vault menu, whatever its button reads now. */
async function openMenu(app: AppDriver): Promise<void> {
  await app.click({ role: "button", name: /^(Vault: .*|Open a vault)$/ });
  await app.waitFor({ role: "menu", name: "Vaults" });
}

/** Closes the vault in view from the menu; the app shows it has none open. */
async function closeVault(app: AppDriver): Promise<void> {
  await openMenu(app);
  await app.click({ role: "menuitem", name: /^Close “/ });
  await app.waitForText("No vault open");
}

/** The app as launched, its vault closed: Open recent holds it. Returns the vault's folder. */
async function closedVault(launched: { readonly app: AppDriver; readonly vault: { readonly root?: string } }): Promise<{ readonly app: AppDriver; readonly root: string }> {
  const { app, vault } = launched;
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await app.waitFor({ role: "heading", name: "Today" });
  await closeVault(app);
  return { app, root };
}

test("R-3.6.149: close a vault, then reopen it from Open recent", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the web keeps no recent vaults (R-3.6.29)");
  const { app, root } = await closedVault(await launch());
  await openMenu(app);
  // The closed vault heads Open recent, with its folder under its name.
  await app.click(recentEntry(root));
  await expect.poll(() => app.exists({ role: "button", name: "Open a vault" }), { timeout: 15_000 }).toBe(false);
  await app.waitFor({ role: "heading", name: "Today" });
  // Open again, it is no longer recent.
  await openMenu(app);
  expect(await app.exists(recentEntry(root))).toBe(false);
});

/** Opens the plain folder `plain` with Open folder…; resolves to the question it asks. */
async function askAbout(app: AppDriver, plain: string): Promise<{ readonly role: string; readonly name: string }> {
  await openMenu(app);
  await app.click({ role: "menuitem", name: "Open folder…" });
  const question = { role: "dialog", name: `Make “${basename(plain)}” a vault?` };
  await app.waitFor(question);
  return question;
}

/** Answers `question` "Make it a vault": the folder becomes a vault, opened beside the first. */
async function makeIt(app: AppDriver, plain: string, question: { readonly role: string; readonly name: string }): Promise<void> {
  await app.click({ role: "button", name: "Make it a vault", within: question });
  await expect.poll(() => existsSync(join(plain, ".allmend", "config.toml")), { timeout: 15_000 }).toBe(true);
  await app.waitFor({ role: "button", name: "Vault: All vaults" });
}

/** The app launched on its vault with `plain` (a new empty folder) to be picked; removed after `journey`. */
async function withPlainFolder(launch: (options: { pickedFolder: string }) => Promise<{ readonly app: AppDriver }>, journey: (app: AppDriver, plain: string) => Promise<void>): Promise<void> {
  const plain = mkdtempSync(join(tmpdir(), "vault-e2e-plain-"));
  try {
    const { app } = await launch({ pickedFolder: plain });
    await app.waitFor({ role: "heading", name: "Today" });
    await journey(app, plain);
  } finally {
    rmSync(plain, { recursive: true, force: true });
  }
}

test("R-3.6.149: Open folder asks before a plain folder becomes a vault; Cancel leaves it untouched", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the journey answers the shell's folder dialog");
  await withPlainFolder(launch, async (app, plain) => {
    const question = await askAbout(app, plain);
    await app.click({ role: "button", name: "Cancel", within: question });
    await expect.poll(() => app.exists(question)).toBe(false);
    expect(readdirSync(plain)).toEqual([]);
    // Answered: it becomes a vault, opened beside the first.
    await makeIt(app, plain, await askAbout(app, plain));
    // "Add starter templates" was left ticked, as it starts: the starters are there (R-3.3.3).
    await expect.poll(() => existsSync(join(plain, "templates", "Meeting notes.md")), { timeout: 15_000 }).toBe(true);
  });
});

// Owner, 2026-12-10 (decision 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md).
test("R-3.6.149: with Add starter templates unticked, the new vault has no templates folder", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the journey answers the shell's folder dialog");
  await withPlainFolder(launch, async (app, plain) => {
    const question = await askAbout(app, plain);
    await keep(app, testInfo, "make a vault, starter templates ticked");
    await app.click({ role: "checkbox", name: "Add starter templates", within: question });
    await keep(app, testInfo, "make a vault, starter templates unticked");
    await makeIt(app, plain, question);
    // Everything else a new vault gets is there; no templates folder, not even an empty one.
    expect(existsSync(join(plain, "AGENTS.md"))).toBe(true);
    expect(existsSync(join(plain, "views", "Today.md"))).toBe(true);
    expect(readdirSync(plain).filter((f) => f.toLowerCase() === "templates")).toEqual([]);
  });
});

test("R-3.6.149: a recent vault that can't be reached is shown so and never made a vault", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the web keeps no recent vaults (R-3.6.29)");
  const { app, root } = await closedVault(await launch());
  // Its folder is no longer a vault (a drive unplugged, the folder emptied).
  rmSync(join(root, ".allmend"), { recursive: true, force: true });
  await openMenu(app);
  const entry = { role: "menuitem", name: new RegExp(`Can’t be reached: .*${escape(basename(root))}`) };
  await app.waitFor(entry);
  const disabled = await app.evaluate<boolean>(
    `return Array.prototype.some.call(document.querySelectorAll('[role="menuitem"][aria-disabled="true"]'), function (el) { return el.textContent.indexOf(${JSON.stringify(basename(root))}) >= 0; });`,
  );
  expect(disabled).toBe(true);
  await app.click(entry);
  // Nothing opens, and nothing is written there. An open would go webview → IPC → shell → disk and
  // finish after the click, so the checks wait first: the menu stays open (a disabled item closes
  // nothing), a while passes, and a later round trip to the shell (the menu read again) is answered.
  expect(await app.exists({ role: "menu", name: "Vaults" })).toBe(true);
  await new Promise((resolve) => setTimeout(resolve, 1_500));
  await app.press("Escape");
  await openMenu(app);
  await app.waitFor(entry);
  expect(await app.exists({ role: "button", name: "Open a vault" })).toBe(true);
  expect(existsSync(join(root, ".allmend"))).toBe(false);
});

/** Whether the main area shows this text now. */
const shows = (app: AppDriver, text: string) => app.evaluate<boolean>(`var main = document.querySelector("main"); return main !== null && main.innerText.indexOf(${JSON.stringify(text)}) >= 0;`);

// Owner, 2026-12-07: the vault chosen in the menu was lost on going to the task bar, both vaults'
// notes stayed in the Notes tab, and a vault could not be closed from "All vaults"
// (docs/decisions/2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and.md).
test("R-3.6.149: the chosen vault holds in every place, narrows the notes tree, and closes", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the journey answers the shell's folder dialog to open a second vault");
  const second = mkdtempSync(join(tmpdir(), "vault-e2e-second-"));
  writeFileSync(join(second, "Inbox.md"), "# Inbox\n\n- [ ] Errand from the second vault\n");
  const name = basename(second);
  try {
    const { app } = await launch({ pickedFolder: second });
    await app.waitFor({ role: "heading", name: "Today" });
    await openMenu(app);
    await app.click({ role: "menuitem", name: "Open folder…" });
    await app.click({ role: "button", name: "Make it a vault", within: { role: "dialog", name: `Make “${name}” a vault?` } });
    await app.waitFor({ role: "button", name: "Vault: All vaults" }, 15_000);
    // All vaults: the Inbox lists both vaults' tasks (R-3.6.30).
    await app.click({ role: "link", name: "Inbox" });
    await app.waitForText("Errand from the second vault", 15_000);
    await app.waitForText("Buy a birthday present for Mia");
    // Chosen, the second vault is the only one the Inbox shows, and it stays chosen in Today and
    // back in the Inbox.
    await openMenu(app);
    await app.click({ role: "menuitemradio", name });
    await app.waitFor({ role: "button", name: `Vault: ${name}` });
    await expect.poll(() => shows(app, "Buy a birthday present for Mia"), { timeout: 15_000 }).toBe(false);
    expect(await shows(app, "Errand from the second vault")).toBe(true);
    await app.click({ role: "link", name: "Today" });
    await app.waitFor({ role: "heading", name: "Today" });
    await app.click({ role: "link", name: "Inbox" });
    await app.waitForText("Errand from the second vault", 15_000);
    expect(await shows(app, "Buy a birthday present for Mia")).toBe(false);
    expect(await app.exists({ role: "button", name: `Vault: ${name}` })).toBe(true);
    // The Notes tab shows the chosen vault's tree only.
    await showNotes(app);
    await app.waitFor({ role: "heading", name }, 15_000);
    expect(await app.exists({ role: "treeitem", name: "Landing page" })).toBe(false);
    // After the window reloads, the choice is still there.
    await app.reload();
    await app.waitFor({ role: "button", name: `Vault: ${name}` }, 20_000);
    // "All vaults" brings the first vault's notes back, and offers Close for each open vault.
    await openMenu(app);
    await app.click({ role: "menuitemradio", name: "All vaults" });
    await app.waitFor({ role: "button", name: "Vault: All vaults" });
    await showNotes(app);
    await app.waitFor({ role: "treeitem", name: "Landing page" }, 15_000);
    await openMenu(app);
    await app.click({ role: "menuitem", name: `Close “${name}”` });
    // One vault left: the button names it; the closed one heads Open recent, its files untouched.
    await expect.poll(() => app.exists({ role: "button", name: "Vault: All vaults" }), { timeout: 15_000 }).toBe(false);
    await openMenu(app);
    await app.waitFor(recentEntry(second));
    expect(existsSync(join(second, "Inbox.md"))).toBe(true);
  } finally {
    rmSync(second, { recursive: true, force: true });
  }
});
