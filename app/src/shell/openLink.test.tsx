// SPDX-License-Identifier: AGPL-3.0-or-later
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../core/CoreProvider";
import type { NotePath, VaultId } from "../core/types";
import { I18nProvider } from "../i18n/I18nProvider";
import { PlatformProvider } from "../platform/PlatformProvider";
import { createFakeCore, VAULT } from "../test/fakeCore";
import { appStateOf, createFakePlatform } from "../test/render";
import { settle } from "../test/settle";
import { AppStateProvider } from "./AppState";
import { LayoutActionsProvider } from "./layout/useLayout";
import { useOpenLinkIn } from "./openLink";
import { ToastProvider } from "./Toast";
import type { Route } from "../routing/routes";

const FROM = "Projects/Plan.md" as NotePath;

/** `useOpenLinkIn` over a core resolving `target` to `file`: the routes the layout was asked for, and the files the system's app was asked to open. */
function setUp(target: string, file: string) {
  const core = createFakeCore();
  core.data.links[`${VAULT.id}|${FROM}|${target}`] = { file: file as NotePath };
  const platform = createFakePlatform();
  const opened: string[] = [];
  platform.openFile = (_vault: VaultId, path: NotePath) => {
    opened.push(path);
    return Promise.resolve();
  };
  const routes: Route[] = [];
  const layout = { openTab: (r: Route) => routes.push(r), openBeside: (r: Route) => routes.push(r), retarget: () => undefined };
  const wrapper = ({ children }: { readonly children: ReactNode }) => (
    <CoreProvider core={core}>
      <PlatformProvider platform={platform}>
        <I18nProvider languages={["en-US"]}>
          <AppStateProvider value={appStateOf(VAULT)}>
            <ToastProvider>
              <LayoutActionsProvider value={layout}>{children}</LayoutActionsProvider>
            </ToastProvider>
          </AppStateProvider>
        </I18nProvider>
      </PlatformProvider>
    </CoreProvider>
  );
  const { result } = renderHook(() => useOpenLinkIn(), { wrapper });
  return { open: result.current, routes, opened };
}

describe("useOpenLinkIn (R-3.6.97, R-3.6.107)", () => {
  it("opens a PDF's page in a new tab", async () => {
    const { open, routes, opened } = setUp("brief.pdf", "files/brief.pdf");
    open(VAULT.id, FROM, { kind: "note", syntax: "wiki", target: "brief.pdf" }, "tab");
    await waitFor(() => {
      expect(routes).toEqual([{ section: "notes", path: "files/brief.pdf" }]);
    });
    expect(opened).toEqual([]);
  });

  it("opens nothing for a file that opens in the system's app: it is no place", async () => {
    const { open, routes, opened } = setUp("brief.zip", "files/brief.zip");
    for (const where of ["tab", "beside"] as const) open(VAULT.id, FROM, { kind: "note", syntax: "wiki", target: "brief.zip" }, where);
    await settle();
    expect(routes).toEqual([]);
    expect(opened).toEqual([]);
  });
});
