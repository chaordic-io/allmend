// SPDX-License-Identifier: AGPL-3.0-or-later
// The web app's live co-editing connection (R-3.6.176 to R-3.6.178, R-3.9.15 to R-3.9.17): the
// live stream of each vault that syncs with the page's server, the presence of the shown note
// with its heartbeat, the relay of its session in order, and what ends a session: a lost stream,
// a failed relay, sharing turned off.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createLive, fromBase64, HEARTBEAT_MS, newParticipant, sharePresence, toBase64, type LiveHub, type LiveNoteHost, type LivePresence } from "./live";
import type { LiveTarget, WebSync } from "./webSync";
import type { NotePath, VaultId } from "./types";

const VAULT = "local-1" as VaultId;
const PATH = "Plan.md" as NotePath;

interface Sent {
  readonly url: string;
  readonly body: Record<string, unknown> | null;
}

/** A server: the live stream it answers (pushed to by the test) and the requests it got. */
function server() {
  const sent: Sent[] = [];
  let stream: ReadableStreamDefaultController<Uint8Array> | null = null;
  let relayOk = true;
  let eventsStatus = 200;
  /** Answers the next relays (a status, or a promise of one), before `relayOk` does. */
  const relayAnswers: (number | Promise<number>)[] = [];
  const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
    if (url.includes("/events?live=") && eventsStatus !== 200) return new Response(null, { status: eventsStatus });
    if (url.includes("/events?live=")) {
      const body = new ReadableStream<Uint8Array>({
        start(controller) {
          stream = controller;
          init.signal?.addEventListener("abort", () => {
            controller.error(new DOMException("aborted", "AbortError"));
          });
        },
      });
      return new Response(body, { status: 200 });
    }
    sent.push({ url, body: typeof init.body === "string" ? (JSON.parse(init.body) as Record<string, unknown>) : null });
    const answer = url.endsWith("/relay") ? relayAnswers.shift() : undefined;
    if (answer !== undefined) return new Response(null, { status: await answer });
    return new Response(null, { status: url.endsWith("/relay") && !relayOk ? 422 : 204 });
  });
  return {
    fetchFn,
    sent,
    push(event: string, data: unknown) {
      stream?.enqueue(new TextEncoder().encode(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`));
    },
    drop() {
      stream?.close();
    },
    failRelays() {
      relayOk = false;
    },
    answerRelays(...answers: (number | Promise<number>)[]) {
      relayAnswers.push(...answers);
    },
    failStreams(status: number) {
      eventsStatus = status;
    },
    opened: () => fetchFn.mock.calls.filter(([url]) => url.includes("/events?live=")).length,
  };
}

/** A sync whose vault syncs with the server as user u1 (or not, until `link`). */
function sync(linked = true) {
  let targets = new Map<VaultId, LiveTarget>(linked ? [[VAULT, { serverVault: "sv1", userId: "u1" }]] : []);
  const listeners = new Set<() => void>();
  const fake = {
    server: { origin: "https://s.example" },
    liveTargets: () => targets,
    onTargets: (l: () => void) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    people: () => Promise.resolve({ me: "bo", names: { "user:u1": "bo", "user:u2": "ana" } }),
  };
  return {
    sync: fake as unknown as WebSync,
    link(on: boolean) {
      targets = new Map(on ? [[VAULT, { serverVault: "sv1", userId: "u1" }]] : []);
      for (const l of listeners) l();
    },
  };
}

function host() {
  const peers: (readonly LivePresence[])[] = [];
  const messages: [string, number[]][] = [];
  let restarts = 0;
  const h: LiveNoteHost = {
    peers: (p) => peers.push(p),
    message: (from, data) => messages.push([from, [...data]]),
    restart: () => {
      restarts += 1;
    },
  };
  return { h, peers, messages, last: () => peers[peers.length - 1] ?? [], restarts: () => restarts };
}

let hub: LiveHub | null = null;
afterEach(() => {
  hub?.stop();
  hub = null;
  sharePresence.write(true);
  vi.useRealTimers();
});

beforeEach(() => {
  sharePresence.write(true);
});

/** The hub of a page whose vault syncs with the server, showing the plan: the server, the note's host and its link. */
function showing() {
  const s = server();
  const live = createLive(sync().sync, s.fetchFn);
  hub = live;
  const shown = host();
  const note = live.show(VAULT, PATH, shown.h);
  return { s, shown, note, live };
}

/** Ana opens the note too, as the server tells it: the shown note's host hears both. */
async function withAna(s: ReturnType<typeof server>, shown: ReturnType<typeof host>, me: string): Promise<void> {
  s.push("presence", { open: [presenceOf("ana-participant-0001", "user:u2", 1), presenceOf(me, "user:u1", 2)] });
  await vi.waitFor(() => {
    expect(shown.last()).toHaveLength(2);
  });
}

const presenceOf = (participant: string, actor: string, since: number, note = PATH, editor = true) => ({ participant, actor, note, since, editor });

describe("R-3.6.176, R-3.9.15: presence and the shown note's session", () => {
  it("opens the vault's live stream, says which note it shows, and names the others", async () => {
    const { s, shown, note, live } = showing();
    await vi.waitFor(() => {
      expect(s.sent).toContainEqual({ url: "https://s.example/vaults/sv1/presence", body: { participant: note.participant, note: PATH } });
    });
    expect(s.fetchFn.mock.calls[0]?.[0]).toBe(`https://s.example/vaults/sv1/events?live=${note.participant}`);
    s.push("presence", { open: [presenceOf("ana-participant-0001", "user:u2", 1), presenceOf(note.participant, "user:u1", 2), presenceOf("viewer-participant-01", "user:u3", 3, PATH, false), presenceOf("other-participant-001", "user:u2", 4, "Other.md" as NotePath)] });
    await vi.waitFor(() => {
      expect(shown.last().map((p) => [p.name, p.me])).toEqual([
        ["ana", false],
        ["bo", true],
      ]);
    });
    // The tree's view: everyone else, this page left out; the same list until it changes.
    const open = live.open(VAULT);
    expect(open.map((p) => p.participant)).toEqual(["ana-participant-0001", "viewer-participant-01", "other-participant-001"]);
    expect(live.open(VAULT)).toBe(open);
  });

  it("repeats the presence every 15 s, and says none when the note is no longer shown", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "setTimeout"] });
    const s = server();
    hub = createLive(sync().sync, s.fetchFn);
    const note = hub.show(VAULT, PATH, host().h);
    await vi.waitFor(() => {
      expect(s.sent.length).toBeGreaterThan(0);
    });
    const before = s.sent.length;
    await vi.advanceTimersByTimeAsync(HEARTBEAT_MS);
    expect(s.sent.length).toBeGreaterThan(before);
    note.release();
    await vi.waitFor(() => {
      expect(s.sent[s.sent.length - 1]?.body).toEqual({ participant: note.participant, note: null });
    });
  });

  it("relays the session's messages in order and hands on the shown note's", async () => {
    const { s, shown, note } = showing();
    for (const n of [1, 2, 3]) note.send(new Uint8Array([n]));
    await vi.waitFor(() => {
      expect(s.sent.filter((r) => r.url.endsWith("/relay")).map((r) => r.body?.["data"])).toEqual(["AQ==", "Ag==", "Aw=="]);
    });
    s.push("relay", { note: PATH, from: "ana-participant-0001", data: toBase64(new Uint8Array([9, 8])) });
    s.push("relay", { note: "Other.md", from: "ana-participant-0001", data: "AA==" });
    await vi.waitFor(() => {
      expect(shown.messages).toEqual([["ana-participant-0001", [9, 8]]]);
    });
  });

  it("relays a message sent in any microtask after the last relay resolves, not only on the next send", async () => {
    // Whichever microtask the send lands in after the drain finds the queue empty, it goes out.
    for (let ticks = 0; ticks < 12; ticks += 1) {
      const { s, note, live } = showing();
      let answer: (status: number) => void = () => undefined;
      s.answerRelays(new Promise<number>((r) => (answer = r)));
      note.send(new Uint8Array([1]));
      await vi.waitFor(() => {
        expect(s.sent.filter((r) => r.url.endsWith("/relay"))).toHaveLength(1);
      });
      answer(204);
      for (let t = 0; t < ticks; t += 1) await Promise.resolve();
      note.send(new Uint8Array([2]));
      await vi.waitFor(() => {
        expect(s.sent.filter((r) => r.url.endsWith("/relay")).map((r) => r.body?.["data"])).toEqual(["AQ==", "Ag=="]);
      });
      live.stop();
    }
  });

  it("ends the session when a relay fails, and when the stream is lost (then opens it again)", async () => {
    const { s, shown, note, live } = showing();
    await withAna(s, shown, note.participant);
    s.failRelays();
    note.send(new Uint8Array([1]));
    await vi.waitFor(() => {
      expect(shown.last()).toEqual([]);
    });
    await withAna(s, shown, note.participant);
    s.drop();
    await vi.waitFor(() => {
      expect(shown.last()).toEqual([]);
    });
    expect(live.open(VAULT)).toEqual([]);
    await vi.waitFor(
      () => {
        expect(s.opened()).toBe(2);
      },
      { timeout: 3000 },
    );
  });

  it("R-3.9.16: a resync on the live stream restarts the session, then hears who is there", async () => {
    const { s, shown, note } = showing();
    await withAna(s, shown, note.participant);
    const before = shown.peers.length;
    s.push("resync", {});
    await vi.waitFor(() => {
      expect(shown.restarts()).toBe(1);
    });
    await withAna(s, shown, note.participant);
    expect(shown.peers.length).toBeGreaterThan(before);
  });

  it("retries a refused relay once after saying its presence again, delivering each message once and in order", async () => {
    const { s, shown, note } = showing();
    await withAna(s, shown, note.participant);
    s.answerRelays(422);
    for (const n of [1, 2]) note.send(new Uint8Array([n]));
    await vi.waitFor(() => {
      expect(s.sent.filter((r) => r.url.endsWith("/relay")).map((r) => r.body?.["data"])).toEqual(["AQ==", "AQ==", "Ag=="]);
    });
    const kinds = s.sent.map((r) => (r.url.endsWith("/relay") ? `relay ${String(r.body?.["data"])}` : "presence"));
    const first = kinds.indexOf("relay AQ==");
    expect(kinds.slice(first, first + 4)).toEqual(["relay AQ==", "presence", "relay AQ==", "relay Ag=="]);
    // Delivered: the session goes on.
    expect(shown.last()).toHaveLength(2);
  });

  it("a failing relay of a note no longer shown never drops the shown note's messages", async () => {
    const { s, shown, note, live } = showing();
    await withAna(s, shown, note.participant);
    let answer: (status: number) => void = () => undefined;
    s.answerRelays(new Promise<number>((r) => (answer = r)), 422);
    note.send(new Uint8Array([1]));
    await vi.waitFor(() => {
      expect(s.sent.filter((r) => r.url.endsWith("/relay"))).toHaveLength(1);
    });
    // Another pane, showing another note of the vault, becomes the active one.
    const other = host();
    const next = live.show(VAULT, "Other.md" as NotePath, other.h);
    note.release();
    next.send(new Uint8Array([7]));
    answer(422);
    await vi.waitFor(() => {
      expect(s.sent.filter((r) => r.url.endsWith("/relay")).map((r) => [r.body?.["note"], r.body?.["data"]])).toContainEqual(["Other.md", "Bw=="]);
    });
  });

  it("opens a lost stream again after 1 s, doubling each failure up to 30 s, and 1 s again once one opened", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "setInterval"] });
    const s = server();
    s.failStreams(503);
    hub = createLive(sync().sync, s.fetchFn);
    await vi.advanceTimersByTimeAsync(0);
    expect(s.opened()).toBe(1);
    for (const wait of [1000, 2000, 4000, 8000, 16_000, 30_000, 30_000]) {
      const before = s.opened();
      await vi.advanceTimersByTimeAsync(wait - 1);
      expect(s.opened()).toBe(before);
      await vi.advanceTimersByTimeAsync(1);
      expect(s.opened()).toBe(before + 1);
    }
    // It opens, then is lost: 1 s again.
    s.failStreams(200);
    await vi.advanceTimersByTimeAsync(30_000);
    const opened = s.opened();
    s.drop();
    await vi.advanceTimersByTimeAsync(999);
    expect(s.opened()).toBe(opened);
    await vi.advanceTimersByTimeAsync(1);
    expect(s.opened()).toBe(opened + 1);
  });

  it("keeps the names it knows when the member list can't be read", async () => {
    const s = server();
    const failing = sync();
    (failing.sync as unknown as { people: () => Promise<never> }).people = () => Promise.reject(new Error("the vault closed"));
    hub = createLive(failing.sync, s.fetchFn);
    const shown = host();
    const note = hub.show(VAULT, PATH, shown.h);
    await withAna(s, shown, note.participant);
    // No unhandled rejection (vitest fails the run on one); the others are there, unnamed.
    expect(shown.last().map((p) => p.name)).toEqual([null, null]);
  });

  it("R-3.6.178: with sharing off it says no note and takes part in no session", async () => {
    const { s, shown, note, live } = showing();
    await withAna(s, shown, note.participant);
    sharePresence.write(false);
    await vi.waitFor(() => {
      expect(s.sent[s.sent.length - 1]?.body).toEqual({ participant: note.participant, note: null });
    });
    expect(shown.last()).toEqual([]);
    // Others are still seen.
    expect(live.open(VAULT).map((p) => p.name)).toEqual(["ana"]);
  });

  it("follows the vault as it starts and stops syncing with the server", async () => {
    const s = server();
    const linked = sync(false);
    hub = createLive(linked.sync, s.fetchFn);
    const shown = host();
    hub.show(VAULT, PATH, shown.h);
    expect(s.opened()).toBe(0);
    linked.link(true);
    await vi.waitFor(() => {
      expect(s.opened()).toBe(1);
    });
    linked.link(false);
    expect(shown.last()).toEqual([]);
  });

  it("gives the same list for a vault with no live stream each time (a stable store snapshot)", () => {
    hub = createLive(sync(false).sync, server().fetchFn);
    expect(hub.open(VAULT)).toBe(hub.open(VAULT));
  });
});

describe("participants and the relay's encoding", () => {
  it("makes 22-character participant ids of letters and digits", () => {
    const id = newParticipant();
    expect(id).toMatch(/^[A-Za-z0-9]{22}$/);
    expect(newParticipant()).not.toBe(id);
  });

  it("round-trips bytes through base64, large ones too", () => {
    const bytes = Uint8Array.from({ length: 100_000 }, (_, i) => (i * 7) % 256);
    expect([...fromBase64(toBase64(bytes))]).toEqual([...bytes]);
  });
});
