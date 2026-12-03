// SPDX-License-Identifier: AGPL-3.0-or-later
// Builds the screenshot page (this folder) the way the app is built, CSP included. Test-only:
// `npm run build:demo -- --outDir <dir>`; never part of the app's build.
import { fileURLToPath } from "node:url";
import { mergeConfig } from "vite";
import base from "../../../vite.config";

export default mergeConfig(base, {
  build: {
    sourcemap: false,
    rollupOptions: { input: fileURLToPath(new URL("./index.html", import.meta.url)) },
  },
});
