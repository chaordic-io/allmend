// SPDX-License-Identifier: AGPL-3.0-or-later
// The service worker's logic (R-3.12.13; docs/proposals/app-sync.md §3.19): it keeps the app's
// own files, the build's every file but source maps and the worker itself, so the app opens and
// works without a network. It keeps nothing of the server's: no vault, no account, no answer of
// the API; every request that is not one of the app's files goes to the network untouched.
// The worker's entry (./worker.ts) binds these to its global scope (`serve`); the build
// (vite.config.ts) writes the list of files and their version into it.

/** The app's files and the version they make up together, as the build writes them into the worker. */
export interface Precache {
  /** A digest of every kept file's name and content: a new build is a new version. */
  readonly version: string;
  /** Each file's path from the origin's root (`/index.html`, `/assets/…`). */
  readonly files: readonly string[];
}

/** Every cache this worker makes starts with this; another version's is removed when this one takes over. */
export const CACHE_PREFIX = "allmend-app-";

/** The page every start opens: `/` and `/index.html` are both it. */
export const APP_PAGE = "/index.html";

/** The cache that holds one version's files. */
export function cacheName(version: string): string {
  return `${CACHE_PREFIX}${version}`;
}

type Fetch = (request: Request) => Promise<Response>;

/**
 * Downloads every file of `precache` into its version's cache, past the browser's HTTP cache.
 * A file that can't be fetched fails the whole install, so a version is kept whole or not at all
 * (the browser tries again on a later visit). A redirected answer is kept as its final body, as a
 * browser refuses a redirected response to a page's navigation.
 */
export async function install(caches: CacheStorage, precache: Precache, fetchFn: Fetch, origin: string): Promise<void> {
  const cache = await caches.open(cacheName(precache.version));
  await Promise.all(
    precache.files.map(async (file) => {
      const answer = await fetchFn(new Request(new URL(file, origin), { cache: "reload" }));
      if (!answer.ok) throw new Error(`${file}: ${String(answer.status)}`);
      await cache.put(file, answer.redirected ? new Response(await answer.arrayBuffer(), { status: answer.status, statusText: answer.statusText, headers: answer.headers }) : answer);
    }),
  );
}

/** Removes the caches of every other version of the app's files once this version takes over. */
export async function activate(caches: CacheStorage, precache: Precache): Promise<void> {
  const keep = cacheName(precache.version);
  const names = await caches.keys();
  await Promise.all(names.filter((name) => name.startsWith(CACHE_PREFIX) && name !== keep).map((name) => caches.delete(name)));
}

/** What of a request decides whether the worker answers it. */
export interface RequestFacts {
  readonly method: string;
  readonly mode: string;
  readonly url: string;
}

/**
 * The kept file that answers `request`, or null when the network does: only a GET on the app's
 * own origin, for one of its files or (a page's navigation) for the app's page at `/` or
 * `/index.html`, whatever its query. Any other navigation (the server's own pages) and every API
 * request pass through.
 */
export function keptFile(request: RequestFacts, origin: string, files: ReadonlySet<string>): string | null {
  if (request.method !== "GET") return null;
  const url = new URL(request.url);
  if (url.origin !== origin) return null;
  if (request.mode === "navigate") return url.pathname === "/" || url.pathname === APP_PAGE ? APP_PAGE : null;
  return files.has(url.pathname) ? url.pathname : null;
}

/** Answers with the kept copy of `file` from this version's cache, or from the network when the browser dropped it. */
export async function respond(caches: CacheStorage, precache: Precache, file: string, request: Request, fetchFn: Fetch): Promise<Response> {
  const cache = await caches.open(cacheName(precache.version));
  const kept = await cache.match(file);
  return kept ?? fetchFn(request);
}

interface ExtendableEventLike extends Event {
  waitUntil(work: Promise<unknown>): void;
}

interface FetchEventLike extends Event {
  readonly request: Request;
  respondWith(answer: Promise<Response>): void;
}

/** The parts of a service worker's global scope the worker uses (the app's types are the page's). */
export interface WorkerScope {
  readonly caches: CacheStorage;
  readonly location: { readonly origin: string };
  readonly clients: { claim(): Promise<void> };
  fetch(request: Request): Promise<Response>;
  addEventListener(type: "install" | "activate", listener: (event: ExtendableEventLike) => void): void;
  addEventListener(type: "fetch", listener: (event: FetchEventLike) => void): void;
}

/** The app's files from the list the build wrote into the worker; none when it wrote none (the placeholder itself). */
export function readPrecache(text: string): Precache {
  try {
    const parsed = JSON.parse(text) as Partial<Precache> | null;
    if (typeof parsed?.version === "string" && Array.isArray(parsed.files)) return { version: parsed.version, files: parsed.files.filter((f): f is string => typeof f === "string") };
  } catch {
    // Not JSON: no list.
  }
  return { version: "none", files: [] };
}

/** Binds the worker's events in `scope`. */
export function serve(scope: WorkerScope, precache: Precache): void {
  const files = new Set(precache.files);
  const fetchFn = (request: Request) => scope.fetch(request);
  scope.addEventListener("install", (event) => {
    event.waitUntil(install(scope.caches, precache, fetchFn, scope.location.origin));
  });
  // A new version takes over only once no page of an older one is open (no skipWaiting): an open
  // page keeps loading the code it started with. Then it takes the pages that open.
  scope.addEventListener("activate", (event) => {
    event.waitUntil(activate(scope.caches, precache).then(() => scope.clients.claim()));
  });
  scope.addEventListener("fetch", (event) => {
    const file = keptFile(event.request, scope.location.origin, files);
    if (file !== null) event.respondWith(respond(scope.caches, precache, file, event.request, fetchFn));
  });
}
