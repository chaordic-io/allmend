// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.8, R-3.12.11: the web app's port to its server carries what the transport asks, with the
// page's cookie, and the vault's sync lock has the tabs take turns.
import { describe, expect, it, vi } from "vitest";
import { fetchHttp, REQUEST_TIMEOUT_MS, withSyncLock, type Fetch } from "../src/http";
import { pageLocker } from "../src/storage";

const text = (s: string) => new TextEncoder().encode(s);
const str = (b: Uint8Array | null) => (b === null ? null : new TextDecoder().decode(b));

/** A fetch that records each call and answers with `answer(path)`. */
function recording(answer: (path: string, init: RequestInit) => Response | Promise<Response>) {
  const calls: { path: string; init: RequestInit }[] = [];
  const fetchFn: Fetch = (path, init) => {
    calls.push({ path, init });
    return Promise.resolve(answer(path, init));
  };
  return { calls, fetchFn };
}

/** A body that yields `chunks`, then stays open until the request is aborted. */
function openStream(chunks: string[], signal: AbortSignal | null | undefined): ReadableStream<Uint8Array> {
  return new ReadableStream({
    start(controller) {
      for (const c of chunks) controller.enqueue(text(c));
      signal?.addEventListener("abort", () => {
        controller.error(new DOMException("aborted", "AbortError"));
      });
    },
  });
}

describe("fetchHttp (R-3.12.8)", () => {
  it("sends on the page's origin with its cookie, never from a cache, and reads the whole answer", async () => {
    const { calls, fetchFn } = recording(() => new Response('{"rev":3}', { status: 201 }));
    const http = fetchHttp(fetchFn);
    const answer = await http.send("POST", "/vaults/v1/changes", { "x-allmend-client": "web" }, text("{}"));
    expect(answer.status).toBe(201);
    expect(str(answer.body)).toBe('{"rev":3}');
    expect(calls[0]?.path).toBe("/vaults/v1/changes");
    expect(calls[0]?.init).toMatchObject({ method: "POST", headers: { "x-allmend-client": "web" }, credentials: "same-origin", cache: "no-store" });
    expect(str(new Uint8Array(calls[0]?.init.body as Uint8Array))).toBe("{}");
    await http.send("GET", "/vaults/v1/head", {}, null);
    expect(calls[1]?.init.body).toBeUndefined();
  });

  it("answers an error status as it came: the transport decides what it means", async () => {
    const http = fetchHttp(() => Promise.resolve(new Response('{"code":"client_header_required"}', { status: 403 })));
    const answer = await http.send("POST", "/x", {}, null);
    expect([answer.status, str(answer.body)]).toEqual([403, '{"code":"client_header_required"}']);
  });

  it("rejects when no answer came, as the transport takes for offline", async () => {
    const http = fetchHttp(() => Promise.reject(new TypeError("Failed to fetch")));
    await expect(http.send("GET", "/x", {}, null)).rejects.toThrow("Failed to fetch");
    await expect(http.stream("GET", "/x", {})).rejects.toThrow("Failed to fetch");
  });

  it("gives a request nobody answers up after the native transport's 60 s, as no answer", async () => {
    vi.useFakeTimers();
    try {
      let signal: AbortSignal | undefined;
      // A fetch that never settles and ignores its signal: the deadline ends the request all the same.
      const http = fetchHttp((_path, init) => {
        signal = init.signal ?? undefined;
        return new Promise<Response>(() => {});
      });
      const pending = http.send("GET", "/vaults/v1/head", {}, null);
      const outcome = expect(pending).rejects.toThrow(`no answer in ${REQUEST_TIMEOUT_MS} ms`);
      await vi.advanceTimersByTimeAsync(REQUEST_TIMEOUT_MS - 1);
      expect(signal?.aborted).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      await outcome;
      expect(REQUEST_TIMEOUT_MS).toBe(60_000);
      expect(signal?.aborted).toBe(true);
      // An answer in time leaves no timer behind.
      const quick = fetchHttp(() => Promise.resolve(new Response("ok")));
      expect((await quick.send("GET", "/x", {}, null)).status).toBe(200);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("reads the event stream as it arrives, and a cancelled one ends without an error", async () => {
    const { calls, fetchFn } = recording((_path, init) => new Response(openStream([": keep-alive\n\n", "event: head\n"], init.signal), { status: 200 }));
    const http = fetchHttp(fetchFn);
    const { status, body } = await http.stream("GET", "/vaults/v1/events", { accept: "text/event-stream" });
    expect(status).toBe(200);
    expect(calls[0]?.init).toMatchObject({ credentials: "same-origin", headers: { accept: "text/event-stream" } });
    expect(str(await body.read())).toBe(": keep-alive\n\n");
    expect(str(await body.read())).toBe("event: head\n");
    const pending = body.read();
    body.cancel();
    expect(await pending).toBeNull();
    expect(await body.read()).toBeNull();
  });

  it("ends every open stream on cancelStreams, and a stream the server closed ends", async () => {
    const http = fetchHttp((_path, init) => Promise.resolve(new Response(openStream(["a"], init.signal), { status: 200 })));
    const one = (await http.stream("GET", "/e1", {})).body;
    const two = (await http.stream("GET", "/e2", {})).body;
    expect(str(await one.read())).toBe("a");
    http.cancelStreams();
    expect(await one.read()).toBeNull();
    expect(await two.read()).toBeNull();
    const closed = fetchHttp(() => Promise.resolve(new Response("done", { status: 200 })));
    const body = (await closed.stream("GET", "/e", {})).body;
    expect(str(await body.read())).toBe("done");
    expect(await body.read()).toBeNull();
    const empty = fetchHttp(() => Promise.resolve(new Response(null, { status: 401 })));
    const refused = await empty.stream("GET", "/e", {});
    expect(refused.status).toBe(401);
    expect(await refused.body.read()).toBeNull();
  });

  it("passes on a stream the network broke", async () => {
    const broken = new ReadableStream<Uint8Array>({
      pull(controller) {
        controller.error(new TypeError("network error"));
      },
    });
    const http = fetchHttp(() => Promise.resolve(new Response(broken, { status: 200 })));
    const { body } = await http.stream("GET", "/e", {});
    await expect(body.read()).rejects.toThrow("network error");
  });
});

describe("withSyncLock (R-3.12.11)", () => {
  it("runs one round of a vault at a time, and another vault's beside it", async () => {
    const locker = pageLocker();
    const log: string[] = [];
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const first = withSyncLock("v1", async () => {
      log.push("first starts");
      await held;
      log.push("first ends");
      return 1;
    }, locker);
    const second = withSyncLock("v1", () => {
      log.push("second");
      return Promise.resolve(2);
    }, locker);
    const other = withSyncLock("v2", () => {
      log.push("other vault");
      return Promise.resolve(3);
    }, locker);
    expect(await other).toBe(3);
    release();
    expect([await first, await second]).toEqual([1, 2]);
    expect(log).toEqual(["first starts", "other vault", "first ends", "second"]);
  });

  it("lets the next round go when one fails", async () => {
    const locker = pageLocker();
    await expect(withSyncLock("v1", () => Promise.reject(new Error("offline")), locker)).rejects.toThrow("offline");
    expect(await withSyncLock("v1", () => Promise.resolve("next"), locker)).toBe("next");
  });
});
