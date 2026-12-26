// SPDX-License-Identifier: AGPL-3.0-or-later
// Print and Save as PDF (R-3.6.52). The view on screen that can be printed (the open note, the
// task list of a place) registers what it prints, per pane (R-3.6.107); "Print…", "Save as PDF…",
// the command palette and Mod+P print the active pane's. The print view (./PrintRoot.tsx, hidden
// on screen, the only thing on paper while a print is made) is prepared ahead, when the user shows
// the intent to print, so the tap itself opens the system's print dialog (Safari asks first when
// `window.print()` comes after an await; an iOS home-screen web app opens none, ./homeScreen.ts). The dialog offers
// saving as PDF on every platform: the browser's on the web, and in the desktop shell the
// webview's (`window.print()`, which Tauri turns into the native print operation on macOS).
import { useEffect, useSyncExternalStore, type ReactNode } from "react";
import { usePane } from "../layout/pane";

/** What a print shows: its header and its body. */
export interface PrintContent {
  /** The note's title or the list's name. */
  readonly title: string;
  /** The vault (or vaults) it is from. */
  readonly vault: string;
  /** What the header says besides (a task list's status choice: "To do", "Done", "All"). */
  readonly subtitle?: string;
  readonly body: ReactNode;
}

/** A view that can be printed: makes its content as it is when printing starts. */
export interface Printable {
  readonly prepare: () => Promise<PrintContent>;
  /**
   * A cheap value (or array of values, compared one by one) that changes whenever what `prepare`
   * makes would change: a note's text. Without it the printable itself stands for its content (a
   * view makes a new one when its content changes).
   */
  readonly version?: () => unknown;
}

export interface PrintJob {
  readonly id: number;
  readonly content: PrintContent;
}

/** What a print asks of the user in its bar: wait, print now, or go to Safari. */
export type PrintAsk = "preparing" | "ready" | "homeScreen";

/** The print view's content, prepared ahead for what is on screen. */
interface Prepared {
  readonly job: PrintJob;
  readonly source: Printable;
  readonly version: unknown;
  root: HTMLElement | null;
  /** Its images, diagrams and embeds have loaded (or the limit passed: `timedOut`). */
  settled: boolean;
  timedOut: boolean;
}

/** A `prepare` under way. */
interface Preparing {
  readonly source: Printable;
  readonly version: unknown;
}

/** What each pane's view prints, by pane id. */
const printables = new Map<string, Printable>();
/** The active pane, while the panes are shown; null outside them. */
let printPane: string | null = null;
let prepared: Prepared | null = null;
let preparing: Preparing | null = null;
/** The print dialog is open: the print view and the page's title are the print's until it closes. */
let printing = false;
let ask: PrintAsk | null = null;
/** Who hears why a print the user asked for (`ask` "preparing") can't be made. */
let asker: ((error: unknown) => void) | null = null;
let jobs = 0;
const listeners = new Set<() => void>();
const notify = () => {
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

/** What prints now: the active pane's view; outside the panes, the latest view registered. */
function printable(): Printable | null {
  if (printPane !== null) return printables.get(printPane) ?? null;
  return [...printables.values()].at(-1) ?? null;
}

const versionOf = (source: Printable): unknown => source.version?.();
/** Two versions are the same: equal values, or arrays of equal values. */
function sameVersion(a: unknown, b: unknown): boolean {
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((value, i) => Object.is(value, b[i]));
  return Object.is(a, b);
}

/**
 * What is on screen changed (another note, a pane without one, a list's new data): a print view
 * made for something else goes, and a print the user waits for is made for what is shown now (or,
 * with nothing to print, its bar closes).
 */
function dropStale(): void {
  const shown = printable();
  if (!printing && prepared !== null && prepared.source !== shown) {
    prepared = null;
    notify();
  }
  if (ask !== "preparing" && ask !== "ready") return;
  if (shown === null) {
    ask = null;
    asker = null;
    notify();
    return;
  }
  if (ask === "ready" && readyFor(shown) !== null) return;
  if (ask === "ready") {
    ask = "preparing";
    notify();
  }
  prime(shown);
}

/** Registers what the view on screen prints while it is shown, for its pane; the latest view of a pane wins. */
export function useRegisterPrintable(value: Printable | null): void {
  const pane = usePane().id;
  useEffect(() => {
    if (value === null) return;
    printables.delete(pane);
    printables.set(pane, value);
    notify();
    dropStale();
    return () => {
      if (printables.get(pane) !== value) return;
      printables.delete(pane);
      notify();
      dropStale();
    };
  }, [value, pane]);
}

/** Makes pane `id` the one printing prints (the active pane, R-3.6.107); null outside the panes. */
export function setPrintPane(id: string | null): void {
  if (printPane === id) return;
  printPane = id;
  notify();
  dropStale();
}

/** Whether the view on screen can be printed (its menus and the palette offer it). */
export function useCanPrint(): boolean {
  return useSyncExternalStore(subscribe, () => printable() !== null);
}

/** The print in the print view, if any: prepared ahead, or being printed. */
export function usePrintJob(): PrintJob | null {
  return useSyncExternalStore(subscribe, () => prepared?.job ?? null);
}

/** What the print bar asks, if anything (./PrintRoot.tsx shows it). */
export function usePrintAsk(): PrintAsk | null {
  return useSyncExternalStore(subscribe, () => ask);
}

/** How long printing waits for images, diagrams and embedded task lists to finish loading. */
export const SETTLE_LIMIT_MS = 10_000;

/** Whether something in `root` is still loading: an image not yet decoded, a `--loading` block. */
const busy = (root: HTMLElement) => root.querySelector('[class*="--loading"]') !== null || [...root.querySelectorAll("img")].some((img) => !img.complete);

/** Resolves once nothing in `root` is loading, true; false when the limit passed first. */
export async function settle(root: HTMLElement, limitMs = SETTLE_LIMIT_MS): Promise<boolean> {
  const end = Date.now() + limitMs;
  while (busy(root)) {
    if (Date.now() >= end) return false;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  return true;
}

/** `p` is what `source` would print now. */
const current = (p: Prepared, source: Printable) => p.source === source && sameVersion(p.version, versionOf(source));

/** The prepared print, when it can go to the dialog at once: it is current and nothing in it is loading. */
function readyFor(source: Printable | null): Prepared | null {
  const p = prepared;
  return source !== null && p !== null && current(p, source) && p.settled && p.root !== null && (p.timedOut || !busy(p.root)) ? p : null;
}

/** Waits for the prepared view's images and diagrams; a waiting request then asks to print. */
function settlePrepared(p: Prepared, root: HTMLElement): void {
  p.root = root;
  p.settled = false;
  void settle(root).then((settled) => {
    if (prepared !== p || p.root !== root) return;
    p.settled = true;
    p.timedOut = !settled;
    if (ask !== "preparing") return;
    const source = printable();
    if (readyFor(source) !== null) {
      ask = "ready";
      notify();
    } else if (source !== null) {
      // Changed while it loaded (the note was edited): prepared again.
      prime(source);
    }
  });
}

/** The print view has drawn job `id` in `root`: ./PrintRoot.tsx calls it. */
export function printDrawn(id: number, root: HTMLElement): void {
  if (prepared?.job.id === id) settlePrepared(prepared, root);
}

/**
 * Prepares the print view for what is on screen, unless it already shows it or is being made for
 * it: when the user shows the intent to print (./PrintRoot.tsx's `watchPrintIntent`) and when a
 * print is asked for. A failure while the user waits for the print is told to them; one nobody
 * asked for is left unsaid (the request that follows tries again and says it).
 */
export function prime(source: Printable | null = printable()): void {
  if (source === null || printing) return;
  const version = versionOf(source);
  if (prepared !== null && current(prepared, source)) return;
  if (preparing !== null && preparing.source === source && sameVersion(preparing.version, version)) return;
  const making: Preparing = { source, version };
  preparing = making;
  source.prepare().then(
    (content) => {
      if (preparing !== making) return;
      preparing = null;
      if (printing) return;
      jobs += 1;
      prepared = { job: { id: jobs, content }, source, version, root: null, settled: false, timedOut: false };
      notify();
    },
    (error: unknown) => {
      if (preparing !== making) return;
      preparing = null;
      if (ask !== "preparing") return;
      const tell = asker;
      ask = null;
      asker = null;
      notify();
      tell?.(error);
    },
  );
}

/**
 * The system's print dialog. "closed" when the call returned once the dialog had closed (browsers,
 * and the desktop webview on Linux and Windows); "open" when it returned a promise, which Tauri's
 * macOS override resolves as soon as its print sheet is shown, not when it closes (wry
 * `print_with_options` runs the sheet without blocking). `window.print()` is called before this
 * returns, within the caller's task: the tap's own (Safari asks first otherwise).
 */
export async function openPrintDialog(): Promise<"closed" | "open"> {
  const target: { print(): unknown } = window;
  const returned = target.print();
  if (!(returned instanceof Promise)) return "closed";
  await returned;
  return "open";
}

/** The attribute that, while a print is made, makes the print view all there is on paper (styles.css). */
export const PRINTING_ATTRIBUTE = "data-printing";

/** Opens the dialog for the prepared print, synchronously; the title and the page are the print's until it closes. */
function printPrepared(p: Prepared, report: (error: unknown) => void): void {
  const title = document.title;
  document.title = p.job.content.title;
  document.documentElement.setAttribute(PRINTING_ATTRIBUTE, "");
  printing = true;
  ask = null;
  asker = null;
  const done = () => {
    document.title = title;
    document.documentElement.removeAttribute(PRINTING_ATTRIBUTE);
    printing = false;
    notify();
    dropStale();
  };
  openPrintDialog().then(
    (dialog) => {
      // Closed: the page is the app's again now, also where no `afterprint` comes, so the print
      // view never stands in for the page in a later print from the browser's menu. Still open
      // (macOS): the sheet prints from the live page, so the print stays until `afterprint`.
      if (dialog === "closed") done();
      else window.addEventListener("afterprint", done, { once: true });
    },
    (error: unknown) => {
      done();
      report(error);
    },
  );
  notify();
}

/**
 * Prints the view on screen (a tap on Print or Save as PDF, Mod+P, the print bar's Print): when its
 * print is prepared and loaded, the dialog opens now, inside the tap; otherwise it is prepared and
 * the print bar says "Ready to print" once it has loaded, its Print button opening the dialog. In
 * an iOS home-screen web app, where no dialog opens, the bar offers Safari instead. False when
 * nothing on screen can be printed.
 */
export function requestPrint(report: (error: unknown) => void, homeScreen: boolean): boolean {
  const source = printable();
  if (source === null) return false;
  if (homeScreen) {
    ask = "homeScreen";
    notify();
    return true;
  }
  if (printing) return true;
  const ready = readyFor(source);
  if (ready !== null) {
    printPrepared(ready, report);
    return true;
  }
  ask = "preparing";
  asker = report;
  notify();
  // Current but loading again (a query block's tasks reloading): waited for anew.
  if (prepared !== null && prepared.root !== null && prepared.settled && current(prepared, source)) settlePrepared(prepared, prepared.root);
  else prime(source);
  return true;
}

/** Closes the print bar. */
export function cancelPrint(): void {
  if (ask === null) return;
  ask = null;
  asker = null;
  notify();
}

/**
 * What shows the intent to print, so the print is prepared before the tap: the pointer over, or
 * the focus on, a "…" menu that offers Print (a note's, a task list's) or the command palette's
 * field; and Mod pressed (before Mod+P). Each prepares at most once per version of what is shown.
 */
export const PRINT_INTENT = ".note__more, .tasks__more, .palette__input";
const MOD_KEYS: ReadonlySet<string> = new Set(["Control", "Meta"]);

/** Listens for the intent to print while the app is shown; returns the cleanup. */
export function watchPrintIntent(): () => void {
  const onPointer = (event: Event) => {
    if (event.target instanceof Element && event.target.closest(PRINT_INTENT) !== null) prime();
  };
  const onKey = (event: KeyboardEvent) => {
    if (MOD_KEYS.has(event.key)) prime();
  };
  const pointer = ["pointerover", "pointerdown", "focusin"] as const;
  for (const type of pointer) document.addEventListener(type, onPointer, true);
  window.addEventListener("keydown", onKey, true);
  return () => {
    for (const type of pointer) document.removeEventListener(type, onPointer, true);
    window.removeEventListener("keydown", onKey, true);
  };
}

/** Whether the print on screen would open the dialog at once (its print prepared and loaded). */
export function printReady(): boolean {
  return readyFor(printable()) !== null;
}
