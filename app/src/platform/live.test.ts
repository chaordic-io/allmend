// SPDX-License-Identifier: AGPL-3.0-or-later
// Live co-editing in the desktop app (R-3.6.176 to R-3.6.178): the hub over the shell's link
// (app/src-tauri/src/live.rs, whose real-server test is app/src-tauri/tests/live.rs). The shell's
// commands and its `shell://live` events are mocked here; what the hub does with them is the web
// app's (../core/live.test.ts).
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CORE_EVENT } from "../core/tauri";
import { fromBase64, sharePresence, type LiveHub, type LiveNoteHost, type LivePresence } from "../core/live";
import type { NotePath, VaultId } from "../core/types";
import { createTauriLive, decodeLiveMessage, decodeLiveTargets, decodeStreamNumber, LIVE_COMMANDS, LIVE_EVENT } from "./live";
import { createTauriPlatform } from "./tauri";

const VAULT = "/home/bo/Team" as VaultId;
const PATH = "Plan.md" as NotePath;
const ANA = "ana-participant-0001";

interface Call {
  readonly cmd: string;
  readonly args: Record<string, unknown>;
}

/** The shell: its answers, and every command it got. Each open answers the next stream number. */
function shell(options: { targets?: unknown; open?: () => unknown } = {}) {
  const calls: Call[] = [];
  let targets: unknown = options.targets ?? [{ vault: VAULT, key: "https://s.example sv1 d1" }];
  let streams = 0;
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
      if (cmd === LIVE_COMMANDS.targets) return targets;
      if (cmd === LIVE_COMMANDS.open) {
        streams += 1;
        return options.open?.() ?? streams;
      }
      if (cmd === LIVE_COMMANDS.presence || cmd === LIVE_COMMANDS.relay) return true;
      if (cmd === "sync_people") return { me: "bo", names: { "user:u1": "bo", "user:u2": "ana" } };
      return null;
    },
    { shouldMockEvents: true },
  );
  return {
    calls,
    of: (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    setTargets(next: unknown) {
      targets = next;
    },
  };
}

function host() {
  const peers: (readonly LivePresence[])[] = [];
  const messages: { from: string; data: Uint8Array }[] = [];
  const h: LiveNoteHost = {
    peers: (p) => peers.push(p),
    message: (from, data) => messages.push({ from, data }),
    restart: () => undefined,
  };
  return { h, peers, messages, last: () => peers[peers.length - 1] ?? [] };
}

const presenceOf = (participant: string, actor: string, since: number) => ({ participant, actor, note: PATH, since, editor: true });
/** Ana and this page (bo) on the plan, ana first. */
const withAna = (me: string) => ({ open: [presenceOf(ANA, "user:u2", 1), presenceOf(me, "user:u1", 2)] });

const reports: { code: string; operation: string }[] = [];
let hub: LiveHub | null = null;
afterEach(() => {
  hub?.stop();
  hub = null;
  reports.length = 0;
  sharePresence.write(true);
  clearMocks();
});

function hubOver(): LiveHub {
  const accounts = { people: () => Promise.resolve({ me: "bo", names: { "user:u1": "bo", "user:u2": "ana" } }) };
  hub = createTauriLive(accounts, (error, operation) => reports.push({ code: error.code, operation }));
  return hub;
}

/** The shell says what `participant`'s stream `stream` (the first opened, unless named) heard. */
async function heard(participant: string, event: string, data: unknown, stream = 1): Promise<void> {
  await emit(LIVE_EVENT, { participant, stream, event, data: typeof data === "string" ? data : JSON.stringify(data) });
}

/** An answer of the shell that comes when the test says. */
function later<T>() {
  let settle: (value: T) => void = () => undefined;
  const promise = new Promise<T>((resolve) => {
    settle = resolve;
  });
  return { promise, settle };
}

const synced = (key: string) => [{ vault: VAULT, key }];
/** The shell says a vault's sync changed, so the page asks for the targets again. */
async function syncChanged(): Promise<void> {
  await emit(CORE_EVENT, { kind: "syncStatus", vault: VAULT, status: { state: "synced", pending: 0 } });
}

describe("R-3.6.176: live co-editing over the desktop shell", () => {
  it("opens each synced vault's stream in the shell, says which note it shows, and hears the others", async () => {
    const s = shell();
    const live = hubOver();
    const shown = host();
    const note = live.show(VAULT, PATH, shown.h);
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.open)).toEqual([{ vault: VAULT, participant: note.participant }]);
    });
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.presence)).toContainEqual({ participant: note.participant, note: PATH });
    });
    await heard(note.participant, "presence", withAna(note.participant));
    // Another participant's messages are not this stream's.
    await heard("someone-else-000001", "presence", { open: [] });
    // Named from the member list, this page marked as itself.
    await vi.waitFor(() => {
      expect(shown.last().map((p) => `${String(p.name)}${p.me ? " (me)" : ""}`)).toEqual(["ana", "bo (me)"]);
    });
    expect(live.open(VAULT).map((p) => p.participant)).toEqual([ANA]);

    // The session's messages go through the shell as base64; the others' reach the host.
    note.send(new Uint8Array([1, 2, 3]));
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.relay)).toEqual([{ participant: note.participant, note: PATH, data: "AQID" }]);
    });
    await heard(note.participant, "relay", { note: PATH, from: ANA, data: "BAUG" });
    await vi.waitFor(() => {
      expect(shown.messages.map((m) => [m.from, [...m.data]])).toEqual([[ANA, [...fromBase64("BAUG")]]]);
    });
    expect(reports).toEqual([]);
  });

  it("R-3.6.177: a stream the shell says closed ends the session, and is opened again", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "setInterval"] });
    try {
      const s = shell();
      const live = hubOver();
      const shown = host();
      const note = live.show(VAULT, PATH, shown.h);
      await vi.waitFor(() => {
        expect(s.of(LIVE_COMMANDS.open)).toHaveLength(1);
      });
      await heard(note.participant, "presence", withAna(note.participant));
      await vi.waitFor(() => {
        expect(shown.last()).toHaveLength(2);
      });
      await heard(note.participant, "closed", "");
      await vi.waitFor(() => {
        expect(shown.last()).toEqual([]);
      });
      await vi.advanceTimersByTimeAsync(1000);
      await vi.waitFor(() => {
        expect(s.of(LIVE_COMMANDS.open)).toHaveLength(2);
      });
    } finally {
      vi.useRealTimers();
    }
  });

  it("follows the vaults' sync: a vault no longer synced closes its stream in the shell", async () => {
    const s = shell();
    const live = hubOver();
    const note = live.show(VAULT, PATH, host().h);
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.open)).toHaveLength(1);
    });
    s.setTargets([]);
    await emit(CORE_EVENT, { kind: "syncStatus", vault: VAULT, status: { state: "offline", pending: 0, reason: "signedOut" } });
    await vi.waitFor(() => {
      // The close names the stream it means (docs/spec/04-sync.md, "On the desktop").
      expect(s.of(LIVE_COMMANDS.close)).toEqual([{ participant: note.participant, stream: 1 }]);
    });
    // Other core events don't ask again.
    const asked = s.of(LIVE_COMMANDS.targets).length;
    await emit(CORE_EVENT, { kind: "vaultChanged", vault: VAULT, paths: [] });
    expect(s.of(LIVE_COMMANDS.targets)).toHaveLength(asked);
  });

  it("R-3.6.35: a refused stream is expected and tried again; a failure of the shell is reported", async () => {
    let refusal: unknown = { code: "unavailable", message: "cannot reach the server" };
    const s = shell({
      open: () => {
        throw refusal;
      },
    });
    hubOver().show(VAULT, PATH, host().h);
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.open)).toHaveLength(1);
    });
    expect(reports).toEqual([]);
    // Nothing is said for a stream that isn't open.
    expect(s.of(LIVE_COMMANDS.presence)).toEqual([]);
    refusal = { code: "internal", message: "the live stream's thread" };
    await vi.waitFor(
      () => {
        expect(reports).toEqual([{ code: "internal", operation: LIVE_COMMANDS.open }]);
      },
      { timeout: 3000 },
    );
  });

  it("reports targets the shell answers outside the contract", async () => {
    shell({ targets: [{ vault: 1 }] });
    hubOver();
    await vi.waitFor(() => {
      expect(reports).toEqual([{ code: "internal", operation: LIVE_COMMANDS.targets }]);
    });
  });
});

/** A note shown over the shell `s`, once its stream was asked for. */
async function shownOnce(s: ReturnType<typeof shell>) {
  const live = hubOver();
  const shown = host();
  const note = live.show(VAULT, PATH, shown.h);
  await vi.waitFor(() => {
    expect(s.of(LIVE_COMMANDS.open)).toHaveLength(1);
  });
  return { live, shown, note };
}

describe("R-3.9.15: a participant's streams in the shell, named by number", () => {
  it("a stream closed while the shell opened it is closed again once open, and never announced", async () => {
    const answer = later<number>();
    const s = shell({ open: () => answer.promise });
    const { live, note } = await shownOnce(s);
    live.stop();
    expect(s.of(LIVE_COMMANDS.close)).toEqual([]);
    answer.settle(7);
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.close)).toEqual([{ participant: note.participant, stream: 7 }]);
    });
    expect(s.of(LIVE_COMMANDS.presence)).toEqual([]);
  });

  it("an open answered after its replacement opened closes only itself: the newer stream stays", async () => {
    const first = later<number>();
    const answers = [first.promise, Promise.resolve(8)];
    const s = shell({ open: () => answers.shift() });
    const { shown, note } = await shownOnce(s);
    // Signed in again while it opened: a new key, so the stream is opened again at once.
    s.setTargets(synced("https://s.example sv1 d2"));
    await syncChanged();
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.presence)).toContainEqual({ participant: note.participant, note: PATH });
    });
    first.settle(7);
    await vi.waitFor(() => {
      expect(s.of(LIVE_COMMANDS.close)).toEqual([{ participant: note.participant, stream: 7 }]);
    });
    // The older stream's end is not the newer one's: it is not opened again, and it still hears.
    await heard(note.participant, "closed", "", 7);
    await heard(note.participant, "presence", withAna(note.participant), 8);
    await vi.waitFor(() => {
      expect(shown.last()).toHaveLength(2);
    });
    expect(s.of(LIVE_COMMANDS.open)).toHaveLength(2);
    expect(reports).toEqual([]);
  });

  it("what the stream hears before the shell answers waits for the answer, and only its own counts", async () => {
    const answer = later<number>();
    const s = shell({ open: () => answer.promise });
    const { shown, note } = await shownOnce(s);
    await heard(note.participant, "presence", withAna(note.participant), 5);
    await heard(note.participant, "closed", "", 4);
    expect(shown.last()).toEqual([]);
    answer.settle(5);
    await vi.waitFor(() => {
      expect(shown.last()).toHaveLength(2);
    });
    // Another stream's `closed`, heard while waiting, ended nothing.
    expect(s.of(LIVE_COMMANDS.open)).toHaveLength(1);
  });

  it("R-3.6.177: a `closed` heard before the shell answers ends the stream once it is open, and it is opened again", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "setInterval"] });
    try {
      const answer = later<number>();
      const answers: unknown[] = [answer.promise];
      const s = shell({ open: () => answers.shift() });
      const { note } = await shownOnce(s);
      await heard(note.participant, "closed", "", 3);
      answer.settle(3);
      await vi.advanceTimersByTimeAsync(1000);
      await vi.waitFor(() => {
        expect(s.of(LIVE_COMMANDS.open)).toHaveLength(2);
      });
    } finally {
      vi.useRealTimers();
    }
  });

  it("R-3.6.176: a vault closed in the shell ends its stream, and the targets asked again drop it", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "setInterval"] });
    try {
      const s = shell();
      const live = hubOver();
      const note = live.show(VAULT, PATH, host().h);
      await vi.waitFor(() => {
        expect(s.of(LIVE_COMMANDS.presence)).toHaveLength(1);
      });
      const asked = s.of(LIVE_COMMANDS.targets).length;
      // The shell closed the vault's stream with the vault; no sync status says so.
      s.setTargets([]);
      await heard(note.participant, "closed", "");
      await vi.waitFor(() => {
        expect(s.of(LIVE_COMMANDS.targets).length).toBeGreaterThan(asked);
      });
      await vi.advanceTimersByTimeAsync(60_000);
      expect(s.of(LIVE_COMMANDS.open)).toHaveLength(1);
      expect(s.of(LIVE_COMMANDS.presence)).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the shell's live answers, checked at the boundary", () => {
  it("decodes the targets and the stream's messages", () => {
    expect(decodeLiveTargets([{ vault: VAULT, key: "k" }])).toEqual(new Map([[VAULT, "k"]]));
    expect(() => decodeLiveTargets({})).toThrow(TypeError);
    expect(() => decodeLiveTargets([{ vault: VAULT }])).toThrow(TypeError);
    expect(decodeLiveMessage({ participant: ANA, stream: 2, event: "relay", data: "{}" })).toEqual({ participant: ANA, stream: 2, event: "relay", data: "{}" });
    expect(decodeLiveMessage({ participant: ANA, stream: 2, event: "relay" })).toBeNull();
    expect(decodeLiveMessage({ participant: ANA, event: "relay", data: "{}" })).toBeNull();
    expect(decodeStreamNumber(4)).toBe(4);
    expect(() => decodeStreamNumber(null)).toThrow(TypeError);
    expect(() => decodeStreamNumber(1.5)).toThrow(TypeError);
    expect(decodeLiveMessage(null)).toBeNull();
  });

  it("the desktop platform offers live co-editing, one hub for the app", () => {
    shell({ targets: [] });
    const platform = createTauriPlatform();
    const first = platform.live;
    expect(first).toBeDefined();
    expect(platform.live).toBe(first);
    (first as LiveHub).stop();
  });
});
