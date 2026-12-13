// SPDX-License-Identifier: AGPL-3.0-or-later
// Task descriptions through the real core (R-3.6.167; docs/proposals/task-description-ux.md;
// decision 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o): "Add task"
// shows the title alone until "Description" is pressed, the row shows the description's first
// line, a task edited in place is the box adding shows, filled in, and the opened task shows the description
// as text, edited with "Edit" and saved with Save; Attach, Note… attaches a note to the task's
// `Context:` list and shows it as a card (R-3.6.39; decision
// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list). Screenshots for the
// visual check.
import { keep, MOD } from "./app";
import { expect, test } from "./fixtures";

const TITLE = "Book flights";

/**
 * In the open task box (`box`: `.add-task` or `.task-edit`), how far the primary button's right
 * edge is from the title field's, in pixels, and whether a status button is in it: the boxes have
 * none, so Cancel and Save line up under the field (product owner 2026-12-13; decision
 * 2026-12-13-the-task-boxes-have-no-status-button-the-row-s-menu-sets-it).
 */
const boxLayout = (box: string) =>
  `const form = document.querySelector(${JSON.stringify(box)}); const field = form.querySelector("input"); const save = form.querySelector(".add-task__actions .button--primary");
   return { off: Math.round(Math.abs(field.getBoundingClientRect().right - save.getBoundingClientRect().right)), status: form.querySelector(".capture__status") !== null };`;

test("R-3.6.167: add a task with a description on request, read it in the opened task, edit it there", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "button", name: "Add task" });
  await app.type({ role: "combobox", name: "New task" }, TITLE);
  expect(await app.evaluate<{ off: number; status: boolean }>(boxLayout(".add-task"))).toEqual({ off: 0, status: false });
  await keep(app, testInfo, "add task, title only");
  // "Description" opens the box, with focus in it; Enter there starts a new line, a blank one is dropped.
  await app.click({ role: "button", name: "Description" });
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
      `const row = [...document.querySelectorAll("[role=treeitem]")].find((r) => r.querySelector(".task__title-text")?.textContent.startsWith(${JSON.stringify(TITLE)})); return row?.querySelector(".task__description")?.textContent ?? "";`,
    );
  await expect.poll(line, { timeout: 15_000 }).toBe("Window seat, see Landing page");
  await keep(app, testInfo, "row with its description line");

  // Edited in place: the box adding shows, filled in (decision
  // 2026-12-13-editing-a-task-in-a-list-opens-the-same-box-as-adding-one-fi): the title, the
  // description loaded into its box, Cancel and Save. Focus leaving keeps it open, what was typed
  // kept; Enter in the title saves; the description, unchanged, is not written.
  await app.click({ role: "button", name: `Edit “${TITLE}”` });
  await expect
    .poll(() => app.evaluate<string>(`return document.querySelector(".task-edit textarea")?.value ?? "";`), { timeout: 15_000 })
    .toBe("Window seat, see [[Landing page]]\nNot on a Friday");
  await app.waitFor({ role: "button", name: "Save" });
  expect(await app.evaluate<{ off: number; status: boolean }>(boxLayout(".task-edit"))).toEqual({ off: 0, status: false });
  await app.press("End");
  await app.type({ role: "combobox", name: "Task title" }, " to Lisbon");
  await keep(app, testInfo, "task edited in place");
  await app.evaluate<null>("document.activeElement.blur(); return null;");
  await expect.poll(() => app.evaluate<string>(`return document.querySelector(".task-edit input")?.value ?? "";`)).toBe(`${TITLE} to Lisbon`);
  await app.click({ role: "combobox", name: "Task title" });
  await app.press("Enter");
  await expect.poll(() => app.evaluate<number>(`return document.querySelectorAll(".task-edit").length;`), { timeout: 15_000 }).toBe(0);
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 15_000 })
    .toMatch(/^- \[ \] Book flights to Lisbon[^\n]*\n {2}Window seat, see \[\[Landing page\]\]\n {2}Not on a Friday\n/m);

  // The opened task reads the description as text; "Edit" opens the box, Save writes it.
  await app.click({ role: "button", name: `Details of “${TITLE} to Lisbon”` });
  const shown = () => app.evaluate<string>(`return document.querySelector(".detail__description-text")?.textContent ?? "";`);
  await expect.poll(shown, { timeout: 15_000 }).toContain("Not on a Friday");
  await keep(app, testInfo, "opened task with its description read");
  await app.click({ role: "button", name: "Edit" });
  await expect.poll(() => app.evaluate<string>("return document.activeElement.getAttribute('aria-label');")).toBe("Description");
  await app.press(`${MOD}+End`);
  await app.type(box, " or Monday");
  await keep(app, testInfo, "opened task with its description edited");
  await app.click({ role: "button", name: "Save" });
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 15_000 })
    .toMatch(/^- \[ \] Book flights to Lisbon[^\n]*\n {2}Window seat, see \[\[Landing page\]\]\n {2}Not on a Friday or Monday\n/m);
  await expect.poll(shown, { timeout: 15_000 }).toContain("Not on a Friday or Monday");

  // Attach, Note…: the note goes into the task's `Context:` list, the text untouched, and shows as
  // a card under "Attached"; the row counts it.
  await app.click({ role: "button", name: "Attach" });
  await app.click({ role: "menuitem", name: "Note…" });
  await app.type({ role: "combobox", name: "Find a note" }, "Landing");
  await app.waitFor({ role: "option", name: /^Landing page/u });
  await app.press("Enter");
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 15_000 })
    .toMatch(/^- \[ \] Book flights to Lisbon[^\n]*\n {2}Window seat, see \[\[Landing page\]\]\n {2}Not on a Friday or Monday\n {2}Context:\n {4}- \[\[Landing page\]\]\n/m);
  const cards = () => app.evaluate<string>(`return [...document.querySelectorAll(".attached-card__name")].map((n) => n.textContent).join("|");`);
  await expect.poll(cards, { timeout: 15_000 }).toBe("Landing page");
  await keep(app, testInfo, "opened task with an attached note");
});
