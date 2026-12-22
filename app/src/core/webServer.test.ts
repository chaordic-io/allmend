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

  it("reports a client error as the web app, and never fails for it (R-3.8.18)", async () => {
    // Signed in: reports go to the server (R-3.12.8: "while signed in; else nowhere").
    const { calls, api } = server({ ...signedIn, "POST /client-errors": () => new Response(null, { status: 204 }) });
    await api.reportError({ code: "internal", operation: "syncRound", detail: "broken", appVersion: "0.1.6" });
    const sent = calls.find((c) => c.key === "POST /client-errors");
    expect(JSON.parse(sent?.init.body as string)).toEqual({ code: "internal", operation: "syncRound", detail: "broken", app_version: "0.1.6", platform: "web" });
    const refused = server({ ...signedIn });
    await expect(refused.api.reportError({ code: "internal", operation: "x", detail: "", appVersion: "1" })).resolves.toBeUndefined();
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
