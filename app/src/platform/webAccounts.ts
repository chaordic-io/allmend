// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Accounts and a vault's sync on the web (R-3.12.8, R-3.12.12; docs/proposals/app-sync.md
// §3.1, §3.2, §3.13, §Q2): the same AccountsApi the desktop shell answers, over the one server that
// serves the app. Its one account row is that server, signed in or not; there are no certificates
// to check (the browser checks them) and no folder to pick (a server vault opens into the
// browser's own storage).
import type { WebServer, WebSession } from "../core/webServer";
import type { WebSync } from "../core/webSync";
import type { VaultId } from "../core/types";
import { AccountsFailure, toAccountsFailure, type AccountsApi, type AccountView, type SignInRequest } from "./accounts";

/** The device name a browser signs in as when none is given: the browser and the system, as the page knows them. */
export function browserDeviceName(agent: string = globalThis.navigator.userAgent): string {
  const has = (word: string) => agent.includes(word);
  const browser = has("Edg/") ? "Edge" : has("Firefox/") ? "Firefox" : has("Chrome/") ? "Chrome" : has("Safari/") ? "Safari" : "Browser";
  const system = has("Windows") ? "Windows" : has("iPhone") || has("iPad") ? "iOS" : has("Android") ? "Android" : has("Mac OS X") ? "macOS" : has("Linux") ? "Linux" : null;
  return system === null ? browser : `${browser} on ${system}`;
}

function viewOf(server: string, session: WebSession | null): AccountView {
  return {
    server,
    email: session?.email ?? null,
    deviceId: session?.deviceId ?? null,
    deviceName: session?.deviceName ?? null,
    signedIn: session !== null,
    // The browser keeps the cookie; no keychain or file of the app's.
    storedIn: null,
    certificate: null,
  };
}

/** A refusal as the accounts UI reads it, whatever threw it. */
async function failing<T>(f: () => Promise<T>): Promise<T> {
  try {
    return await f();
  } catch (raw) {
    throw toAccountsFailure(raw);
  }
}

export function createWebAccounts(server: WebServer, sync: WebSync, deviceName: () => string = () => browserDeviceName()): AccountsApi {
  const origin = server.origin;
  /** Every call names a server; the web app has only its own. */
  const own = (named: string) => {
    if (named !== origin) throw new AccountsFailure("invalidAddress", `the web app syncs only with ${origin}`);
  };
  /** The server vault the open vault `vault` syncs with; `notConnected` for one on this device only. */
  const serverVaultOf = async (vault: string): Promise<string> => {
    const serverVault = await sync.serverVaultOf(vault as VaultId);
    if (serverVault !== null) return serverVault;
    throw new AccountsFailure("notConnected", "the vault syncs with no server");
  };
  const named = (request: SignInRequest) => (request.deviceName === undefined || request.deviceName.trim() === "" ? deviceName() : request.deviceName.trim());
  return {
    fixedServer: origin,
    list: () =>
      failing(async () => {
        // Out of reach: shown signed out rather than not at all, so signing in stays at hand.
        const session = await server.session().catch(() => null);
        return [viewOf(origin, session)];
      }),
    signIn: (request) =>
      failing(async () => {
        own(request.server);
        return viewOf(origin, await server.signIn(request.email, request.password, named(request)));
      }),
    signUp: (request) =>
      failing(async () => {
        own(request.server);
        return viewOf(origin, await server.signUp(request.email, request.password, named(request), request.invite));
      }),
    signOut: (named) =>
      failing(async () => {
        own(named);
        return { serverTold: await server.signOut() };
      }),
    devices: (named) =>
      failing(async () => {
        own(named);
        return server.devices();
      }),
    revokeDevice: (named, deviceId) =>
      failing(async () => {
        own(named);
        const session = await server.session();
        // This browser's own device: signing out is revoking it, and clears the cookie too.
        if (session !== null && session.deviceId === deviceId) {
          await server.signOut();
          return true;
        }
        await server.revokeDevice(deviceId);
        return false;
      }),
    // The browser checks the page's certificate before the app runs at all.
    checkCertificate: () => Promise.resolve(null),
    acceptCertificate: () => Promise.reject(new AccountsFailure("certificate", "the browser checks the server's certificate")),
    forgetCertificate: () => Promise.resolve(),
    // Each with the open vault in this browser that syncs with it: Open from server goes to that
    // one instead of downloading the server vault again (R-3.6.170).
    serverVaults: (named) =>
      failing(async () => {
        own(named);
        const [listed, opened] = await Promise.all([server.vaults(), sync.opened()]);
        return listed.map((v) => {
          const open = opened.get(v.id);
          return open === undefined ? v : { ...v, open };
        });
      }),
    upload: (vault, named, name) =>
      failing(async () => {
        own(named);
        await sync.upload(vault as VaultId, name);
      }),
    link: (vault, named, vaultId) =>
      failing(async () => {
        own(named);
        await sync.link(vault as VaultId, vaultId);
      }),
    open: (named, vaultId) =>
      failing(async () => {
        own(named);
        return sync.open(vaultId);
      }),
    // A new server vault, and a vault set up as every new vault is in the folder of the
    // browser's own storage it syncs into, remembered for the next visit as every server vault's
    // folder is (R-3.12.12); its first round uploads what it was set up with.
    createVault: (named, name, created) =>
      failing(async () => {
        own(named);
        return sync.create(await server.createVault(name), name, created);
      }),
    disconnect: (vault) => failing(() => sync.disconnect(vault as VaultId)),
    info: (named) =>
      failing(async () => {
        own(named);
        return server.info();
      }),
    acceptInvite: (named, token) =>
      failing(async () => {
        own(named);
        return server.acceptInvite(token);
      }),
    serverPage: (named) =>
      failing(async () => {
        own(named);
        return server.serverPage();
      }),
    setOperator: (named, userId, operator) =>
      failing(async () => {
        own(named);
        await server.setOperator(userId, operator);
      }),
    setSignup: (named, mode) =>
      failing(async () => {
        own(named);
        await server.setSignup(mode);
      }),
    setAccountDisabled: (named, userId, disabled) =>
      failing(async () => {
        own(named);
        await server.setAccountDisabled(userId, disabled);
      }),
    removeAccount: (named, userId) =>
      failing(async () => {
        own(named);
        await server.removeAccount(userId);
      }),
    exportVault: (named, vaultId) =>
      failing(async () => {
        own(named);
        return server.exportVault(vaultId);
      }),
    importVault: (named, archive, name) =>
      failing(async () => {
        own(named);
        return server.importVault(archive, name);
      }),
    // A vault's invites (R-3.8.8): its server vault is the one this browser's vault syncs with.
    vaultInvites: (vault) => failing(async () => server.vaultInvites(await serverVaultOf(vault))),
    invite: (vault, email, role) => failing(async () => server.invite(await serverVaultOf(vault), email, role)),
    revokeInvite: (vault, inviteId) => failing(async () => server.revokeInvite(await serverVaultOf(vault), inviteId)),
    people: (vault) => sync.people(vault as VaultId),
  };
}
