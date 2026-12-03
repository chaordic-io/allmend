// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.149 (docs/proposals/vault-menu.md §3): the vault menu through the real shell: a closed vault
// reopens from Open recent, Open folder asks before a plain folder becomes a vault, and a recent
// vault that can't be reached is shown so and never made a vault again. Desktop only: the web
// keeps no recent vaults (R-3.6.29), and its picker can't be answered without a person.
import { existsSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { AppDriver } from "./app";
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

test("R-3.6.149: Open folder asks before a plain folder becomes a vault; Cancel leaves it untouched", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the journey answers the shell's folder dialog");
  const plain = mkdtempSync(join(tmpdir(), "vault-e2e-plain-"));
  try {
    const { app } = await launch({ pickedFolder: plain });
    await app.waitFor({ role: "heading", name: "Today" });
    await openMenu(app);
    await app.click({ role: "menuitem", name: "Open folder…" });
    const question = { role: "dialog", name: `Make “${basename(plain)}” a vault?` };
    await app.waitFor(question);
    await app.click({ role: "button", name: "Cancel", within: question });
    await expect.poll(() => app.exists(question)).toBe(false);
    expect(readdirSync(plain)).toEqual([]);
    // Answered: it becomes a vault, opened beside the first.
    await openMenu(app);
    await app.click({ role: "menuitem", name: "Open folder…" });
    await app.click({ role: "button", name: "Make it a vault", within: question });
    await expect.poll(() => existsSync(join(plain, ".allmend", "config.toml")), { timeout: 15_000 }).toBe(true);
    await app.waitFor({ role: "button", name: "Vault: All vaults" });
  } finally {
    rmSync(plain, { recursive: true, force: true });
  }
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
