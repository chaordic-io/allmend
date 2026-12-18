// SPDX-License-Identifier: AGPL-3.0-or-later
/// <reference types="vitest/config" />
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// The production page's content security policy (E7: no inline script or style, no third-party
// requests). The dev server injects inline styles for hot reloading, so the policy is added only
// to the built page. The desktop shell sets its own policy in src-tauri/tauri.conf.json.
const CSP = [
  "default-src 'self'",
  // WebAssembly compilation only (the web core, crates/vault-wasm); no JavaScript eval.
  "script-src 'self' 'wasm-unsafe-eval'",
  "style-src 'self'",
  // blob: for attachments: an image embed is an <img> of the file's bytes (R-3.6.40). https: for
  // a remote image the user chose to load ("Load image from <host>", R-3.6.36): the <img> is put
  // in only after that click. A browser can't fetch the bytes itself (most image hosts send no
  // CORS headers), so the address is the image's source; nothing else may load from it. The
  // desktop shell's own policy (tauri.conf.json) keeps no remote source: there the shell fetches
  // the image, and the stricter policy applies on top of this meta tag.
  "img-src 'self' data: blob: https:",
  "font-src 'self'",
  "connect-src 'self' ipc: http://ipc.localhost",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
].join("; ");

function contentSecurityPolicy(): Plugin {
  return {
    name: "content-security-policy",
    apply: "build",
    transformIndexHtml: () => [
      { tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: CSP }, injectTo: "head-prepend" },
    ],
  };
}

// pdf.js's own files that it loads by URL at run time (src/shell/attachments/pdf.ts): the image
// decoders' JavaScript fallbacks (no WebAssembly, so the desktop policy needs no wasm-unsafe-eval)
// and the standard fonts. Served from the app under `pdfjs/`, never from a third party (E7).
const PDF_ASSETS = [
  { from: "wasm", files: (name: string) => name.endsWith("_nowasm_fallback.js") },
  { from: "standard_fonts", files: () => true },
];
const pdfRoot = fileURLToPath(new URL("./node_modules/pdfjs-dist/", import.meta.url));
const pdfAssetFiles = () => PDF_ASSETS.flatMap(({ from, files }) => readdirSync(join(pdfRoot, from)).filter(files).map((name) => `${from}/${name}`));

function pdfAssets(): Plugin {
  return {
    name: "pdf-assets",
    configureServer(server) {
      const served = new Set(pdfAssetFiles());
      server.middlewares.use("/pdfjs/", (req, res, next) => {
        const path = (req.url ?? "").split("?")[0]?.replace(/^\//, "") ?? "";
        if (!served.has(path)) {
          next();
          return;
        }
        res.setHeader("Content-Type", path.endsWith(".js") ? "text/javascript" : "application/octet-stream");
        res.end(readFileSync(join(pdfRoot, path)));
      });
    },
    generateBundle() {
      for (const file of pdfAssetFiles()) this.emitFile({ type: "asset", fileName: `pdfjs/${file}`, source: readFileSync(join(pdfRoot, file)) });
    },
  };
}

export default defineConfig({
  plugins: [react(), contentSecurityPolicy(), pdfAssets()],
  // The web core: vault-core's WASM build and its JS adapters (crates/vault-wasm; `make wasm`).
  // Mermaid's optional ELK layout (elkjs, EPL-2.0 or GPL-3.0) is replaced by a stub, so it never ships (R-3.6.48).
  resolve: {
    alias: {
      "@vault-wasm": fileURLToPath(new URL("../crates/vault-wasm", import.meta.url)),
      // The PDF extractor's own module, loaded only into the PDF worker (R-3.2.48).
      "@pdf-wasm": fileURLToPath(new URL("../crates/pdf-wasm", import.meta.url)),
      "elkjs/lib/elk.bundled.js": fileURLToPath(new URL("./src/shell/editor/elkStub.ts", import.meta.url)),
    },
  },
  // Tauri: a fixed port the shell's devUrl points at, and keep Rust errors visible.
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] }, fs: { allow: [".", "../crates/vault-wasm", "../crates/pdf-wasm"] } },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: { sourcemap: true },
  test: {
    // Whether this run is under coverage, for the timing claims a coverage run can't measure
    // (src/test/timing.ts).
    env: { ALLMEND_COVERAGE: process.argv.includes("--coverage") ? "1" : "" },
    environment: "jsdom",
    globals: true,
    // Under coverage, the gate's run beside the other checks (`make check`'s parallel pass, decision
    // 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone), a test's wall-clock
    // limit measures the machine's load: tests of 0.5 s took over 5 s there (2026-12-14 on CI,
    // 2026-12-18 here). It is 60 s there, which still catches a hang; 5 s (Vitest's default) in
    // every other run, so a slow test still shows (src/test/testTimeout.test.ts).
    testTimeout: process.argv.includes("--coverage") ? 60_000 : 5_000,
    hookTimeout: process.argv.includes("--coverage") ? 60_000 : 10_000,
    // reactCommits first: its DevTools hook must be there before React DOM loads.
    setupFiles: ["./src/test/reactCommits.ts", "./src/test/setup.ts"],
    // Mermaid goes through the app's own module graph, so the tests draw with what ships: its
    // ELK layout replaced by the stub above (R-3.6.48), not the elkjs installed beside it.
    server: { deps: { inline: ["mermaid"] } },
    restoreMocks: true,
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,tsx}"],
      // main.tsx only mounts <App/> into the page; the test setup and fake core exist only for tests.
      exclude: ["src/main.tsx", "src/test/**", "src/**/*.test.{ts,tsx}", "src/vite-env.d.ts"],
      reporter: ["text-summary", "text"],
      // Logic and components share one floor: 90% of lines, as in the Rust workspace (Makefile COVERAGE_MIN).
      thresholds: { lines: 90, functions: 90, statements: 90, branches: 85 },
    },
  },
});
