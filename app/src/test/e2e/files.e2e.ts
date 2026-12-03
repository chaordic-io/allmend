// SPDX-License-Identifier: AGPL-3.0-or-later
// Files in the notes tree through the real core (R-3.6.62 to R-3.6.64, R-3.10.25, R-3.10.26;
// docs/decisions/2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t.md): a PDF
// beside its notes opens as a page, a file renamed from the tree takes its link along, and a file
// picked with "Add file…" lands in the folder.
import { MOD, pickOnNextDialog, showNotes, type AppDriver } from "./app";
import { expect, test } from "./fixtures";
import { plainPdf } from "../fixtures/pdfs";

/** Text as base64, as the picker stand-in takes a file's bytes. */
const text = (s: string) => Buffer.from(s).toString("base64");

/** Opens the Notes tab, waits for the folder `Docs` written beside the app and opens it, then opens `agenda.pdf` in it. */
async function openAgenda(app: AppDriver): Promise<void> {
  await showNotes(app);
  // The web client takes in outside changes every few seconds (R-3.12.2).
  await app.waitFor({ role: "treeitem", name: "Docs" }, 15_000);
  await app.click({ role: "treeitem", name: "Docs" });
  await app.click({ role: "treeitem", name: "agenda.pdf" });
}

test("R-3.6.62, R-3.6.63: a PDF beside its notes shows in the tree and opens as a page", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.writeBytes("Docs/agenda.pdf", Buffer.from(plainPdf(2)).toString("base64"));
  await vault.write("Docs/Minutes.md", "# Minutes\n\nSee ![[Docs/agenda.pdf]]\n");
  await openAgenda(app);
  await app.waitFor({ role: "heading", name: "agenda.pdf" });
  await app.waitFor({ role: "img", name: "Page 2 of 2" });
  expect(await app.exists({ role: "button", name: app.kind === "desktop" ? "Open in system viewer" : "Download" })).toBe(true);
  // Linked from: the note, which opens.
  await app.click({ role: "link", name: "Minutes" });
  await app.waitFor({ role: "textbox", name: "Text of Minutes" });
});

test("R-3.6.62, R-3.10.25: a file renamed from the tree takes the link to it along", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.writeBytes("Docs/agenda.pdf", Buffer.from(plainPdf(1)).toString("base64"));
  await vault.write("Plans.md", "# Plans\n\n![[Docs/agenda.pdf]] and [the agenda](Docs/agenda.pdf)\n");
  await openAgenda(app);
  await app.press("F2");
  await app.press(`${MOD}+a`);
  await app.type({ role: "textbox", name: "Name" }, "Agenda 2026.pdf");
  await app.press("Enter");
  await expect.poll(() => vault.read("Plans.md"), { timeout: 10_000 }).toBe("# Plans\n\n![[Docs/Agenda 2026.pdf]] and [the agenda](Docs/Agenda%202026.pdf)\n");
  // R-3.10.25 rewrites the links first, then renames the file (one storage rename): for a moment
  // the links are new and the file is still at its old name, so its move is waited for too.
  await expect.poll(() => vault.readIfThere("Docs/agenda.pdf"), { timeout: 10_000 }).toBeNull();
  expect(await vault.readIfThere("Docs/Agenda 2026.pdf")).toMatch(/^%PDF-/);
  await app.waitFor({ role: "treeitem", name: "Agenda 2026.pdf" });
  // The open page followed the file.
  await app.waitFor({ role: "heading", name: "Agenda 2026.pdf" });
});

test("R-3.6.64, R-3.10.26: Add file… in a folder's menu puts the picked file into that folder", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.write("Docs/readme.txt", "read me\n");
  await showNotes(app);
  await app.waitFor({ role: "treeitem", name: "Docs" }, 15_000);
  await app.click({ role: "treeitem", name: "Docs" });
  await app.press("Shift+F10");
  await app.evaluate(pickOnNextDialog(text("call the plumber\n"), "todo.txt", "text/plain"));
  await app.click({ role: "menuitem", name: "Add file…" });
  await expect.poll(() => vault.readIfThere("Docs/todo.txt"), { timeout: 10_000 }).toBe("call the plumber\n");
  await app.waitForText("Added todo.txt to Docs");
  await app.waitFor({ role: "treeitem", name: "todo.txt" });
  // A name already in the folder is refused, never overwritten.
  await app.click({ role: "treeitem", name: "Docs" });
  await app.press("Shift+F10");
  await app.evaluate(pickOnNextDialog(text("something else\n"), "todo.txt", "text/plain"));
  await app.click({ role: "menuitem", name: "Add file…" });
  await app.waitForText(/^Couldn’t add todo\.txt:/);
  expect(await vault.read("Docs/todo.txt")).toBe("call the plumber\n");
});
