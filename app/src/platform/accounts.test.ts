// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.4.32 to R-3.4.34: the shell's account and sync commands, their replies checked at the
// boundary and their refusals kept with code, field, certificate and paths.
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import fc from "fast-check";
import { afterEach, describe, expect, it } from "vitest";
import {
  ACCOUNT_COMMANDS,
  ACCOUNTS_ERROR_CODES,
  AccountsFailure,
  acceptable,
  certificateIn,
  decodeAccounts,
  decodeAgentToken,
  decodeAgentTokens,
  decodeCloudAgentToken,
  decodeCertificateCheck,
  decodeDevices,
  decodeImported,
  decodeInfo,
  decodeInviteOutcome,
  decodeCreatedInvite,
  decodeVaultInvites,
  decodeServerPage,
  decodeServerVaults,
  decodeSyncPeople,
  toAccountsFailure,
} from "./accounts";
import { createTauriAccounts } from "./tauri";

afterEach(() => {
  clearMocks();
});

const SERVER = "https://sync.example.com";
const INVITE = { id: "i1", email: "ana@example.org", role: "editor", createdAt: "2026-12-26T10:00:00Z", expiresAt: "2027-01-02T10:00:00Z" } as const;
const INVITE_LINK = `${SERVER}/#/settings?invite=vlt_inv_1`;

describe("the account replies", () => {
  it("decodes an account, a missing field read as none, and refuses a wrong one", () => {
    expect(decodeAccounts([{ server: SERVER, email: "me@example.com", deviceId: "d1", deviceName: "Laptop", signedIn: true, storedIn: "file" }])).toEqual([
      { server: SERVER, email: "me@example.com", deviceId: "d1", deviceName: "Laptop", signedIn: true, storedIn: "file", certificate: null },
    ]);
    expect(() => decodeAccounts([{ server: SERVER, signedIn: "yes" }])).toThrow(TypeError);
    expect(() => decodeAccounts([{ server: SERVER, signedIn: true, storedIn: "disk" }])).toThrow(TypeError);
    expect(() => decodeAccounts({})).toThrow(TypeError);
  });

  it("decodes devices and server vaults", () => {
    expect(decodeDevices([{ id: "d1", name: "Laptop", createdAt: "2026-12-22T08:00:00Z", lastUsedAt: null, current: true }])).toEqual([
      { id: "d1", name: "Laptop", createdAt: "2026-12-22T08:00:00Z", lastUsedAt: null, current: true },
    ]);
    expect(() => decodeDevices([{ id: "d1", name: "Laptop", current: true }])).toThrow(TypeError);
    expect(decodeServerVaults([{ id: "v", name: "Team", role: "editor" }])).toEqual([{ id: "v", name: "Team", role: "editor" }]);
    expect(() => decodeServerVaults([{ id: "v" }])).toThrow(TypeError);
    // R-3.6.170: the open vault here that syncs with it, when one does.
    expect(decodeServerVaults([{ id: "v", name: "Team", role: "editor", open: "f1" }])).toEqual([{ id: "v", name: "Team", role: "editor", open: "f1" }]);
    expect(() => decodeServerVaults([{ id: "v", name: "Team", role: "editor", open: 3 }])).toThrow(TypeError);
  });

  it("decodes who is who in a vault on a server (app-sync §3.7), and refuses a name that is no text", () => {
    expect(decodeSyncPeople({ me: "bo", names: { "user:u1": "ana", "device:d1": "Laptop" } })).toEqual({ me: "bo", names: { "user:u1": "ana", "device:d1": "Laptop" } });
    expect(decodeSyncPeople({ names: {} })).toEqual({ me: null, names: {} });
    expect(() => decodeSyncPeople({ me: null, names: { "user:u1": 7 } })).toThrow(TypeError);
    expect(() => decodeSyncPeople({ me: 3, names: {} })).toThrow(TypeError);
    expect(() => decodeSyncPeople(null)).toThrow(TypeError);
  });

  it("reads each certificate problem the shell sends, and only those", () => {
    expect(decodeCertificateCheck(null)).toBeNull();
    expect(decodeCertificateCheck({ kind: "selfSigned", fingerprint: "ab" })).toEqual({ kind: "selfSigned", fingerprint: "ab" });
    expect(certificateIn({ kind: "changed", pinned: "a", presented: "b" })).toEqual({ kind: "changed", pinned: "a", presented: "b" });
    expect(certificateIn({ kind: "other", fingerprint: "a", reason: "revoked" })).toEqual({ kind: "other", fingerprint: "a", reason: "revoked" });
    expect(certificateIn({ kind: "changed", pinned: "a" })).toBeUndefined();
    expect(() => decodeCertificateCheck({ kind: "nope" })).toThrow(TypeError);
  });

  it("R-3.8.20: decodes a server's info in the server's own shape, null when it doesn't say", () => {
    const info = { name: "Home", url: SERVER, signup: "invite", sign_in: ["password"], limits: { vaults_per_account: 2, members_per_vault: null, storage_per_account: 1048576, file_bytes: 1024 } };
    expect(decodeInfo(info)).toEqual({ name: "Home", url: SERVER, signup: "invite", signIn: ["password"], vaultsPerAccount: 2, membersPerVault: null, storagePerAccount: 1048576, fileBytes: 1024 });
    expect(decodeInfo(null)).toBeNull();
    expect(() => decodeInfo({ name: "Home" })).toThrow(TypeError);
  });

  // Since task app-sync/41 the shell's page names this account's id and each account's role and
  // whether it is disabled (R-3.6.175, R-3.8.23), so the desktop page offers the operator's controls.
  it("R-3.6.175: decodes the Server page with this account's id and each account's role, and refuses one without them", () => {
    const account = { id: "u1", email: "me@example.com", createdAt: "2026-12-22T08:00:00Z", vaultsOwned: 1, devices: 2, lastUsedAt: null, operator: true, disabled: false };
    const page = { userId: "u1", operator: true, accounts: [account], ownVaults: [{ id: "v", name: "Team", role: "owner" }] };
    expect(decodeServerPage(page)).toEqual(page);
    expect(decodeServerPage({ userId: "u2", operator: false, accounts: [], ownVaults: [] })).toEqual({ userId: "u2", operator: false, accounts: [], ownVaults: [] });
    expect(() => decodeServerPage({ ...page, accounts: [{ ...account, devices: -1 }] })).toThrow(TypeError);
    expect(() => decodeServerPage({ ...page, ownVaults: [{ id: "v" }] })).toThrow(TypeError);
    expect(() => decodeServerPage({ ...page, operator: "yes" })).toThrow(TypeError);
    for (const userId of [undefined, "", 7]) expect(() => decodeServerPage({ ...page, userId })).toThrow(TypeError);
    for (const field of ["operator", "disabled"]) {
      expect(() => decodeServerPage({ ...page, accounts: [{ ...account, [field]: undefined }] })).toThrow(TypeError);
      expect(() => decodeServerPage({ ...page, accounts: [{ ...account, [field]: "no" }] })).toThrow(TypeError);
    }
  });

  it("R-3.8.24, R-3.8.8: decodes an import (null: cancelled) and an invite's outcome", () => {
    const vault = { id: "v", name: "Team", role: "owner" };
    expect(decodeImported({ vault, head: 4, squashed: 0 })).toEqual({ vault, head: 4, squashed: 0 });
    expect(decodeImported(null)).toBeNull();
    expect(() => decodeImported({ vault, head: 1.5, squashed: 0 })).toThrow(TypeError);
    expect(decodeInviteOutcome({ joined: vault })).toEqual({ joined: vault });
    for (const refused of ["expired", "notFound", "wrongAccount", "alreadyMember", "quota"] as const) expect(decodeInviteOutcome({ refused })).toEqual({ refused });
    expect(() => decodeInviteOutcome({ refused: "nope" })).toThrow(TypeError);
    expect(() => decodeInviteOutcome({})).toThrow(TypeError);
  });

  it("R-3.4.33: only a self-signed certificate or a changed one's new fingerprint can be accepted", () => {
    expect(acceptable({ kind: "selfSigned", fingerprint: "a" })).toBe("a");
    expect(acceptable({ kind: "changed", pinned: "a", presented: "b" })).toBe("b");
    for (const kind of ["expired", "wrongName", "unknownIssuer"] as const) expect(acceptable({ kind, fingerprint: "a" })).toBeNull();
    expect(acceptable({ kind: "other", fingerprint: "a", reason: "r" })).toBeNull();
  });
});

describe("R-3.8.8: a vault's invites", () => {
  it("decodes an owner's invites and an invite made, and refuses what the shell never sends", () => {
    expect(decodeVaultInvites({ owner: true, invites: [INVITE] })).toEqual({ owner: true, invites: [INVITE] });
    expect(decodeVaultInvites({ owner: false, invites: [] })).toEqual({ owner: false, invites: [] });
    // Nobody but an owner is shown invites.
    expect(() => decodeVaultInvites({ owner: false, invites: [INVITE] })).toThrow(TypeError);
    expect(() => decodeVaultInvites({ owner: true, invites: [{ ...INVITE, role: "owner" }] })).toThrow(TypeError);
    expect(() => decodeVaultInvites({ owner: true, invites: [{ ...INVITE, expiresAt: null }] })).toThrow(TypeError);
    expect(() => decodeVaultInvites({ invites: [] })).toThrow(TypeError);
    expect(decodeCreatedInvite({ invite: INVITE, link: INVITE_LINK })).toEqual({ invite: INVITE, link: INVITE_LINK });
    expect(() => decodeCreatedInvite({ invite: INVITE, link: "" })).toThrow(TypeError);
    expect(() => decodeCreatedInvite({ link: INVITE_LINK })).toThrow(TypeError);
  });
});

describe("R-3.4.36, R-3.8.7: agent tokens", () => {
  const token = { id: "t1", name: "claude", role: "editor", vaultIds: ["v1"], createdAt: "2026-12-23T08:00:00Z", lastUsedAt: null, keptHere: true, refused: false };

  it("decodes a token and a list, and refuses one without its marks", () => {
    expect(decodeAgentToken(token)).toEqual(token);
    expect(decodeAgentTokens([token, { ...token, id: "t2", createdAt: null, refused: true }])).toHaveLength(2);
    expect(() => decodeAgentToken({ ...token, keptHere: "yes" })).toThrow(TypeError);
    expect(() => decodeAgentToken({ ...token, vaultIds: [1] })).toThrow(TypeError);
    expect(() => decodeAgentTokens({})).toThrow(TypeError);
  });

  it("R-3.6.78: decodes a cloud agent's token with its secret, and refuses one without", () => {
    const cloud = { token: { ...token, keptHere: false }, secret: "vlt_agt_s" };
    expect(decodeCloudAgentToken(cloud)).toEqual(cloud);
    expect(() => decodeCloudAgentToken({ ...cloud, secret: "" })).toThrow(TypeError);
    expect(() => decodeCloudAgentToken({ token: cloud.token })).toThrow(TypeError);
    expect(() => decodeCloudAgentToken({ ...cloud, token: { ...token, refused: 1 } })).toThrow(TypeError);
    expect(() => decodeCloudAgentToken(null)).toThrow(TypeError);
  });

  it("decodes back any token the shell can send", () => {
    const view = fc.record({
      id: fc.string(),
      name: fc.string(),
      role: fc.constantFrom("viewer", "editor"),
      vaultIds: fc.array(fc.string()),
      createdAt: fc.option(fc.string(), { nil: null }),
      lastUsedAt: fc.option(fc.string(), { nil: null }),
      keptHere: fc.boolean(),
      refused: fc.boolean(),
    });
    fc.assert(
      fc.property(view, (sent) => {
        expect(decodeAgentToken(JSON.parse(JSON.stringify(sent)))).toEqual(sent);
      }),
    );
  });
});

describe("toAccountsFailure", () => {
  it("keeps every code the shell sends, with its field, certificate and paths", () => {
    fc.assert(
      fc.property(fc.constantFrom(...ACCOUNTS_ERROR_CODES), fc.option(fc.string(), { nil: undefined }), fc.array(fc.string()), (code, field, paths) => {
        const failure = toAccountsFailure({ code, message: "m", field, paths });
        expect(failure.code).toBe(code);
        expect(failure.field).toBe(field);
        expect(failure.paths).toEqual(paths);
      }),
    );
  });

  it("keeps the server's own code a refusal came with (R-3.8.11), and none for anything else", () => {
    expect(toAccountsFailure({ code: "refused", serverCode: "invalid_archive" }).serverCode).toBe("invalid_archive");
    expect(toAccountsFailure({ code: "refused", serverCode: 7 }).serverCode).toBeUndefined();
    expect(toAccountsFailure({ code: "refused" }).serverCode).toBeUndefined();
  });

  it("makes anything else internal", () => {
    expect(toAccountsFailure({ code: "teapot" }).code).toBe("internal");
    expect(toAccountsFailure(new Error("boom")).code).toBe("internal");
    expect(toAccountsFailure("boom").message).toBe("boom");
    const failure = new AccountsFailure("unavailable");
    expect(toAccountsFailure(failure)).toBe(failure);
  });
});

describe("the Tauri accounts adapter", () => {
  it("sends each command with the shell's argument names", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === ACCOUNT_COMMANDS.signIn) return { server: SERVER, email: "me@example.com", deviceId: "d1", deviceName: "Laptop", signedIn: true, storedIn: "keychain", certificate: null };
      if (cmd === ACCOUNT_COMMANDS.open) return { vault: "v-new", state: "synced" };
      if (cmd === ACCOUNT_COMMANDS.revokeDevice) return false;
      if (cmd === ACCOUNT_COMMANDS.signUp) return { server: SERVER, signedIn: true };
      if (cmd === ACCOUNT_COMMANDS.signOut) return { serverTold: false };
      if (cmd === ACCOUNT_COMMANDS.list || cmd === ACCOUNT_COMMANDS.devices || cmd === ACCOUNT_COMMANDS.serverVaults) return [];
      if (cmd === ACCOUNT_COMMANDS.acceptCertificate) return "ab";
      if (cmd === ACCOUNT_COMMANDS.people) return { me: "bo", names: { "user:u1": "ana" } };
      if (cmd === ACCOUNT_COMMANDS.findServer) return SERVER;
      if (cmd === ACCOUNT_COMMANDS.acceptInvite) return { refused: "expired" };
      if (cmd === ACCOUNT_COMMANDS.vaultInvites) return { owner: true, invites: [INVITE] };
      if (cmd === ACCOUNT_COMMANDS.invite) return { invite: INVITE, link: INVITE_LINK };
      if (cmd === ACCOUNT_COMMANDS.serverPage) return { userId: "u1", operator: false, accounts: [], ownVaults: [] };
      if (cmd === ACCOUNT_COMMANDS.exportVaultFile) return true;
      if (cmd === ACCOUNT_COMMANDS.agentTokens) return [];
      if (cmd === ACCOUNT_COMMANDS.issueAgentToken || cmd === ACCOUNT_COMMANDS.restoreAgentToken) return { id: "t1", name: "claude", role: "viewer", vaultIds: ["v1"], createdAt: null, lastUsedAt: null, keptHere: true, refused: false };
      if (cmd === ACCOUNT_COMMANDS.forgetAgentToken) return true;
      if (cmd === ACCOUNT_COMMANDS.issueCloudAgentToken) return { token: { id: "t2", name: "chatgpt", role: "editor", vaultIds: ["v1"], createdAt: "2026-12-25T08:00:00Z", lastUsedAt: null, keptHere: false, refused: false }, secret: "vlt_agt_s" };
      return null;
    });
    const api = createTauriAccounts(() => undefined);
    await api.signIn({ server: SERVER, email: "me@example.com", password: "pw", deviceName: "  " });
    expect(await api.open(SERVER, "sv-1", "/home/me/Team")).toBe("v-new");
    // New vault's folder (docs/proposals/open-vaults-and-unknown-projects.md §3).
    await api.checkNewFolder?.("/home/me/Garden");
    expect(await api.revokeDevice(SERVER, "d2")).toBe(false);
    await api.upload("v1", SERVER);
    await api.link("v1", SERVER, "sv-1");
    expect(await api.list()).toEqual([]);
    await api.signUp({ server: SERVER, email: "me@example.com", password: "pw", deviceName: "Laptop" });
    expect(await api.signOut(SERVER)).toEqual({ serverTold: false });
    expect(await api.devices(SERVER)).toEqual([]);
    expect(await api.checkCertificate(SERVER)).toBeNull();
    expect(await api.acceptCertificate(SERVER, "ab")).toBe("ab");
    await api.forgetCertificate(SERVER);
    expect(await api.serverVaults(SERVER)).toEqual([]);
    await api.upload("v1", SERVER, "Team");
    await api.disconnect("v1");
    expect(await api.people("v1")).toEqual({ me: "bo", names: { "user:u1": "ana" } });
    expect(await api.findServer?.("me@example.com")).toBe(SERVER);
    expect(await api.info?.(SERVER)).toBeNull();
    expect(await api.acceptInvite?.(SERVER, "vlt_inv_1")).toEqual({ refused: "expired" });
    expect(await api.serverPage?.(SERVER)).toEqual({ userId: "u1", operator: false, accounts: [], ownVaults: [] });
    // A vault's invites, by the open vault (R-3.8.8).
    expect(await api.vaultInvites?.("v1")).toEqual({ owner: true, invites: [INVITE] });
    expect(await api.invite?.("v1", "ana@example.org", "editor")).toEqual({ invite: INVITE, link: INVITE_LINK });
    await api.revokeInvite?.("v1", "i1");
    // The operator's controls (R-3.8.23).
    await api.setOperator?.(SERVER, "u2", true);
    await api.setSignup?.(SERVER, "open");
    await api.setAccountDisabled?.(SERVER, "u2", false);
    await api.removeAccount?.(SERVER, "u2");
    expect(await api.exportVaultFile?.(SERVER, "sv-1", "Team.allmend-history.jsonl")).toBe(true);
    expect(await api.importVaultFile?.(SERVER)).toBeNull();
    // A sign-up from an invite names it (R-3.8.2).
    await api.signUp({ server: SERVER, email: "me@example.com", password: "pw", invite: "vlt_inv_1" });
    // A local agent's own token (R-3.4.36, R-3.8.7).
    expect(await api.agentTokens?.(SERVER)).toEqual([]);
    await api.revokeAgentToken?.(SERVER, "t1");
    expect((await api.issueAgentToken?.("v1", "claude", true))?.keptHere).toBe(true);
    expect(await api.forgetAgentToken?.(SERVER, "claude")).toBe(true);
    expect((await api.restoreAgentToken?.(SERVER, "claude", "viewer", ["v1"]))?.role).toBe("viewer");
    // An agent in the cloud's token, shown once (R-3.6.78).
    expect((await api.issueCloudAgentToken?.("v1", "chatgpt", false))?.secret).toBe("vlt_agt_s");
    expect(calls).toEqual([
      // An empty device name is left to the shell, which takes the host name.
      { cmd: ACCOUNT_COMMANDS.signIn, args: { server: SERVER, email: "me@example.com", password: "pw", deviceName: null } },
      { cmd: ACCOUNT_COMMANDS.open, args: { server: SERVER, vaultId: "sv-1", folder: "/home/me/Team" } },
      { cmd: ACCOUNT_COMMANDS.checkNewFolder, args: { folder: "/home/me/Garden" } },
      { cmd: ACCOUNT_COMMANDS.revokeDevice, args: { server: SERVER, deviceId: "d2" } },
      { cmd: ACCOUNT_COMMANDS.upload, args: { vault: "v1", server: SERVER, name: null } },
      { cmd: ACCOUNT_COMMANDS.link, args: { vault: "v1", server: SERVER, vaultId: "sv-1" } },
      { cmd: ACCOUNT_COMMANDS.list, args: {} },
      { cmd: ACCOUNT_COMMANDS.signUp, args: { server: SERVER, email: "me@example.com", password: "pw", deviceName: "Laptop" } },
      { cmd: ACCOUNT_COMMANDS.signOut, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.devices, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.checkCertificate, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.acceptCertificate, args: { server: SERVER, fingerprint: "ab" } },
      { cmd: ACCOUNT_COMMANDS.forgetCertificate, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.serverVaults, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.upload, args: { vault: "v1", server: SERVER, name: "Team" } },
      { cmd: ACCOUNT_COMMANDS.disconnect, args: { vault: "v1" } },
      { cmd: ACCOUNT_COMMANDS.people, args: { vault: "v1" } },
      { cmd: ACCOUNT_COMMANDS.findServer, args: { text: "me@example.com" } },
      { cmd: ACCOUNT_COMMANDS.info, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.acceptInvite, args: { server: SERVER, token: "vlt_inv_1" } },
      { cmd: ACCOUNT_COMMANDS.serverPage, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.vaultInvites, args: { vault: "v1" } },
      { cmd: ACCOUNT_COMMANDS.invite, args: { vault: "v1", email: "ana@example.org", role: "editor" } },
      { cmd: ACCOUNT_COMMANDS.revokeInvite, args: { vault: "v1", inviteId: "i1" } },
      { cmd: ACCOUNT_COMMANDS.setOperator, args: { server: SERVER, userId: "u2", operator: true } },
      { cmd: ACCOUNT_COMMANDS.setSignup, args: { server: SERVER, mode: "open" } },
      { cmd: ACCOUNT_COMMANDS.setAccountDisabled, args: { server: SERVER, userId: "u2", disabled: false } },
      { cmd: ACCOUNT_COMMANDS.removeAccount, args: { server: SERVER, userId: "u2" } },
      { cmd: ACCOUNT_COMMANDS.exportVaultFile, args: { server: SERVER, vaultId: "sv-1", fileName: "Team.allmend-history.jsonl" } },
      { cmd: ACCOUNT_COMMANDS.importVaultFile, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.signUp, args: { server: SERVER, email: "me@example.com", password: "pw", deviceName: null, invite: "vlt_inv_1" } },
      { cmd: ACCOUNT_COMMANDS.agentTokens, args: { server: SERVER } },
      { cmd: ACCOUNT_COMMANDS.revokeAgentToken, args: { server: SERVER, id: "t1" } },
      { cmd: ACCOUNT_COMMANDS.issueAgentToken, args: { vault: "v1", agent: "claude", readOnly: true } },
      { cmd: ACCOUNT_COMMANDS.forgetAgentToken, args: { server: SERVER, agent: "claude" } },
      { cmd: ACCOUNT_COMMANDS.restoreAgentToken, args: { server: SERVER, agent: "claude", role: "viewer", vaultIds: ["v1"] } },
      { cmd: ACCOUNT_COMMANDS.issueCloudAgentToken, args: { vault: "v1", agent: "chatgpt", readOnly: false } },
    ]);
    // Every command the adapter has, once at least.
    expect(new Set(calls.map((c) => c.cmd))).toEqual(new Set(Object.values(ACCOUNT_COMMANDS)));
  });

  it("rejects a malformed reply to sign-out or to accepting a certificate as internal, and reports it (R-3.6.35)", async () => {
    mockIPC((cmd) => {
      if (cmd === ACCOUNT_COMMANDS.signOut) return { serverTold: "yes" };
      if (cmd === ACCOUNT_COMMANDS.acceptCertificate) return 42;
      if (cmd === ACCOUNT_COMMANDS.revokeDevice) return "no";
      return null;
    });
    const reported: string[] = [];
    const api = createTauriAccounts((error, operation) => {
      reported.push(`${error.code} ${operation}`);
    });
    await expect(api.signOut(SERVER)).rejects.toMatchObject({ code: "internal" });
    await expect(api.acceptCertificate(SERVER, "ab")).rejects.toMatchObject({ code: "internal" });
    await expect(api.revokeDevice(SERVER, "d2")).rejects.toMatchObject({ code: "internal" });
    expect(reported).toEqual([`internal ${ACCOUNT_COMMANDS.signOut}`, `internal ${ACCOUNT_COMMANDS.acceptCertificate}`, `internal ${ACCOUNT_COMMANDS.revokeDevice}`]);
  });

  it("rejects a refusal as an AccountsFailure, reporting only internal ones and bad replies (R-3.6.35)", async () => {
    let refusal: unknown = { code: "filesDiffer", message: "files differ", paths: ["a.md"] };
    mockIPC((cmd) => {
      if (cmd === ACCOUNT_COMMANDS.link) throw refusal;
      return { not: "a list" };
    });
    const reported: string[] = [];
    const api = createTauriAccounts((error, operation) => {
      reported.push(`${error.code} ${operation}`);
    });
    const refused = await api.link("v1", SERVER, "sv-1").then(
      () => null,
      (raw: unknown) => raw,
    );
    expect(refused).toBeInstanceOf(AccountsFailure);
    expect((refused as AccountsFailure).paths).toEqual(["a.md"]);
    expect(reported).toEqual([]);
    refusal = { code: "internal", message: "bug" };
    await expect(api.link("v1", SERVER, "sv-1")).rejects.toMatchObject({ code: "internal" });
    await expect(api.list()).rejects.toMatchObject({ code: "internal" });
    expect(reported).toEqual([`internal ${ACCOUNT_COMMANDS.link}`, `internal ${ACCOUNT_COMMANDS.list}`]);
  });
});
