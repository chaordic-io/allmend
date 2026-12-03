// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.37, R-3.6.40: how the app drives pdf.js (pdf.test.ts runs pdf.js itself): its worker from
// the app, the options every document opens with, pages drawn without annotations, and closing.
import { describe, expect, it, vi } from "vitest";

const pdfjs = vi.hoisted(() => {
  const state = {
    calls: [] as { data: Uint8Array; options: Record<string, unknown> }[],
    renders: [] as { viewport: { width: number; height: number }; annotationMode: number }[],
    destroyed: 0,
  };
  const page = {
    getViewport: ({ scale }: { scale: number }) => ({ width: 200 * scale, height: 100 * scale }),
    render: (params: { viewport: { width: number; height: number }; annotationMode: number }) => {
      state.renders.push(params);
      return { promise: Promise.resolve() };
    },
  };
  const module = {
    GlobalWorkerOptions: { workerSrc: "" },
    AnnotationMode: { DISABLE: 0 },
    getDocument: ({ data, ...options }: { data: Uint8Array } & Record<string, unknown>) => {
      state.calls.push({ data, options });
      return {
        promise: Promise.resolve({ numPages: 4, getPage: () => Promise.resolve(page) }),
        destroy: () => {
          state.destroyed += 1;
          return Promise.resolve();
        },
      };
    },
  };
  return { state, module };
});
vi.mock("pdfjs-dist", () => pdfjs.module);
vi.mock("pdfjs-dist/build/pdf.worker.min.mjs?url", () => ({ default: "/assets/pdf.worker.mjs" }));

describe("R-3.6.37: opening a PDF", () => {
  it("opens a copy of the bytes with the app's options and its own worker, and draws a page to the width", async () => {
    const { openPdf, pdfOptions } = await import("./pdf");
    const bytes = new Uint8Array([1, 2, 3]);
    const doc = await openPdf(bytes);
    expect(pdfjs.module.GlobalWorkerOptions.workerSrc).toBe("/assets/pdf.worker.mjs");
    expect(doc.pages).toBe(4);
    const call = pdfjs.state.calls[0];
    expect(call?.data).not.toBe(bytes);
    expect([...(call?.data ?? [])]).toEqual([1, 2, 3]);
    expect(call?.options).toEqual(pdfOptions("/"));
    expect(call?.options).toMatchObject({ useWasm: false, enableXfa: false, wasmUrl: "/pdfjs/wasm/", standardFontDataUrl: "/pdfjs/standard_fonts/" });
    const canvas = document.createElement("canvas");
    await doc.render(1, canvas, 100);
    expect([canvas.width, canvas.height]).toEqual([100 * window.devicePixelRatio, 50 * window.devicePixelRatio]);
    expect(pdfjs.state.renders[0]?.annotationMode).toBe(0);
    // A page's shape without drawing it: width over height (the mock page is 200 by 100).
    expect(await doc.aspect?.(2)).toBe(2);
    doc.destroy();
    expect(pdfjs.state.destroyed).toBe(1);
  });

  it("opens every document in one worker, which outlives them", async () => {
    vi.resetModules();
    const made: unknown[] = [];
    vi.stubGlobal(
      "Worker",
      vi.fn(function (url: string, options: unknown) {
        made.push([url, options]);
      }),
    );
    const { openPdf } = await import("./pdf");
    const first = await openPdf(new Uint8Array([1]));
    const second = await openPdf(new Uint8Array([2]));
    first.destroy();
    second.destroy();
    expect(made).toEqual([["/assets/pdf.worker.mjs", { type: "module" }]]);
    expect((pdfjs.module.GlobalWorkerOptions as { workerPort?: unknown }).workerPort).toBeDefined();
    vi.unstubAllGlobals();
  });
});
