// SPDX-License-Identifier: AGPL-3.0-or-later
// The end-to-end journeys talk to the app through this interface, so the same spec runs
// against the desktop app (tauri-driver, WebDriver) and the web build (Playwright). Elements are
// found by role and accessible name, as a user finds them.
import { writeFileSync } from "node:fs";
import type { TestInfo } from "@playwright/test";

export interface Target {
  /** By ARIA role (or the role an element's tag implies) and accessible name. */
  readonly role: string;
  readonly name: string | RegExp;
  /** Only inside the first element found by this role and name: for a name that is on the page twice. */
  readonly within?: { readonly role: string; readonly name: string | RegExp };
}

export interface AppDriver {
  /** Which kind of client this is: the desktop shell, or a browser. */
  readonly kind: "desktop" | "web";
  click(target: Target): Promise<void>;
  /** Clicks with the mouse at a point of the page (CSS pixels from the viewport's top left), for
   * what has no role of its own, such as a highlighted phrase behind a field (R-3.6.18). */
  clickAt(x: number, y: number): Promise<void>;
  /**
   * Drags with the main mouse button through `points` (CSS pixels from the viewport's top left):
   * down at the first, a move to each next one `stepMs` apart, up at the last. For what is
   * dragged by hand, such as a resize handle (R-3.6.107).
   */
  drag(points: readonly { readonly x: number; readonly y: number }[], stepMs: number): Promise<void>;
  /** Moves the pointer over the element, as a user does before using what shows on hover. */
  hover(target: Target): Promise<void>;
  /** Moves the pointer to a point of the page (CSS pixels from the viewport's top left), no button down: hover over what has no role of its own. */
  moveAt(x: number, y: number): Promise<void>;
  /** Types into the element, as key presses. */
  type(target: Target, text: string): Promise<void>;
  /** Picks the option with this text in a `<select>`, as a user does. */
  select(target: Target, option: string): Promise<void>;
  /** Presses one key or chord, e.g. `q`, `Enter`, `Control+k`. */
  press(chord: string): Promise<void>;
  /** Waits until an element is present and visible; returns its text. */
  waitFor(target: Target, timeoutMs?: number): Promise<string>;
  /** Waits until some visible element's text matches. */
  waitForText(text: string | RegExp, timeoutMs?: number): Promise<void>;
  /** Whether an element is there now (no waiting). */
  exists(target: Target): Promise<boolean>;
  /** Reloads the page, as the browser's or window's reload does; resolves once the new page has loaded. */
  reload(): Promise<void>;
  /** The page's address hash, e.g. `#/today`. */
  hash(): Promise<string>;
  /** The window as it looks now, as a PNG: for the visual check of UI work, attached to the report. */
  screenshot(): Promise<Buffer>;
  /**
   * Sets the window's (desktop) or the viewport's (web) size, for a journey that needs room for
   * two panes (R-3.6.107) or a phone's width (R-3.6.111) after the app has started.
   */
  resize(width: number, height: number): Promise<void>;
  /** Runs a script in the page; returns its JSON-able result. */
  evaluate<T>(script: string): Promise<T>;
  close(): Promise<void>;
}

/** Attaches the window as it looks now to the report, for the visual check. */
export async function shot(app: AppDriver, testInfo: TestInfo, name: string): Promise<void> {
  await testInfo.attach(name, { body: await app.screenshot(), contentType: "image/png" });
}

/** The device's today plus `offset` days as the app takes it (R-3.6.32): this machine's local date, YYYY-MM-DD. */
export function localDay(offset = 0): string {
  const day = new Date();
  day.setDate(day.getDate() + offset);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${String(day.getFullYear())}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

/** The template picker of "New note from template…" (R-3.6.104), from the notes tree's "+", once the tree shows the templates folder. */
export const TEMPLATE_PICKER = { role: "dialog", name: "New note from template" } as const;

/** Opens "New note from template…" from the notes tree's "+" and waits for its picker (R-3.6.104). */
export async function openTemplatePicker(app: AppDriver): Promise<void> {
  await showNotes(app);
  await app.waitFor({ role: "treeitem", name: "templates" }, 20_000);
  await app.click({ role: "button", name: "New note or folder" });
  await app.click({ role: "menuitem", name: "New note from template…" });
  await app.waitFor(TEMPLATE_PICKER, 15_000);
}

/** The phone bar's More, with or without its badge: "More", or "More 2 items need your attention" (R-3.6.171). */
export const MORE = /^More(\s|$)/;

/** The modifier the app uses for its shortcuts on this machine (R-3.6.3). */
export const MOD = process.platform === "darwin" ? "Meta" : "Control";

/** Runs one of the one field's commands by its label (R-3.6.54). */
export async function runCommand(app: AppDriver, words: string, label: string): Promise<void> {
  // From its button: in a note's text Mod+K is "Link to…" (R-3.6.98).
  await app.click({ role: "button", name: "Search or type a command" });
  await app.type({ role: "combobox", name: "Search or type a command" }, `>${words}`);
  await app.click({ role: "option", name: label });
}

/** Shows the sidebar's Notes tab, with the notes tree (R-3.6.1, R-3.6.41). */
export async function showNotes(app: AppDriver): Promise<void> {
  await app.click({ role: "tab", name: "Notes" });
}

/** Shows the sidebar's Tasks tab (R-3.6.1): opening a note switches the sidebar to Notes. */
export async function showTasks(app: AppDriver): Promise<void> {
  await app.click({ role: "tab", name: "Tasks" });
}

/** Opens a note from the notes tree in the sidebar (R-3.6.41), once the tree lists it, and waits for its text. */
export async function openNote(app: AppDriver, title: string): Promise<void> {
  await showNotes(app);
  await app.waitFor({ role: "treeitem", name: title }, 20_000);
  await app.click({ role: "treeitem", name: title });
  await app.waitFor({ role: "textbox", name: `Text of ${title}` }, 15_000);
}

/** Opens a note from the notes tree in the sidebar (R-3.6.41) and puts the cursor at its end. */
export async function openNoteAtEnd(app: AppDriver, title: string): Promise<void> {
  await showNotes(app);
  await app.click({ role: "treeitem", name: title });
  await app.click({ role: "textbox", name: `Text of ${title}` });
  await app.press(`${MOD}+End`);
}

/**
 * A script that stands in for the system's file dialog: when the app opens the picker (a click on
 * its file input), the input gets the file through a DataTransfer and fires `change` on a later
 * task, as the dialog does once a file is chosen (never inside `click()`, which a real dialog
 * returns from first). The native dialog itself can't be driven by WebDriver or
 * Playwright alike; everything from the button to the core is the app's own path.
 */
export function pickOnNextDialog(base64: string, name: string, type: string): string {
  return `
    const bytes = Uint8Array.from(atob(${JSON.stringify(base64)}), (c) => c.charCodeAt(0));
    const original = HTMLInputElement.prototype.click;
    HTMLInputElement.prototype.click = function () {
      if (this.type !== "file") return original.call(this);
      HTMLInputElement.prototype.click = original;
      // On a later task, as from the real dialog: click() returns before the choice arrives, so
      // the handler that opened the picker has finished (and React has rendered what it set)
      // when change fires.
      setTimeout(() => {
        const transfer = new DataTransfer();
        transfer.items.add(new File([bytes], ${JSON.stringify(name)}, { type: ${JSON.stringify(type)} }));
        this.files = transfer.files;
        this.dispatchEvent(new Event("change", { bubbles: true }));
      }, 0);
    };
    return true;
  `;
}

/** The window as it looks now: attached to the report, and kept as a file beside the test's results. */
export async function keep(app: AppDriver, testInfo: TestInfo, name: string): Promise<void> {
  await shot(app, testInfo, name);
  writeFileSync(testInfo.outputPath(`${name.replaceAll(" ", "-")}.png`), await app.screenshot());
}

/** Opens the Inbox and waits for the task row whose name has `title`. */
export async function showInboxTask(app: AppDriver, title: string): Promise<void> {
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "treeitem", name: new RegExp(title) });
}

/** Right-clicks the task row titled `title` at (`x`, `y`), or at its title's start; the point it used. */
export async function rightClickRow(app: AppDriver, title: string, at?: { readonly x: number; readonly y: number }): Promise<{ x: number; y: number }> {
  return app.evaluate<{ x: number; y: number }>(
    `var el = Array.prototype.find.call(document.querySelectorAll("[role=tree] .task__title-text"), function (e) { return e.textContent.trim() === ${JSON.stringify(title)}; });
     var r = el.getBoundingClientRect();
     var p = ${JSON.stringify(at ?? null)} || { x: Math.round(r.left + 24), y: Math.round(r.top + r.height / 2) };
     el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, button: 2, clientX: p.x, clientY: p.y }));
     return p;`,
  );
}
