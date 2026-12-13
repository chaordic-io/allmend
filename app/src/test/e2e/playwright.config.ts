// SPDX-License-Identifier: AGPL-3.0-or-later
// End-to-end journeys (a slow suite, run by the main session: `make app-e2e-desktop`,
// `make app-e2e-web`). Not part of `make check`.
import { defineConfig } from "@playwright/test";

const webPort = 4180;

/** The journeys that time frames against a budget: never run beside others. */
export const TIMED = ["resizing.e2e.ts"];

export default defineConfig({
  testDir: ".",
  testMatch: "*.e2e.ts",
  // The journeys that time frames against a budget (R-3.6.107) run in a pass of their own, one at
  // a time, so other journeys running beside them never skew what they measure (`make
  // app-e2e-web`; decision 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone):
  // E2E_UNTIMED=1 runs every journey but those, E2E_TIMED=1 only those. TIMED is the one list both
  // passes read, so a journey added to it moves from the first pass to the second.
  ...(process.env["E2E_UNTIMED"] === "1" ? { testIgnore: TIMED } : {}),
  ...(process.env["E2E_TIMED"] === "1" ? { testMatch: TIMED } : {}),
  timeout: 90_000,
  expect: { timeout: 10_000 },
  fullyParallel: false,
  // One app at a time: tauri-driver drives one window per session. The web journeys, each in its
  // own browser context with its own storage, run several at once (`--workers` in the Makefile).
  workers: 1,
  forbidOnly: true,
  retries: 0,
  reporter: [["list"]],
  outputDir: "../../../test-results/e2e",
  // A step that can never happen fails in 10 s rather than at the test timeout.
  use: { baseURL: `http://127.0.0.1:${String(webPort)}`, trace: "retain-on-failure", actionTimeout: 10_000 },
  projects: [
    { name: "desktop" },
    { name: "web-chromium", use: { browserName: "chromium" } },
    { name: "web-webkit", use: { browserName: "webkit" } },
  ],
  // The production web build, served as built; only for the web projects.
  ...(process.env["E2E_WEB"] === "1"
    ? { webServer: { command: `npx vite preview --host 127.0.0.1 --port ${String(webPort)} --strictPort`, cwd: "../../..", url: `http://127.0.0.1:${String(webPort)}`, reuseExistingServer: false } }
    : {}),
});
