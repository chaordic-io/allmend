// SPDX-License-Identifier: AGPL-3.0-or-later
// Task descriptions in lists through the real core (R-3.6.167; docs/proposals/
// task-description-field.md; product owner, 2026-12-11: "a small description field … and a
// snippet of it visible as small text below the todo, similar to todoist"): "Add task" takes a
// description under the title, the row shows its first line, and the title edited in place opens
// with the description to change. Screenshots for the visual check.
import { keep, MOD } from "./app";
import { expect, test } from "./fixtures";

const TITLE = "Book flights";

test("R-3.6.167: add a task with a description, see its first line, edit it in place", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "button", name: "Add task" });
  await app.type({ role: "combobox", name: "New task" }, TITLE);
  // Tab goes from the title to the box; Enter there starts a new line, a blank one is dropped.
  await app.press("Tab");
  const box = { role: "combobox", name: "Description" } as const;
  await expect.poll(() => app.evaluate<string>("return document.activeElement.getAttribute('aria-label');")).toBe("Description");
  await app.type(box, "Window seat, see [[Landing page]]");
  await app.press("Enter");
  await app.press("Enter");
  await app.type(box, "Not on a Friday");
  await keep(app, testInfo, "add task with a description");
  await app.press(`${MOD}+Enter`);
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 15_000 })
    .toMatch(/^- \[ \] Book flights[^\n]*\n {2}Window seat, see \[\[Landing page\]\]\n {2}Not on a Friday\n/m);

  // Saved from the box, focus is back in the title for the next task: Escape closes the row.
  await expect.poll(() => app.evaluate<boolean>("const a = document.activeElement; return a.tagName === 'INPUT' && a.closest('.add-task') !== null;")).toBe(true);
  await app.press("Escape");
  await app.waitFor({ role: "button", name: "Add task" });
  // The row shows the first line, the link as its text, small under the title.
  const line = () =>
    app.evaluate<string>(
      `const row = [...document.querySelectorAll("[role=treeitem]")].find((r) => r.querySelector(".task__title-text")?.textContent === ${JSON.stringify(TITLE)}); return row?.querySelector(".task__description")?.textContent ?? "";`,
    );
  await expect.poll(line, { timeout: 15_000 }).toBe("Window seat, see Landing page");
  await keep(app, testInfo, "row with its description line");

  // Edited in place: the box opens with the description; Enter in the title saves both.
  await app.click({ role: "button", name: `Edit “${TITLE}”` });
  await expect
    .poll(() => app.evaluate<string>(`return document.querySelector(".task__edit-group textarea")?.value ?? "";`), { timeout: 15_000 })
    .toBe("Window seat, see [[Landing page]]\nNot on a Friday");
  await keep(app, testInfo, "title and description edited in place");
  await app.click({ role: "combobox", name: "Description" });
  await app.press(`${MOD}+End`);
  await app.type({ role: "combobox", name: "Description" }, " or Monday");
  await app.click({ role: "combobox", name: "Task title" });
  await app.press("End");
  await app.type({ role: "combobox", name: "Task title" }, " to Lisbon");
  await app.press("Enter");
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 15_000 })
    .toMatch(/^- \[ \] Book flights to Lisbon[^\n]*\n {2}Window seat, see \[\[Landing page\]\]\n {2}Not on a Friday or Monday\n/m);
});
