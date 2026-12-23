// SPDX-License-Identifier: AGPL-3.0-or-later
/// <reference types="vitest/config" />
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { createCanvas, loadImage } from "@napi-rs/canvas";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { ICONS, iconSvg, type IconSpec } from "./src/pwa/icons.js";
import { precacheFiles, SERVICE_WORKER_FILE, writePrecache } from "./src/pwa/precache.js";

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

// The installable, offline web app (R-3.12.13, R-3.12.14; docs/proposals/app-sync.md §3.19): the
// service worker, built on its own into `/sw.js` with the list of the build's files it keeps
// written into it, and the home-screen icons, drawn from public/icon.svg (the one icon) for the
// manifest (public/manifest.webmanifest) and iOS (index.html's apple-touch-icon). The decision:
// docs/decisions/2026-12-22-the-web-app-keeps-its-own-files-with-a-service-worker-of-its.md.
const publicDir = fileURLToPath(new URL("./public/", import.meta.url));
const workerEntry = fileURLToPath(new URL("./src/pwa/worker.ts", import.meta.url));

/** Draws `spec` from public/icon.svg as a PNG. */
async function drawIcon(spec: IconSpec): Promise<Buffer> {
  const image = await loadImage(Buffer.from(iconSvg(readFileSync(join(publicDir, "icon.svg"), "utf8"), spec.shape)));
  const canvas = createCanvas(spec.size, spec.size);
  canvas.getContext("2d").drawImage(image, 0, 0, spec.size, spec.size);
  return canvas.toBuffer("image/png");
}

/** The public folder's files (copied into the build as they are), as paths from it. */
const publicFiles = () =>
  readdirSync(publicDir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(publicDir, join(entry.parentPath, entry.name)).split("\\").join("/"));

function installableWeb(): Plugin {
  let building = false;
  return {
    name: "installable-web",
    // After Vite's own build plugins: the page (index.html) and pdf.js's files are in the bundle.
    enforce: "post",
    configResolved(config) {
      building = config.command === "build";
    },
    configureServer(server) {
      // The icons on the development server too, so its manifest names none that is missing.
      server.middlewares.use((req, res, next) => {
        const spec = ICONS.find((icon) => `/${icon.file}` === (req.url ?? "").split("?")[0]);
        if (spec === undefined) {
          next();
          return;
        }
        drawIcon(spec).then(
          (png) => {
            res.setHeader("Content-Type", "image/png");
            res.end(png);
          },
          (error: unknown) => {
            next(error);
          },
        );
      });
    },
    buildStart() {
      if (!building) return;
      this.emitFile({ type: "chunk", id: workerEntry, fileName: SERVICE_WORKER_FILE });
    },
    async generateBundle(_options, bundle) {
      const worker = bundle[SERVICE_WORKER_FILE];
      if (worker?.type !== "chunk") throw new Error(`no ${SERVICE_WORKER_FILE} chunk in the build`);
      if (worker.imports.length > 0 || worker.exports.length > 0) throw new Error(`${SERVICE_WORKER_FILE} imports or exports code: it must run as a plain script`);
      if (bundle["index.html"] === undefined) throw new Error("no index.html in the build to keep");
      // Every kept file's name and content make the version: the worker changes with any of them,
      // and the browser installs a new worker when its bytes change.
      const contents = new Map<string, string | Uint8Array>();
      // The icons, emitted here, are not in `bundle` yet.
      for (const spec of ICONS) {
        const png = await drawIcon(spec);
        this.emitFile({ type: "asset", fileName: spec.file, source: png });
        contents.set(spec.file, png);
      }
      for (const file of Object.values(bundle)) contents.set(file.fileName, file.type === "chunk" ? file.code : file.source);
      for (const file of publicFiles()) contents.set(file, readFileSync(join(publicDir, file)));
      const files = precacheFiles(contents.keys());
      const digest = createHash("sha256");
      for (const file of files) digest.update(file).update("\0").update(contents.get(file.slice(1)) ?? "").update("\0");
      worker.code = writePrecache(worker.code, { version: digest.digest("hex").slice(0, 16), files });
    },
  };
}

export default defineConfig({
  plugins: [react(), contentSecurityPolicy(), pdfAssets(), installableWeb()],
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
