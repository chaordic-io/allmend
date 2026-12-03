// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.37, R-3.6.40: pdf.js as the app configures it, run for real (its Node build, in this
// process) against fixture PDFs: page counts, and a hostile PDF whose scripts must never run.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { createCanvas } from "@napi-rs/canvas";
import { describe, expect, it, vi } from "vitest";
import { hostilePdf, plainPdf, PWNED } from "../../test/fixtures/pdfs";
import { loadedOnce, pdfOptions } from "./pdf";

const root = join(import.meta.dirname, "..", "..", "..", "node_modules", "pdfjs-dist");

async function open(bytes: Uint8Array) {
  const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
  // The Node build reads its own files from disk, not from the app's URLs.
  const options = { ...pdfOptions(""), standardFontDataUrl: join(root, "standard_fonts") + "/", verbosity: pdfjs.VerbosityLevel.ERRORS };
  const task = pdfjs.getDocument({ data: bytes, ...options });
  const doc = await task.promise;
  return { doc, close: () => task.destroy() };
}

describe("R-3.6.37: PDF previews with pdf.js", () => {
  it("counts the pages and draws them", async () => {
    const { doc, close } = await open(plainPdf(3));
    expect(doc.numPages).toBe(3);
    const page = await doc.getPage(2);
    const ops = await page.getOperatorList();
    expect(ops.fnArray.length).toBeGreaterThan(0);
    await close();
  });

  it("refuses bytes that are no PDF", async () => {
    await expect(open(new TextEncoder().encode("not a pdf"))).rejects.toThrow();
  });
});

describe("R-3.6.37: loading pdf.js", () => {
  it("keeps a loaded library, and tries again after a failed load", async () => {
    let calls = 0;
    const load = loadedOnce(() => {
      calls += 1;
      return calls === 1 ? Promise.reject(new Error("offline")) : Promise.resolve(calls);
    });
    await expect(load()).rejects.toThrow("offline");
    await expect(load()).resolves.toBe(2);
    await expect(load()).resolves.toBe(2);
    expect(calls).toBe(2);
  });
});

describe("R-3.6.40: a hostile PDF runs nothing", () => {
  it("parses and draws a PDF full of scripts and actions without running any of them", async () => {
    const alert = vi.fn();
    vi.stubGlobal("alert", alert);
    const opened = vi.spyOn(window, "open").mockImplementation(() => null);
    const { doc, close } = await open(hostilePdf());
    const page = await doc.getPage(1);
    // The fixture does carry scripts, so the test isn't vacuous.
    expect(JSON.stringify([...((await page.getJSActions()) ?? new Map<unknown, unknown>())])).toContain(PWNED);
    await page.getOperatorList();
    await page.getTextContent();
    await page.getAnnotations();
    // Drawn for real, glyphs included (the path CVE-2024-4367 ran in), as the app draws: to a
    // canvas, with annotations disabled.
    const viewport = page.getViewport({ scale: 1 });
    const canvas = createCanvas(Math.floor(viewport.width), Math.floor(viewport.height));
    await page.render({ canvas: canvas as unknown as HTMLCanvasElement, viewport, annotationMode: (await import("pdfjs-dist/legacy/build/pdf.mjs")).AnnotationMode.DISABLE }).promise;
    expect(canvas.width).toBeGreaterThan(0);
    expect((globalThis as Record<string, unknown>)[PWNED]).toBeUndefined();
    expect(alert).not.toHaveBeenCalled();
    expect(opened).not.toHaveBeenCalled();
    await close();
    vi.unstubAllGlobals();
  });

  it("ships no code that compiles text into script (the CVE-2024-4367 class) in the bundles the app loads", () => {
    const bundles = ["build/pdf.min.mjs", "build/pdf.worker.min.mjs", ...readdirSync(join(root, "wasm")).filter((f) => f.endsWith("_nowasm_fallback.js")).map((f) => `wasm/${f}`)];
    // `Function(…)` with or without `new`, and `eval(…)` bare, as a property (`globalThis.eval(`)
    // or by name (`["eval"](`).
    const compiles = [/\bFunction\s*\(/, /(^|[^\w$])eval\s*\(/, /\[\s*["'`]eval["'`]\s*\]/];
    const caught = (code: string) => compiles.some((pattern) => pattern.test(code));
    for (const sample of ["new Function('a')", "x=Function('a')", "globalThis.eval(s)", "eval(s)", 'w["eval"](s)']) expect(caught(sample), sample).toBe(true);
    for (const sample of ["isFunction(x)", "typeof f==='function'", "medieval(x)", "x.evaluate(s)"]) expect(caught(sample), sample).toBe(false);
    for (const bundle of bundles) expect(caught(readFileSync(join(root, bundle), "utf8")), bundle).toBe(false);
  });

  it("uses a pdf.js release with CVE-2024-4367 fixed (4.2.67 or later)", () => {
    const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8")) as { version: string };
    const [major = 0, minor = 0, patch = 0] = version.split(".").map(Number);
    expect(major * 1e6 + minor * 1e3 + patch).toBeGreaterThanOrEqual(4 * 1e6 + 2 * 1e3 + 67);
  });
});
