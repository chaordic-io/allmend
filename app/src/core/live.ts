// SPDX-License-Identifier: AGPL-3.0-or-later
// Live co-editing's connection to a sync server (R-3.6.176 to R-3.6.178, R-3.9.15 to R-3.9.17;
// docs/proposals/app-sync.md §3.15, §Q15 (a)). For each vault that syncs with a server it keeps
// the vault's live event stream open (who has which note open, and the relay of the shown note's
// session), says which note this page shows (a heartbeat every 15 s, unless the person turned
// sharing their presence off), and sends the session's messages to the note's other participants,
// one after another. A page is one participant per vault: the note shown in its active pane.
// Everything here lives in memory; nothing reaches the vault. How it reaches the server is a
// LiveLink: the web app's own requests to the server that serves it (`createLive`), or the
// desktop shell's, which holds the device's sign-in (../platform/live.ts).
import { remembered } from "../platform/deviceSettings";
import { readEvents } from "./sse";
import { webHeaders, type Fetch } from "./webServer";
import type { WebSync } from "./webSync";
import type { NotePath, VaultId } from "./types";

/** How often the page repeats its presence (R-3.9.15). */
export const HEARTBEAT_MS = 15_000;

const NOBODY: readonly LivePresence[] = [];
/** The first and the longest wait before the live stream is opened again. */
export const RECONNECT_MS = [1000, 30_000] as const;

/** Someone with a note open (R-3.9.15), as the app shows them. */
export interface LivePresence {
  readonly participant: string;
  /** `user:<id>`. */
  readonly actor: string;
  /** Their handle in the vault, once the member list names them. */
  readonly name: string | null;
  readonly note: NotePath;
  /** When they opened it (ms since the epoch, the server's clock): the first writes (R-3.6.177). */
  readonly since: number;
  /** Whether they may write: only those take part in a session. */
  readonly editor: boolean;
  /** This page itself. */
  readonly me: boolean;
}

/** What a shown note's live session hears (./shell/editor/liveSession.ts). */
export interface LiveNoteHost {
  /**
   * The note's participants who may write, the first to open it first, this page's included once
   * the server has it; empty when no session can be (offline, signed out, sharing off).
   */
  peers(peers: readonly LivePresence[]): void;
  /** A message from another participant of the note. */
  message(from: string, data: Uint8Array): void;
  /**
   * Messages to this page may have been lost (the server's `resync` on the live stream,
   * R-3.9.16): a session that runs ends, so nothing typed is lost, and starts again.
   */
  restart(): void;
}

/** A note shown in this page, as its session speaks to the others. */
export interface LiveNote {
  /** This page's participant in the vault. */
  readonly participant: string;
  /** Sends a message to the note's other participants; in order, after the ones before. */
  send(data: Uint8Array): void;
  /** The note is no longer shown. */
  release(): void;
}

export interface LiveApi {
  /** Who else has a note open in the vault (this page left out). */
  open(vault: VaultId): readonly LivePresence[];
  /** Hears when anyone's presence changes. */
  subscribe(listener: () => void): () => void;
  /** This page shows `path` in `vault` (its active pane); its session's host hears the rest. */
  show(vault: VaultId, path: NotePath, host: LiveNoteHost): LiveNote;
}

/** Whether this device shares which note it has open (R-3.6.178): on unless turned off. */
export const sharePresence = remembered<boolean>(
  "live-share-presence",
  true,
  (stored) => stored !== "off",
  (on) => (on ? "on" : "off"),
);

/**
 * How the live side reaches a vault's server: the web app's requests to the server that serves
 * it, or the desktop shell's (../platform/live.ts). Each call names the open vault; the link
 * knows which server vault that is.
 */
export interface LiveLink {
  /**
   * The vaults that sync with a server this page may join on, each with a key that names where
   * its live side goes (server, server vault, who this page is): a new key starts it again.
   */
  targets(): ReadonlyMap<VaultId, string>;
  /** Hears when the targets may have changed. */
  onTargets(listener: () => void): () => void;
  /** What the vault's member list calls each actor (`user:<id>`). */
  names(vault: VaultId): Promise<Readonly<Record<string, string>>>;
  /**
   * Opens the vault's live stream as `participant`: `opened` once the server took it, each event
   * to `event` until the stream ends, when the promise settles (rejected when it couldn't open or
   * broke). Aborting `signal` closes it; nothing is heard after.
   */
  stream(vault: VaultId, participant: string, signal: AbortSignal, opened: () => void, event: (kind: string, data: string) => void): Promise<void>;
  /** Says which note `participant` has open (null: none): whether the server took it. */
  presence(vault: VaultId, participant: string, note: NotePath | null): Promise<boolean>;
  /** Sends a session's message (base64) to the note's other participants: whether the server took it. */
  relay(vault: VaultId, participant: string, note: NotePath, data: string): Promise<boolean>;
}

/** A random participant id: 22 characters of A-Z a-z 0-9 (R-3.9.15 takes 16 to 64). */
export function newParticipant(random: (n: number) => Uint8Array = (n) => globalThis.crypto.getRandomValues(new Uint8Array(n))): string {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
  return Array.from(random(22), (b) => alphabet[b % alphabet.length]).join("");
}

/** base64 of bytes, and back (the relay's `data`). */
export function toBase64(bytes: Uint8Array): string {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

export function fromBase64(text: string): Uint8Array {
  const raw = atob(text);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

/** A presence event's entry, checked at the boundary. */
function presenceOf(raw: unknown): Omit<LivePresence, "name" | "me"> | null {
  if (typeof raw !== "object" || raw === null) return null;
  const { participant, actor, note, since, editor } = raw as Record<string, unknown>;
  if (typeof participant !== "string" || typeof actor !== "string" || typeof note !== "string" || typeof since !== "number" || typeof editor !== "boolean") return null;
  return { participant, actor, note: note as NotePath, since, editor };
}

/** A note shown in the page, and its session. */
interface Shown {
  readonly path: NotePath;
  readonly host: LiveNoteHost;
}

/** The live side of one vault. */
class VaultLive {
  readonly participant = newParticipant();
  /** Where the vault's live side goes (LiveLink.targets), while it syncs. */
  private target: string | null = null;
  private stream: AbortController | null = null;
  private failures = 0;
  private reconnect: ReturnType<typeof setTimeout> | null = null;
  private heartbeat: ReturnType<typeof setInterval> | null = null;
  /** Everyone's presence, as the stream last said. */
  private everyone: Omit<LivePresence, "name" | "me">[] = [];
  private names: Readonly<Record<string, string>> = {};
  private shown: Shown | null = null;
  /** The relay's messages waiting, sent one at a time, each with the shown note it is for. */
  private queue: { readonly shown: Shown; readonly data: Uint8Array }[] = [];
  /** The sending of the queue, while it runs. */
  private draining: Promise<void> | null = null;

  private readonly id: VaultId;
  private readonly hub: LiveHub;

  constructor(id: VaultId, hub: LiveHub) {
    this.id = id;
    this.hub = hub;
  }

  /** The vault started or stopped syncing with this server. */
  retarget(target: string | null): void {
    if (target !== null && target === this.target) return;
    this.close();
    this.target = target;
    if (target !== null) this.connect();
  }

  close(): void {
    this.stream?.abort();
    this.stream = null;
    if (this.reconnect !== null) clearTimeout(this.reconnect);
    this.reconnect = null;
    if (this.heartbeat !== null) clearInterval(this.heartbeat);
    this.heartbeat = null;
    this.queue = [];
    this.setEveryone([]);
  }

  /** The others, kept until they change: what the UI reads is the same list between changes. */
  private othersNow: readonly LivePresence[] | null = null;

  others(): readonly LivePresence[] {
    this.othersNow ??= this.everyone.filter((p) => p.participant !== this.participant).map((p) => this.named(p));
    return this.othersNow;
  }

  private named(p: Omit<LivePresence, "name" | "me">): LivePresence {
    return { ...p, name: this.names[p.actor] ?? null, me: p.participant === this.participant };
  }

  private setEveryone(list: Omit<LivePresence, "name" | "me">[]): void {
    this.everyone = list;
    this.othersNow = null;
    // A failure (the vault closing meanwhile, a read that fails) keeps the names last known, as
    // a server out of reach does.
    if (list.some((p) => this.names[p.actor] === undefined)) void this.loadNames().catch(() => undefined);
    this.hub.changed();
    this.tellShown();
  }

  private async loadNames(): Promise<void> {
    this.names = await this.hub.link.names(this.id);
    this.othersNow = null;
    this.hub.changed();
    this.tellShown();
  }

  /** The shown note's session hears its participants who may write, first opener first. */
  private tellShown(): void {
    const shown = this.shown;
    if (shown === null) return;
    const sharing = sharePresence.read();
    const peers = !sharing || this.target === null ? [] : this.everyone.filter((p) => p.note === shown.path && p.editor).map((p) => this.named(p));
    shown.host.peers(peers);
  }

  private connect(): void {
    const target = this.target;
    if (target === null) return;
    const controller = new AbortController();
    this.stream = controller;
    const opened = this.hub.link.stream(
      this.id,
      this.participant,
      controller.signal,
      () => {
        this.failures = 0;
        // The stream is open: the server knows this page again, so it says what it shows.
        void this.announce();
        this.heartbeat ??= setInterval(() => void this.announce(), HEARTBEAT_MS);
      },
      (kind, data) => {
        this.event(kind, data);
      },
    );
    opened
      .catch(() => undefined)
      .finally(() => {
        if (this.stream !== controller) return;
        // Lost: nobody is known to be here any more, so sessions end (R-3.6.177); tried again.
        this.stream = null;
        if (this.heartbeat !== null) clearInterval(this.heartbeat);
        this.heartbeat = null;
        this.queue = [];
        this.setEveryone([]);
        const [first, longest] = RECONNECT_MS;
        const wait = Math.min(longest, first * 2 ** this.failures);
        this.failures += 1;
        this.reconnect = setTimeout(() => {
          this.reconnect = null;
          if (this.target === target) this.connect();
        }, wait);
      });
  }

  private event(kind: string, data: string): void {
    let body: unknown;
    try {
      body = JSON.parse(data);
    } catch {
      return;
    }
    if (kind === "resync") {
      // Relays to this page may have been lost (R-3.9.16): the session starts again; the
      // `presence` that follows says who is there.
      this.shown?.host.restart();
    } else if (kind === "presence") {
      const open = (body as { open?: unknown }).open;
      if (!Array.isArray(open)) return;
      this.setEveryone(open.map(presenceOf).filter((p) => p !== null));
    } else if (kind === "relay") {
      const { note, from, data: message } = body as Record<string, unknown>;
      const shown = this.shown;
      if (shown === null || note !== shown.path || typeof from !== "string" || typeof message !== "string") return;
      try {
        shown.host.message(from, fromBase64(message));
      } catch {
        // Not base64: nothing a participant sent.
      }
    }
  }

  /** Says which note this page shows, if it shares that (R-3.6.178); none otherwise. */
  async announce(): Promise<void> {
    if (this.target === null || this.stream === null) return;
    const note = sharePresence.read() ? (this.shown?.path ?? null) : null;
    await this.hub.link.presence(this.id, this.participant, note).catch(() => false);
  }

  show(path: NotePath, host: LiveNoteHost): LiveNote {
    // One note per page and vault: the one shown before stops being in a session.
    this.shown?.host.peers([]);
    const shown = { path, host };
    this.shown = shown;
    void this.announce();
    this.tellShown();
    return {
      participant: this.participant,
      send: (data) => {
        if (this.shown === shown) this.send(shown, data);
      },
      release: () => {
        if (this.shown !== shown) return;
        this.shown = null;
        // What the session sent last (its last write's word) goes out before the presence ends.
        void (this.draining ?? Promise.resolve()).then(() => {
          if (this.shown === null) void this.announce();
        });
      },
    };
  }

  private send(shown: Shown, data: Uint8Array): void {
    this.queue.push({ shown, data });
    // The drain clears `draining` itself as it finds the queue empty: a message sent after that
    // starts a new drain rather than waiting in the queue for the next one.
    this.draining ??= this.drain();
  }

  private async drain(): Promise<void> {
    // Cleared in the step whose loop finds the queue empty, not a microtask later (a `.finally`
    // or an awaited helper would leave a gap where a sent message starts no drain).
    try {
      for (let next = this.queue.shift(); next !== undefined; next = this.queue.shift()) {
        const { shown, data } = next;
        const relay = () => this.hub.link.relay(this.id, this.participant, shown.path, toBase64(data)).catch(() => false);
        let sent = await relay();
        // The server may not have this page's presence yet (another replica): once more after it.
        if (!sent && this.shown === shown) {
          await this.announce();
          sent = await relay();
        }
        // A note no longer shown (another one is now): its message is dropped, the rest go on.
        if (sent || this.shown !== shown) continue;
        // The relay fails: the session ends, and the normal sync takes over (R-3.6.177).
        this.queue = this.queue.filter((m) => m.shown !== shown);
        shown.host.peers([]);
      }
    } finally {
      this.draining = null;
    }
  }

  /** Sharing was turned on or off. */
  sharingChanged(): void {
    void this.announce();
    this.tellShown();
  }
}

/** Live co-editing over a link to the vaults' servers. */
export class LiveHub implements LiveApi {
  private readonly vaults = new Map<VaultId, VaultLive>();
  private readonly listeners = new Set<() => void>();

  readonly link: LiveLink;
  private readonly stops: (() => void)[] = [];

  constructor(link: LiveLink) {
    this.link = link;
    this.stops.push(
      link.onTargets(() => {
        this.follow();
      }),
      sharePresence.subscribe(() => {
        for (const live of this.vaults.values()) live.sharingChanged();
      }),
    );
    this.follow();
  }

  /** Each vault's live side follows whether it syncs with this server (the tree shows presence for every one that does). */
  private follow(): void {
    const targets = this.link.targets();
    for (const id of targets.keys()) this.vault(id);
    for (const [id, live] of this.vaults) live.retarget(targets.get(id) ?? null);
  }

  private vault(id: VaultId): VaultLive {
    let live = this.vaults.get(id);
    if (live === undefined) {
      live = new VaultLive(id, this);
      this.vaults.set(id, live);
      live.retarget(this.link.targets().get(id) ?? null);
    }
    return live;
  }

  changed(): void {
    for (const listener of [...this.listeners]) listener();
  }

  open(vault: VaultId): readonly LivePresence[] {
    // The same empty list each time: React reads this as a store snapshot, and a new one each
    // read is a change each render (an endless loop).
    return this.vaults.get(vault)?.others() ?? NOBODY;
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  show(vault: VaultId, path: NotePath, host: LiveNoteHost): LiveNote {
    return this.vault(vault).show(path, host);
  }

  /** Closes every vault's stream (the page goes away; tests). */
  stop(): void {
    for (const stop of this.stops.splice(0)) stop();
    for (const live of this.vaults.values()) live.close();
    this.vaults.clear();
  }
}

/** The web app's link: its own requests to `sync`'s server (the page's origin), with its session cookie. */
export function webLiveLink(sync: WebSync, fetchFn: Fetch): LiveLink {
  const url = (vault: VaultId, rest: string) => `${sync.server.origin}/vaults/${encodeURIComponent(sync.liveTargets().get(vault)?.serverVault ?? "")}${rest}`;
  const post = async (vault: VaultId, rest: string, body: unknown) => {
    const response = await fetchFn(url(vault, rest), {
      method: "POST",
      credentials: "same-origin",
      headers: { ...webHeaders(), "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    return response.ok;
  };
  return {
    targets: () => {
      const keys = new Map<VaultId, string>();
      for (const [id, target] of sync.liveTargets()) keys.set(id, `${target.serverVault} ${target.userId}`);
      return keys;
    },
    onTargets: (listener) => sync.onTargets(listener),
    names: async (vault) => (await sync.people(vault)).names,
    stream: async (vault, participant, signal, opened, event) => {
      const response = await fetchFn(url(vault, `/events?live=${participant}`), {
        credentials: "same-origin",
        cache: "no-store",
        headers: webHeaders(),
        signal,
      });
      if (!response.ok || response.body === null) throw new Error(`live stream: ${String(response.status)}`);
      opened();
      await readEvents(response.body, (heard) => {
        event(heard.event, heard.data);
      });
    },
    presence: (vault, participant, note) => post(vault, "/presence", { participant, note }),
    relay: (vault, participant, note, data) => post(vault, "/relay", { participant, note, data }),
  };
}

/** The web app's live co-editing with `sync`'s server (the page's origin). */
export function createLive(sync: WebSync, fetchFn: Fetch = (input, init) => globalThis.fetch(input, init)): LiveHub {
  return new LiveHub(webLiveLink(sync, fetchFn));
}
