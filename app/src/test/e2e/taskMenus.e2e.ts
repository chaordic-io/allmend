// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's menu (product owner, 2026-12-04): a right-click's menu opens where the pointer was, kept
// inside the window (R-3.6.157), and "Add subtask" adds tasks under a task from an inline field
// (R-3.6.158). Screenshots in light and dark for the visual check.
import { writeFileSync } from "node:fs";
import type { TestInfo } from "@playwright/test";
import { runCommand, shot, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

const PARENT = "Buy a birthday present for Mia";
const MORE = `More for “${PARENT}”`;

/** The window as it looks now: attached to the report, and kept as a file beside the test's results. */
async function keep(app: AppDriver, testInfo: TestInfo, name: string): Promise<void> {
  await shot(app, testInfo, name);
  writeFileSync(testInfo.outputPath(`${name.replaceAll(" ", "-")}.png`), await app.screenshot());
}

/** Right-clicks the task row titled `title` at (`x`, `y`), or at its title's start; the point it used. */
async function rightClickRow(app: AppDriver, title: string, at?: { readonly x: number; readonly y: number }): Promise<{ x: number; y: number }> {
  return app.evaluate<{ x: number; y: number }>(
    `var el = Array.prototype.find.call(document.querySelectorAll("[role=tree] .task__title-text"), function (e) { return e.textContent.trim() === ${JSON.stringify(title)}; });
     var r = el.getBoundingClientRect();
     var p = ${JSON.stringify(at ?? null)} || { x: Math.round(r.left + 24), y: Math.round(r.top + r.height / 2) };
     el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, button: 2, clientX: p.x, clientY: p.y }));
     return p;`,
  );
}

/** The open menu's box and the window's size. */
async function menuBox(app: AppDriver, name: string): Promise<{ left: number; top: number; right: number; bottom: number; width: number; height: number }> {
  return app.evaluate(
    `var m = Array.prototype.find.call(document.querySelectorAll("[role=menu]"), function (e) { return e.getAttribute("aria-label") === ${JSON.stringify(name)}; });
     var r = m.getBoundingClientRect();
     return { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: window.innerWidth, height: window.innerHeight };`,
  );
}

test("R-3.6.157: a task row's right-click menu opens at the pointer, inside the window", async ({ launch }, testInfo) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "treeitem", name: new RegExp(PARENT) });
  const p = await rightClickRow(app, PARENT);
  await app.waitFor({ role: "menu", name: MORE });
  const box = await menuBox(app, MORE);
  // At the pointer, not at the row's far end.
  expect(Math.abs(box.left - p.x)).toBeLessThanOrEqual(1);
  expect(box.top - p.y).toBeGreaterThanOrEqual(0);
  expect(box.top - p.y).toBeLessThanOrEqual(6);
  await keep(app, testInfo, "menu at pointer light");
  // The keys work as before: Escape closes it.
  await app.press("Escape");
  expect(await app.exists({ role: "menu", name: MORE })).toBe(false);
  // Near the window's bottom right corner it stays inside.
  const corner = await app.evaluate<{ x: number; y: number }>("return { x: window.innerWidth - 6, y: window.innerHeight - 6 };");
  await rightClickRow(app, PARENT, corner);
  await app.waitFor({ role: "menu", name: MORE });
  const inside = await menuBox(app, MORE);
  expect(inside.left).toBeGreaterThanOrEqual(0);
  expect(inside.top).toBeGreaterThanOrEqual(0);
  expect(inside.right).toBeLessThanOrEqual(inside.width);
  expect(inside.bottom).toBeLessThanOrEqual(inside.height);
  await app.press("Escape");
  await runCommand(app, "dark", "Use dark theme");
  await rightClickRow(app, PARENT);
  await app.waitFor({ role: "menu", name: MORE });
  await keep(app, testInfo, "menu at pointer dark");
  await app.press("Escape");
});

test("R-3.6.158: Add subtask adds tasks under a task from a field under it", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "treeitem", name: new RegExp(PARENT) });
  await rightClickRow(app, PARENT);
  await app.click({ role: "menuitem", name: "Add subtask" });
  const field = { role: "combobox", name: `New subtask of “${PARENT}”` } as const;
  await app.waitFor(field);
  await app.type(field, "Wrap it p1 >Inbox");
  await keep(app, testInfo, "add subtask light");
  await app.press("Enter");
  // The last subtask, at its indentation; `>Inbox` stays in the title.
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 10_000 }).toMatch(/- \[ \] Buy a birthday present for Mia\n {2}- \[ \] Wrap it >Inbox @p\(high\) @id\(t-[a-z0-9]+\)\n- \[ \] Renew passport/);
  await app.waitFor({ role: "treeitem", name: /Wrap it/ });
  expect(await app.evaluate<string | null>(`return Array.prototype.find.call(document.querySelectorAll("[role=treeitem]"), function (e) { return e.textContent.indexOf("Wrap it") >= 0; }).getAttribute("aria-level");`)).toBe("2");
  // Kept open and empty for the next one, which goes last.
  await expect.poll(() => app.evaluate<string>("return document.activeElement.value;")).toBe("");
  await app.type(field, "Write a card");
  await app.press("Enter");
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 10_000 }).toMatch(/ {2}- \[ \] Wrap it [^\n]*\n {2}- \[ \] Write a card @id\(t-[a-z0-9]+\)\n- \[ \] Renew passport/);
  await runCommand(app, "dark", "Use dark theme");
  await rightClickRow(app, PARENT);
  await app.click({ role: "menuitem", name: "Add subtask" });
  await app.waitFor(field);
  await app.type(field, "Find wrapping paper tomorrow");
  await keep(app, testInfo, "add subtask dark");
  // Escape closes it, writing nothing more; the parent's row is selected.
  await app.press("Escape");
  expect(await app.exists(field)).toBe(false);
  expect(await vault.read("Inbox.md")).not.toContain("wrapping paper");
  expect(await app.evaluate<string | null>(`return Array.prototype.find.call(document.querySelectorAll("[role=treeitem]"), function (e) { return e.textContent.indexOf(${JSON.stringify(PARENT)}) >= 0; }).getAttribute("aria-selected");`)).toBe("true");
});
