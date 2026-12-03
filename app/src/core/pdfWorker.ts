// SPDX-License-Identifier: AGPL-3.0-or-later
// The worker that reads one PDF for the web build (R-3.2.48): the core's extractor as its own
// WASM module (crates/pdf-wasm, its memory capped), loaded here only, so the page's thread never
// waits for a PDF and the scan can terminate a page that takes too long. It posts the helper
// process's lines (vault-core pdf::protocol), one per page, or the error a trap throws.
import init, { openPdf } from "@pdf-wasm/pkg/pdf_wasm.js";

interface Job {
  readonly bytes: Uint8Array;
  readonly start: number;
}

/** The worker's own scope (the app's types are the window's). */
const scope = self as unknown as { postMessage(message: unknown): void; onmessage: ((event: MessageEvent<Job>) => void) | null };

const post = (message: { line: string } | { error: string }) => {
  scope.postMessage(message);
};

scope.onmessage = (event: MessageEvent<Job>) => {
  void read(event.data);
};

async function read(job: Job): Promise<void> {
  try {
    await init();
    let doc;
    try {
      doc = openPdf(job.bytes);
    } catch (state: unknown) {
      // The document's state line (encrypted, unreadable), or a trap while opening.
      if (typeof state === "string") post({ line: state });
      else post({ error: String(state) });
      return;
    }
    post({ line: doc.openLine() });
    for (let page = Math.max(1, job.start); page <= doc.pages(); page += 1) post({ line: doc.page(page) });
    post({ line: doc.doneLine() });
  } catch (trap: unknown) {
    post({ error: trap instanceof Error ? `${trap.name}: ${trap.message}` : String(trap) });
  }
}
