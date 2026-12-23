// SPDX-License-Identifier: AGPL-3.0-or-later
// The desktop shell's accounts and vault connections as the tests see them (R-3.4.32 to
// R-3.4.34): servers in memory, a record of every call, and the refusals a test sets up, raised as
// the Tauri adapter raises the shell's.
import { AccountsFailure, NO_SYNC_PEOPLE, type AccountDevice, type AccountsApi, type AccountView, type AgentTokenView, type CertificateProblem, type ServerVault, type SignInRequest, type SyncPeople } from "../platform/accounts";

export interface FakeAccounts extends AccountsApi {
  /** The servers Accounts lists, in order. */
  accountsData: AccountView[];
  /** Each server's devices. */
  readonly devicesData: Map<string, AccountDevice[]>;
  /** Each server's vaults for the account. */
  readonly vaultsData: Map<string, ServerVault[]>;
  /** Each server's agent tokens (R-3.8.7), as Settings → Agents lists them. */
  readonly agentTokensData: Map<string, AgentTokenView[]>;
  /** Who is who in each open vault on a server, by vault id (none: nobody known). */
  readonly peopleData: Map<string, SyncPeople>;
  /** A server's certificate the app does not trust yet, by server; an accepted one is removed. */
  readonly certificates: Map<string, CertificateProblem>;
  /** The refusal the next call of a method raises, once. */
  failNext(method: keyof AccountsApi, failure: AccountsFailure): void;
  /** Whether sign-out reached the server (false: "the server couldn't be reached"). */
  serverTold: boolean;
  /** Whether "Stop using" reached the server (false: the token stays valid there). */
  forgetTold: boolean;
  /** The server an issued agent token is listed on (its vault's), when a test wants it listed. */
  issueServer: string | null;
  /** What `open` answers: the vault id the shell opened, set by the test with the vault in the core. */
  openedVault: string;
  /** Every call, by method and arguments (no password: it is never kept). */
  readonly calls: { readonly method: keyof AccountsApi; readonly args: unknown }[];
}

/** An agent token named `name` on a server: the server's (`keptHere` false) unless `extra` says otherwise. */
export function agentToken(name: string, extra: Partial<AgentTokenView> = {}): AgentTokenView {
  return { id: `tok-${name}`, name, role: "editor", vaultIds: ["v1"], createdAt: "2026-12-20T10:00:00Z", lastUsedAt: null, keptHere: false, refused: false, ...extra };
}

/** One account signed in to `server`. */
export function signedIn(server: string, email = "me@example.com", device = "Laptop"): AccountView {
  return { server, email, deviceId: `d-${device}`, deviceName: device, signedIn: true, storedIn: "keychain", certificate: null };
}

export function createFakeAccounts(): FakeAccounts {
  const failures = new Map<keyof AccountsApi, AccountsFailure>();
  const answer = <T>(method: keyof AccountsApi, args: unknown, work: () => T): Promise<T> => {
    fake.calls.push({ method, args });
    const failure = failures.get(method);
    if (failure !== undefined) {
      failures.delete(method);
      return Promise.reject(failure);
    }
    try {
      return Promise.resolve(work());
    } catch (raw: unknown) {
      return Promise.reject(raw instanceof Error ? raw : new Error(String(raw)));
    }
  };
  const signing = (method: "signIn" | "signUp") => (request: SignInRequest) =>
    answer(method, { server: request.server, email: request.email, deviceName: request.deviceName ?? "", ...(request.invite === undefined ? {} : { invite: request.invite }) }, () => {
      const problem = fake.certificates.get(request.server);
      if (problem !== undefined) throw new AccountsFailure("certificate", "not trusted", { field: "server", certificate: problem });
      const account = signedIn(request.server, request.email, request.deviceName === undefined || request.deviceName === "" ? "This computer" : request.deviceName);
      fake.accountsData = [...fake.accountsData.filter((a) => a.server !== request.server), account];
      return account;
    });
  const fake: FakeAccounts = {
    accountsData: [],
    devicesData: new Map(),
    agentTokensData: new Map(),
    vaultsData: new Map(),
    peopleData: new Map(),
    certificates: new Map(),
    serverTold: true,
    forgetTold: true,
    issueServer: null,
    openedVault: "",
    calls: [],
    failNext: (method, failure) => failures.set(method, failure),
    list: () => answer("list", undefined, () => fake.accountsData),
    signIn: signing("signIn"),
    signUp: signing("signUp"),
    signOut: (server) =>
      answer("signOut", { server }, () => {
        fake.accountsData = fake.accountsData.map((a) => (a.server === server ? { ...a, signedIn: false, storedIn: null } : a));
        return { serverTold: fake.serverTold };
      }),
    devices: (server) => answer("devices", { server }, () => fake.devicesData.get(server) ?? []),
    revokeDevice: (server, deviceId) =>
      answer("revokeDevice", { server, deviceId }, () => {
        const devices = fake.devicesData.get(server) ?? [];
        const own = devices.find((d) => d.id === deviceId)?.current ?? false;
        fake.devicesData.set(server, devices.filter((d) => d.id !== deviceId));
        if (own) fake.accountsData = fake.accountsData.map((a) => (a.server === server ? { ...a, signedIn: false, storedIn: null } : a));
        return own;
      }),
    checkCertificate: (server) => answer("checkCertificate", { server }, () => fake.certificates.get(server) ?? null),
    acceptCertificate: (server, fingerprint) =>
      answer("acceptCertificate", { server, fingerprint }, () => {
        fake.certificates.delete(server);
        return fingerprint;
      }),
    forgetCertificate: (server) =>
      answer("forgetCertificate", { server }, () => {
        fake.accountsData = fake.accountsData.map((a) => (a.server === server ? { ...a, certificate: null } : a));
      }),
    serverVaults: (server) => answer("serverVaults", { server }, () => fake.vaultsData.get(server) ?? []),
    upload: (vault, server, name) => answer("upload", { vault, server, name: name ?? null }, () => undefined),
    link: (vault, server, vaultId) => answer("link", { vault, server, vaultId }, () => undefined),
    open: (server, vaultId, folder) => answer("open", { server, vaultId, folder }, () => fake.openedVault),
    disconnect: (vault) => answer("disconnect", { vault }, () => undefined),
    people: (vault) => answer("people", { vault }, () => fake.peopleData.get(vault) ?? NO_SYNC_PEOPLE),
    agentTokens: (server) => answer("agentTokens", { server }, () => fake.agentTokensData.get(server) ?? []),
    revokeAgentToken: (server, id) =>
      answer("revokeAgentToken", { server, id }, () => {
        // One kept here stays, refused; the server's own is gone.
        const tokens = fake.agentTokensData.get(server) ?? [];
        fake.agentTokensData.set(
          server,
          tokens.filter((t) => t.id !== id || t.keptHere).map((t) => (t.id === id ? { ...t, refused: true, createdAt: null } : t)),
        );
      }),
    issueAgentToken: (vault, agent, readOnly) =>
      answer("issueAgentToken", { vault, agent, readOnly }, () => {
        // As the core does (issue_agent_token): a kept token of the same role, not refused, is
        // reused; any other is revoked and issued anew, with a new id.
        const role = readOnly ? "viewer" : "editor";
        const server = fake.issueServer;
        const had = server === null ? undefined : fake.agentTokensData.get(server)?.find((t) => t.name === agent && t.keptHere);
        if (had?.role === role && !had.refused) return had;
        const made = agentToken(agent, { id: had === undefined ? `tok-${agent}` : `${had.id}+`, role, keptHere: true });
        if (server !== null) fake.agentTokensData.set(server, [...(fake.agentTokensData.get(server) ?? []).filter((t) => t.name !== agent), made]);
        return made;
      }),
    restoreAgentToken: (server, agent, role, vaultIds) =>
      answer("restoreAgentToken", { server, agent, role, vaultIds }, () => {
        // As the core does (restore_agent_token): one with the role and vaults is kept, any other
        // is revoked and issued anew with them, with a new id.
        const had = fake.agentTokensData.get(server)?.find((t) => t.name === agent && t.keptHere);
        if (had?.role === role && !had.refused && [...had.vaultIds].sort().join() === [...vaultIds].sort().join()) return had;
        const made = agentToken(agent, { id: `${had?.id ?? `tok-${agent}`}-`, role, vaultIds: [...vaultIds], keptHere: true });
        fake.agentTokensData.set(server, [...(fake.agentTokensData.get(server) ?? []).filter((t) => t.name !== agent), made]);
        return made;
      }),
    forgetAgentToken: (server, agent) =>
      answer("forgetAgentToken", { server, agent }, () => {
        fake.agentTokensData.set(server, (fake.agentTokensData.get(server) ?? []).filter((t) => t.name !== agent));
        return fake.forgetTold;
      }),
  };
  return fake;
}

/** The calls of one method, by their arguments. */
export const accountCalls = (fake: FakeAccounts, method: keyof AccountsApi): unknown[] => fake.calls.filter((c) => c.method === method).map((c) => c.args);
