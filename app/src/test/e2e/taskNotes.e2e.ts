// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's notes through the real core (docs/proposals/task-comments-and-notes.md step 3; product
// owner, 2026-12-06: "when adding a task, and/or in the context menu: an easy way to
// attach/create notes that the task links to"): `[[` in the "Add task" field completes a link
// kept in the title (R-3.6.161); "Link a note…" in a task's right-click menu adds the note to its
// `Context:` list (R-3.6.159, R-3.1.72); the detail panel shows it as a link and "New note for this
// task" makes a note titled after the task, linked into the list, and opens it (R-3.6.160).
// Screenshots for the visual check.
import { writeFileSync } from "node:fs";
import type { TestInfo } from "@playwright/test";
import { shot, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

const TASK = "Renew passport";

/** The window as it looks now: attached to the report, and kept as a file beside the test's results. */
async function keep(app: AppDriver, testInfo: TestInfo, name: string): Promise<void> {
  await shot(app, testInfo, name);
  writeFileSync(testInfo.outputPath(`${name.replaceAll(" ", "-")}.png`), await app.screenshot());
}

/** Right-clicks the task row titled `title` at its title's start (R-3.6.157). */
async function rightClickRow(app: AppDriver, title: string): Promise<void> {
  await app.evaluate(
    `var el = Array.prototype.find.call(document.querySelectorAll("[role=tree] .task__title-text"), function (e) { return e.textContent.trim() === ${JSON.stringify(title)}; });
     var r = el.getBoundingClientRect();
     el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, button: 2, clientX: Math.round(r.left + 24), clientY: Math.round(r.top + r.height / 2) }));
     return null;`,
  );
}

test("R-3.6.159 to R-3.6.161: a task's notes: [[ in Add task, Link a note… and New note for this task", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "treeitem", name: new RegExp(TASK) });

  // `[[` in the Add task field offers the vault's notes; Enter completes the link, which the
  // title keeps as typed.
  await app.click({ role: "button", name: "Add task" });
  const field = { role: "combobox", name: "New task" } as const;
  await app.waitFor(field);
  await app.type(field, "Read [[Land");
  await app.waitFor({ role: "option", name: /^Landing page/, within: { role: "listbox", name: "Notes to link" } }, 15_000);
  await keep(app, testInfo, "add task link suggestions");
  await app.press("Enter");
  await expect.poll(() => app.evaluate<string>("return document.activeElement.value;")).toBe("Read [[Landing page]]");
  await app.type(field, " again");
  await app.press("Enter");
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 10_000 }).toMatch(/^- \[ \] Read \[\[Landing page\]\] again/m);
  await app.press("Escape");

  // "Link a note…" in the right-click menu: the note goes into the task's Context list.
  await rightClickRow(app, TASK);
  await app.click({ role: "menuitem", name: "Link a note…" });
  const dialog = { role: "dialog", name: `Link a note to “${TASK}”` } as const;
  await app.waitFor(dialog, 15_000);
  await app.type({ role: "combobox", name: "Find a note", within: dialog }, "Landing");
  await app.waitFor({ role: "option", name: /^Landing page/, within: dialog }, 15_000);
  await keep(app, testInfo, "link a note");
  await app.click({ role: "option", name: /^Landing page/, within: dialog });
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 10_000 })
    .toMatch(/^- \[ \] Renew passport @due\(2027-01-15\) @id\(t-[a-z0-9]+\)\n {2}Context:\n {4}- \[\[Landing page\]\]\n/m);
  expect(await app.exists(dialog)).toBe(false);

  // The detail panel lists it as a link, and "New note for this task" makes the task's note,
  // links it and opens it.
  await app.hover({ role: "treeitem", name: new RegExp(TASK) });
  await app.click({ role: "button", name: `Details of “${TASK}”` });
  const context = { role: "region", name: "Context" } as const;
  await app.waitFor({ role: "link", name: "Landing page", within: context }, 15_000);
  await keep(app, testInfo, "task context in the detail panel");
  await app.click({ role: "button", name: "New note for this task", within: context });
  await expect.poll(() => app.hash(), { timeout: 10_000 }).toBe("#/notes/Renew%20passport.md");
  await expect.poll(() => vault.read("Renew passport.md"), { timeout: 10_000 }).toBe("# Renew passport\n");
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 10_000 })
    .toMatch(/^- \[ \] Renew passport [^\n]*\n {2}Context:\n {4}- \[\[Landing page\]\]\n {4}- \[\[Renew passport\]\]\n/m);
  await keep(app, testInfo, "new note for this task");
});
