// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's notes through the real core (docs/proposals/task-comments-and-notes.md step 3; product
// owner, 2026-12-06: "when adding a task, and/or in the context menu: an easy way to
// attach/create notes that the task links to"): `[[` in the "Add task" field completes a link
// kept in the title (R-3.6.161); "Link a note…" in a task's right-click menu adds the note to its
// `Context:` list (R-3.6.159, R-3.1.72); the opened task shows it as an attached card, and Attach,
// New note makes a note titled after the task, linked into the list, and opens it (R-3.6.160;
// decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list, which moved both
// from the Context section to the description's Attach menu and cards).
// Screenshots for the visual check.
import { keep, rightClickRow } from "./app";
import { expect, test } from "./fixtures";

const TASK = "Renew passport";


test("R-3.6.159 to R-3.6.161: a task's notes: [[ in Add task, Link a note… and New note for this task", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "treeitem", name: new RegExp(TASK) });

  // `[[` in the Add task field offers the vault's notes; picking one completes the link, which the
  // title keeps as typed.
  await app.click({ role: "button", name: "Add task" });
  const field = { role: "combobox", name: "New task" } as const;
  await app.waitFor(field);
  await app.type(field, "Read [[Land");
  await app.waitFor({ role: "option", name: /^Landing page/, within: { role: "listbox", name: "Notes to link" } }, 15_000);
  await keep(app, testInfo, "add task link suggestions");
  // Suggestions are in path order (R-3.2.24): AGENTS.md ("Working in this vault") links Landing
  // page in its text and comes first, so the journey picks the note by name.
  await app.click({ role: "option", name: /^Landing page/, within: { role: "listbox", name: "Notes to link" } });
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
  // The dialog closes once the write's refresh is done, which can be a moment after the file has
  // it (TaskNotes.tsx: `apply`, then `onClose`): waited for, never read at once (WebKit raced it).
  await expect.poll(() => app.exists(dialog), { timeout: 10_000 }).toBe(false);

  // The opened task shows it as an attached card, and Attach, New note makes the task's note,
  // links it and opens it.
  await app.hover({ role: "treeitem", name: new RegExp(TASK) });
  await app.click({ role: "button", name: `Details of “${TASK}”` });
  const attached = { role: "list", name: "Attached" } as const;
  await app.waitFor({ role: "link", name: /^Landing page/, within: attached }, 15_000);
  await keep(app, testInfo, "attached note in the opened task");
  await app.click({ role: "button", name: "Attach" });
  await app.click({ role: "menuitem", name: "New note" });
  await expect.poll(() => app.hash(), { timeout: 10_000 }).toBe("#/notes/Renew%20passport.md");
  await expect.poll(() => vault.read("Renew passport.md"), { timeout: 10_000 }).toBe("# Renew passport\n");
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 10_000 })
    .toMatch(/^- \[ \] Renew passport [^\n]*\n {2}Context:\n {4}- \[\[Landing page\]\]\n {4}- \[\[Renew passport\]\]\n/m);
  await keep(app, testInfo, "new note for this task");
});
