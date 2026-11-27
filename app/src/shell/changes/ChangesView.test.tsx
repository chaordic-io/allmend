import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import type { VaultId, VaultScope } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createDemoCore } from "../../test/demoData";
import { VAULT } from "../../test/fakeCore";
import { createFakePlatform, present } from "../../test/render";
import { AppStateProvider, type AppState } from "../AppState";
import { ToastProvider } from "../Toast";
import { CHANGES_PAGE, ChangesView } from "./ChangesView";

describe("R-3.6.23: Show older changes", () => {
  it("starts again at the first page in another scope", async () => {
    const core = createDemoCore();
    const base = present(core.data.history[0]);
    core.data.history = Array.from({ length: 3 * CHANGES_PAGE }, (_, i) => ({ ...base, id: `c-${String(i)}`, at: new Date(Date.parse("2026-11-27T12:00:00Z") - i * 60_000).toISOString() }));
    const history = vi.spyOn(core, "history");
    const state = (scope: VaultScope): AppState => ({
      vaults: [VAULT],
      vault: VAULT,
      scope,
      revision: 0,
      bump: () => undefined,
      vaultError: null,
      openFolder: () => Promise.resolve(),
      openBrowserVault: () => Promise.resolve(),
      closeVault: () => Promise.resolve(),
      unavailable: [],
      retryVault: () => Promise.resolve(),
      forgetVault: () => Promise.resolve(),
    });
    const wrap = (scope: VaultScope, children: ReactNode) => (
      <IntlProvider locale="en-US" messages={en}>
        <CoreProvider core={core}>
          <PlatformProvider platform={createFakePlatform()}>
            <ToastProvider>
              <AppStateProvider value={state(scope)}>{children}</AppStateProvider>
            </ToastProvider>
          </PlatformProvider>
        </CoreProvider>
      </IntlProvider>
    );
    const all: VaultScope = { kind: "all" };
    const view = render(wrap(all, <ChangesView />));
    /** Waits until the feed shows `pages` pages of changes. */
    const shows = (pages: number) =>
      waitFor(() => {
        expect(document.querySelectorAll("li.change")).toHaveLength(pages * CHANGES_PAGE);
      });
    await shows(1);
    await userEvent.click(screen.getByRole("button", { name: en["changes.showOlder"] }));
    await shows(2);
    view.rerender(wrap({ kind: "vault", vault: "v-personal" as VaultId }, <ChangesView />));
    await shows(1);
    expect(history.mock.calls.at(-1)?.[1]).toMatchObject({ limit: CHANGES_PAGE + 1 });
  });
});
