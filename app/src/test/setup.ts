// SPDX-License-Identifier: AGPL-3.0-or-later
// Test setup: DOM matchers, cleanup, and quiet-log enforcement (E9: a test fails on an error or
// warning it did not expect; a test that expects one replaces the spy itself).
import "@testing-library/jest-dom/vitest";
import { cleanup, configure } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import { settle } from "./settle";

/** jsdom has no matchMedia; tests drive `prefers-color-scheme` and the window's width (a
 * desktop's by default; `(min-width: …)` and `(max-width: …)` read it) through this stub. */
export const media = { dark: false, width: 1440, listeners: new Set<() => void>() };

// How long a findBy* or waitFor waits: a bound, not a measurement (a failure still fails, later).
// The default second was too short on a loaded machine for a query by role over the whole app's
// DOM, which computes every element's role, name and visibility on each try in jsdom: LocalGraph's
// first test failed at 1,925 ms in a full gate beside other jobs (2026-12-03), passing alone in a
// fraction of it. Three seconds stay inside the test's own five (R-3.6.154; decision
// 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
configure({ asyncUtilTimeout: 3_000 });

/** Whether `query` matches the stub's window. */
function matches(query: string): boolean {
  if (query.includes("prefers-color-scheme")) return query.includes("dark") && media.dark;
  const min = /min-width:\s*(\d+)px/.exec(query);
  const max = /max-width:\s*(\d+)px/.exec(query);
  if (min === null && max === null) return false;
  return (min === null || media.width >= Number(min[1])) && (max === null || media.width <= Number(max[1]));
}

/** Sets the stub window's width and tells the listeners, as a resize does. */
export function resizeWindow(width: number): void {
  media.width = width;
  for (const listener of media.listeners) listener();
}

function installMatchMedia(): void {
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    value: (query: string): MediaQueryList =>
      ({
        media: query,
        get matches() {
          return matches(query);
        },
        addEventListener: (_: string, listener: () => void) => media.listeners.add(listener),
        removeEventListener: (_: string, listener: () => void) => media.listeners.delete(listener),
      }) as unknown as MediaQueryList,
  });
}

/** jsdom has no layout and no `scrollIntoView`; the stub records what was scrolled into view. */
export const scrolledIntoView: Element[] = [];
Element.prototype.scrollIntoView = function (this: Element) {
  scrolledIntoView.push(this);
};

/**
 * jsdom has no blob: URLs; the stub hands out `blob:test/<n>` and records what was created and
 * revoked, so tests check that every URL an attachment made is revoked when it goes.
 */
export const blobUrls = { created: new Map<string, Blob>(), revoked: new Set<string>() };

function installBlobUrls(): void {
  blobUrls.created.clear();
  blobUrls.revoked.clear();
  URL.createObjectURL = (blob: Blob | MediaSource) => {
    const url = `blob:test/${String(blobUrls.created.size + 1)}`;
    blobUrls.created.set(url, blob as Blob);
    return url;
  };
  URL.revokeObjectURL = (url: string) => {
    blobUrls.revoked.add(url);
  };
}

/** jsdom has no layout for ranges either: CodeMirror measures a line with inline widgets (embeds) through them. */
const noRects = { length: 0, item: () => null, [Symbol.iterator]: [][Symbol.iterator] } as unknown as DOMRectList;
Range.prototype.getClientRects = () => noRects;
Range.prototype.getBoundingClientRect = () => new DOMRect();

/**
 * jsdom has no `execCommand`: CodeMirror reads the selection in a shadow root through it where
 * the root has no `getSelection` (Safari's way), as the editor's does when it takes the focus
 * back from the formatting toolbar. Doing nothing leaves CodeMirror its own selection.
 */
Object.defineProperty(document, "execCommand", { configurable: true, value: () => false });

let unexpected: string[] = [];

beforeEach(() => {
  media.dark = false;
  media.width = 1440;
  media.listeners.clear();
  installMatchMedia();
  installBlobUrls();
  scrolledIntoView.length = 0;
  window.localStorage.clear();
  window.location.hash = "";
  unexpected = [];
  for (const level of ["error", "warn"] as const) {
    vi.spyOn(console, level).mockImplementation((...args: unknown[]) => {
      unexpected.push(`console.${level}: ${args.map(String).join(" ")}`);
    });
  }
});

afterEach(async () => {
  // A test can end while loads the app started are still in flight (a refresh after a write
  // that the test did not wait for); landing after the test, outside act, each would log an act
  // warning, failing the test only when the timing made it land late (the flaky "moves a note
  // dropped onto a folder"). They finish inside act here, before the app is unmounted.
  await settle();
  cleanup();
  if (unexpected.length > 0) throw new Error(`unexpected log output:\n${unexpected.join("\n")}`);
});
