// SPDX-License-Identifier: AGPL-3.0-or-later
// Print and Save as PDF (R-3.6.52) in the production build and the desktop app: the system's
// print dialog is stubbed in the page (window.print), which records what the print view held
// when it was called, and the event it was called in: the dialog opens from the tap or key press
// itself (inside its handler, where `window.event` is that event; after an await it is gone, and
// Safari then asks first). The real dialog is the platform's own and is not driven here.
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

/** Replaces the print dialog: each call records the print view's text and the page's title. */
const STUB_PRINT = `
  window.__printed = [];
  window.print = () => {
    const view = document.querySelector('[data-testid="print-view"]');
    window.__printed.push({ text: view === null ? null : view.textContent, title: document.title, onlyView: view !== null && getComputedStyle(view).display === "none", event: window.event === undefined ? null : window.event.type });
  };
  return true;
`;
const PRINTED = "return window.__printed;";
/** The print view is prepared and loaded: a tap now opens the dialog at once. */
const PREPARED = `
  const view = document.querySelector('[data-testid="print-view"]');
  return view !== null && view.querySelector('[class*="--loading"]') === null && [...view.querySelectorAll("img")].every((img) => img.complete);
`;

interface Printed {
  readonly text: string | null;
  readonly title: string;
  /** Hidden on screen: the print view is only on paper. */
  readonly onlyView: boolean;
  /** The event the dialog was opened in; null when it was not opened from one. */
  readonly event: string | null;
}

test("R-3.6.52: Print from a note's … menu shows the note in the print view and opens the dialog", async ({ launch }) => {
  const { app, consoleErrors } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.evaluate(STUB_PRINT);
  await app.click({ role: "button", name: "More for this note" });
  // Opening the menu prepares the print (Mod pressed before it, too); a user's move to the item gives it this time.
  await expect.poll(() => app.evaluate<boolean>(PREPARED), { timeout: 10_000 }).toBe(true);
  await app.click({ role: "menuitem", name: "Print…" });
  // Within the click: called before the click returned, in its handler.
  const [printed, ...more] = await app.evaluate<Printed[]>(PRINTED);
  expect(more).toEqual([]);
  expect(printed?.event).toBe("click");
  expect(printed?.text).toContain("Landing page");
  expect(printed?.text).toMatch(/Printed /);
  expect(printed?.title).toBe("Landing page");
  expect(printed?.onlyView).toBe(true);
  // Mod+P prints the same, from the key press itself (the print is still the one prepared).
  await app.press(`${MOD}+p`);
  await expect.poll(() => app.evaluate<Printed[]>(PRINTED), { timeout: 10_000 }).toHaveLength(2);
  const [, again] = await app.evaluate<Printed[]>(PRINTED);
  expect(again?.event).toBe("keydown");
  expect(again?.text).toContain("Landing page");
  expect(await app.exists({ role: "region", name: "Print" })).toBe(false);
  expect(consoleErrors).toEqual([]);
});

test("R-3.6.52: Save as PDF from a task list's … menu prints the list as shown", async ({ launch }) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.evaluate(STUB_PRINT);
  await app.click({ role: "button", name: "More for this list" });
  await expect.poll(() => app.evaluate<boolean>(PREPARED), { timeout: 10_000 }).toBe(true);
  await app.click({ role: "menuitem", name: "Save as PDF…" });
  const [printed] = await app.evaluate<Printed[]>(PRINTED);
  expect(printed?.event).toBe("click");
  expect(printed?.title).toBe("Inbox");
  expect(printed?.text).toContain("To do");
  expect(printed?.text).toContain("Buy a birthday present for Mia");
});

test("R-3.6.52: a print asked for right after an edit prints the edit, its dialog opened from a tap or key press", async ({ launch }) => {
  const { app, consoleErrors } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.evaluate(STUB_PRINT);
  await app.type({ role: "textbox", name: "Text of Landing page" }, " Added just before printing.");
  // At once: the print made before the edit is stale, so the dialog opens now only if the edited
  // one was ready in time; otherwise the bar says "Ready to print" and its Print opens it.
  await app.press(`${MOD}+p`);
  await expect
    .poll(async () => (await app.evaluate<Printed[]>(PRINTED)).length > 0 || (await app.exists({ role: "button", name: /^Print$/, within: { role: "region", name: "Print" } })), { timeout: 10_000 })
    .toBe(true);
  if ((await app.evaluate<Printed[]>(PRINTED)).length === 0) await app.click({ role: "button", name: /^Print$/, within: { role: "region", name: "Print" } });
  const [printed, ...more] = await app.evaluate<Printed[]>(PRINTED);
  expect(more).toEqual([]);
  expect(["click", "keydown"]).toContain(printed?.event);
  expect(printed?.text).toContain("Added just before printing.");
  expect(consoleErrors).toEqual([]);
});
