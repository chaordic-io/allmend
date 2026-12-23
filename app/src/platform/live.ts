// SPDX-License-Identifier: AGPL-3.0-or-later
// Live co-editing in the desktop app (R-3.6.176 to R-3.6.178): the same presence, relay and
// sessions as in the web app (../core/live.ts), over the shell's link to each vault's server
// (app/src-tauri/src/live.rs). The shell holds the device's sign-in, so the web view never sees
// its token: it opens a vault's live stream and sends what it hears as `shell://live` events, one
// stream per participant, each open named by the number the shell answers (a late close or end of
// an older stream never touches a newer one); presence and the relay go through the same stream's
// sign-in.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { CoreError } from "../core/errors";
import { LiveHub, type LiveLink } from "../core/live";
import { CORE_EVENT } from "../core/tauri";
import type { CoreEvent, NotePath, VaultId } from "../core/types";
import { toAccountsFailure, type AccountsApi } from "./accounts";
import type { PlatformApi } from "./api";

/** The shell's live commands (app/src-tauri/src/live.rs). */
export const LIVE_COMMANDS = { targets: "live_targets", open: "live_open", close: "live_close", presence: "live_presence", relay: "live_relay" } as const;
/** What a live stream heard (live.rs `LIVE_EVENT`, a `LiveMessage`). */
export const LIVE_EVENT = "shell://live";

/** A live stream's message, as the shell sends it. */
export interface LiveMessage {
  readonly participant: string;
  /** Which of the participant's streams: what `live_open` answered for it. */
  readonly stream: number;
  /** `presence`, `relay`, `resync`, or `closed` when the stream ended. */
  readonly event: string;
  readonly data: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/** `live_targets`' answer, checked at the boundary: each open vault's key. */
export function decodeLiveTargets(raw: unknown): Map<VaultId, string> {
  if (!Array.isArray(raw)) throw new TypeError(`${LIVE_COMMANDS.targets}: not a list`);
  const targets = new Map<VaultId, string>();
  for (const entry of raw) {
    if (!isRecord(entry) || typeof entry["vault"] !== "string" || typeof entry["key"] !== "string") throw new TypeError(`${LIVE_COMMANDS.targets}: an entry`);
    targets.set(entry["vault"] as VaultId, entry["key"]);
  }
  return targets;
}

/** A `shell://live` event's payload, or null for anything that is not one. */
export function decodeLiveMessage(raw: unknown): LiveMessage | null {
  if (!isRecord(raw)) return null;
  const { participant, stream, event, data } = raw;
  if (typeof participant !== "string" || typeof stream !== "number" || typeof event !== "string" || typeof data !== "string") return null;
  return { participant, stream, event, data };
}

function sameTargets(a: ReadonlyMap<VaultId, string>, b: ReadonlyMap<VaultId, string>): boolean {
  return a.size === b.size && [...a].every(([vault, key]) => b.get(vault) === key);
}

/** `live_open`'s answer, checked at the boundary: the stream's number. */
export function decodeStreamNumber(raw: unknown): number {
  if (typeof raw !== "number" || !Number.isSafeInteger(raw)) throw new TypeError(`${LIVE_COMMANDS.open}: not a stream number`);
  return raw;
}

/**
 * The shell's link to the vaults' servers. The targets are asked again whenever a vault's sync
 * changes (a sign-in or sign-out, a vault linked or disconnected, all said by `syncStatus`), and
 * whenever a stream ends or can't be opened (a vault closed ends its streams).
 * A refused command (signed out, a server out of reach) is expected; only `internal`, or an
 * answer that isn't what the contract says, is a bug and reported (R-3.6.35).
 */
export function tauriLiveLink(accounts: Pick<AccountsApi, "people">, report: PlatformApi["reportError"]): LiveLink {
  const reported = (raw: unknown, operation: string) => {
    const failure = toAccountsFailure(raw);
    if (failure.code !== "internal") return;
    try {
      report(new CoreError("internal", failure.message), operation);
    } catch {
      // A broken report must not hide the failure it reports.
    }
  };
  const flag = async (command: string, args: Record<string, unknown>): Promise<boolean> => {
    try {
      const answer = await invoke<unknown>(command, args);
      if (typeof answer !== "boolean") throw new TypeError(`${command}: not a boolean`);
      return answer;
    } catch (raw: unknown) {
      reported(raw, command);
      return false;
    }
  };

  let targets: ReadonlyMap<VaultId, string> = new Map();
  const targetListeners = new Set<() => void>();
  /** Answers older than the newest question are dropped. */
  let asked = 0;
  const refresh = async () => {
    asked += 1;
    const mine = asked;
    try {
      const fresh = decodeLiveTargets(await invoke<unknown>(LIVE_COMMANDS.targets));
      if (mine !== asked || sameTargets(fresh, targets)) return;
      targets = fresh;
      for (const listener of [...targetListeners]) listener();
    } catch (raw: unknown) {
      reported(raw, LIVE_COMMANDS.targets);
    }
  };
  void listen<CoreEvent>(CORE_EVENT, (heard) => {
    if (heard.payload.kind === "syncStatus") void refresh();
  }).catch((raw: unknown) => {
    reported(raw, `listen:${CORE_EVENT}`);
  });

  /** Each open stream's hearer, by participant. */
  const hearers = new Map<string, (message: LiveMessage) => void>();
  const listening = listen(LIVE_EVENT, (heard) => {
    const message = decodeLiveMessage(heard.payload);
    if (message !== null) hearers.get(message.participant)?.(message);
  });
  listening.catch((raw: unknown) => {
    reported(raw, `listen:${LIVE_EVENT}`);
  });
  void refresh();

  return {
    targets: () => targets,
    onTargets: (listener) => {
      targetListeners.add(listener);
      return () => {
        targetListeners.delete(listener);
      };
    },
    names: async (vault) => (await accounts.people(vault)).names,
    stream: (vault, participant, signal, opened, event) =>
      new Promise<void>((resolve, reject) => {
        // What arrives before the shell says the stream is open waits for that, as on the web,
        // where nothing is read before the answer; then only this stream's (its number) counts.
        let waiting: LiveMessage[] | null = [];
        let mine: number | null = null;
        let ended = false;
        const end = (failure?: Error) => {
          if (ended) return;
          ended = true;
          if (hearers.get(participant) === hear) hearers.delete(participant);
          if (failure === undefined) resolve();
          else reject(failure);
        };
        const deliver = (message: LiveMessage) => {
          if (message.stream !== mine) return;
          if (message.event === "closed") {
            end();
            void refresh();
          } else event(message.event, message.data);
        };
        const hear = (message: LiveMessage) => {
          if (ended) return;
          if (waiting === null) deliver(message);
          else waiting.push(message);
        };
        const close = (stream: number) => {
          invoke(LIVE_COMMANDS.close, { participant, stream }).catch((raw: unknown) => {
            reported(raw, LIVE_COMMANDS.close);
          });
        };
        signal.addEventListener(
          "abort",
          () => {
            if (mine !== null) close(mine);
            end();
          },
          { once: true },
        );
        hearers.set(participant, hear);
        listening
          .then(async () => decodeStreamNumber(await invoke<unknown>(LIVE_COMMANDS.open, { vault, participant })))
          .then(
            (stream) => {
              // Closed while the shell opened it: it is closed again, now that it is open.
              if (signal.aborted) {
                close(stream);
                return;
              }
              mine = stream;
              opened();
              const before = waiting ?? [];
              waiting = null;
              for (const message of before) if (!ended) deliver(message);
            },
            (raw: unknown) => {
              reported(raw, LIVE_COMMANDS.open);
              end(toAccountsFailure(raw));
              void refresh();
            },
          );
      }),
    presence: (_vault, participant, note: NotePath | null) => flag(LIVE_COMMANDS.presence, { participant, note }),
    relay: (_vault, participant, note, data) => flag(LIVE_COMMANDS.relay, { participant, note, data }),
  };
}

/** Live co-editing in the desktop app, over the shell's link. */
export function createTauriLive(accounts: Pick<AccountsApi, "people">, report: PlatformApi["reportError"]): LiveHub {
  return new LiveHub(tauriLiveLink(accounts, report));
}
