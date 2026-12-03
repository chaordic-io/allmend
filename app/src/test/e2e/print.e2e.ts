// SPDX-License-Identifier: AGPL-3.0-or-later
// Print and Save as PDF (R-3.6.52) in the production build and the desktop app: the system's
// print dialog is stubbed in the page (window.print), which records what the print view held
// when it was called. The real dialog is the platform's own and is not driven here.
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";

/** Replaces the print dialog: each call records the print view's text and the page's title. */
const STUB_PRINT = `
  window.__printed = [];
  window.print = () => {
    const view = document.querySelector('[data-testid="print-view"]');
    window.__printed.push({ text: view === null ? null : view.textContent, title: document.title, onlyView: view !== null && getComputedStyle(view).display === "none" });
  };
  return true;
`;
const PRINTED = "return window.__printed;";

interface Printed {
  readonly text: string | null;
  readonly title: string;
  /** Hidden on screen: the print view is only on paper. */
  readonly onlyView: boolean;
}

test("R-3.6.52: Print from a note's … menu shows the note in the print view and opens the dialog", async ({ launch }) => {
  const { app, consoleErrors } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.evaluate(STUB_PRINT);
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "Print…" });
  await expect.poll(() => app.evaluate<Printed[]>(PRINTED), { timeout: 10_000 }).toHaveLength(1);
  const [printed] = await app.evaluate<Printed[]>(PRINTED);
  expect(printed?.text).toContain("Landing page");
  expect(printed?.text).toMatch(/Printed /);
  expect(printed?.title).toBe("Landing page");
  expect(printed?.onlyView).toBe(true);
  // Mod+P prints the same.
  await app.press(`${MOD}+p`);
  await expect.poll(() => app.evaluate<Printed[]>(PRINTED), { timeout: 10_000 }).toHaveLength(2);
  expect(consoleErrors).toEqual([]);
});

test("R-3.6.52: Save as PDF from a task list's … menu prints the list as shown", async ({ launch }) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.evaluate(STUB_PRINT);
  await app.click({ role: "button", name: "More for this list" });
  await app.click({ role: "menuitem", name: "Save as PDF…" });
  await expect.poll(() => app.evaluate<Printed[]>(PRINTED), { timeout: 10_000 }).toHaveLength(1);
  const [printed] = await app.evaluate<Printed[]>(PRINTED);
  expect(printed?.title).toBe("Inbox");
  expect(printed?.text).toContain("To do");
  expect(printed?.text).toContain("Buy a birthday present for Mia");
});
