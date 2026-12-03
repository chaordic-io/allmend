// SPDX-License-Identifier: AGPL-3.0-or-later
// Print and Save as PDF (R-3.6.52). The view on screen that can be printed (the open note, the
// task list of a place) registers what it prints, per pane (R-3.6.107); "Print…", "Save as PDF…",
// the command palette and Mod+P print the active pane's. Printing mounts the print view (./PrintRoot.tsx, hidden on screen, the
// only thing on paper), waits for its images and diagrams, and opens the system's print dialog,
// which offers saving as PDF on every platform: the browser's on the web, and in the desktop shell
// the webview's (`window.print()`, which Tauri turns into the native print operation on macOS).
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
}

export interface PrintJob {
  readonly id: number;
  readonly content: PrintContent;
}

/** What each pane's view prints, by pane id. */
const printables = new Map<string, Printable>();
/** The active pane, while the panes are shown; null outside them. */
let printPane: string | null = null;
let job: PrintJob | null = null;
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

/** Registers what the view on screen prints while it is shown, for its pane; the latest view of a pane wins. */
export function useRegisterPrintable(value: Printable | null): void {
  const pane = usePane().id;
  useEffect(() => {
    if (value === null) return;
    printables.delete(pane);
    printables.set(pane, value);
    notify();
    return () => {
      if (printables.get(pane) !== value) return;
      printables.delete(pane);
      notify();
    };
  }, [value, pane]);
}

/** Makes pane `id` the one printing prints (the active pane, R-3.6.107); null outside the panes. */
export function setPrintPane(id: string | null): void {
  if (printPane === id) return;
  printPane = id;
  notify();
}

/** Whether the view on screen can be printed (its menus and the palette offer it). */
export function useCanPrint(): boolean {
  return useSyncExternalStore(subscribe, () => printable() !== null);
}

/** The print being shown in the print view, if any. */
export function usePrintJob(): PrintJob | null {
  return useSyncExternalStore(subscribe, () => job);
}

/** The print view, once it has drawn a job: ./PrintRoot.tsx calls it. */
const drawn = new Map<number, (root: HTMLElement) => void>();
export function printDrawn(id: number, root: HTMLElement): void {
  drawn.get(id)?.(root);
  drawn.delete(id);
}

/** How long printing waits for images, diagrams and embedded task lists to finish loading. */
export const SETTLE_LIMIT_MS = 10_000;

/** Resolves once nothing in `root` is loading (an image not yet decoded, a `--loading` block), or after the limit. */
export async function settle(root: HTMLElement, limitMs = SETTLE_LIMIT_MS): Promise<void> {
  const end = Date.now() + limitMs;
  const busy = () => root.querySelector('[class*="--loading"]') !== null || [...root.querySelectorAll("img")].some((img) => !img.complete);
  while (busy() && Date.now() < end) await new Promise((resolve) => setTimeout(resolve, 50));
}

/**
 * The system's print dialog. "closed" when the call returned once the dialog had closed (browsers,
 * and the desktop webview on Linux and Windows); "open" when it returned a promise, which Tauri's
 * macOS override resolves as soon as its print sheet is shown, not when it closes (wry
 * `print_with_options` runs the sheet without blocking).
 */
export async function openPrintDialog(): Promise<"closed" | "open"> {
  const target: { print(): unknown } = window;
  const returned = target.print();
  if (!(returned instanceof Promise)) return "closed";
  await returned;
  return "open";
}

/** Ends the shown print (after the dialog closed); with `id`, only that print. */
export function endPrint(id?: number): void {
  if (job === null || (id !== undefined && job.id !== id)) return;
  job = null;
  notify();
}

/**
 * Prints the view on screen: its content in the print view, then the print dialog. The page's
 * title is the print's while the dialog is open: it names the PDF a "Save as PDF" writes. False
 * when nothing on screen can be printed.
 */
export async function startPrint(): Promise<boolean> {
  const source = printable();
  if (source === null) return false;
  const content = await source.prepare();
  jobs += 1;
  const id = jobs;
  const root = new Promise<HTMLElement>((resolve) => drawn.set(id, resolve));
  job = { id, content };
  notify();
  await settle(await root);
  const title = document.title;
  document.title = content.title;
  const done = () => {
    document.title = title;
    endPrint(id);
  };
  let dialog: "closed" | "open" = "closed";
  try {
    dialog = await openPrintDialog();
  } finally {
    // Closed: the print view goes now, also where no `afterprint` comes, so it never stands in
    // for the page in a later print from the browser's menu. Still open (macOS): the sheet prints
    // from the live page, so the view and the title stay until `afterprint`; a later print
    // replaces the job anyway.
    if (dialog === "closed") done();
    else window.addEventListener("afterprint", done, { once: true });
  }
  return true;
}
