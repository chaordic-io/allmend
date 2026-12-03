// SPDX-License-Identifier: AGPL-3.0-or-later
// PDF previews with pdf.js (pdfjs-dist, Apache-2.0), loaded only when a PDF is shown. A PDF is
// untrusted input (R-3.6.37): pages are drawn to a canvas only, with no annotation, form, XFA or
// text layer, so nothing in the file can run, link or submit. pdf.js 6 has no code path that
// compiles font glyphs with eval (the one CVE-2024-4367 abused; its `isEvalSupported` option is
// gone with it), which pdf.test.ts pins against the shipped bundles, so the policy needs no
// `unsafe-eval`. The worker, the image decoders' JavaScript fallbacks and the standard fonts are
// served from the app itself (vite.config.ts `pdfAssets`).

import type * as PdfJs from "pdfjs-dist";

/** Where the built app serves pdf.js's own files (vite.config.ts `pdfAssets`). */
export const PDF_ASSET_DIR = "pdfjs/";

/**
 * The options every document opens with. `useWasm: false`: the image decoders' JavaScript
 * fallbacks run instead, so the desktop policy needs no `wasm-unsafe-eval`.
 */
export function pdfOptions(base: string) {
  return {
    useWasm: false,
    wasmUrl: `${base}${PDF_ASSET_DIR}wasm/`,
    standardFontDataUrl: `${base}${PDF_ASSET_DIR}standard_fonts/`,
    enableXfa: false,
    // Nothing is fetched for the document itself: it is given as bytes.
    disableRange: true,
    disableStream: true,
    disableAutoFetch: true,
  } as const;
}

/** An open PDF: its page count, a page drawn into a canvas, and closing it. */
export interface PdfDocument {
  readonly pages: number;
  /** Draws page `page` (1-based) into `canvas`, `width` CSS pixels wide. */
  render(page: number, canvas: HTMLCanvasElement, width: number): Promise<void>;
  /** Page `page`'s shape, width over height, read without drawing it (R-3.2.48: opening a PDF at a page). */
  aspect?(page: number): Promise<number>;
  destroy(): void;
}

export type PdfOpener = (bytes: Uint8Array) => Promise<PdfDocument>;

/**
 * `load`, run once and its result kept; a failed load is forgotten, so the next call tries again
 * (a chunk that couldn't be fetched offline, or after a redeploy, loads once the network is back).
 */
export function loadedOnce<T>(load: () => Promise<T>): () => Promise<T> {
  let loading: Promise<T> | null = null;
  return () =>
    (loading ??= load().catch((error: unknown) => {
      loading = null;
      throw error;
    }));
}

/**
 * pdf.js, with the one worker every document opens in (`workerPort`): without it, each
 * `getDocument` starts a worker thread of its own, one per card on a note with many PDFs.
 * Destroying a document leaves a worker given this way running for the next one.
 */
const library = loadedOnce(async (): Promise<typeof PdfJs> => {
  const [pdfjs, workerUrl] = await Promise.all([import("pdfjs-dist"), import("pdfjs-dist/build/pdf.worker.min.mjs?url")]);
  pdfjs.GlobalWorkerOptions.workerSrc = workerUrl.default;
  if (typeof Worker !== "undefined") pdfjs.GlobalWorkerOptions.workerPort = new Worker(workerUrl.default, { type: "module" });
  return pdfjs;
});

/** Opens a PDF from its bytes with pdf.js, in the shared worker. */
export const openPdf: PdfOpener = async (bytes) => {
  const pdfjs = await library();
  // pdf.js hands the buffer to its worker, which detaches it: a copy keeps the caller's bytes.
  const task = pdfjs.getDocument({ data: bytes.slice(), ...pdfOptions(import.meta.env.BASE_URL) });
  const doc = await task.promise;
  return {
    pages: doc.numPages,
    async render(number, canvas, width) {
      const page = await doc.getPage(number);
      const natural = page.getViewport({ scale: 1 });
      const ratio = window.devicePixelRatio > 0 ? window.devicePixelRatio : 1;
      const viewport = page.getViewport({ scale: (width / natural.width) * ratio });
      canvas.width = Math.floor(viewport.width);
      canvas.height = Math.floor(viewport.height);
      await page.render({ canvas, viewport, annotationMode: pdfjs.AnnotationMode.DISABLE }).promise;
    },
    async aspect(number) {
      const natural = (await doc.getPage(number)).getViewport({ scale: 1 });
      return natural.width / Math.max(natural.height, 1);
    },
    destroy() {
      void task.destroy();
    },
  };
};
