// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.170: each vault's sync in Settings → Vaults, and Upload, Link, Open from server and
// Disconnect (app-sync §3.2, §3.4; R-3.4.34), against the fake shell accounts.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { SyncSummary, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { AccountsFailure, type ServerVault } from "../../platform/accounts";
import { createDemoCore } from "../../test/demoData";
import { accountCalls, createFakeAccounts, signedIn, type FakeAccounts } from "../../test/fakeAccounts";
import { VAULT, type FakeCore } from "../../test/fakeCore";
import { createFakePlatform, renderApp } from "../../test/render";

const SERVER = "https://sync.example.com";

function setUp(sync: FakeCore["data"]["sync"] = { state: "local" }) {
  const core = createDemoCore({ conflicts: false });
  core.data.sync = sync;
  const accounts = createFakeAccounts();
  accounts.accountsData = [signedIn(SERVER)];
  const platform = createFakePlatform("desktop");
  platform.accounts = accounts;
  return { core, accounts, platform };
}

async function openVaults({ core, accounts, platform }: { core: FakeCore; accounts: FakeAccounts; platform: ReturnType<typeof createFakePlatform> }) {
  window.location.hash = "#/settings";
  renderApp({ core, platform });
  const group = await screen.findByRole("group", { name: `Sync of ${VAULT.name}` });
  return { group, core, accounts, platform };
}

/** Open from server with the account's vault "Team" on the server, the folder picker answering `picked`; Team chosen. */
async function chooseTeam(picked: string | null, team: VaultId | null = null) {
  const state = setUp();
  state.accounts.vaultsData.set(SERVER, [{ id: "sv-team", name: "Team", role: "editor" }]);
  state.accounts.openedVault = team ?? "";
  state.platform.picked = picked;
  const { accounts, core } = await openVaults(state);
  await userEvent.click(screen.getByRole("button", { name: en["vaultSync.openFromServer"] }));
  const dialog = await screen.findByRole("dialog", { name: en["vaultSync.openTitle"] });
  await userEvent.click(await within(dialog).findByRole("radio", { name: /Team/ }));
  return { accounts, core, dialog };
}

/** Upload from `group`'s row with the dialog as it opens: the dialog. */
async function upload(group: HTMLElement) {
  await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.upload"] }));
  const dialog = await screen.findByRole("dialog", { name: `Upload ${VAULT.name} to a server` });
  await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.uploadAction"] }));
  return dialog;
}

describe("R-3.6.170: a vault's sync in Settings → Vaults", () => {
  it("shows the state, the server, the last sync and the skipped files with the CLI's advice", async () => {
    const at = Date.UTC(2026, 11, 22, 9, 30);
    const { group } = await openVaults(
      setUp({ state: "synced", vault: VAULT.id, vaults: [{ vault: VAULT.id, state: "synced", server: SERVER, lastSync: at, skipped: ["big.mov", "a:b.md"], tooLarge: ["big.mov"] }] }),
    );
    expect(group).toHaveTextContent(en["sync.synced"]);
    expect(group).toHaveTextContent(`Server: ${SERVER}`);
    expect(group).toHaveTextContent(/Last synced .*2026/);
    expect(group).toHaveTextContent("2 files aren’t synced:");
    expect(within(group).getByText("big.mov").closest("li")).toHaveTextContent(en["sync.tooLarge"]);
    expect(within(group).getByText("a:b.md").closest("li")).toHaveTextContent(en["sync.badName"]);
    // A vault on a server is disconnected, not uploaded again.
    expect(within(group).queryByRole("button", { name: en["vaultSync.upload"] })).toBeNull();
  });

  it("signed out and access lost are their own states, each saying what to do", async () => {
    const { group, core } = await openVaults(setUp({ state: "offline", pending: 2, reason: "signedOut", vault: VAULT.id, vaults: [{ vault: VAULT.id, state: "offline", pending: 2, reason: "signedOut", server: SERVER }] }));
    expect(group).toHaveTextContent("Signed out · 2 changes waiting");
    expect(group).toHaveTextContent(en["sync.signedOutHelp"]);
    act(() => {
      core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "offline", pending: 0, reason: "accessLost", server: SERVER } });
    });
    await waitFor(() => {
      expect(group).toHaveTextContent(en["sync.accessLostHelp"]);
    });
    expect(within(group).getByRole("button", { name: en["vaultSync.disconnect"] })).toBeInTheDocument();
  });

  it("R-3.6.169: a round past the account's storage quota is said as that limit, never as read-only, access lost or a retry later", async () => {
    // As the shell sends it (app/src-tauri/src/sync/status.rs): an error with the code `quota` (task app-sync/42).
    const at = Date.UTC(2026, 11, 25, 9, 30);
    const quota = { state: "error", code: "quota", message: "`quota_exceeded`", server: SERVER, lastSync: at } as const;
    const { group } = await openVaults(setUp({ ...quota, vault: VAULT.id, vaults: [{ ...quota, vault: VAULT.id }] }));
    expect(group).toHaveTextContent(en["sync.errorQuota"]);
    // The quota is the vault owner's (R-3.8.21): a member of a shared vault is not told their own account is full.
    expect(group).toHaveTextContent("The account that owns this vault is at the storage limit");
    expect(group).toHaveTextContent(`Server: ${SERVER}`);
    expect(group).toHaveTextContent(/Last synced .*2026/);
    expect(group).not.toHaveTextContent(en["sync.errorOther"]);
    expect(group).not.toHaveTextContent(en["sync.accessLostHelp"]);
    // The vault stays on its server, its role kept: Disconnect, not Upload.
    expect(within(group).getByRole("button", { name: en["vaultSync.disconnect"] })).toBeInTheDocument();
  });

  it("Disconnect asks first, then stops the vault's sync through the shell", async () => {
    const { group, accounts } = await openVaults(setUp({ state: "synced", vault: VAULT.id, vaults: [{ vault: VAULT.id, state: "synced", server: SERVER }] }));
    await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.disconnect"] }));
    const ask = await screen.findByRole("dialog", { name: `Stop syncing ${VAULT.name}?` });
    expect(ask).toHaveTextContent(en["vaultSync.disconnectBody"]);
    expect(accountCalls(accounts, "disconnect")).toEqual([]);
    await userEvent.click(within(ask).getByRole("button", { name: en["vaultSync.disconnect"] }));
    expect(accountCalls(accounts, "disconnect")).toEqual([{ vault: VAULT.id }]);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("offers neither Upload, Link nor Disconnect until the vault's sync state is known", async () => {
    const state = setUp();
    let answer: (summary: SyncSummary) => void = () => undefined;
    vi.spyOn(state.core, "syncStatus").mockReturnValue(
      new Promise<SyncSummary>((resolve) => {
        answer = resolve;
      }),
    );
    window.location.hash = "#/settings";
    renderApp(state);
    const vaults = await screen.findByRole("region", { name: en["settings.vaults"] });
    expect(await within(vaults).findByText(VAULT.name)).toBeInTheDocument();
    for (const action of [en["vaultSync.upload"], en["vaultSync.link"], en["vaultSync.disconnect"]]) expect(within(vaults).queryByRole("button", { name: action })).toBeNull();
    expect(within(vaults).queryByText(en["sync.local"])).toBeNull();
    // The core answers: the vault already syncs, so it is disconnected, never uploaded again.
    await act(async () => {
      answer({ state: "synced", vault: VAULT.id, vaults: [{ vault: VAULT.id, state: "synced", server: SERVER }] });
      await Promise.resolve();
    });
    const group = await screen.findByRole("group", { name: `Sync of ${VAULT.name}` });
    expect(within(group).getByRole("button", { name: en["vaultSync.disconnect"] })).toBeInTheDocument();
    expect(within(group).queryByRole("button", { name: en["vaultSync.upload"] })).toBeNull();
  });

  it("after switching servers, offers only the new server's vaults, never the last one's while they load", async () => {
    const OTHER = "https://other.example.com";
    const state = setUp();
    state.accounts.accountsData = [signedIn(SERVER), signedIn(OTHER)];
    state.accounts.vaultsData.set(SERVER, [{ id: "sv-1", name: "Personal", role: "owner" }]);
    let answer: (vaults: readonly ServerVault[]) => void = () => undefined;
    const listed = state.accounts.serverVaults.bind(state.accounts);
    state.accounts.serverVaults = (server) =>
      server === OTHER
        ? new Promise((resolve) => {
            answer = resolve;
          })
        : listed(server);
    const { group, accounts } = await openVaults(state);
    await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.link"] }));
    const dialog = await screen.findByRole("dialog", { name: `Link ${VAULT.name} to a server vault` });
    expect(await within(dialog).findByRole("radio", { name: /Personal/ })).toBeInTheDocument();
    await userEvent.selectOptions(within(dialog).getByLabelText(en["vaultSync.server"]), OTHER);
    expect(within(dialog).queryByRole("radio", { name: /Personal/ })).toBeNull();
    await act(async () => {
      answer([{ id: "sv-2", name: "Shared", role: "editor" }]);
      await Promise.resolve();
    });
    await userEvent.click(await within(dialog).findByRole("radio", { name: /Shared/ }));
    expect(within(dialog).queryByRole("radio", { name: /Personal/ })).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.linkAction"] }));
    expect(accountCalls(accounts, "link")).toEqual([{ vault: VAULT.id, server: OTHER, vaultId: "sv-2" }]);
  });

  it("uploads a vault on this device to the server, named as the vault unless renamed", async () => {
    const { group, accounts } = await openVaults(setUp());
    expect(group).toHaveTextContent(en["sync.local"]);
    await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.upload"] }));
    const dialog = await screen.findByRole("dialog", { name: `Upload ${VAULT.name} to a server` });
    expect(within(dialog).getByLabelText(en["vaultSync.name"])).toHaveValue(VAULT.name);
    expect(dialog).toHaveTextContent(`Server: ${SERVER}`);
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.uploadAction"] }));
    expect(accountCalls(accounts, "upload")).toEqual([{ vault: VAULT.id, server: SERVER, name: VAULT.name }]);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  // The product owner, 2026-12-26 (Q1 "rename at once"): the vault takes the name typed at once.
  it("R-3.4.34: an Upload under a name typed shows the vault under that name at once, the vault shown kept", async () => {
    const state = setUp();
    state.accounts.upload = (vault, _server, name) => {
      // As the shell does: the vault's own config is named so.
      state.core.data.vaults = state.core.data.vaults.map((v) => (v.id === vault && name !== undefined ? { ...v, name } : v));
      return Promise.resolve();
    };
    const { group } = await openVaults(state);
    await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.upload"] }));
    const dialog = await screen.findByRole("dialog", { name: `Upload ${VAULT.name} to a server` });
    const field = within(dialog).getByLabelText(en["vaultSync.name"]);
    await userEvent.clear(field);
    await userEvent.type(field, "Notes");
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.uploadAction"] }));
    expect(await screen.findByRole("button", { name: "Vault: Notes" })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/settings");
  });

  it("R-3.4.34: while an Upload runs, it says how many of the vault's files are on the server, from the shell's batch progress", async () => {
    const state = setUp({ state: "local", vault: VAULT.id, vaults: [{ vault: VAULT.id, state: "local" }] });
    let finish: () => void = () => undefined;
    state.accounts.upload = () =>
      new Promise((resolve) => {
        finish = () => {
          resolve(undefined);
        };
      });
    const { group, core } = await openVaults(state);
    const dialog = await upload(group);
    // Before the first batch is told: only that it uploads.
    expect(within(dialog).getByRole("button", { name: en["vaultSync.uploading"] })).toBeDisabled();
    expect(within(dialog).queryByRole("status")).toBeNull();
    const progress = (done: number, total: number) => {
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "syncing", server: SERVER, progress: { done, total } } });
      });
    };
    progress(0, 1);
    expect(await within(dialog).findByRole("status")).toHaveTextContent("Uploading 0 of 1 file");
    progress(2, 7);
    await waitFor(() => {
      expect(within(dialog).getByRole("status")).toHaveTextContent("Uploading 2 of 7 files");
    });
    act(() => {
      finish();
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("R-3.8.21: an Upload past the server's vault quota is said as the quota, never as access lost, and the dialog stays", async () => {
    const state = setUp();
    // As the shell refuses it (app/src-tauri/tests/hosting.rs): the server's 403 quota_exceeded.
    state.accounts.upload = () => Promise.reject(new AccountsFailure("refused", "quota", { field: "quota", serverCode: "quota_exceeded" }));
    const { group } = await openVaults(state);
    const dialog = await upload(group);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["accounts.error.quota"]);
    expect(dialog).not.toHaveTextContent(en["accounts.error.accessLost"]);
  });

  it("says to sign in first when no server is signed in to", async () => {
    const state = setUp();
    state.accounts.accountsData = [];
    const { group, accounts } = await openVaults(state);
    await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.upload"] }));
    const dialog = await screen.findByRole("dialog", { name: `Upload ${VAULT.name} to a server` });
    expect(await within(dialog).findByText(en["vaultSync.noServer"])).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: en["vaultSync.uploadAction"] })).toBeDisabled();
    expect(accountCalls(accounts, "upload")).toEqual([]);
  });

  it("R-3.4.34: a link refused because files differ lists them and offers Upload instead", async () => {
    const state = setUp();
    state.accounts.vaultsData.set(SERVER, [{ id: "sv-1", name: "Personal", role: "owner" }]);
    state.accounts.failNext("link", new AccountsFailure("filesDiffer", "files differ", { paths: ["Inbox.md", "Work/Plan.md"] }));
    const { group, accounts } = await openVaults(state);
    await userEvent.click(within(group).getByRole("button", { name: en["vaultSync.link"] }));
    const dialog = await screen.findByRole("dialog", { name: `Link ${VAULT.name} to a server vault` });
    const choice = await within(dialog).findByRole("radio", { name: /Personal/ });
    expect(choice.closest("label")).toHaveTextContent(en["settings.people.role.owner"]);
    await userEvent.click(choice);
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.linkAction"] }));
    expect(accountCalls(accounts, "link")).toEqual([{ vault: VAULT.id, server: SERVER, vaultId: "sv-1" }]);
    const refused = await within(dialog).findByRole("alert");
    expect(refused).toHaveTextContent("These 2 files differ on the two sides");
    expect(within(refused).getByText("Inbox.md")).toBeInTheDocument();
    expect(within(refused).getByText("Work/Plan.md")).toBeInTheDocument();
    await userEvent.click(within(refused).getByRole("button", { name: en["vaultSync.uploadInstead"] }));
    expect(await screen.findByRole("dialog", { name: `Upload ${VAULT.name} to a server` })).toBeInTheDocument();
  });

  it("opens a server vault into an empty folder the user picks, and lists it with the open vaults", async () => {
    const team = { ...VAULT, id: "v-team" as VaultId, name: "Team", location: { kind: "folder" as const, path: "/home/me/Team" } };
    const { accounts, core, dialog } = await chooseTeam("/home/me/Team", team.id);
    // The shell opened it: the core lists it from now on.
    core.data.vaults = [...core.data.vaults, team];
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    await waitFor(() => {
      expect(accountCalls(accounts, "open")).toEqual([{ server: SERVER, vaultId: "sv-team", folder: "/home/me/Team" }]);
    });
    expect(await screen.findByText("/home/me/Team")).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("R-3.12.12: on the web a server vault opens into the browser's own storage, no folder asked for", async () => {
    const state = setUp();
    Object.defineProperty(state.accounts, "fixedServer", { value: SERVER });
    // A browser that keeps files, as the web app's Open from server needs one
    // (docs/proposals/open-vaults-and-unknown-projects.md §3, VaultOpeners).
    Object.defineProperty(state.platform, "browserStorage", { value: true });
    state.accounts.vaultsData.set(SERVER, [{ id: "sv-team", name: "Team", role: "editor" }]);
    await openVaults(state);
    await userEvent.click(screen.getByRole("button", { name: en["vaultSync.openFromServer"] }));
    const dialog = await screen.findByRole("dialog", { name: en["vaultSync.openTitle"] });
    expect(dialog).toHaveTextContent(en["vaultSync.openHelpBrowser"]);
    await userEvent.click(await within(dialog).findByRole("radio", { name: /Team/ }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openActionBrowser"] }));
    await waitFor(() => {
      expect(accountCalls(state.accounts, "open")).toEqual([{ server: SERVER, vaultId: "sv-team", folder: "" }]);
    });
  });

  it("closing the folder picker leaves the dialog as it was, nothing opened", async () => {
    const { accounts, dialog } = await chooseTeam(null);
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    expect(accountCalls(accounts, "open")).toEqual([]);
    expect(dialog).toBeInTheDocument();
  });
});
