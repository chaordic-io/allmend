// SPDX-License-Identifier: AGPL-3.0-or-later
// Builds the screenshot page (this folder) the way the app is built, CSP included. Test-only:
// `npm run build:demo -- --outDir <dir>`; never part of the app's build. Without the app's service
// worker and icons (`installable-web`): a screenshot page is never installed or used offline, and
// its page is not the app's `index.html` the worker keeps.
import { fileURLToPath } from "node:url";
import { mergeConfig, type PluginOption } from "vite";
import base from "../../../vite.config";

const isInstallableWeb = (plugin: PluginOption) => typeof plugin === "object" && plugin !== null && "name" in plugin && plugin.name === "installable-web";

export default mergeConfig({ ...base, plugins: (base.plugins ?? []).filter((plugin) => !isInstallableWeb(plugin)) }, {
  build: {
    sourcemap: false,
    rollupOptions: { input: fileURLToPath(new URL("./index.html", import.meta.url)) },
  },
});
