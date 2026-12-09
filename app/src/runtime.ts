// SPDX-License-Identifier: AGPL-3.0-or-later
import { isTauri } from "@tauri-apps/api/core";
import type { CoreApi } from "./core/api";
import { logCalls } from "./core/callLog";
import { createTauriCore } from "./core/tauri";
import { reportIfInternal, withErrorReports, type ErrorReport } from "./core/reporting";
import { createWasmCore, type WasmModule } from "./core/wasm";
import type { PlatformApi } from "./platform/api";
import { createTauriPlatform } from "./platform/tauri";
import { canKeepFiles } from "@vault-wasm/js/src/storage";
import { createWebPlatform } from "./platform/web";

/**
 * Picks the adapters for where the app runs: inside a Tauri shell, or in a browser, after asking
 * the browser whether its own storage keeps files (R-3.12.7).
 */
export async function createRuntime(
  inShell: boolean = isTauri(),
  keepsFiles: () => Promise<boolean> = canKeepFiles,
  loadWasm?: () => Promise<WasmModule>,
): Promise<{ core: CoreApi; platform: PlatformApi }> {
  const platform = inShell ? createTauriPlatform() : createWebPlatform(await keepsFiles());
  // Internal errors go to the platform's report (R-3.6.35): the calls the UI makes, and the web
  // core's own refreshes, which no caller sees.
  const report: ErrorReport = (error, operation) => {
    platform.reportError(error, operation);
  };
  const core = inShell
    ? createTauriCore()
    : createWasmCore(loadWasm, {
        report: (raw, operation) => {
          reportIfInternal(report, raw, operation);
        },
      });
  // The calls logged only while the performance harness asks (./core/callLog.ts).
  return { core: withErrorReports(logCalls(core), report), platform };
}
