// R-3.6.40: the content security policies, pinned. Attachments widen them by one source only:
// `blob:` images (an embed is an <img> of the file's bytes). pdf.js runs under them unchanged: its
// worker and files come from the app ('self'), and it needs no `unsafe-eval` (attachments/pdf.ts).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const app = join(import.meta.dirname, "..");

const WEB = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self'",
  "img-src 'self' data: blob:",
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

describe("R-3.6.40: content security policies", () => {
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

  it("neither allows eval, inline script or a third-party source", () => {
    for (const value of [...WEB, ...Object.values(DESKTOP)]) {
      expect(value).not.toMatch(/'unsafe-eval'|'unsafe-inline'|https?:\/\/(?!ipc\.localhost)|\*/);
    }
  });
});
