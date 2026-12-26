// SPDX-License-Identifier: AGPL-3.0-or-later
// The account API of the server that serves the web app (R-3.8.1 to R-3.8.9, R-3.8.17, R-3.8.18;
// docs/proposals/app-sync.md §3.1, §3.13, §Q2): sign-in by cookie, the account's devices, its
// server vaults and their members, and client errors. The web app syncs only with this server, so
// every request goes to the page's own origin with the page's cookie, and every one carries
// `X-Allmend-Client: web`, without which the server refuses a change the cookie signs in. The
// answers are checked here, at the boundary; a refusal is an AccountsFailure the UI words.
import { AccountsFailure, type AccountDevice, type AccountsErrorCode, type CreatedInvite, type ImportedVault, type InviteOutcome, type InviteRefusal, type InviteRole, type VaultInvite, type VaultInvites, type ServerAccount, type ServerPage, type ServerVault, type SignupChoice } from "../platform/accounts";
import { decodeServerInfo, type ServerInfo } from "./hosting";

/** Who this browser is signed in as: the account and this browser's device (R-3.8.4). */
export interface WebSession {
  readonly userId: string;
  readonly email: string;
  readonly deviceId: string;
  readonly deviceName: string;
}

/** A vault's member as the server lists it (`GET /vaults/{id}/members`, R-3.8.9). */
export interface WebMember {
  readonly userId: string;
  readonly handle: string;
}

/** An internal error the app reports (R-3.8.18, R-3.6.35). */
export interface ClientErrorReport {
  readonly code: string;
  readonly operation: string;
  readonly detail: string;
  readonly appVersion: string;
}

export interface WebServer {
  /** The server: the page's origin. */
  readonly origin: string;
  /** Who this browser is signed in as, asked of the server once and kept; null when it is not signed in. */
  session(): Promise<WebSession | null>;
  /** Signs in by cookie (R-3.8.17): the device token stays in the cookie, which scripts never see. */
  signIn(email: string, password: string, deviceName: string): Promise<WebSession>;
  /** Creates an account (R-3.8.2; with `invite`, where the invite lets its address in), then signs in. */
  signUp(email: string, password: string, deviceName: string, invite?: string): Promise<WebSession>;
  /** Signs out (revokes this device, clears the cookie); whether the server was told. */
  signOut(): Promise<boolean>;
  /** The server no longer takes this browser's cookie (a 401 anywhere): signed out here too. */
  forget(): void;
  devices(): Promise<readonly AccountDevice[]>;
  revokeDevice(id: string): Promise<void>;
  vaults(): Promise<readonly ServerVault[]>;
  /** Makes a server vault; its id. */
  createVault(name: string): Promise<string>;
  members(vaultId: string): Promise<readonly WebMember[]>;
  /** What the server offers (`GET /info`, R-3.8.20); null when it doesn't say. */
  info(): Promise<ServerInfo | null>;
  /** Accepts an invite with its token (R-3.8.8, R-3.8.22): the vault joined, or why not. */
  acceptInvite(token: string): Promise<InviteOutcome>;
  /** Whether this account owns the server vault (`GET /vaults/{id}`'s role), and for an owner its open invites (R-3.8.8). */
  vaultInvites(vaultId: string): Promise<VaultInvites>;
  /** Invites `email` as `role`, valid the server's default 7 days (R-3.8.8): the invite and its link. */
  invite(vaultId: string, email: string, role: InviteRole): Promise<CreatedInvite>;
  /** Withdraws an open invite (R-3.8.8). */
  revokeInvite(vaultId: string, inviteId: string): Promise<void>;
  /** The Server page (R-3.6.175): every account for the operator (R-3.8.23), and the vaults this account owns. */
  serverPage(): Promise<ServerPage>;
  /** For an operator (R-3.8.23): makes `userId` an operator too, or (`operator` false) steps this account down. */
  setOperator(userId: string, operator: boolean): Promise<void>;
  /** For an operator (R-3.8.23): who may sign up from now on. */
  setSignup(mode: SignupChoice): Promise<void>;
  /** For an operator (R-3.8.23): disables another account, or (`disabled` false) enables it again. */
  setAccountDisabled(userId: string, disabled: boolean): Promise<void>;
  /** For an operator (R-3.8.23): removes another account (`account_owner` while it owns a vault). */
  removeAccount(userId: string): Promise<void>;
  /**
   * Where a server vault's history archive (R-3.8.24) is downloaded from, once the server says the
   * vault is there for this account. The archive is never read into the page: the browser's own
   * download streams it to disk (it may be as large as the vault and its history).
   */
  exportVault(vaultId: string): Promise<string>;
  /** Imports a history archive as a new vault of this account (R-3.8.24). */
  importVault(archive: Blob, name?: string): Promise<ImportedVault>;
  /** Sends an internal error to the server (R-3.8.18); never rejects. */
  reportError(report: ClientErrorReport): Promise<void>;
  /** Called with the new session (or null) whenever it changes. */
  onChange(listener: (session: WebSession | null) => void): () => void;
}

/** `fetch` as the page has it. */
export type Fetch = (input: string, init: RequestInit) => Promise<Response>;

/** `n` random bytes in lowercase hex, never all zeros (W3C Trace Context forbids it). */
function randomHex(n: number): string {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(n));
  if (bytes.every((b) => b === 0)) bytes[n - 1] = 1;
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * The headers every request of the web app to its server carries (R-3.12.8): `X-Allmend-Client:
 * web`, and a `traceparent` of its own, so the server's log lines of it can be found by a trace id
 * the page chose (E9).
 */
export function webHeaders(): { "x-allmend-client": "web"; traceparent: string } {
  return { "x-allmend-client": "web", traceparent: `00-${randomHex(16)}-${randomHex(8)}-01` };
}

/**
 * Set while a sign-out could not reach the server: the cookie, which scripts can't clear, still
 * signs this browser in there, so it is used for nothing until the server is told (R-3.4.32).
 */
const PENDING_LOGOUT = "web-pending-logout";

function logoutPending(): boolean {
  try {
    return window.localStorage.getItem(PENDING_LOGOUT) !== null;
  } catch {
    return false;
  }
}

function setLogoutPending(pending: boolean): void {
  try {
    if (pending) window.localStorage.setItem(PENDING_LOGOUT, "1");
    else window.localStorage.removeItem(PENDING_LOGOUT);
  } catch {
    // No storage: the sign-out holds for this page only.
  }
}

const pageFetch: Fetch = (input, init) => globalThis.fetch(input, init);

/** An invite refusal's server code (R-3.8.8, R-3.8.21) in the UI's terms. */
const INVITE_REFUSALS: Readonly<Record<string, InviteRefusal>> = {
  invite_expired: "expired",
  invite_not_found: "notFound",
  invite_wrong_account: "wrongAccount",
  already_member: "alreadyMember",
  quota_exceeded: "quota",
};

/** The account API's field names as the UI's (a refused `device_name` is the device name field). */
const FIELDS: Readonly<Record<string, string>> = { email: "email", password: "password", device_name: "deviceName" };

/** A refusal's code in the UI's terms (R-3.8.11 problem bodies); `paths`, the files a refusal names (an archive's missing ones, R-3.8.24). */
function refusal(status: number, code: string, field: string | undefined, detail: string, paths: readonly string[] = []): AccountsFailure {
  const as = (c: AccountsErrorCode, extra: { field?: string } = {}) => new AccountsFailure(c, detail, { ...extra, paths, ...(code === "" ? {} : { serverCode: code }) });
  if (code === "invalid_credentials") return as("invalidCredentials");
  if (code === "signup_closed") return as("signupClosed");
  // A quota of the server (R-3.8.21): refused, about the quota, never "access lost".
  if (code === "quota_exceeded") return as("refused", { field: "quota" });
  if (status === 401) return as("signedOut");
  if (status === 422) {
    const named = field === undefined ? undefined : FIELDS[field];
    return as("refused", named === undefined ? {} : { field: named });
  }
  if (status === 404) return as("notFound");
  if (status === 403) return as("accessLost");
  if (status >= 500) return as("unavailable");
  return as("refused");
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;
const text = (v: unknown, key: string): string | undefined => (isRecord(v) && typeof v[key] === "string" ? v[key] : undefined);

function malformed(what: string): never {
  throw new AccountsFailure("internal", `the server's answer has no ${what}`);
}

function deviceOf(raw: unknown): AccountDevice {
  const id = text(raw, "id") ?? malformed("device id");
  const name = text(raw, "name") ?? malformed("device name");
  const createdAt = text(raw, "created_at") ?? malformed("device created_at");
  const last = isRecord(raw) ? raw["last_used_at"] : undefined;
  const current = isRecord(raw) && raw["current"] === true;
  return { id, name, createdAt, lastUsedAt: typeof last === "string" ? last : null, current };
}

/** A JSON answer, or null for none or for one that isn't JSON (a proxy's page: nothing in it is read). */
function parsed(raw: string): unknown {
  try {
    return raw === "" ? null : JSON.parse(raw);
  } catch {
    return null;
  }
}

const strings = (v: unknown): readonly string[] => (Array.isArray(v) ? v.filter((p): p is string => typeof p === "string") : []);
const count = (v: unknown, key: string): number => {
  const n = isRecord(v) ? v[key] : undefined;
  return typeof n === "number" && Number.isSafeInteger(n) && n >= 0 ? n : malformed(key);
};

function serverVaultOf(raw: unknown): ServerVault {
  return { id: text(raw, "id") ?? malformed("vault id"), name: text(raw, "name") ?? malformed("vault name"), role: text(raw, "role") ?? malformed("vault role") };
}

function inviteOf(raw: unknown): VaultInvite {
  const role = text(raw, "role");
  return {
    id: text(raw, "id") ?? malformed("invite id"),
    email: text(raw, "email") ?? malformed("invite email"),
    role: role === "editor" || role === "viewer" ? role : malformed("invite role"),
    createdAt: text(raw, "created_at") ?? malformed("invite created_at"),
    expiresAt: text(raw, "expires_at") ?? malformed("invite expires_at"),
  };
}

function accountOf(raw: unknown): ServerAccount {
  const last = isRecord(raw) ? raw["last_used_at"] : undefined;
  return {
    id: text(raw, "id") ?? malformed("account id"),
    email: text(raw, "email") ?? malformed("account email"),
    createdAt: text(raw, "created_at") ?? malformed("account created_at"),
    vaultsOwned: count(raw, "vaults_owned"),
    devices: count(raw, "devices"),
    lastUsedAt: typeof last === "string" ? last : null,
    operator: isRecord(raw) && raw["operator"] === true,
    disabled: isRecord(raw) && raw["disabled"] === true,
  };
}

function listOf(raw: unknown, key: string): readonly unknown[] {
  const list = isRecord(raw) ? raw[key] : undefined;
  return Array.isArray(list) ? list : malformed(key);
}

export function createWebServer(origin: string = globalThis.location.origin, fetchFn: Fetch = pageFetch): WebServer {
  const listeners = new Set<(session: WebSession | null) => void>();
  let known: Promise<WebSession | null> | null = null;
  /** The session as last heard: undefined while not known yet. */
  let current: WebSession | null | undefined;
  const tell = (session: WebSession | null) => {
    current = session;
    known = Promise.resolve(session);
    for (const listener of listeners) listener(session);
  };

  /** One request with a body of `type`; the answer when it succeeds; a refusal as an AccountsFailure. */
  const send = async (method: string, path: string, body?: { readonly content: BodyInit; readonly type: string }): Promise<Response> => {
    const headers: Record<string, string> = webHeaders();
    if (body !== undefined) headers["content-type"] = body.type;
    let answer: Response;
    try {
      answer = await fetchFn(path, { method, headers, credentials: "same-origin", cache: "no-store", ...(body === undefined ? {} : { body: body.content }) });
    } catch (error) {
      throw new AccountsFailure("unavailable", error instanceof Error ? error.message : String(error));
    }
    if (answer.ok) return answer;
    const problem = parsed(await answer.text());
    const failure = refusal(answer.status, text(problem, "code") ?? "", text(problem, "field"), text(problem, "detail") ?? `${String(answer.status)} ${path}`, strings(isRecord(problem) ? problem["paths"] : undefined));
    // The cookie no longer signs in: signed out here too, everywhere it is asked (R-3.4.32).
    // Only a change is told: signed out already, every listener knows.
    if (failure.code === "signedOut" && current !== null && current !== undefined) tell(null);
    throw failure;
  };

  /** One request; its JSON answer (null for none); a refusal as an AccountsFailure. */
  const call = async (method: string, path: string, body?: unknown): Promise<unknown> => {
    const answer = await send(method, path, body === undefined ? undefined : { content: JSON.stringify(body), type: "application/json" });
    return parsed(await answer.text());
  };

  const ask = async (): Promise<WebSession | null> => {
    try {
      const me = await call("GET", "/me");
      const devices = listOf(await call("GET", "/me/devices"), "devices").map(deviceOf);
      const user = isRecord(me) ? me["user"] : undefined;
      const device = devices.find((d) => d.current) ?? malformed("current device");
      return { userId: text(user, "id") ?? malformed("user id"), email: text(user, "email") ?? malformed("user email"), deviceId: device.id, deviceName: device.name };
    } catch (error) {
      if (error instanceof AccountsFailure && error.code === "signedOut") return null;
      throw error;
    }
  };

  /** Tells the server of a sign-out that could not reach it before; whether none is pending now. */
  const toldOfLogout = async (): Promise<boolean> => {
    if (!logoutPending()) return true;
    try {
      await call("POST", "/auth/logout");
    } catch (error) {
      // Signed out there already: nothing is left to tell. Anything else: told on a later try.
      if (!(error instanceof AccountsFailure && error.code === "signedOut")) return false;
    }
    setLogoutPending(false);
    return true;
  };

  const signIn = async (email: string, password: string, deviceName: string): Promise<WebSession> => {
    // The sign-in replaces the cookie: the one a sign-out left must end on the server first.
    await toldOfLogout();
    const answer = await call("POST", "/auth/login", { email, password, device_name: deviceName, session: "cookie" });
    const user = isRecord(answer) ? answer["user"] : undefined;
    const device = deviceOf(isRecord(answer) ? answer["device"] : undefined);
    const session = { userId: text(user, "id") ?? malformed("user id"), email: text(user, "email") ?? malformed("user email"), deviceId: device.id, deviceName: device.name };
    setLogoutPending(false);
    tell(session);
    return session;
  };

  const session = (): Promise<WebSession | null> => {
    // A failed ask (offline) is asked again next time; an answer is kept. While a sign-out waits
    // to be told, this browser is signed out, and the server is told first on each ask.
    known ??= (async () => {
      if (!(await toldOfLogout())) {
        known = null;
        return null;
      }
      const asked = await ask();
      current = asked;
      return asked;
    })().catch((error: unknown) => {
      known = null;
      throw error;
    });
    return known;
  };

  return {
    origin,
    session,
    signIn,
    signUp: async (email, password, deviceName, invite) => {
      await call("POST", "/auth/signup", invite === undefined ? { email, password } : { email, password, invite });
      return signIn(email, password, deviceName);
    },
    signOut: async () => {
      try {
        await call("POST", "/auth/logout");
        return true;
      } catch (error) {
        // Already signed out there, or out of reach: signed out here either way. Out of reach,
        // the cookie still signs in there, so the server is told on the next ask or sign-in.
        if (error instanceof AccountsFailure && error.code === "signedOut") return true;
        if (error instanceof AccountsFailure && error.code === "unavailable") {
          setLogoutPending(true);
          return false;
        }
        throw error;
      } finally {
        tell(null);
      }
    },
    forget: () => {
      tell(null);
    },
    devices: async () => listOf(await call("GET", "/me/devices"), "devices").map(deviceOf),
    revokeDevice: async (id) => {
      await call("DELETE", `/me/devices/${encodeURIComponent(id)}`);
    },
    vaults: async () => listOf(await call("GET", "/vaults"), "vaults").map(serverVaultOf),
    createVault: async (name) => {
      const created = await call("POST", "/vaults", { name });
      return text(isRecord(created) ? created["vault"] : undefined, "id") ?? malformed("vault id");
    },
    members: async (vaultId) =>
      listOf(await call("GET", `/vaults/${encodeURIComponent(vaultId)}/members`), "members").flatMap((m) => {
        const userId = text(m, "user_id");
        const handle = text(m, "handle");
        return userId === undefined || handle === undefined ? [] : [{ userId, handle }];
      }),
    info: async () => decodeServerInfo(await call("GET", "/info")),
    acceptInvite: async (token) => {
      try {
        const joined = await call("POST", "/invites/accept", { token });
        const vault = isRecord(joined) ? joined["vault"] : undefined;
        return { joined: { id: text(vault, "id") ?? malformed("vault id"), name: text(vault, "name") ?? malformed("vault name"), role: text(vault, "role") ?? malformed("vault role") } };
      } catch (error) {
        const refused = error instanceof AccountsFailure ? INVITE_REFUSALS[error.serverCode ?? ""] : undefined;
        if (refused !== undefined) return { refused };
        throw error;
      }
    },
    vaultInvites: async (vaultId) => {
      const vault = `/vaults/${encodeURIComponent(vaultId)}`;
      const shown = await call("GET", vault);
      const role = text(isRecord(shown) ? shown["vault"] : undefined, "role") ?? malformed("vault role");
      // Only an owner is asked for the invites (R-3.8.8); anyone else is shown none.
      if (role !== "owner") return { owner: false, invites: [] };
      return { owner: true, invites: listOf(await call("GET", `${vault}/invites`), "invites").map(inviteOf) };
    },
    invite: async (vaultId, email, role) => {
      const made = await call("POST", `/vaults/${encodeURIComponent(vaultId)}/invites`, { email: email.trim(), role });
      const link = text(made, "link") ?? malformed("invite link");
      return { invite: inviteOf(isRecord(made) ? made["invite"] : undefined), link };
    },
    revokeInvite: async (vaultId, inviteId) => {
      await call("DELETE", `/vaults/${encodeURIComponent(vaultId)}/invites/${encodeURIComponent(inviteId)}`);
    },
    serverPage: async () => {
      const me = await call("GET", "/me");
      const userId = text(isRecord(me) ? me["user"] : undefined, "id") ?? malformed("user id");
      const operator = isRecord(me) && me["operator"] === true;
      const listed = listOf(await call("GET", "/vaults"), "vaults");
      const ownVaults = listed.filter((v) => text(v, "account_owner_id") === userId).map(serverVaultOf);
      const accounts = operator ? listOf(await call("GET", "/server/accounts"), "accounts").map(accountOf) : [];
      return { operator, userId, accounts, ownVaults };
    },
    setOperator: async (userId, operator) => {
      await call(operator ? "PUT" : "DELETE", `/server/accounts/${encodeURIComponent(userId)}/operator`);
    },
    setSignup: async (mode) => {
      await call("PUT", "/server/signup", { mode });
    },
    setAccountDisabled: async (userId, disabled) => {
      await call(disabled ? "PUT" : "DELETE", `/server/accounts/${encodeURIComponent(userId)}/disabled`);
    },
    removeAccount: async (userId) => {
      await call("DELETE", `/server/accounts/${encodeURIComponent(userId)}`);
    },
    exportVault: async (vaultId) => {
      const vault = `/vaults/${encodeURIComponent(vaultId)}`;
      // Asked first, so a vault gone or a session ended is said in the page, not in a failed download.
      await call("GET", vault);
      return `${vault}/export`;
    },
    importVault: async (archive, name) => {
      const query = name === undefined ? "" : `?name=${encodeURIComponent(name)}`;
      const answer = parsed(await (await send("POST", `/vaults/import${query}`, { content: archive, type: "application/x-ndjson" })).text());
      return { vault: serverVaultOf(isRecord(answer) ? answer["vault"] : undefined), head: count(answer, "head"), squashed: count(answer, "squashed") };
    },
    reportError: async (report) => {
      try {
        // Only while signed in (R-3.12.8); else nowhere.
        if ((await session().catch(() => null)) === null) return;
        await call("POST", "/client-errors", { code: report.code, operation: report.operation, detail: report.detail, app_version: report.appVersion, platform: "web" });
      } catch {
        // Nowhere else to report it: a report that fails is dropped (R-3.6.35).
      }
    },
    onChange: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
