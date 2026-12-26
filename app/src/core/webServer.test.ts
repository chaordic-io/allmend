// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.8: the web app's account API calls the server that serves it by cookie, names itself on
// every request, and words each refusal as the accounts UI reads it.
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import { AccountsFailure } from "../platform/accounts";
import { createWebServer, webHeaders, type Fetch } from "./webServer";

type Route = (init: RequestInit) => Response;

const json = (status: number, body: unknown) => new Response(body === null ? null : JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const problem = (status: number, code: string, field?: string) => json(status, { code, detail: `${code} detail`, ...(field === undefined ? {} : { field }) });

const DEVICE = { id: "d1", name: "Firefox on Linux", created_at: "2026-12-01T10:00:00Z", last_used_at: null, current: true };
const OTHER = { id: "d2", name: "Laptop", created_at: "2026-11-01T10:00:00Z", last_used_at: "2026-12-20T10:00:00Z", current: false };
const USER = { id: "u1", email: "sam@example.org" };

/** A server answering `routes` (by "METHOD path"); 401 for anything else, as when not signed in. */
function server(routes: Record<string, Route>) {
  const calls: { key: string; init: RequestInit }[] = [];
  const fetchFn: Fetch = (path, init) => {
    const key = `${init.method ?? "GET"} ${path}`;
    calls.push({ key, init });
    const route = routes[key];
    return Promise.resolve(route === undefined ? problem(401, "unauthenticated") : route(init));
  };
  return { calls, api: createWebServer("https://sync.example.org", fetchFn) };
}

const signedIn = { "GET /me": () => json(200, { user: USER }), "GET /me/devices": () => json(200, { devices: [DEVICE, OTHER] }) };

describe("createWebServer (R-3.12.8)", () => {
  it("knows who is signed in from the cookie, asks once, and names the web app on every request", async () => {
    const { calls, api } = server(signedIn);
    expect(await api.session()).toEqual({ userId: "u1", email: "sam@example.org", deviceId: "d1", deviceName: "Firefox on Linux" });
    await api.session();
    expect(calls.map((c) => c.key)).toEqual(["GET /me", "GET /me/devices"]);
    for (const { init } of calls) expect(init).toMatchObject({ credentials: "same-origin", headers: { "x-allmend-client": "web" } });
    // And a trace of its own (R-3.12.8, E9): W3C traceparent, a new trace id each time.
    const traces = calls.map(({ init }) => (init.headers as Record<string, string | undefined>)["traceparent"] ?? "");
    for (const trace of traces) expect(trace).toMatch(/^00-[0-9a-f]{32}-[0-9a-f]{16}-01$/u);
    expect(new Set(traces).size).toBe(traces.length);
  });

  it("names every kind of request with a well-formed trace, never an all-zero one", () => {
    fc.assert(
      fc.property(fc.constant(null), () => {
        const [, trace = "", parent = ""] = webHeaders().traceparent.split("-");
        expect(trace).toMatch(/^[0-9a-f]{32}$/u);
        expect(parent).toMatch(/^[0-9a-f]{16}$/u);
        expect(/^0+$/u.test(trace) || /^0+$/u.test(parent)).toBe(false);
      }),
    );
    const zeros = vi.spyOn(globalThis.crypto, "getRandomValues").mockImplementation((array) => array);
    try {
      expect(webHeaders().traceparent).toBe(`00-${"0".repeat(31)}1-${"0".repeat(15)}1-01`);
    } finally {
      zeros.mockRestore();
    }
  });

  it("is signed out when the cookie signs nobody in", async () => {
    const { api } = server({});
    expect(await api.session()).toBeNull();
  });

  it("asks again after a failed ask: out of reach is not signed out", async () => {
    let up = false;
    const fetchFn: Fetch = (path, init) => {
      if (!up) return Promise.reject(new TypeError("Failed to fetch"));
      const route = (signedIn as Record<string, Route | undefined>)[`GET ${path}`];
      return Promise.resolve(route === undefined ? problem(404, "not_found") : route(init));
    };
    const api = createWebServer("https://s", fetchFn);
    await expect(api.session()).rejects.toMatchObject({ code: "unavailable" });
    up = true;
    expect(await api.session()).toMatchObject({ userId: "u1" });
  });

  it("signs in by cookie, the token never in the page, and tells who listens", async () => {
    const { calls, api } = server({ "POST /auth/login": () => json(200, { user: USER, device: DEVICE }) });
    const heard: unknown[] = [];
    const stop = api.onChange((s) => heard.push(s?.deviceId ?? null));
    expect(await api.signIn("sam@example.org", "secret", "Firefox on Linux")).toMatchObject({ deviceId: "d1" });
    expect(JSON.parse(calls[0]?.init.body as string)).toEqual({ email: "sam@example.org", password: "secret", device_name: "Firefox on Linux", session: "cookie" });
    expect(calls[0]?.init.headers).toMatchObject({ "content-type": "application/json" });
    // Known without asking the server again.
    expect(await api.session()).toMatchObject({ email: "sam@example.org" });
    expect(calls).toHaveLength(1);
    stop();
    api.forget();
    expect(heard).toEqual(["d1"]);
    expect(await api.session()).toBeNull();
  });

  it("signs up, then in", async () => {
    const { calls, api } = server({ "POST /auth/signup": () => json(201, { user: USER }), "POST /auth/login": () => json(200, { user: USER, device: DEVICE }) });
    expect(await api.signUp("sam@example.org", "secret", "B")).toMatchObject({ userId: "u1" });
    expect(calls.map((c) => c.key)).toEqual(["POST /auth/signup", "POST /auth/login"]);
    expect(JSON.parse(calls[0]?.init.body as string)).toEqual({ email: "sam@example.org", password: "secret" });
  });

  it("signs up with the invite that lets its address in (R-3.8.2, assumed 2026-12-22)", async () => {
    const { calls, api } = server({ "POST /auth/signup": () => json(201, { user: USER }), "POST /auth/login": () => json(200, { user: USER, device: DEVICE }) });
    await api.signUp("sam@example.org", "secret", "B", "vlt_inv_abc");
    expect(JSON.parse(calls[0]?.init.body as string)).toEqual({ email: "sam@example.org", password: "secret", invite: "vlt_inv_abc" });
  });

  it.each([
    [problem(401, "invalid_credentials"), "invalidCredentials", undefined],
    [problem(403, "signup_closed"), "signupClosed", undefined],
    [problem(422, "invalid", "device_name"), "refused", "deviceName"],
    [problem(422, "invalid", "email"), "refused", "email"],
    [problem(422, "invalid", "nickname"), "refused", undefined],
    [problem(422, "invalid"), "refused", undefined],
    [problem(404, "not_found"), "notFound", undefined],
    [problem(403, "forbidden"), "accessLost", undefined],
    [problem(503, "not_ready"), "unavailable", undefined],
    [problem(429, "rate_limited"), "refused", undefined],
    // R-3.8.21: a quota is refused about the quota, never "access lost" for its 403.
    [problem(403, "quota_exceeded"), "refused", "quota"],
    [new Response("<html>proxy</html>", { status: 502 }), "unavailable", undefined],
  ])("words a refusal as the accounts UI reads it: %#", async (answer, code, field) => {
    const api = createWebServer("https://s", () => Promise.resolve(answer));
    const refused = await api.signIn("a@b.c", "p", "d").catch((e: unknown) => e);
    expect(refused).toBeInstanceOf(AccountsFailure);
    expect(refused).toMatchObject({ code, field });
  });

  it("refuses an answer it can't read", async () => {
    const api = createWebServer("https://s", () => Promise.resolve(json(200, { user: USER })));
    await expect(api.signIn("a@b.c", "p", "d")).rejects.toMatchObject({ code: "internal" });
    const noList = createWebServer("https://s", () => Promise.resolve(json(200, {})));
    await expect(noList.vaults()).rejects.toMatchObject({ code: "internal" });
    const noCurrent = server({ "GET /me": () => json(200, { user: USER }), "GET /me/devices": () => json(200, { devices: [OTHER] }) });
    await expect(noCurrent.api.session()).rejects.toMatchObject({ code: "internal" });
  });

  it("is signed out everywhere once the server no longer takes the cookie (R-3.4.32)", async () => {
    let revoked = false;
    const { api } = server({ ...signedIn, "GET /vaults": () => (revoked ? problem(401, "unauthenticated") : json(200, { vaults: [] })) });
    const heard: unknown[] = [];
    api.onChange((s) => heard.push(s));
    await api.session();
    expect(await api.vaults()).toEqual([]);
    revoked = true;
    await expect(api.vaults()).rejects.toMatchObject({ code: "signedOut" });
    expect(heard).toEqual([null]);
    expect(await api.session()).toBeNull();
    // Signed out already: another 401 tells nobody again (each telling restarts every vault's sync).
    await expect(api.vaults()).rejects.toMatchObject({ code: "signedOut" });
    expect(heard).toEqual([null]);
  });

  it("tells nobody of a 401 while signed out from the start", async () => {
    const { api } = server({});
    const heard: unknown[] = [];
    api.onChange((s) => heard.push(s));
    expect(await api.session()).toBeNull();
    await expect(api.vaults()).rejects.toMatchObject({ code: "signedOut" });
    expect(heard).toEqual([]);
  });

  it("keeps a sign-out the server could not hear: signed out until it is told, on the next start (R-3.4.32)", async () => {
    let up = false;
    let loggedOut = 0;
    const calls: string[] = [];
    const fetchFn: Fetch = (path, init) => {
      calls.push(`${init.method ?? "GET"} ${path}`);
      if (!up) return Promise.reject(new TypeError("Failed to fetch"));
      if (path === "/auth/logout") {
        loggedOut += 1;
        return Promise.resolve(new Response(null, { status: 204 }));
      }
      // The cookie still signs in until the server is told.
      const route = (signedIn as Record<string, Route | undefined>)[`GET ${path}`];
      return Promise.resolve(loggedOut > 0 || route === undefined ? problem(401, "unauthenticated") : route(init));
    };
    const first = createWebServer("https://s", fetchFn);
    expect(await first.signOut()).toBe(false);
    // The next page load, still out of reach: signed out, and nothing but the sign-out is sent.
    const offline = createWebServer("https://s", fetchFn);
    calls.length = 0;
    expect(await offline.session()).toBeNull();
    expect(calls).toEqual(["POST /auth/logout"]);
    // Reachable again: the server is told first, so the cookie signs nobody in.
    up = true;
    const next = createWebServer("https://s", fetchFn);
    expect(await next.session()).toBeNull();
    expect(loggedOut).toBe(1);
    // Told once: a later load asks as usual.
    calls.length = 0;
    expect(await createWebServer("https://s", fetchFn).session()).toBeNull();
    expect(calls).toEqual(["GET /me"]);
  });

  it("tells the server of a pending sign-out before a new sign-in replaces the cookie", async () => {
    const away = createWebServer("https://s", () => Promise.reject(new TypeError("offline")));
    expect(await away.signOut()).toBe(false);
    const { calls, api } = server({ "POST /auth/logout": () => new Response(null, { status: 204 }), "POST /auth/login": () => json(200, { user: USER, device: DEVICE }) });
    await api.signIn("sam@example.org", "pw", "Firefox on Linux");
    expect(calls.map((c) => c.key)).toEqual(["POST /auth/logout", "POST /auth/login"]);
    expect(await api.session()).toMatchObject({ userId: "u1" });
    calls.length = 0;
    // The new sign-in is never taken for the old one's sign-out.
    await createWebServer("https://sync.example.org", (path, init) => {
      calls.push({ key: `${init.method ?? "GET"} ${path}`, init });
      return Promise.resolve(path === "/me" ? json(200, { user: USER }) : json(200, { devices: [DEVICE] }));
    }).session();
    expect(calls.map((c) => c.key)).toEqual(["GET /me", "GET /me/devices"]);
  });

  it("signs out, told or not", async () => {
    const told = server({ "POST /auth/logout": () => new Response(null, { status: 204 }) });
    expect(await told.api.signOut()).toBe(true);
    // Already signed out there: nothing is left on the server to tell.
    const gone = server({});
    expect(await gone.api.signOut()).toBe(true);
    const away = createWebServer("https://s", () => Promise.reject(new TypeError("offline")));
    expect(await away.signOut()).toBe(false);
    expect(await away.session().catch(() => "asked")).toBeNull();
    const broken = server({ "POST /auth/logout": () => problem(500, "internal") });
    await expect(broken.api.signOut()).resolves.toBe(false);
    const refused = server({ "POST /auth/logout": () => problem(403, "client_header_required") });
    await expect(refused.api.signOut()).rejects.toMatchObject({ code: "accessLost" });
  });

  it("lists and revokes devices, lists, makes and reads vaults and their members", async () => {
    const { calls, api } = server({
      "GET /me/devices": () => json(200, { devices: [DEVICE, OTHER] }),
      "DELETE /me/devices/d%202": () => new Response(null, { status: 204 }),
      "GET /vaults": () => json(200, { vaults: [{ id: "v1", name: "Work", role: "owner", account_owner_id: "u1" }] }),
      "POST /vaults": () => json(201, { vault: { id: "v2", name: "New" } }),
      "GET /vaults/v1/members": () => json(200, { members: [{ user_id: "u1", handle: "sam" }, { user_id: "u2" }] }),
    });
    expect(await api.devices()).toEqual([
      { id: "d1", name: "Firefox on Linux", createdAt: "2026-12-01T10:00:00Z", lastUsedAt: null, current: true },
      { id: "d2", name: "Laptop", createdAt: "2026-11-01T10:00:00Z", lastUsedAt: "2026-12-20T10:00:00Z", current: false },
    ]);
    await api.revokeDevice("d 2");
    expect(await api.vaults()).toEqual([{ id: "v1", name: "Work", role: "owner" }]);
    expect(await api.createVault("New")).toBe("v2");
    expect(JSON.parse(calls.find((c) => c.key === "POST /vaults")?.init.body as string)).toEqual({ name: "New" });
    expect(await api.members("v1")).toEqual([{ userId: "u1", handle: "sam" }]);
  });

  it("R-3.8.20: reads what the server offers, null for an answer that isn't GET /info's", async () => {
    const info = { name: "Example", url: "https://sync.example.org", signup: "invite", sign_in: ["password"], limits: { vaults_per_account: null, members_per_vault: 5, file_bytes: 1024 } };
    const { calls, api } = server({ "GET /info": () => json(200, info) });
    expect(await api.info()).toMatchObject({ name: "Example", signup: "invite", membersPerVault: 5 });
    expect(calls[0]?.key).toBe("GET /info");
    const old = server({ "GET /info": () => json(200, { name: "x" }) });
    expect(await old.api.info()).toBeNull();
  });

  it("R-3.8.22: accepts an invite, and says why one is refused", async () => {
    const token = `vlt_inv_${"0a".repeat(32)}`;
    const { calls, api } = server({ "POST /invites/accept": () => json(200, { vault: { id: "v1", name: "Team", role: "editor" }, member: {} }) });
    expect(await api.acceptInvite(token)).toEqual({ joined: { id: "v1", name: "Team", role: "editor" } });
    const sent = calls.find((c) => c.key === "POST /invites/accept");
    expect(JSON.parse(sent?.init.body as string)).toEqual({ token });
    expect(new Headers(sent?.init.headers).get("x-allmend-client")).toBe("web");
    for (const [answer, refused] of [
      [problem(410, "invite_expired"), "expired"],
      [problem(404, "invite_not_found"), "notFound"],
      [problem(403, "invite_wrong_account"), "wrongAccount"],
      [problem(409, "already_member"), "alreadyMember"],
      [problem(403, "quota_exceeded"), "quota"],
    ] as const) {
      const refusing = server({ "POST /invites/accept": () => answer });
      expect(await refusing.api.acceptInvite(token)).toEqual({ refused });
    }
    // Anything else is a failure as any other request's.
    const away = server({ "POST /invites/accept": () => problem(503, "not_ready") });
    await expect(away.api.acceptInvite(token)).rejects.toMatchObject({ code: "unavailable" });
  });

  // R-3.8.8, docs/proposals/open-vaults-and-unknown-projects.md task 06.
  const INVITE = { id: "i1", email: "ana@example.org", role: "editor", created_at: "2026-12-26T10:00:00Z", expires_at: "2027-01-02T10:00:00Z" };
  const SHOWN = { id: "i1", email: "ana@example.org", role: "editor", createdAt: "2026-12-26T10:00:00Z", expiresAt: "2027-01-02T10:00:00Z" };

  it("R-3.8.8: lists an owner's open invites, and asks nobody else's", async () => {
    const { calls, api } = server({
      "GET /vaults/v%201": () => json(200, { vault: { id: "v 1", name: "Team", role: "owner" } }),
      "GET /vaults/v%201/invites": () => json(200, { invites: [INVITE] }),
    });
    expect(await api.vaultInvites("v 1")).toEqual({ owner: true, invites: [SHOWN] });
    expect(calls.map((c) => c.key)).toEqual(["GET /vaults/v%201", "GET /vaults/v%201/invites"]);
    const editor = server({ "GET /vaults/v1": () => json(200, { vault: { id: "v1", name: "Team", role: "editor" } }) });
    expect(await editor.api.vaultInvites("v1")).toEqual({ owner: false, invites: [] });
    expect(editor.calls.map((c) => c.key)).toEqual(["GET /vaults/v1"]);
    const odd = server({ "GET /vaults/v1": () => json(200, { vault: { role: "owner" } }), "GET /vaults/v1/invites": () => json(200, { invites: [{ ...INVITE, role: "owner" }] }) });
    await expect(odd.api.vaultInvites("v1")).rejects.toMatchObject({ code: "internal" });
  });

  it("R-3.8.8: invites an address with the role, the server's validity, and the link once; and says each refusal", async () => {
    const link = "https://sync.example.org/#/settings?invite=vlt_inv_x";
    const { calls, api } = server({
      "POST /vaults/v1/invites": () => json(201, { invite: INVITE, token: "vlt_inv_x", link }),
      "DELETE /vaults/v1/invites/i1": () => new Response(null, { status: 204 }),
    });
    expect(await api.invite("v1", " ana@example.org ", "editor")).toEqual({ invite: SHOWN, link });
    const sent = calls.find((c) => c.key === "POST /vaults/v1/invites");
    // No validity sent: the server's default, 7 days.
    expect(JSON.parse(sent?.init.body as string)).toEqual({ email: "ana@example.org", role: "editor" });
    expect(new Headers(sent?.init.headers).get("x-allmend-client")).toBe("web");
    await api.revokeInvite("v1", "i1");
    expect(calls.at(-1)?.key).toBe("DELETE /vaults/v1/invites/i1");
    for (const [answer, expected] of [
      [problem(409, "already_member"), { code: "refused", serverCode: "already_member" }],
      [problem(409, "invite_pending"), { code: "refused", serverCode: "invite_pending" }],
      [problem(403, "quota_exceeded"), { code: "refused", field: "quota" }],
      [problem(403, "forbidden"), { serverCode: "forbidden" }],
      [problem(422, "validation_failed", "email"), { code: "refused", field: "email" }],
    ] as const) {
      const refusing = server({ "POST /vaults/v1/invites": () => answer });
      await expect(refusing.api.invite("v1", "ana@example.org", "viewer")).rejects.toMatchObject(expected);
    }
    const offline = createWebServer("https://sync.example.org", () => Promise.reject(new TypeError("Failed to fetch")));
    await expect(offline.invite("v1", "ana@example.org", "viewer")).rejects.toMatchObject({ code: "unavailable" });
  });

  it("reports a client error as the web app, and never fails for it (R-3.8.18)", async () => {
    // Signed in: reports go to the server (R-3.12.8: "while signed in; else nowhere").
    const { calls, api } = server({ ...signedIn, "POST /client-errors": () => new Response(null, { status: 204 }) });
    await api.reportError({ code: "internal", operation: "syncRound", detail: "broken", appVersion: "0.1.6" });
    const sent = calls.find((c) => c.key === "POST /client-errors");
    expect(JSON.parse(sent?.init.body as string)).toEqual({ code: "internal", operation: "syncRound", detail: "broken", app_version: "0.1.6", platform: "web" });
    const refused = server({ ...signedIn });
    await expect(refused.api.reportError({ code: "internal", operation: "x", detail: "", appVersion: "1" })).resolves.toBeUndefined();
  });

  it("R-3.8.23: reads the Server page: every account for the operator, and the vaults this account owns", async () => {
    const vaults = [
      { id: "v1", name: "Mine", role: "owner", account_owner_id: "u1" },
      { id: "v2", name: "Shared", role: "owner", account_owner_id: "u9" },
    ];
    const account = { id: "u1", email: "sam@example.org", created_at: "2026-12-01T10:00:00Z", operator: true, vaults_owned: 1, devices: 2, last_used_at: null };
    const other = { id: "u2", email: "kim@example.org", created_at: "2026-12-02T10:00:00Z", vaults_owned: 0, devices: 0, last_used_at: null };
    const disabled = { id: "u3", email: "lee@example.org", created_at: "2026-12-03T10:00:00Z", operator: false, disabled: true, vaults_owned: 0, devices: 1, last_used_at: null };
    const operator = server({ "GET /me": () => json(200, { user: USER, operator: true }), "GET /vaults": () => json(200, { vaults }), "GET /server/accounts": () => json(200, { accounts: [account, other, disabled] }) });
    expect(await operator.api.serverPage()).toEqual({
      operator: true,
      userId: "u1",
      accounts: [
        // `disabled` since accounts can be disabled (R-3.8.23, product owner 2026-12-25).
        { id: "u1", email: "sam@example.org", createdAt: "2026-12-01T10:00:00Z", vaultsOwned: 1, devices: 2, lastUsedAt: null, operator: true, disabled: false },
        // An older server says nothing of who else is an operator, or of disabled accounts: neither.
        { id: "u2", email: "kim@example.org", createdAt: "2026-12-02T10:00:00Z", vaultsOwned: 0, devices: 0, lastUsedAt: null, operator: false, disabled: false },
        { id: "u3", email: "lee@example.org", createdAt: "2026-12-03T10:00:00Z", vaultsOwned: 0, devices: 1, lastUsedAt: null, operator: false, disabled: true },
      ],
      ownVaults: [{ id: "v1", name: "Mine", role: "owner" }],
    });
    // Anyone else isn't asked for the accounts at all.
    const member = server({ "GET /me": () => json(200, { user: USER, operator: false }), "GET /vaults": () => json(200, { vaults }) });
    expect(await member.api.serverPage()).toEqual({ operator: false, userId: "u1", accounts: [], ownVaults: [{ id: "v1", name: "Mine", role: "owner" }] });
    expect(member.calls.map((c) => c.key)).toEqual(["GET /me", "GET /vaults"]);
    // An older server says nothing of an operator: not one.
    const older = server({ "GET /me": () => json(200, { user: USER }), "GET /vaults": () => json(200, { vaults: [] }) });
    expect((await older.api.serverPage()).operator).toBe(false);
    const broken = server({ "GET /me": () => json(200, { user: USER, operator: true }), "GET /vaults": () => json(200, { vaults }), "GET /server/accounts": () => json(200, { accounts: [{ ...account, devices: -1 }] }) });
    await expect(broken.api.serverPage()).rejects.toMatchObject({ code: "internal" });
  });

  it("R-3.8.23: makes another account an operator, and steps this one down", async () => {
    const { calls, api } = server({
      "PUT /server/accounts/u%202/operator": () => new Response(null, { status: 204 }),
      "DELETE /server/accounts/u1/operator": () => new Response(null, { status: 204 }),
    });
    await api.setOperator("u 2", true);
    await api.setOperator("u1", false);
    expect(calls.map((c) => c.key)).toEqual(["PUT /server/accounts/u%202/operator", "DELETE /server/accounts/u1/operator"]);
    for (const { init } of calls) expect(init).toMatchObject({ headers: { "x-allmend-client": "web" } });
    // The last operator is refused, with the server's code for the page to say why.
    const last = server({ "DELETE /server/accounts/u1/operator": () => problem(409, "last_operator") });
    await expect(last.api.setOperator("u1", false)).rejects.toMatchObject({ serverCode: "last_operator" });
  });

  it("R-3.8.23: sets who may sign up, disables and enables an account, and removes one", async () => {
    const { calls, api } = server({
      "PUT /server/signup": () => json(200, { signup: "open" }),
      "PUT /server/accounts/u%202/disabled": () => new Response(null, { status: 204 }),
      "DELETE /server/accounts/u%202/disabled": () => new Response(null, { status: 204 }),
      "DELETE /server/accounts/u%202": () => new Response(null, { status: 204 }),
    });
    await api.setSignup("open");
    await api.setAccountDisabled("u 2", true);
    await api.setAccountDisabled("u 2", false);
    await api.removeAccount("u 2");
    expect(calls.map((c) => c.key)).toEqual(["PUT /server/signup", "PUT /server/accounts/u%202/disabled", "DELETE /server/accounts/u%202/disabled", "DELETE /server/accounts/u%202"]);
    expect(JSON.parse(calls[0]?.init.body as string)).toEqual({ mode: "open" });
    for (const { init } of calls) expect(init).toMatchObject({ headers: { "x-allmend-client": "web" } });
    // An account that still owns a vault is refused, with the server's code for the page to say why.
    const owner = server({ "DELETE /server/accounts/u2": () => problem(409, "account_owner") });
    await expect(owner.api.removeAccount("u2")).rejects.toMatchObject({ serverCode: "account_owner" });
  });

  it("R-3.8.24: exports a vault's history archive and imports one as it is, as the web app", async () => {
    const archive = '{"kind":"header"}\n';
    const { calls, api } = server({
      "GET /vaults/v%201": () => json(200, { vault: { id: "v 1", name: "Work", role: "owner" } }),
      "GET /vaults/gone": () => problem(404, "not_found"),
      "POST /vaults/import?name=Moved%20here": () => json(201, { vault: { id: "v2", name: "Moved here", role: "owner" }, head: 7, squashed: 2 }),
      "POST /vaults/import": () => json(201, { vault: { id: "v3", name: "Old", role: "owner" }, head: 1, squashed: 0 }),
    });
    // The archive is streamed to disk by the browser's own download, never read into the page
    // (decision 2026-12-22-a-vault-moves-between-servers-as-a-json-lines-history-archiv: neither
    // side holds more than one content at once): the export answers where to download it from,
    // once the server has said the vault is there.
    expect(await api.exportVault("v 1")).toBe("/vaults/v%201/export");
    await expect(api.exportVault("gone")).rejects.toMatchObject({ code: "notFound" });
    expect(calls.some((c) => c.key.endsWith("/export"))).toBe(false);
    const file = new Blob([archive], { type: "application/x-ndjson" });
    expect(await api.importVault(file, "Moved here")).toEqual({ vault: { id: "v2", name: "Moved here", role: "owner" }, head: 7, squashed: 2 });
    expect(await api.importVault(file)).toMatchObject({ vault: { id: "v3" }, squashed: 0 });
    const sent = calls.find((c) => c.key.startsWith("POST /vaults/import"));
    // The file as it is, never read into the page; with the client header like every change.
    expect(sent?.init.body).toBe(file);
    expect(sent?.init.headers).toMatchObject({ "content-type": "application/x-ndjson", "x-allmend-client": "web" });
  });

  it("R-3.8.24: an import refused for missing files names them; one that isn't an archive says so", async () => {
    const { api } = server({
      "POST /vaults/import": () => json(422, { code: "archive_incomplete", detail: "lacks", paths: ["a.md", 3, "b.md"] }),
      "POST /vaults/import?name=x": () => json(422, { code: "invalid_archive", detail: "line 1", line: 1 }),
    });
    const blob = new Blob(["x"]);
    await expect(api.importVault(blob)).rejects.toMatchObject({ code: "refused", serverCode: "archive_incomplete", paths: ["a.md", "b.md"] });
    await expect(api.importVault(blob, "x")).rejects.toMatchObject({ code: "refused", serverCode: "invalid_archive", paths: [] });
  });

  it("reports nothing while signed out, and tells nobody of it (R-3.12.8)", async () => {
    const { calls, api } = server({ "POST /client-errors": () => new Response(null, { status: 204 }) });
    const heard: unknown[] = [];
    api.onChange((s) => heard.push(s));
    await api.reportError({ code: "internal", operation: "syncStart", detail: "broken", appVersion: "0.1.6" });
    await api.reportError({ code: "internal", operation: "syncStart", detail: "broken", appVersion: "0.1.6" });
    expect(calls.map((c) => c.key)).toEqual(["GET /me"]);
    expect(heard).toEqual([]);
    // Out of reach: dropped too.
    const away = createWebServer("https://s", () => Promise.reject(new TypeError("offline")));
    await expect(away.reportError({ code: "internal", operation: "x", detail: "", appVersion: "1" })).resolves.toBeUndefined();
  });
});
