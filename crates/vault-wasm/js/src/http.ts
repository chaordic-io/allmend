// SPDX-License-Identifier: AGPL-3.0-or-later
// The web app's port to the server that serves it (R-3.12.8; docs/proposals/app-sync.md §3.13):
// `fetch` on the page's own origin with the page's cookie (the session, R-3.8.17), for the sync
// transport in vault-wasm (src/sync.rs, `SyncHttpLike` in the bindings). The requests, their
// headers and what their answers mean are decided there; this only carries them. And the lock
// that has the tabs of one browser take turns at a vault's rounds (R-3.12.11).
import type { SyncBodyLike, SyncHttpLike } from "../../pkg/vault_wasm";
import { defaultLocker, type Locker } from "./storage";

/** The port, and a way to end every event stream it has open (a stream gone silent, a vault closed). */
export interface SyncHttp extends SyncHttpLike {
  cancelStreams(): void;
}

/** `fetch` as the page has it. */
export type Fetch = (input: string, init: RequestInit) => Promise<Response>;

const pageFetch: Fetch = (input, init) => globalThis.fetch(input, init);

/**
 * How long one request may take, its answer read whole, before it is given up and taken for no
 * answer (the transport's offline, retried with backoff): the desktop transport's `TIMEOUT` in
 * vault-core's sync/http.rs, 60 s, so answers mean the same to both (R-3.12.8). Without it a
 * request nobody answers would hold the vault's sync lock in every tab (R-3.12.11).
 */
export const REQUEST_TIMEOUT_MS = 60_000;

/** The port over `fetchFn`: same-origin requests with the page's cookie, never a cached answer. */
export function fetchHttp(fetchFn: Fetch = pageFetch): SyncHttp {
  const open = new Set<AbortController>();
  const init = (method: string, headers: Record<string, string>): RequestInit => ({ method, headers, credentials: "same-origin", cache: "no-store" });
  return {
    async send(method, path, headers, body) {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(new DOMException(`no answer in ${REQUEST_TIMEOUT_MS} ms`, "TimeoutError")), REQUEST_TIMEOUT_MS);
      const request = { ...init(method, headers), signal: controller.signal };
      // A fetch that does not heed the signal still ends: the deadline rejects on its own.
      const deadline = new Promise<never>((_resolve, reject) => {
        controller.signal.addEventListener("abort", () => reject(controller.signal.reason as Error), { once: true });
      });
      try {
        return await Promise.race([
          (async () => {
            const answer = await fetchFn(path, body === null ? request : { ...request, body: body as BodyInit });
            return { status: answer.status, body: new Uint8Array(await answer.arrayBuffer()) };
          })(),
          deadline,
        ]);
      } finally {
        clearTimeout(timer);
      }
    },
    async stream(method, path, headers) {
      const controller = new AbortController();
      open.add(controller);
      const ended = () => open.delete(controller);
      let answer: Response;
      try {
        answer = await fetchFn(path, { ...init(method, headers), signal: controller.signal });
      } catch (error) {
        ended();
        throw error;
      }
      const reader = answer.body?.getReader();
      const body: SyncBodyLike = {
        async read() {
          if (reader === undefined || controller.signal.aborted) return null;
          try {
            const { done, value } = await reader.read();
            if (done) ended();
            return done ? null : value;
          } catch (error) {
            ended();
            // A stream cancelled here ends; one the network broke is the caller's error.
            if (controller.signal.aborted) return null;
            throw error;
          }
        },
        cancel() {
          ended();
          controller.abort();
        },
      };
      return { status: answer.status, body };
    },
    cancelStreams() {
      for (const controller of [...open]) controller.abort();
      open.clear();
    },
  };
}

/**
 * Runs `round` holding the vault's sync lock, which every tab of this origin shares (Web Locks,
 * else this page only): rounds and confirmed claims of one vault in several tabs take turns
 * (R-3.12.11). Apart from the storage's flush lock, which a round takes inside it.
 */
export async function withSyncLock<T>(vault: string, round: () => Promise<T>, locker: Locker = defaultLocker()): Promise<T> {
  const release = await locker(`sync:${vault}`);
  try {
    return await round();
  } finally {
    await release();
  }
}
