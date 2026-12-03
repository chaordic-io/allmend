// SPDX-License-Identifier: AGPL-3.0-or-later
// Formulas in the live preview and print (R-3.6.102): the core finds them (`ParsedNote.math`,
// R-3.1.73); KaTeX draws each as MathML, which the platform's own engine lays out, so no KaTeX
// stylesheet or font is shipped and the content security policy stays `style-src 'self';
// font-src 'self'` (src/csp.test.ts). KaTeX is loaded only when a note shows a formula, as
// Mermaid is. It builds DOM nodes (`katex.render`), never an HTML string, and runs untrusted
// (`trust: false`: no `\href`, `\url`, `\includegraphics`, `\htmlClass`). A formula it can't
// read shows its source in the error style, the reason as its tooltip: never a blank or a crash.

import type { KatexOptions } from "katex";

/** What the app needs from the `katex` module. */
export interface KatexLike {
  render(tex: string, element: HTMLElement, options?: KatexOptions): void;
}

/** How every formula is drawn (https://katex.org/docs/options). */
export const KATEX_OPTIONS = {
  output: "mathml",
  trust: false,
  // A failure is caught and drawn by the app (`drawMath`), so its reason is known.
  throwOnError: true,
  maxExpand: 1000,
  strict: "ignore",
} as const satisfies KatexOptions;

const defaultLoader = async (): Promise<KatexLike> => (await import("katex")).default;
let loader: () => Promise<KatexLike> = defaultLoader;
let loaded: KatexLike | null = null;
let loading: Promise<KatexLike> | null = null;

/** Replaces how the library is loaded (tests); `null` restores the real import. */
export function setKatexLoader(next: (() => Promise<KatexLike>) | null): void {
  loader = next ?? defaultLoader;
  loaded = null;
  loading = null;
}

/** The library, loaded once. */
function katexNow(): Promise<KatexLike> {
  loading ??= loader().then(
    (katex) => {
      loaded = katex;
      return katex;
    },
    (raw: unknown) => {
      // The next formula tries again (a chunk that failed to load once may load later).
      loading = null;
      throw raw;
    },
  );
  return loading;
}

/** A formula's error drawing: its source as typed, in the error style, the reason as its tooltip. */
function drawError(container: HTMLElement, source: string, reason: string): void {
  container.replaceChildren(source);
  container.classList.add("cm-math--error");
  container.title = reason;
}

/**
 * Draws `tex` into `container` with `katex` (`display`: as a block, centred); a formula KaTeX
 * can't read shows `source` instead, `failed` wording the reason.
 */
export function drawMath(katex: KatexLike, container: HTMLElement, tex: string, source: string, display: boolean, failed: (reason: string) => string): void {
  container.classList.remove("cm-math--error");
  container.removeAttribute("title");
  container.replaceChildren();
  try {
    katex.render(tex, container, { ...KATEX_OPTIONS, displayMode: display });
  } catch (raw: unknown) {
    drawError(container, source, failed(raw instanceof Error ? raw.message : String(raw)));
  }
}

/** What a formula's drawing says: the reason a formula can't be drawn, worded for the UI's locale. */
export interface MathLabels {
  readonly failed: (reason: string) => string;
}

/**
 * Draws a formula into a widget's container: at once when KaTeX is loaded, else its source shows
 * (marked loading, which print waits for) until it is. Returns the cleanup.
 */
export function mountMath(container: HTMLElement, tex: string, source: string, display: boolean, labels: MathLabels): () => void {
  if (loaded !== null) {
    drawMath(loaded, container, tex, source, display, labels.failed);
    return () => undefined;
  }
  let alive = true;
  container.replaceChildren(source);
  container.classList.add("cm-math--loading");
  katexNow().then(
    (katex) => {
      if (!alive) return;
      container.classList.remove("cm-math--loading");
      drawMath(katex, container, tex, source, display, labels.failed);
    },
    (raw: unknown) => {
      if (!alive) return;
      container.classList.remove("cm-math--loading");
      drawError(container, source, labels.failed(raw instanceof Error ? raw.message : String(raw)));
    },
  );
  return () => {
    alive = false;
  };
}
