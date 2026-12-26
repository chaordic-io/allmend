// SPDX-License-Identifier: AGPL-3.0-or-later
// The ways in to a vault (docs/proposals/open-vaults-and-unknown-projects.md §3 "Ways in" and "New
// vault", owner 2026-12-26; R-3.12.12, R-3.4.34): Open folder where a folder can be picked, Open
// from server when signed in or Sign in to a server in its place, Keep a vault in this browser on
// the web; the same on the start page, in the vault menu and in Settings → Vaults. New vault in
// Open from server makes an empty vault here and on the server.
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { VaultId } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { AccountsFailure } from "../platform/accounts";
import { accountCalls, createFakeAccounts, signedIn, type FakeAccounts } from "../test/fakeAccounts";
import { createFakeCore, VAULT } from "../test/fakeCore";
import { createFakePlatform, renderApp, type FakePlatform } from "../test/render";
import { signInThrough } from "../test/signInDialog";

const SERVER = "https://sync.example.com";

type Situation = "desktop signed in" | "desktop signed out" | "web served signed in" | "web served signed out" | "web unserved";

/** The platform and accounts of a situation; on the web a browser without a folder picker (Firefox, Safari). */
function situation(which: Situation): { platform: FakePlatform; accounts: FakeAccounts } {
  const accounts = createFakeAccounts();
  const web = which.startsWith("web");
  const platform = createFakePlatform(web ? "web" : "desktop");
  if (which.endsWith("signed in")) accounts.accountsData = [signedIn(SERVER)];
  // The web app's one server is listed signed out, as webAccounts lists it.
  else if (web) accounts.accountsData = [{ ...signedIn(SERVER), signedIn: false, email: null, deviceId: null, deviceName: null, storedIn: null }];
  if (web) Object.defineProperty(accounts, "fixedServer", { value: SERVER });
  if (which !== "web unserved") platform.accounts = accounts;
  return { platform, accounts };
}

/** The labels of the start page's ways in, once they are all known. */
async function startPageChoices(expected: number): Promise<string[]> {
  const main = await screen.findByRole("main");
  await waitFor(() => {
    expect(within(main).getAllByRole("button")).toHaveLength(expected);
  });
  return within(main)
    .getAllByRole("button")
    .map((b) => b.textContent);
}

describe("VaultOpeners: the ways in, in each situation", () => {
  it.each<[Situation, string[]]>([
    ["desktop signed in", [en["vault.open"], en["vaultSync.openFromServer"]]],
    ["desktop signed out", [en["vault.open"], en["accounts.signInToServer"]]],
    ["web served signed in", [en["vaultSync.openFromServer"], en["vault.useBrowser"]]],
    ["web served signed out", [en["accounts.signInToServer"], en["vault.useBrowser"]]],
    // A web build no server serves has no accounts: neither Open from server nor Sign in.
    ["web unserved", [en["vault.useBrowser"]]],
  ])("%s", async (which, choices) => {
    renderApp({ platform: situation(which).platform });
    expect(await startPageChoices(choices.length)).toEqual(choices);
  });

  it("the first way in is the primary button", async () => {
    renderApp({ platform: situation("web served signed in").platform });
    await startPageChoices(2);
    expect(screen.getByRole("button", { name: en["vaultSync.openFromServer"] })).toHaveClass("button--primary");
    expect(screen.getByRole("button", { name: en["vault.useBrowser"] })).not.toHaveClass("button--primary");
  });

  it("R-3.12.7: a private window, which keeps no files, is offered no server vault either", async () => {
    const { platform } = situation("web served signed in");
    Object.assign(platform, { browserStorage: false, privateWindow: true });
    renderApp({ platform });
    expect(await screen.findByRole("heading", { name: en["vault.private.title"] })).toBeInTheDocument();
    expect(within(screen.getByRole("main")).queryAllByRole("button")).toEqual([]);
  });

  // The product owner, 2026-12-26: once signed in, Open from server opens right away.
  it("Sign in to a server on the desktop asks for a server, and once signed in Open from server opens and takes its place", async () => {
    const { platform, accounts } = situation("desktop signed out");
    renderApp({ platform });
    await userEvent.click(await screen.findByRole("button", { name: en["accounts.signInToServer"] }));
    await signInThrough({ server: SERVER });
    expect(await screen.findByRole("dialog", { name: en["vaultSync.openTitle"] })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: en["accounts.signInTitle"] })).toBeNull();
    expect(screen.getByRole("button", { name: en["vaultSync.openFromServer"] })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["accounts.signInToServer"] })).toBeNull();
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
  });

  it("Sign in to a server on the web signs in to the server that serves the app, no address asked", async () => {
    const { platform, accounts } = situation("web served signed out");
    renderApp({ platform });
    await userEvent.click(await screen.findByRole("button", { name: en["accounts.signInToServer"] }));
    expect(within(await screen.findByRole("dialog", { name: en["accounts.signInTitle"] })).queryByLabelText(en["accounts.server"])).toBeNull();
    await signInThrough();
    expect(await screen.findByRole("dialog", { name: en["vaultSync.openTitle"] })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["vaultSync.openFromServer"] })).toBeInTheDocument();
    expect(accountCalls(accounts, "signIn")).toEqual([{ server: SERVER, email: "me@example.com", deviceName: "" }]);
  });

  // The product owner, 2026-12-26: the start page's text names opening a vault from the server
  // where that choice shows, and only there.
  it.each<[Situation, boolean, keyof typeof en]>([
    ["desktop signed in", true, "vault.none.serverBody"],
    ["desktop signed out", true, "vault.none.serverBody"],
    ["web served signed in", true, "vault.none.browserServerBody"],
    ["web served signed in", false, "vault.none.browserOnlyServerBody"],
    ["web served signed out", false, "vault.none.browserOnlyServerBody"],
    ["web unserved", true, "vault.none.browserBody"],
    ["web unserved", false, "vault.none.browserOnlyBody"],
  ])("the start page's text: %s, a folder picker %s", async (which, picker, body) => {
    const { platform } = situation(which);
    Object.assign(platform, { canPickFolder: picker });
    renderApp({ platform });
    expect(await screen.findByText(en[body])).toBeInTheDocument();
  });
});

describe("VaultOpeners: the start page, the vault menu and Settings → Vaults offer the same", () => {
  it.each<Situation>(["desktop signed in", "desktop signed out", "web served signed in", "web served signed out", "web unserved"])("%s", async (which) => {
    renderApp({ platform: situation(which).platform });
    // The empty state's buttons, once the accounts are read.
    const expected = which === "web unserved" ? 1 : 2;
    const start = await startPageChoices(expected);
    // The vault menu's items under its "Open a vault" button (no vault open, no recent one).
    await userEvent.click(screen.getByRole("button", { name: en["vaultMenu.none"] }));
    const menu = await screen.findByRole("menu", { name: en["vaultMenu.label"] });
    const items = within(menu)
      .getAllByRole("menuitem")
      .map((i) => i.textContent);
    await userEvent.keyboard("{Escape}");
    // Settings → Vaults' buttons.
    window.location.hash = "#/settings";
    const vaults = await screen.findByRole("region", { name: en["settings.vaults"] });
    await waitFor(() => {
      expect(within(vaults).getAllByRole("button")).toHaveLength(expected);
    });
    const settings = within(vaults)
      .getAllByRole("button")
      .map((b) => b.textContent);
    expect(items).toEqual(start);
    expect(settings).toEqual(start);
  });
});

/** Open from server's New vault, from the start page, named `name`: the dialog. */
async function newVault(name: string): Promise<HTMLElement> {
  await userEvent.click(await screen.findByRole("button", { name: en["vaultSync.openFromServer"] }));
  const dialog = await screen.findByRole("dialog", { name: en["vaultSync.openTitle"] });
  await userEvent.click(await within(dialog).findByRole("button", { name: en["vaultSync.newVault"] }));
  expect(within(dialog).getByRole("heading")).toHaveTextContent(en["vaultSync.newTitle"]);
  await userEvent.type(within(dialog).getByLabelText(en["vaultSync.name"]), name);
  return dialog;
}

describe("New vault in Open from server", () => {
  it("on the desktop: made as every new vault is in an empty folder picked, uploaded under its name, then open", async () => {
    const { platform, accounts } = situation("desktop signed in");
    const checked: string[] = [];
    accounts.checkNewFolder = (folder) => {
      checked.push(folder);
      return Promise.resolve();
    };
    platform.picked = "/home/me/Garden";
    const { core } = renderApp({ platform });
    const dialog = await newVault("Garden");
    expect(dialog).toHaveTextContent(en["vaultSync.newHelp"]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    await waitFor(() => {
      expect(accountCalls(accounts, "upload")).toHaveLength(1);
    });
    expect(checked).toEqual(["/home/me/Garden"]);
    expect(core.opened).toEqual([{ folder: "/home/me/Garden", created: { statuses: ["In progress", "Blocked", "Waiting"], locale: "en-US", starters: true } }]);
    const made = core.data.vaults.find((v) => v.location.kind === "folder" && v.location.path === "/home/me/Garden");
    expect(accountCalls(accounts, "upload")).toEqual([{ vault: made?.id, server: SERVER, name: "Garden" }]);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(screen.queryByText(en["vault.none.title"])).toBeNull();
  });

  it("on the desktop: a folder that isn't empty is refused, nothing made or uploaded, and the dialog stays", async () => {
    const { platform, accounts } = situation("desktop signed in");
    accounts.checkNewFolder = () => Promise.reject(new AccountsFailure("notEmpty", "not empty", { field: "folder" }));
    const { core } = renderApp({ platform });
    const dialog = await newVault("Garden");
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    expect(await within(dialog).findByText(en["accounts.error.notEmpty"])).toBeInTheDocument();
    expect(core.opened).toEqual([]);
    expect(accountCalls(accounts, "upload")).toEqual([]);
  });

  it("on the desktop: an upload that failed is tried again for the vault made, no folder asked again", async () => {
    const { platform, accounts } = situation("desktop signed in");
    accounts.failNext("upload", new AccountsFailure("unavailable"));
    platform.picked = "/home/me/Garden";
    const { core } = renderApp({ platform });
    const dialog = await newVault("Garden");
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    platform.picked = "/home/me/Elsewhere";
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.uploadAction"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(core.opened.map((o) => o.folder)).toEqual(["/home/me/Garden"]);
    expect(screen.queryByText(en["vault.none.title"])).toBeNull();
    const made = core.data.vaults.find((v) => v.location.kind === "folder" && v.location.path === "/home/me/Garden");
    expect(accountCalls(accounts, "upload")).toEqual([
      { vault: made?.id, server: SERVER, name: "Garden" },
      { vault: made?.id, server: SERVER, name: "Garden" },
    ]);
  });

  it("on the desktop: closed after a failed upload, the vault made stays open, to upload later", async () => {
    const { platform, accounts } = situation("desktop signed in");
    accounts.failNext("upload", new AccountsFailure("unavailable"));
    platform.picked = "/home/me/Garden";
    renderApp({ platform });
    const dialog = await newVault("Garden");
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: en["accounts.cancel"] }));
    await waitFor(() => {
      expect(screen.queryByText(en["vault.none.title"])).toBeNull();
    });
    expect(accountCalls(accounts, "upload")).toHaveLength(1);
  });

  it("closing the folder picker makes nothing", async () => {
    const { platform, accounts } = situation("desktop signed in");
    platform.picked = null;
    const { core } = renderApp({ platform });
    const dialog = await newVault("Garden");
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] }));
    expect(dialog).toBeInTheDocument();
    expect(core.opened).toEqual([]);
    expect(accountCalls(accounts, "upload")).toEqual([]);
  });

  // The product owner, 2026-12-26: "same as desktop": set up as every new vault is.
  it("on the web: the platform makes it on the server and sets it up as every new vault is in the browser's own storage, no folder asked", async () => {
    const { platform, accounts } = situation("web served signed in");
    const core = createFakeCore();
    const made: string[] = [];
    const garden = { ...VAULT, id: "server:sv-garden" as VaultId, name: "Garden", location: { kind: "browser" as const } };
    accounts.createVault = (server, name, created) => {
      made.push(`${server} ${name} ${created.locale} ${created.statuses.join("/")} ${String(created.starters)}`);
      // As webAccounts does: the new server vault downloaded into the browser and open in the core.
      core.data.vaults = [...core.data.vaults, garden];
      return Promise.resolve(garden.id);
    };
    platform.pickFolder = () => Promise.reject(new Error("no folder is picked on the web"));
    renderApp({ core, platform });
    const dialog = await newVault("Garden");
    expect(dialog).toHaveTextContent(en["vaultSync.newHelpBrowser"]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.newActionBrowser"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(made).toEqual([`${SERVER} Garden en-US In progress/Blocked/Waiting true`]);
    expect(accountCalls(accounts, "upload")).toEqual([]);
    expect(screen.queryByText(en["vault.none.title"])).toBeNull();
  });

  it("asks for a name first", async () => {
    renderApp({ platform: situation("desktop signed in").platform });
    const dialog = await newVault(" ");
    expect(within(dialog).getByRole("button", { name: en["vaultSync.openAction"] })).toBeDisabled();
  });
});

// The product owner, 2026-12-26: "when I open from server again, it does not recognize that it is
// already open" (R-3.6.170).
describe("Open from server and a server vault open here already", () => {
  it.each<Situation>(["desktop signed in", "web served signed in"])("%s: said open, and chosen it is gone to, not downloaded again", async (which) => {
    const { platform, accounts } = situation(which);
    const core = createFakeCore();
    const work = { ...VAULT, id: "server:sv1" as VaultId, name: "Work" };
    core.data.vaults = [work];
    accounts.vaultsData.set(SERVER, [
      { id: "sv1", name: "Work", role: "owner", open: work.id },
      { id: "sv2", name: "Team", role: "editor" },
    ]);
    renderApp({ core, platform });
    await userEvent.click(await screen.findByRole("button", { name: /^Vault: / }));
    await userEvent.click(await screen.findByRole("menuitem", { name: en["vaultSync.openFromServer"] }));
    const dialog = await screen.findByRole("dialog", { name: en["vaultSync.openTitle"] });
    const open = await within(dialog).findByRole("radio", { name: new RegExp(`^Work`) });
    expect(open.closest("label")).toHaveTextContent(en[which.startsWith("web") ? "vaultSync.isOpenBrowser" : "vaultSync.isOpen"]);
    expect(within(dialog).getByRole("radio", { name: /^Team/ }).closest("label")).not.toHaveTextContent(en["vaultSync.isOpen"]);
    await userEvent.click(open);
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultSync.showVault"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(accountCalls(accounts, "open")).toEqual([]);
  });
});
