// The end-to-end journeys talk to the app through this interface, so the same spec runs
// against the desktop app (tauri-driver, WebDriver) and the web build (Playwright). Elements are
// found by role and accessible name, as a user finds them.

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
  /** Moves the pointer over the element, as a user does before using what shows on hover. */
  hover(target: Target): Promise<void>;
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
  /** Runs a script in the page; returns its JSON-able result. */
  evaluate<T>(script: string): Promise<T>;
  close(): Promise<void>;
}

/** The modifier the app uses for its shortcuts on this machine (R-3.6.3). */
export const MOD = process.platform === "darwin" ? "Meta" : "Control";

/** Shows the sidebar's Notes tab, with the notes tree (R-3.6.1, R-3.6.41). */
export async function showNotes(app: AppDriver): Promise<void> {
  await app.click({ role: "tab", name: "Notes" });
}

/** Shows the sidebar's Tasks tab (R-3.6.1): opening a note switches the sidebar to Notes. */
export async function showTasks(app: AppDriver): Promise<void> {
  await app.click({ role: "tab", name: "Tasks" });
}

/** Opens a note from the notes tree in the sidebar (R-3.6.41) and puts the cursor at its end. */
export async function openNoteAtEnd(app: AppDriver, title: string): Promise<void> {
  await showNotes(app);
  await app.click({ role: "treeitem", name: title });
  await app.click({ role: "textbox", name: `Text of ${title}` });
  await app.press(`${MOD}+End`);
}
