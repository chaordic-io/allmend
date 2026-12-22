// SPDX-License-Identifier: AGPL-3.0-or-later
// The account API of the server that serves the web app (R-3.8.1 to R-3.8.9, R-3.8.17, R-3.8.18;
// docs/proposals/app-sync.md §3.1, §3.13, §Q2): sign-in by cookie, the account's devices, its
// server vaults and their members, and client errors. The web app syncs only with this server, so
// every request goes to the page's own origin with the page's cookie, and every one carries
// `X-Allmend-Client: web`, without which the server refuses a change the cookie signs in. The
// answers are checked here, at the boundary; a refusal is an AccountsFailure the UI words.
import { AccountsFailure, type AccountDevice, type AccountsErrorCode, type ServerVault } from "../platform/accounts";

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
  /** Creates an account (R-3.8.2), then signs in. */
  signUp(email: string, password: string, deviceName: string): Promise<WebSession>;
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

/** The account API's field names as the UI's (a refused `device_name` is the device name field). */
const FIELDS: Readonly<Record<string, string>> = { email: "email", password: "password", device_name: "deviceName" };

/** A refusal's code in the UI's terms (R-3.8.11 problem bodies). */
function refusal(status: number, code: string, field: string | undefined, detail: string): AccountsFailure {
  const as = (c: AccountsErrorCode, extra: { field?: string } = {}) => new AccountsFailure(c, detail, extra);
  if (code === "invalid_credentials") return as("invalidCredentials");
  if (code === "signup_closed") return as("signupClosed");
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

  /** One request; its JSON answer (null for none); a refusal as an AccountsFailure. */
  const call = async (method: string, path: string, body?: unknown): Promise<unknown> => {
    const headers: Record<string, string> = webHeaders();
    if (body !== undefined) headers["content-type"] = "application/json";
    let answer: Response;
    try {
      answer = await fetchFn(path, { method, headers, credentials: "same-origin", cache: "no-store", ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    } catch (error) {
      throw new AccountsFailure("unavailable", error instanceof Error ? error.message : String(error));
    }
    const raw = await answer.text();
    let parsed: unknown;
    try {
      parsed = raw === "" ? null : JSON.parse(raw);
    } catch {
      // Not JSON (a proxy's page): nothing in it is read.
      parsed = null;
    }
    if (answer.ok) return parsed;
    const failure = refusal(answer.status, text(parsed, "code") ?? "", text(parsed, "field"), text(parsed, "detail") ?? `${String(answer.status)} ${path}`);
    // The cookie no longer signs in: signed out here too, everywhere it is asked (R-3.4.32).
    // Only a change is told: signed out already, every listener knows.
    if (failure.code === "signedOut" && current !== null && current !== undefined) tell(null);
    throw failure;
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
    signUp: async (email, password, deviceName) => {
      await call("POST", "/auth/signup", { email, password });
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
    vaults: async () =>
      listOf(await call("GET", "/vaults"), "vaults").map((v) => ({
        id: text(v, "id") ?? malformed("vault id"),
        name: text(v, "name") ?? malformed("vault name"),
        role: text(v, "role") ?? malformed("vault role"),
      })),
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
