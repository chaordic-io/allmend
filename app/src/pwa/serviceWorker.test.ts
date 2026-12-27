// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.13: the service worker keeps the app's own files, and nothing of the server's.
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import { activate, ACTIVATED_KEY, APP_PAGE, ASK_VERSION, cacheName, CACHE_PREFIX, install, keptFile, messageKind, olderFile, readPrecache, respond, respondOlder, serve, TAKE_OVER, type Precache, type WorkerScope } from "./serviceWorker";

const ORIGIN = "https://vault.example.ts.net";
const PRECACHE: Precache = { version: "v2", files: ["/index.html", "/assets/index-abc.js", "/icon.svg"] };

/** CacheStorage in memory: each cache a map from a path (or a request's path) to its response. */
function fakeCaches(initial: Record<string, Record<string, Response>> = {}) {
  const stores = new Map<string, Map<string, Response>>(Object.entries(initial).map(([name, entries]) => [name, new Map(Object.entries(entries))]));
  const key = (request: RequestInfo | URL) => (typeof request === "string" ? request : request instanceof URL ? request.pathname : new URL(request.url).pathname);
  const caches = {
    open: (name: string) => {
      let store = stores.get(name);
      if (store === undefined) {
        store = new Map();
        stores.set(name, store);
      }
      const opened = store;
      return Promise.resolve({
        put: (request: RequestInfo | URL, response: Response) => {
          opened.set(key(request), response);
          return Promise.resolve();
        },
        // A copy each time, as a real cache answers: a body is read once.
        match: (request: RequestInfo | URL) => Promise.resolve(opened.get(key(request))?.clone()),
      } as unknown as Cache);
    },
    keys: () => Promise.resolve([...stores.keys()]),
    delete: (name: string) => Promise.resolve(stores.delete(name)),
    has: (name: string) => Promise.resolve(stores.has(name)),
    match: () => Promise.resolve(undefined),
  } as unknown as CacheStorage;
  return { caches, stores };
}

const ok = (body: string, init: ResponseInit = {}) => new Response(body, { status: 200, ...init });

describe("R-3.12.13: the service worker", () => {
  it("installs every file of its version past the HTTP cache", async () => {
    const { caches, stores } = fakeCaches();
    const asked: Request[] = [];
    await install(caches, PRECACHE, (request) => {
      asked.push(request);
      return Promise.resolve(ok(`body of ${new URL(request.url).pathname}`));
    }, ORIGIN);
    expect(asked.map((r) => new URL(r.url).pathname).sort()).toEqual([...PRECACHE.files].sort());
    expect(asked.every((r) => r.cache === "reload")).toBe(true);
    const kept = stores.get(cacheName("v2"));
    expect([...(kept?.keys() ?? [])].sort()).toEqual([...PRECACHE.files].sort());
    expect(await kept?.get("/icon.svg")?.text()).toBe("body of /icon.svg");
  });

  it("fails the install when a file can't be fetched, so a version is kept whole or not at all", async () => {
    const { caches } = fakeCaches();
    await expect(install(caches, PRECACHE, (request) => Promise.resolve(new URL(request.url).pathname === "/icon.svg" ? new Response(null, { status: 404 }) : ok("x")), ORIGIN)).rejects.toThrow("/icon.svg: 404");
  });

  it("keeps a redirected answer as its body, status and headers, not as a redirect", async () => {
    const { caches, stores } = fakeCaches();
    const redirected = ok("<!doctype html>", { headers: { "content-type": "text/html" } });
    Object.defineProperty(redirected, "redirected", { value: true });
    await install(caches, { version: "v1", files: ["/index.html"] }, () => Promise.resolve(redirected), ORIGIN);
    const kept = stores.get(cacheName("v1"))?.get("/index.html");
    expect(kept).not.toBe(redirected);
    expect(kept?.redirected).toBe(false);
    expect(kept?.headers.get("content-type")).toBe("text/html");
    expect(await kept?.text()).toBe("<!doctype html>");
  });

  it("removes only the caches of its other versions when it takes over", async () => {
    const { caches, stores } = fakeCaches({ [cacheName("v1")]: {}, [cacheName("v2")]: {}, "someone-else": {} });
    await activate(caches, PRECACHE);
    expect([...stores.keys()].sort()).toEqual([cacheName("v2"), "someone-else"].sort());
  });

  it("keeps the cache of the version that served before it, until the next one takes over (review app-ui#5)", async () => {
    // v1 served; v0 never took over (an install the browser left). Restart makes v2 take over
    // while a page of v1 stays open.
    const { caches, stores } = fakeCaches({ [cacheName("v0")]: {}, [cacheName("v1")]: { "/assets/old-1.js": ok("old chunk"), [ACTIVATED_KEY]: ok("2") } });
    await activate(caches, PRECACHE, 3);
    expect([...stores.keys()].sort()).toEqual([cacheName("v1"), cacheName("v2")].sort());
    // The page on v1's code still loads its chunk, offline too.
    const offline = vi.fn(() => Promise.reject(new TypeError("Failed to fetch")));
    const request = new Request(`${ORIGIN}/assets/old-1.js`);
    expect(await (await respondOlder(caches, "/assets/old-1.js", request, offline)).text()).toBe("old chunk");
    expect(offline).not.toHaveBeenCalled();
    // One kept nowhere goes to the network.
    await expect(respondOlder(caches, "/assets/gone.js", new Request(`${ORIGIN}/assets/gone.js`), offline)).rejects.toThrow("Failed to fetch");
    // The next version takes over: v1's cache goes, v2's stays.
    await activate(caches, { version: "v3", files: [] }, 4);
    expect([...stores.keys()].sort()).toEqual([cacheName("v2"), cacheName("v3")].sort());
    expect(stores.get(cacheName("v3"))?.has(ACTIVATED_KEY)).toBe(true);
  });

  it("answers an earlier build's files only for a GET of /assets/ on its origin that this version lacks", () => {
    const files = new Set(PRECACHE.files);
    const at = (path: string, method = "GET", mode = "cors", origin = ORIGIN) => olderFile({ method, mode, url: `${origin}${path}` }, ORIGIN, files);
    expect(at("/assets/old-1.js")).toBe("/assets/old-1.js");
    expect(at("/assets/index-abc.js")).toBeNull();
    expect(at("/assets/old-1.js", "POST")).toBeNull();
    expect(at("/assets/old-1.js", "GET", "navigate")).toBeNull();
    expect(at("/assets/old-1.js", "GET", "cors", "https://elsewhere.example")).toBeNull();
    expect(at("/vaults/sv1/changes")).toBeNull();
  });

  it("answers the app's page for a navigation to / or /index.html, whatever the query, and the app's files", () => {
    const files = new Set(PRECACHE.files);
    const get = (path: string, mode = "cors") => keptFile({ method: "GET", mode, url: `${ORIGIN}${path}` }, ORIGIN, files);
    expect(get("/", "navigate")).toBe(APP_PAGE);
    expect(get("/?from=home", "navigate")).toBe(APP_PAGE);
    expect(get("/index.html", "navigate")).toBe(APP_PAGE);
    expect(get("/assets/index-abc.js")).toBe("/assets/index-abc.js");
    expect(get("/assets/index-abc.js?import")).toBe("/assets/index-abc.js");
  });

  it("lets everything else through: the server's pages, the API, other origins and other methods", () => {
    const files = new Set(PRECACHE.files);
    const ask = (method: string, mode: string, url: string) => keptFile({ method, mode, url }, ORIGIN, files);
    expect(ask("GET", "navigate", `${ORIGIN}/healthz`)).toBeNull();
    expect(ask("GET", "navigate", `${ORIGIN}/oauth/authorize?x=1`)).toBeNull();
    expect(ask("GET", "cors", `${ORIGIN}/vaults/v1/events`)).toBeNull();
    expect(ask("GET", "cors", `${ORIGIN}/`)).toBeNull();
    expect(ask("POST", "cors", `${ORIGIN}/index.html`)).toBeNull();
    expect(ask("HEAD", "cors", `${ORIGIN}/icon.svg`)).toBeNull();
    expect(ask("GET", "no-cors", "https://images.example.com/icon.svg")).toBeNull();
  });

  it("never answers a request outside the app's files with a kept file (property)", () => {
    const files = new Set(PRECACHE.files);
    fc.assert(
      fc.property(fc.constantFrom("GET", "POST", "PUT", "DELETE", "HEAD"), fc.constantFrom("navigate", "cors", "no-cors", "same-origin"), fc.webPath(), fc.boolean(), (method, mode, path, sameOrigin) => {
        const url = `${sameOrigin ? ORIGIN : "https://elsewhere.example"}${path.startsWith("/") ? path : `/${path}`}`;
        const answer = keptFile({ method, mode, url }, ORIGIN, files);
        if (answer === null) return;
        // Only a GET on this origin is ever answered, and only with one of the kept files.
        expect(method).toBe("GET");
        expect(sameOrigin).toBe(true);
        expect(files.has(answer)).toBe(true);
      }),
    );
  });

  it("answers from this version's cache, and from the network when the browser dropped the file", async () => {
    const { caches } = fakeCaches({ [cacheName("v2")]: { "/index.html": ok("kept page") } });
    const network = vi.fn(() => Promise.resolve(ok("from the network")));
    const request = new Request(`${ORIGIN}/`);
    expect(await (await respond(caches, PRECACHE, "/index.html", request, network)).text()).toBe("kept page");
    expect(network).not.toHaveBeenCalled();
    expect(await (await respond(caches, PRECACHE, "/icon.svg", request, network)).text()).toBe("from the network");
    expect(network).toHaveBeenCalledWith(request);
  });

  it("reads the list the build wrote, and keeps nothing without one", () => {
    expect(readPrecache(JSON.stringify({ version: "v9", files: ["/a.js", 3, "/b.css"] }))).toEqual({ version: "v9", files: ["/a.js", "/b.css"] });
    expect(readPrecache("__ALLMEND_PRECACHE__")).toEqual({ version: "none", files: [] });
    expect(readPrecache("null")).toEqual({ version: "none", files: [] });
    expect(readPrecache(JSON.stringify({ files: [] }))).toEqual({ version: "none", files: [] });
  });

  it("binds install, activate and fetch in its scope", async () => {
    const { caches, stores } = fakeCaches({ [`${CACHE_PREFIX}old`]: {} });
    const listeners = new Map<string, (event: Event) => void>();
    const claim = vi.fn(() => Promise.resolve());
    const scope = {
      caches,
      location: { origin: ORIGIN },
      clients: { claim },
      skipWaiting: () => Promise.resolve(),
      fetch: (request: Request) => Promise.resolve(ok(`net ${new URL(request.url).pathname}`)),
      addEventListener: (type: string, listener: (event: Event) => void) => {
        listeners.set(type, listener);
      },
    } as unknown as WorkerScope;
    serve(scope, PRECACHE);
    const fire = async (type: string, extra: Record<string, unknown> = {}) => {
      const waits: Promise<unknown>[] = [];
      const event = Object.assign(new Event(type), { waitUntil: (p: Promise<unknown>) => waits.push(p), respondWith: (p: Promise<unknown>) => waits.push(p) }, extra);
      listeners.get(type)?.(event);
      return Promise.all(waits);
    };
    await fire("install");
    expect(stores.get(cacheName("v2"))?.size).toBe(PRECACHE.files.length);
    await fire("activate");
    expect(stores.has(`${CACHE_PREFIX}old`)).toBe(false);
    expect(claim).toHaveBeenCalledOnce();
    // A navigation's request (no Request made here can have the navigate mode): the kept page.
    const [page] = (await fire("fetch", { request: { method: "GET", mode: "navigate", url: `${ORIGIN}/` } })) as Response[];
    expect(await page?.text()).toBe("net /index.html");
    const [script] = (await fire("fetch", { request: new Request(`${ORIGIN}/assets/index-abc.js`) })) as Response[];
    expect(await script?.text()).toBe("net /assets/index-abc.js");
    expect(await fire("fetch", { request: new Request(`${ORIGIN}/vaults`) })).toEqual([]);
  });
});

/** A worker scope that records its listeners and its `skipWaiting` calls. */
function messageScope() {
  const listeners = new Map<string, (event: Event) => void>();
  const skipWaiting = vi.fn(() => Promise.resolve());
  const scope = {
    caches: fakeCaches().caches,
    location: { origin: ORIGIN },
    clients: { claim: () => Promise.resolve() },
    skipWaiting,
    fetch: () => Promise.resolve(ok("")),
    addEventListener: (type: string, listener: (event: Event) => void) => {
      listeners.set(type, listener);
    },
  } as unknown as WorkerScope;
  serve(scope, PRECACHE);
  /** Sends `data` as a page's message, with a port that keeps what the worker answers on it. */
  const send = async (data: unknown) => {
    const waits: Promise<unknown>[] = [];
    const answers: unknown[] = [];
    const event = Object.assign(new Event("message"), { data, ports: [{ postMessage: (answer: unknown) => answers.push(answer) }], waitUntil: (p: Promise<unknown>) => waits.push(p) });
    listeners.get("message")?.(event);
    await Promise.all(waits);
    return answers;
  };
  return { send, skipWaiting };
}

describe("R-3.12.17: the worker's messages", () => {
  it("takes over when a page asks the waiting worker to (Restart)", async () => {
    const { send, skipWaiting } = messageScope();
    expect(await send({ type: TAKE_OVER })).toEqual([]);
    expect(skipWaiting).toHaveBeenCalledOnce();
  });

  it("answers the version of the files it serves on the message's port", async () => {
    const { send, skipWaiting } = messageScope();
    expect(await send({ type: ASK_VERSION })).toEqual([{ version: PRECACHE.version }]);
    expect(skipWaiting).not.toHaveBeenCalled();
  });

  it("acts on nothing else a page sends", async () => {
    const { send, skipWaiting } = messageScope();
    for (const data of [null, undefined, "allmend:take-over", 7, {}, { type: "skip-waiting" }, { type: 1 }]) expect(await send(data)).toEqual([]);
    expect(skipWaiting).not.toHaveBeenCalled();
  });

  it("knows only its two messages (property)", () => {
    fc.assert(
      fc.property(fc.anything(), (data) => {
        const kind = messageKind(data);
        if (kind === null) return;
        expect((data as { type: unknown }).type).toBe(kind);
      }),
    );
    expect(messageKind({ type: TAKE_OVER, extra: 1 })).toBe(TAKE_OVER);
    expect(messageKind({ type: ASK_VERSION })).toBe(ASK_VERSION);
  });
});
