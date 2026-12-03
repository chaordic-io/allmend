// SPDX-License-Identifier: AGPL-3.0-or-later
// End-to-end journeys (a slow suite, run by the main session: `make app-e2e-desktop`,
// `make app-e2e-web`). Not part of `make check`.
import { defineConfig } from "@playwright/test";

const webPort = 4180;

export default defineConfig({
  testDir: ".",
  testMatch: "*.e2e.ts",
  timeout: 90_000,
  expect: { timeout: 10_000 },
  fullyParallel: false,
  // One app at a time: tauri-driver drives one window per session.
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
