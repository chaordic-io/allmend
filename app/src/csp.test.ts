// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.40: the content security policies, pinned. Attachments widen them by one source only:
// `blob:` images (an embed is an <img> of the file's bytes). pdf.js runs under them unchanged: its
// worker and files come from the app ('self'), and it needs no `unsafe-eval` (attachments/pdf.ts).
// Mermaid diagrams (R-3.6.48) leave them unchanged too: a diagram is an <img> of its SVG from a
// blob: URL, and Mermaid's inline styles are never allowed (shell/editor/diagram.ts).
// Remote images (R-3.6.36), loaded only on "Load image from <host>": the web policy allows
// `https:` images, its one remote source, since a browser can't fetch the bytes of most image
// hosts (no CORS); the desktop policy doesn't, as the shell fetches them (src-tauri/src/remote.rs).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const app = join(import.meta.dirname, "..");

const WEB = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self'",
  "img-src 'self' data: blob: https:",
  "font-src 'self'",
  "connect-src 'self' ipc: http://ipc.localhost",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
];

const DESKTOP = {
  "default-src": "'self'",
  "script-src": "'self'",
  "style-src": "'self'",
  "img-src": "'self' data: blob:",
  "font-src": "'self'",
  "connect-src": "'self' ipc: http://ipc.localhost",
  "object-src": "'none'",
  "base-uri": "'none'",
  "form-action": "'none'",
};

describe("R-3.6.40, R-3.6.48: content security policies", () => {
  it("the web build's policy is exactly this", () => {
    const config = readFileSync(join(app, "vite.config.ts"), "utf8");
    const block = /const CSP = \[([\s\S]*?)\]\.join\("; "\);/.exec(config)?.[1] ?? "";
    const directives = [...block.matchAll(/^\s*"([^"]+)",?$/gm)].map((m) => m[1]);
    expect(directives).toEqual(WEB);
  });

  it("the desktop shell's policy is exactly this", () => {
    const conf = JSON.parse(readFileSync(join(app, "src-tauri", "tauri.conf.json"), "utf8")) as { app: { security: { csp: unknown } } };
    expect(conf.app.security.csp).toEqual(DESKTOP);
  });

  it("the desktop window hands files dropped from the file manager to the page (R-3.6.64)", () => {
    // With Tauri's own drag-drop handling on, a dropped file never reaches the page's drop events
    // (the notes tree's drop onto a folder, the editor's drop), and on Windows HTML5 drag and
    // drop does not work at all (docs/decisions/2026-11-28-file-ops-are-applyops-ops-add-file-carries-raw-bytes-and-the.md).
    const conf = JSON.parse(readFileSync(join(app, "src-tauri", "tauri.conf.json"), "utf8")) as { app: { windows: { dragDropEnabled?: boolean }[] } };
    expect(conf.app.windows.map((w) => w.dragDropEnabled)).toEqual([false]);
  });

  it("neither allows eval, inline script or a third-party source", () => {
    for (const value of [...WEB, ...Object.values(DESKTOP)]) {
      expect(value).not.toMatch(/'unsafe-eval'|'unsafe-inline'|https?:\/\/(?!ipc\.localhost)|\*/);
    }
  });

  it("only the web policy's images may come from another origin, over https only", () => {
    const remote = (directive: string) => directive.split(" ").slice(1).filter((s) => !s.startsWith("'") && s !== "data:" && s !== "blob:" && s !== "ipc:" && s !== "http://ipc.localhost");
    expect(WEB.flatMap((d) => remote(d).map((s) => `${d.split(" ")[0] ?? ""} ${s}`))).toEqual(["img-src https:"]);
    expect(Object.values(DESKTOP).flatMap((d) => remote(`x ${d}`))).toEqual([]);
  });
});
