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
  // blob: for attachments: an image embed is an <img> of the file's bytes (R-3.6.40).
  "img-src 'self' data: blob:",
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
  resolve: { alias: { "@vault-wasm": fileURLToPath(new URL("../crates/vault-wasm", import.meta.url)) } },
  // Tauri: a fixed port the shell's devUrl points at, and keep Rust errors visible.
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] }, fs: { allow: [".", "../crates/vault-wasm"] } },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: { sourcemap: true },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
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
