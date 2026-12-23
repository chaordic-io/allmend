// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.13: the service worker keeps the app's own files, and nothing of the server's.
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import { activate, APP_PAGE, cacheName, CACHE_PREFIX, install, keptFile, readPrecache, respond, serve, type Precache, type WorkerScope } from "./serviceWorker";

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
        match: (request: RequestInfo | URL) => Promise.resolve(opened.get(key(request))),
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
