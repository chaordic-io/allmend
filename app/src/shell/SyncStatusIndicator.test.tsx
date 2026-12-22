// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../core/CoreProvider";
import type { SyncStatus, VaultId } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { I18nProvider } from "../i18n/I18nProvider";
import { createFakeCore } from "../test/fakeCore";
import { SyncStatusIndicator } from "./SyncStatusIndicator";

const A = "vault-a" as VaultId;
const B = "vault-b" as VaultId;

function shown(core: ReturnType<typeof createFakeCore>, open: readonly VaultId[] | null = null) {
  return (
    <CoreProvider core={core}>
      <I18nProvider languages={["en-US"]}>
        <SyncStatusIndicator open={open} />
      </I18nProvider>
    </CoreProvider>
  );
}

/** One vault's event, as the desktop shell sends it. */
function emitFor(core: ReturnType<typeof createFakeCore>, vault: VaultId, status: SyncStatus) {
  act(() => {
    core.emit({ kind: "syncStatus", vault, status });
  });
}

function show(core: ReturnType<typeof createFakeCore>, open: readonly VaultId[] | null = null) {
  return render(shown(core, open));
}

describe("R-3.4.35: the sidebar's sync indicator", () => {
  it("shows the most urgent state across the vaults: one vault's synced round does not hide another's error", async () => {
    const core = createFakeCore({
      sync: { state: "synced", vault: A, vaults: [{ vault: A, state: "synced" }, { vault: B, state: "synced" }] },
    });
    show(core);
    expect(await screen.findByText(en["sync.synced"])).toBeTruthy();
    act(() => {
      core.emit({ kind: "syncStatus", vault: A, status: { state: "error" } });
    });
    expect(screen.getByRole("status").textContent).toBe(en["sync.error"]);
    act(() => {
      core.emit({ kind: "syncStatus", vault: B, status: { state: "synced" } });
    });
    expect(screen.getByRole("status").textContent).toBe(en["sync.error"]);
    // Once A's round ends well, the sidebar says so.
    act(() => {
      core.emit({ kind: "syncStatus", vault: A, status: { state: "synced" } });
    });
    expect(screen.getByRole("status").textContent).toBe(en["sync.synced"]);
  });

  it("an event naming no vault (the web client) replaces the state", async () => {
    const core = createFakeCore({ sync: { state: "error" } });
    show(core);
    expect(await screen.findByText(en["sync.error"])).toBeTruthy();
    act(() => {
      core.emit({ kind: "syncStatus", status: { state: "synced" } });
    });
    expect(screen.getByRole("status").textContent).toBe(en["sync.synced"]);
  });

  it("a closed vault's error no longer counts: the open vault's synced state shows", async () => {
    const core = createFakeCore({
      sync: { state: "synced", vault: A, vaults: [{ vault: A, state: "synced" }, { vault: B, state: "synced" }] },
    });
    const view = show(core, [A, B]);
    expect(await screen.findByText(en["sync.synced"])).toBeTruthy();
    emitFor(core, A, { state: "error" });
    expect(screen.getByRole("status").textContent).toBe(en["sync.error"]);
    // A is closed: the shell sends no event for it, the sidebar's list of open vaults changes.
    view.rerender(shown(core, [B]));
    expect(screen.getByRole("status").textContent).toBe(en["sync.synced"]);
    emitFor(core, B, { state: "synced" });
    expect(screen.getByRole("status").textContent).toBe(en["sync.synced"]);
    // Reopened, A does not come back in the state it was closed in.
    view.rerender(shown(core, [B, A]));
    expect(screen.getByRole("status").textContent).toBe(en["sync.synced"]);
  });

  it("a closed vault's changes waiting offline no longer count, and with every vault closed it shows local", async () => {
    const core = createFakeCore({ sync: { state: "synced", vault: A, vaults: [{ vault: A, state: "synced" }] } });
    const view = show(core, [A]);
    expect(await screen.findByText(en["sync.synced"])).toBeTruthy();
    emitFor(core, A, { state: "offline", pending: 3 });
    expect(screen.getByRole("status").className).toContain("sync--offline");
    view.rerender(shown(core, []));
    expect(screen.getByRole("status").className).toContain("sync--local");
  });
});
