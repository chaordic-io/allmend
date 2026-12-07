// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's comments through the real core (docs/proposals/task-comments-and-notes.md step 4;
// product owner, 2026-12-06: "adding comments to a task ... a good way to record the outcome for
// agents"): "Comment…" in a task's right-click menu opens its details with the focus in the add box
// (R-3.6.164); a comment of two lines with a `[[` link goes into the task's `Comments:` list as the
// app's (R-3.6.162, R-3.1.89); the app's own comment is edited and deleted, the list going with it
// (R-3.6.163). Screenshots for the visual check.
import { keep, MOD, rightClickRow, showInboxTask } from "./app";
import { expect, test } from "./fixtures";

const TASK = "Renew passport";
/** A comment's bullet as the core writes it: the vault's local time, the app as its author. */
const BULLET = String.raw`- \d{4}-\d{2}-\d{2} \d{2}:\d{2} app: `;

test("R-3.6.162 to R-3.6.164: comment on a task from its menu, edit and delete it", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await showInboxTask(app, TASK);

  // "Comment…" opens the details, the add box ready to type in.
  await rightClickRow(app, TASK);
  await app.click({ role: "menuitem", name: "Comment…" });
  const comments = { role: "region", name: "Comments" } as const;
  const box = { role: "combobox", name: "Add a comment", within: comments } as const;
  await app.waitFor(box, 15_000);
  await expect.poll(() => app.evaluate<string>("return document.activeElement.tagName;")).toBe("TEXTAREA");

  // Enter starts a new line; `[[` offers the vault's notes, and picking one completes the link.
  await app.type(box, "Booked an appointment");
  await app.press("Enter");
  await app.type(box, "for Friday, see [[Land");
  await app.waitFor({ role: "option", name: /^Landing page/, within: { role: "listbox", name: "Notes to link" } }, 15_000);
  await keep(app, testInfo, "comment link suggestions");
  // Suggestions are in path order (R-3.2.24): AGENTS.md ("Working in this vault") links Landing
  // page in its text and comes first, so the journey picks the note by name.
  await app.click({ role: "option", name: /^Landing page/, within: { role: "listbox", name: "Notes to link" } });
  await expect.poll(() => app.evaluate<string>("return document.activeElement.value;")).toBe("Booked an appointment\nfor Friday, see [[Landing page]]");
  // Ctrl/Cmd+Enter adds it, in the file under the task, two lines.
  await app.press(`${MOD}+Enter`);
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 10_000 })
    .toMatch(new RegExp(String.raw`^- \[ \] Renew passport @due\(2027-01-15\)[^\n]*\n {2}Comments:\n {4}${BULLET}Booked an appointment\n {6}for Friday, see \[\[Landing page\]\]\n`, "m"));
  // The thread shows it as the app's own, its link a link.
  await app.waitFor({ role: "link", name: /Landing page/, within: comments }, 15_000);
  await app.waitFor({ role: "button", name: /^Edit your comment from /, within: comments });
  await keep(app, testInfo, "comment in the detail panel");

  // Edit: the text as it is, with more at its end; Save writes it in place.
  await app.click({ role: "button", name: /^Edit your comment from /, within: comments });
  const edit = { role: "combobox", name: "Edit your comment", within: comments } as const;
  await app.waitFor(edit);
  await app.press("End");
  await app.type(edit, " (moved to Monday)");
  await app.click({ role: "button", name: "Save", within: comments });
  await expect
    .poll(() => vault.read("Inbox.md"), { timeout: 10_000 })
    .toMatch(new RegExp(String.raw`\n {2}Comments:\n {4}${BULLET}Booked an appointment\n {6}for Friday, see \[\[Landing page\]\] \(moved to Monday\)\n`));

  // Delete: the comment goes, and the list with its only comment; the toast offers Undo.
  await app.click({ role: "button", name: /^Delete your comment from /, within: comments });
  await app.waitForText("Comment deleted.", 10_000);
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 10_000 }).not.toContain("Comments:");
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[ \] Renew passport @due\(2027-01-15\)[^\n]*\n- \[ \] Renew the domain/m);
  await app.waitFor({ role: "region", name: "Comments" });
  await app.waitForText("No comments yet.", 10_000);
  await keep(app, testInfo, "comment deleted");
});
