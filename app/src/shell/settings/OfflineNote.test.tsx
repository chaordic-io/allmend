// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.16 (docs/proposals/app-sync.md §3.11): where the browser doesn't keep the app's files for
// use offline, Settings → Vaults says so and what makes it work; otherwise nothing.
import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import type { OfflineUse } from "../../pwa/register";
import { createFakePlatform, renderApp } from "../../test/render";

async function settingsWith(offline: OfflineUse) {
  const platform = createFakePlatform("web");
  platform.offlineUse = () => Promise.resolve(offline);
  window.location.hash = "#/settings";
  renderApp({ platform });
  await screen.findByRole("heading", { name: en["settings.vaults"] });
}

describe("R-3.12.16: Settings says when the app won't open offline", () => {
  it("says so where the browser doesn't keep the app's files", async () => {
    await settingsWith("unavailable");
    expect(await screen.findByText(en["settings.offlineUnavailable"])).toBeInTheDocument();
  });

  it.each([
    ["where the browser keeps them", "kept", "web"],
    ["on the desktop", undefined, "desktop"],
    ["on a development server", undefined, "web"],
  ] as const)("says nothing %s", async (_where, offline, kind) => {
    const asked = { done: false };
    const platform = createFakePlatform(kind);
    if (offline !== undefined)
      platform.offlineUse = () => {
        asked.done = true;
        return Promise.resolve(offline);
      };
    window.location.hash = "#/settings";
    renderApp({ platform });
    await screen.findByRole("heading", { name: en["settings.vaults"] });
    // The answer is in before the check.
    await act(() => Promise.resolve());
    expect(asked.done).toBe(offline !== undefined);
    expect(screen.queryByText(en["settings.offlineUnavailable"])).toBeNull();
  });
});
