// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.8, R-3.12.12: Settings → Accounts and a vault's sync on the web answer as the desktop
// shell's commands do, over the one server that serves the app.
import { describe, expect, it } from "vitest";
import type { WebServer, WebSession } from "../core/webServer";
import type { WebSync } from "../core/webSync";
import type { NewVault, VaultId } from "../core/types";
import { NO_SYNC_PEOPLE } from "./accounts";
import { browserDeviceName, createWebAccounts } from "./webAccounts";
import { createWebPlatform } from "./web";
import { CoreError } from "../core/errors";

const ORIGIN = "https://sync.example.org";
const SESSION: WebSession = { userId: "u1", email: "sam@example.org", deviceId: "d1", deviceName: "Firefox on Linux" };

function setUp(opened: ReadonlyMap<string, VaultId> = new Map(), session: WebSession | null = SESSION, links: ReadonlyMap<string, string> = new Map([...opened].map(([serverVault, open]) => [open, serverVault]))) {
  const calls: string[] = [];
  let current = session;
  const server = {
    origin: ORIGIN,
    session: () => Promise.resolve(current),
    signIn: (email: string, _password: string, device: string) => {
      calls.push(`signIn ${email} ${device}`);
      current = SESSION;
      return Promise.resolve(SESSION);
    },
    signUp: (email: string, _password: string, device: string, invite?: string) => {
      calls.push(`signUp ${email} ${device}${invite === undefined ? "" : ` ${invite}`}`);
      return Promise.resolve(SESSION);
    },
    signOut: () => {
      calls.push("signOut");
      current = null;
      return Promise.resolve(true);
    },
    devices: () => Promise.resolve([]),
    revokeDevice: (id: string) => {
      calls.push(`revoke ${id}`);
      return Promise.resolve();
    },
    vaults: () => Promise.resolve([{ id: "sv1", name: "Work", role: "owner" }]),
    info: () => Promise.resolve(null),
    serverPage: () => Promise.resolve({ operator: true, accounts: [], ownVaults: [] }),
    setOperator: (userId: string, operator: boolean) => {
      calls.push(`operator ${userId} ${String(operator)}`);
      return Promise.resolve();
    },
    setSignup: (mode: string) => {
      calls.push(`signup ${mode}`);
      return Promise.resolve();
    },
    setAccountDisabled: (userId: string, disabled: boolean) => {
      calls.push(`disabled ${userId} ${String(disabled)}`);
      return Promise.resolve();
    },
    removeAccount: (userId: string) => {
      calls.push(`remove ${userId}`);
      return Promise.resolve();
    },
    exportVault: (id: string) => {
      calls.push(`export ${id}`);
      return Promise.resolve(`/vaults/${id}/export`);
    },
    importVault: (_archive: Blob, name?: string) => {
      calls.push(`import ${String(name)}`);
      return Promise.resolve({ vault: { id: "sv3", name: "Moved", role: "owner" }, head: 3, squashed: 0 });
    },
    createVault: (name: string) => {
      calls.push(`create ${name}`);
      return Promise.resolve("sv9");
    },
    acceptInvite: (token: string) => {
      calls.push(`accept ${token}`);
      return Promise.resolve({ joined: { id: "sv2", name: "Team", role: "editor" } });
    },
    vaultInvites: (id: string) => {
      calls.push(`invites ${id}`);
      return Promise.resolve({ owner: true, invites: [] });
    },
    invite: (id: string, email: string, role: string) => {
      calls.push(`invite ${id} ${email} ${role}`);
      return Promise.resolve({ invite: { id: "i1", email, role, createdAt: "a", expiresAt: "b" }, link: "https://sync.example.org/#/settings?invite=vlt_inv_x" });
    },
    revokeInvite: (id: string, invite: string) => {
      calls.push(`revoke invite ${id} ${invite}`);
      return Promise.resolve();
    },
  } as unknown as WebServer;
  const sync = {
    upload: (vault: string, name?: string) => {
      calls.push(`upload ${vault} ${String(name)}`);
      return Promise.resolve();
    },
    link: (vault: string, id: string) => {
      calls.push(`link ${vault} ${id}`);
      return Promise.resolve();
    },
    open: (id: string) => {
      calls.push(`open ${id}`);
      return Promise.resolve(`server:${id}`);
    },
    create: (id: string, name: string, created: NewVault) => {
      calls.push(`set up ${id} ${name} ${created.locale} ${created.statuses.join("/")} ${String(created.starters)}`);
      return Promise.resolve(`server:${id}`);
    },
    opened: () => Promise.resolve(opened),
    // Each vault's own link (as WebSync reads it); by default the opened ones'.
    serverVaultOf: (vault: string) => Promise.resolve(links.get(vault) ?? null),
    disconnect: (vault: string) => {
      calls.push(`disconnect ${vault}`);
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- an error as the binding raises it
      return Promise.reject({ code: "notConnected", message: "no server" });
    },
    people: () => Promise.resolve(NO_SYNC_PEOPLE),
  } as unknown as WebSync;
  return { calls, api: createWebAccounts(server, sync, () => "Chrome on macOS") };
}

describe("createWebAccounts (R-3.12.8)", () => {
  it("lists the one server, signed in or not, with no keychain and no certificate of its own", async () => {
    const { api } = setUp();
    expect(api.fixedServer).toBe(ORIGIN);
    expect(await api.list()).toEqual([{ server: ORIGIN, email: "sam@example.org", deviceId: "d1", deviceName: "Firefox on Linux", signedIn: true, storedIn: null, certificate: null }]);
    expect(await setUp(new Map(), null).api.list()).toEqual([{ server: ORIGIN, email: null, deviceId: null, deviceName: null, signedIn: false, storedIn: null, certificate: null }]);
    expect(await api.checkCertificate(ORIGIN)).toBeNull();
    await expect(api.acceptCertificate(ORIGIN, "ab")).rejects.toMatchObject({ code: "certificate" });
    await api.forgetCertificate(ORIGIN);
  });

  it("signs in and up as this browser, named as the user said or after the browser", async () => {
    const { api, calls } = setUp(new Map(), null);
    expect(await api.signIn({ server: ORIGIN, email: "sam@example.org", password: "p" })).toMatchObject({ signedIn: true });
    await api.signUp({ server: ORIGIN, email: "sam@example.org", password: "p", deviceName: " Desk " });
    expect(calls).toEqual(["signIn sam@example.org Chrome on macOS", "signUp sam@example.org Desk"]);
  });

  it("signs up with the invite that lets its address in (R-3.8.2, assumed 2026-12-22)", async () => {
    const { api, calls } = setUp(new Map(), null);
    await api.signUp({ server: ORIGIN, email: "sam@example.org", password: "p", invite: "vlt_inv_abc" });
    expect(calls).toEqual(["signUp sam@example.org Chrome on macOS vlt_inv_abc"]);
  });

  it("refuses any other server: the web app syncs only with its own (app-sync §Q2)", async () => {
    const { api, calls } = setUp();
    await expect(api.signIn({ server: "https://elsewhere", email: "a", password: "p" })).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.serverVaults("https://elsewhere")).rejects.toMatchObject({ code: "invalidAddress" });
    expect(calls).toEqual([]);
  });

  it("R-3.8.20, R-3.8.22: asks its own server what it offers and joins by invite there, and no other", async () => {
    const { calls, api } = setUp();
    expect(await api.info?.(ORIGIN)).toBeNull();
    expect(await api.acceptInvite?.(ORIGIN, "vlt_inv_x")).toEqual({ joined: { id: "sv2", name: "Team", role: "editor" } });
    expect(calls).toEqual(["accept vlt_inv_x"]);
    await expect(api.acceptInvite?.("https://elsewhere.example", "vlt_inv_x")).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.info?.("https://elsewhere.example")).rejects.toMatchObject({ code: "invalidAddress" });
  });

  it("R-3.8.23, R-3.8.24: reads its own server's page, changes its operators, sign-up and accounts, exports and imports there, and nowhere else", async () => {
    const { calls, api } = setUp();
    expect(await api.serverPage?.(ORIGIN)).toEqual({ operator: true, accounts: [], ownVaults: [] });
    // Where the browser downloads it from (the archive is never read into the page, R-3.8.24).
    expect(await api.exportVault?.(ORIGIN, "sv1")).toBe("/vaults/sv1/export");
    expect(await api.importVault?.(ORIGIN, new Blob(["a"]), "Moved")).toMatchObject({ vault: { id: "sv3" }, head: 3 });
    await api.setOperator?.(ORIGIN, "u2", true);
    await api.setSignup?.(ORIGIN, "open");
    await api.setAccountDisabled?.(ORIGIN, "u2", true);
    await api.removeAccount?.(ORIGIN, "u2");
    const asked = ["export sv1", "import Moved", "operator u2 true", "signup open", "disabled u2 true", "remove u2"];
    expect(calls).toEqual(asked);
    const elsewhere = "https://elsewhere.example";
    await expect(api.serverPage?.(elsewhere)).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.setOperator?.(elsewhere, "u2", true)).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.setSignup?.(elsewhere, "open")).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.setAccountDisabled?.(elsewhere, "u2", true)).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.removeAccount?.(elsewhere, "u2")).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.exportVault?.(elsewhere, "sv1")).rejects.toMatchObject({ code: "invalidAddress" });
    await expect(api.importVault?.(elsewhere, new Blob(["a"]))).rejects.toMatchObject({ code: "invalidAddress" });
    expect(calls).toHaveLength(asked.length);
  });

  it("revokes another device, and signs out for this browser's own", async () => {
    const { api, calls } = setUp();
    expect(await api.revokeDevice(ORIGIN, "d2")).toBe(false);
    expect(await api.revokeDevice(ORIGIN, "d1")).toBe(true);
    expect(calls).toEqual(["revoke d2", "signOut"]);
    expect(await api.signOut(ORIGIN)).toEqual({ serverTold: true });
    expect(await api.devices(ORIGIN)).toEqual([]);
  });

  it("connects vaults through the sync, its refusals as the accounts UI reads them", async () => {
    const { api, calls } = setUp();
    expect(await api.serverVaults(ORIGIN)).toEqual([{ id: "sv1", name: "Work", role: "owner" }]);
    await api.upload("v1", ORIGIN);
    await api.upload("v1", ORIGIN, "Named");
    await api.link("v1", ORIGIN, "sv1");
    expect(await api.open(ORIGIN, "sv1", "")).toBe("server:sv1");
    await expect(api.disconnect("v1")).rejects.toMatchObject({ code: "notConnected", name: "AccountsFailure" });
    expect(await api.people("v1")).toEqual(NO_SYNC_PEOPLE);
    expect(calls).toEqual(["upload v1 undefined", "upload v1 Named", "link v1 sv1", "open sv1", "disconnect v1"]);
  });

  // docs/proposals/open-vaults-and-unknown-projects.md §3: New vault on the web.
  // The product owner, 2026-12-26: "same as desktop": set up as every new vault is, in the
  // folder the new server vault syncs into (R-3.12.12).
  it("makes a new vault on its own server and sets it up as every new vault is, in the folder it syncs into, and on no other server", async () => {
    const { api, calls } = setUp();
    const created = { statuses: ["Zu erledigen", "Erledigt"], locale: "de-CH", starters: true };
    expect(await api.createVault?.(ORIGIN, "Garten", created)).toBe("server:sv9");
    expect(calls).toEqual(["create Garten", "set up sv9 Garten de-CH Zu erledigen/Erledigt true"]);
    await expect(api.createVault?.("https://elsewhere.example", "Garden", created)).rejects.toMatchObject({ code: "invalidAddress" });
    expect(calls).toHaveLength(2);
  });

  // R-3.8.8, docs/proposals/open-vaults-and-unknown-projects.md task 06: a vault's invites go to
  // the server vault this browser's vault syncs with, and a vault on this device only has none.
  it("asks a vault's invites of the server vault it syncs with, and refuses one that syncs with none", async () => {
    const { api, calls } = setUp(new Map([["sv1", "browser" as VaultId]]));
    expect(await api.vaultInvites?.("browser")).toEqual({ owner: true, invites: [] });
    expect((await api.invite?.("browser", "ana@example.org", "editor"))?.link).toBe("https://sync.example.org/#/settings?invite=vlt_inv_x");
    await api.revokeInvite?.("browser", "i1");
    expect(calls).toEqual(["invites sv1", "invite sv1 ana@example.org editor", "revoke invite sv1 i1"]);
    await expect(api.vaultInvites?.("local")).rejects.toMatchObject({ code: "notConnected" });
    await expect(api.invite?.("local", "ana@example.org", "viewer")).rejects.toMatchObject({ code: "notConnected" });
    await expect(api.revokeInvite?.("local", "i1")).rejects.toMatchObject({ code: "notConnected" });
    expect(calls).toHaveLength(3);
  });

  // Review app-ui-core#1: a second open vault syncing with the same server vault has its invites there.
  it("asks a second open vault's invites of the server vault it syncs with, though another open vault syncs with it too", async () => {
    const { api, calls } = setUp(new Map([["sv1", "browser" as VaultId]]), SESSION, new Map([["browser", "sv1"], ["browser-2", "sv1"]]));
    expect(await api.vaultInvites?.("browser-2")).toEqual({ owner: true, invites: [] });
    await api.invite?.("browser-2", "ana@example.org", "editor");
    await api.revokeInvite?.("browser-2", "i1");
    expect(calls).toEqual(["invites sv1", "invite sv1 ana@example.org editor", "revoke invite sv1 i1"]);
  });

  // The product owner, 2026-12-26: Open from server didn't know a server vault already open.
  it("R-3.6.170: lists each server vault with the open vault in this browser that syncs with it", async () => {
    const { api } = setUp(new Map([["sv1", "browser" as VaultId]]));
    expect(await api.serverVaults(ORIGIN)).toEqual([{ id: "sv1", name: "Work", role: "owner", open: "browser" }]);
  });

  it.each([
    ["Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0", "Firefox on Linux"],
    ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15", "Safari on macOS"],
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36 Edg/131.0", "Edge on Windows"],
    ["Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36", "Chrome on Android"],
    ["Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 Version/18.1 Mobile Safari/604.1", "Safari on iOS"],
    ["curl/8", "Browser"],
  ])("names a browser's device after it: %s", (agent, name) => {
    expect(browserDeviceName(agent)).toBe(name);
  });
});

describe("the web platform served by a server (R-3.6.35, R-3.8.18)", () => {
  it("reports an internal error to the server, and has its accounts", () => {
    const reports: unknown[] = [];
    const { api } = setUp();
    const platform = createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("no")) }, {
      accounts: api,
      report: (r) => {
        reports.push(r);
        return Promise.resolve();
      },
    });
    expect(platform.accounts).toBe(api);
    platform.reportError(new CoreError("internal", "broken"), "syncRound");
    expect(reports).toEqual([{ code: "internal", operation: "syncRound", detail: "broken", appVersion: expect.stringMatching(/^\d+\.\d+\.\d+/u) as unknown }]);
    const alone = createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("no")) });
    expect(alone.accounts).toBeUndefined();
    alone.reportError(new CoreError("internal", "broken"), "x");
  });

  // Regression: in WebKit a round in flight as the page navigated away failed with "Responsible
  // document is not fully active" (its Web Lock) or "Promise was rejected because the browsing
  // context is going away", and the page reported that to the server as an internal error.
  it("reports nothing while the page is going away, and again once it is back (R-3.12.8)", () => {
    const reports: string[] = [];
    const page = new EventTarget();
    const platform = createWebPlatform(
      true,
      { can: () => false, pick: () => Promise.reject(new Error("no")) },
      {
        accounts: setUp().api,
        report: (r) => {
          reports.push(r.detail);
          return Promise.resolve();
        },
      },
      undefined,
      page,
    );
    page.dispatchEvent(new Event("pagehide"));
    platform.reportError(new CoreError("internal", "Responsible document is not fully active"), "syncRound");
    expect(reports).toEqual([]);
    page.dispatchEvent(new Event("pageshow"));
    platform.reportError(new CoreError("internal", "broken"), "syncRound");
    expect(reports).toEqual(["broken"]);
  });
});
