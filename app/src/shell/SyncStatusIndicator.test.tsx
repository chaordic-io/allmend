// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../core/CoreProvider";
import type { SyncStatus, VaultId } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { I18nProvider } from "../i18n/I18nProvider";
import { createFakeCore } from "../test/fakeCore";
import { SyncStatusIndicator, type NamedVault } from "./SyncStatusIndicator";

const A = "vault-a" as VaultId;
const B = "vault-b" as VaultId;

/** The indicator with the sidebar's open vaults (`null` while they load), as Sidebar passes them. */
function shown(core: ReturnType<typeof createFakeCore>, open: readonly VaultId[] | null = null) {
  const vaults: readonly NamedVault[] | null = open?.map((id) => ({ id, name: id })) ?? null;
  return (
    <CoreProvider core={core}>
      <I18nProvider languages={["en-US"]}>
        <SyncStatusIndicator vaults={vaults} />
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
    // Reopened, A does not come back in the state it was closed in: its state is the summary's,
    // asked again for the vault it doesn't know (R-3.6.170).
    await act(async () => {
      view.rerender(shown(core, [B, A]));
      await Promise.resolve();
    });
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

describe("R-3.6.9: the states and the popover per vault (app-sync §3.4)", () => {
  function withVaults(core: ReturnType<typeof createFakeCore>, vaults: readonly NamedVault[]) {
    return render(
      <CoreProvider core={core}>
        <I18nProvider languages={["en-US"]}>
          <SyncStatusIndicator vaults={vaults} />
        </I18nProvider>
      </CoreProvider>,
    );
  }

  it("signed out and access lost are states of their own, styled as offline is, not as a problem", async () => {
    const core = createFakeCore({ sync: { state: "offline", pending: 1, reason: "signedOut", vault: A, vaults: [{ vault: A, state: "offline", pending: 1, reason: "signedOut" }] } });
    show(core);
    expect(await screen.findByText("Signed out · 1 change waiting")).toBeTruthy();
    expect(screen.getByRole("status").className).toContain("sync--offline");
    emitFor(core, B, { state: "offline", pending: 0, reason: "accessLost" });
    // Access lost is more urgent than signed out (R-3.4.35).
    expect(screen.getByRole("status").textContent).toBe(en["sync.accessLost"]);
    expect(screen.getByRole("status").className).not.toContain("sync--error");
  });

  it("opens a popover with each vault's state, last sync and skipped files, and Escape closes it", async () => {
    const core = createFakeCore({
      sync: {
        state: "error",
        vault: B,
        vaults: [
          { vault: A, state: "synced", server: "https://sync.example.com", lastSync: Date.UTC(2026, 11, 22, 9, 0), skipped: ["huge.pdf"], tooLarge: ["huge.pdf"] },
          { vault: B, state: "error", code: "certificate", message: "the server's certificate changed" },
        ],
      },
    });
    withVaults(core, [
      { id: A, name: "Personal" },
      { id: B, name: "Team" },
    ]);
    const button = await screen.findByRole("button", { name: en["sync.details"] });
    expect(screen.getByRole("status").textContent).toBe(en["sync.error"]);
    await userEvent.click(button);
    const popover = screen.getByRole("dialog", { name: en["sync.details"] });
    const personal = within(popover).getByRole("region", { name: "Personal" });
    expect(personal).toHaveTextContent(en["sync.synced"]);
    expect(personal).toHaveTextContent(/Last synced .*2026/);
    expect(personal).toHaveTextContent("1 file isn’t synced:");
    expect(personal).toHaveTextContent(en["sync.tooLarge"]);
    const team = within(popover).getByRole("region", { name: "Team" });
    // The shell's English message is for its log; the UI words the error by its code (R-3.6.10).
    expect(team).toHaveTextContent(en["sync.errorCertificate"]);
    expect(team).not.toHaveTextContent("certificate changed");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(button);
  });

  it("names the state to a screen reader that focuses the button, not only 'Sync details'", async () => {
    const core = createFakeCore({ sync: { state: "offline", pending: 3, vault: A, vaults: [{ vault: A, state: "offline", pending: 3 }] } });
    withVaults(core, [{ id: A, name: "Personal" }]);
    const button = await screen.findByRole("button", { name: en["sync.details"] });
    expect(button).toHaveAccessibleDescription("Offline · 3 changes waiting");
    emitFor(core, A, { state: "offline", pending: 0, reason: "accessLost" });
    expect(button).toHaveAccessibleDescription(en["sync.accessLost"]);
  });

  it("'Sync settings' in the popover goes to Settings and closes the popover", async () => {
    window.location.hash = "";
    const core = createFakeCore({ sync: { state: "synced", vault: A, vaults: [{ vault: A, state: "synced" }] } });
    let navigated = 0;
    render(
      <CoreProvider core={core}>
        <I18nProvider languages={["en-US"]}>
          <SyncStatusIndicator
            vaults={[{ id: A, name: "Personal" }]}
            onNavigate={() => {
              navigated += 1;
            }}
          />
        </I18nProvider>
      </CoreProvider>,
    );
    await userEvent.click(await screen.findByRole("button", { name: en["sync.details"] }));
    const link = within(screen.getByRole("dialog", { name: en["sync.details"] })).getByRole("link", { name: en["sync.settings"] });
    expect(link).toHaveAttribute("href", "#/settings");
    await userEvent.click(link);
    expect(window.location.hash).toBe("#/settings");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(navigated).toBe(1);
  });

  it("shows no guessed state for a vault the shell's summary doesn't list yet", async () => {
    const core = createFakeCore({ sync: { state: "synced", vault: A, vaults: [{ vault: A, state: "synced" }] } });
    withVaults(core, [
      { id: A, name: "Personal" },
      { id: B, name: "Team" },
    ]);
    await userEvent.click(await screen.findByRole("button", { name: en["sync.details"] }));
    const popover = screen.getByRole("dialog", { name: en["sync.details"] });
    expect(within(popover).getByRole("region", { name: "Personal" })).toHaveTextContent(en["sync.synced"]);
    // B is open but not in the summary (asked again, still missing): neither local nor anything else.
    const team = within(popover).getByRole("region", { name: "Team" });
    expect(team).not.toHaveTextContent(en["sync.local"]);
    expect(team.textContent).toBe("Team");
    // Its first event brings its state.
    emitFor(core, B, { state: "syncing" });
    expect(within(popover).getByRole("region", { name: "Team" })).toHaveTextContent(en["sync.syncing"]);
  });

  it("keeps its status element as the states change, so the live region is not replaced", async () => {
    const core = createFakeCore({ sync: { state: "local", vaults: [{ vault: A, state: "local" }] } });
    withVaults(core, [{ id: A, name: "Personal" }]);
    const status = await screen.findByRole("status");
    expect(status.textContent).toBe(en["sync.local"]);
    emitFor(core, A, { state: "syncing" });
    expect(screen.getByRole("status")).toBe(status);
    expect(status.textContent).toBe(en["sync.syncing"]);
  });
});
