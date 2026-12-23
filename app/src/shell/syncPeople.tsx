// SPDX-License-Identifier: AGPL-3.0-or-later
// Who is who in the open vaults on sync servers (docs/proposals/app-sync.md §3.6, §3.7, §Q7;
// R-3.6.23, R-3.6.68, R-3.6.70): the account's member handle in each, which is the app's person
// ("Me", and whom "Take this" assigns), and the names the server gives the actors of the Changes
// feed (a person's `user:<id>` their handle, this account's `device:<id>` the device's name).
// Asked of the platform once per open vault, again whenever a vault's sync becomes synced, and
// again after changes came into the vault (a member who joined later is named; at most once per
// ASK_GAP_MS a vault); a platform without accounts knows nobody.
import {
  createContext,
  use,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { useCore } from "../core/CoreProvider";
import type { VaultId } from "../core/types";
import { NO_SYNC_PEOPLE, type SyncPeople } from "../platform/accounts";
import { usePlatform } from "../platform/PlatformProvider";

export interface SyncNames {
  /**
   * The name the vault's server gives `actor`, if it gives one. Without a vault, the first vault
   * that names it (a server's ids are its own, so no two vaults name one id differently).
   */
  nameOf(vault: VaultId | undefined, actor: string): string | undefined;
  /** The app's person in `vault`: the account's member handle there; null on this device only, or while not known. */
  meOf(vault: VaultId): string | null;
  /** The account's own actor in `vault`: the `user:<id>` its server names with the account's handle; null when not known. */
  selfOf(vault: VaultId): string | null;
  /** Whether the shell has answered for `vault` yet (or failed to): until then `meOf` is null for want of an answer. */
  known(vault: VaultId): boolean;
}

const NOBODY: SyncNames = {
  nameOf: () => undefined,
  meOf: () => null,
  selfOf: () => null,
  known: () => true,
};

const Context = createContext<SyncNames>(NOBODY);

/** The names `people` (by vault) give; the vaults in `waiting` have no answer yet. */
export function namesFrom(
  people: ReadonlyMap<VaultId, SyncPeople>,
  waiting: ReadonlySet<VaultId> = new Set(),
): SyncNames {
  return {
    nameOf: (vault, actor) => {
      if (vault !== undefined) return people.get(vault)?.names[actor];
      for (const known of people.values()) {
        const name = known.names[actor];
        if (name !== undefined) return name;
      }
      return undefined;
    },
    meOf: (vault) => people.get(vault)?.me ?? null,
    selfOf: (vault) => {
      const known = people.get(vault);
      const me = known?.me ?? null;
      if (known === undefined || me === null) return null;
      return Object.keys(known.names).find((actor) => actor.startsWith("user:") && known.names[actor] === me) ?? null;
    },
    known: (vault) => !waiting.has(vault),
  };
}

/**
 * "Me" over the vaults of a list (R-3.6.68): the one handle the app's person has in all of them
 * that know it, so `assign:me` is that handle; null when none knows one, or two know different
 * ones (the list then offers no "Me").
 */
export function meOver(
  names: SyncNames,
  vaults: readonly VaultId[],
): string | null {
  const handles = new Set(
    vaults
      .map((vault) => names.meOf(vault))
      .filter((me): me is string => me !== null),
  );
  return handles.size === 1 ? ([...handles][0] ?? null) : null;
}

/**
 * Whether "Me" over `vaults` may still become a handle: none is known yet and the shell has not
 * answered for one of them. A list on "Me" waits for it rather than asking the core for
 * `assign:me`, which knows no handle of the app's and would match nobody (R-3.6.68).
 */
export function meAwaited(
  names: SyncNames,
  vaults: readonly VaultId[],
): boolean {
  return (
    meOver(names, vaults) === null &&
    vaults.some((vault) => !names.known(vault))
  );
}

/**
 * A vault's names are asked for again after changes came into it at most this often: the asks of
 * a busy vault stay one per gap, and a member who joined later is named within it (decision
 * 2026-12-22-the-app-asks-who-is-who-again-after-changes-came-in-at-most-).
 */
export const ASK_GAP_MS = 10_000;

/**
 * Asks the shell who is who in each of `vaults`; again when one's sync becomes synced after it
 * was not (offline, signed out, an error), not after each round, which goes syncing, synced; and
 * again after changes came into a vault from outside the app (a pull, another program, another
 * tab), whose actors may be members the names don't know yet: at once when the vault was last
 * asked `ASK_GAP_MS` ago or longer, else once at the gap's end, however many changes came.
 */
export function SyncPeopleProvider({
  vaults,
  children,
}: {
  readonly vaults: readonly VaultId[];
  readonly children: ReactNode;
}) {
  const api = usePlatform().accounts;
  const core = useCore();
  const [people, setPeople] = useState<ReadonlyMap<VaultId, SyncPeople>>(
    () => new Map(),
  );
  // By value: the list is a new array on every render.
  const vaultsKey = vaults.join("\n");
  useEffect(() => {
    if (api === undefined) return undefined;
    const open = (vaultsKey === "" ? [] : vaultsKey.split("\n")) as VaultId[];
    let live = true;
    const load = (vault: VaultId) => {
      api.people(vault).then(
        (known) => {
          if (live) setPeople((now) => new Map(now).set(vault, known));
        },
        // A vault closed meanwhile, or its remote unreadable: its actors keep the names the
        // core gives them (an internal error was reported by the platform already), and it is
        // answered for, with nobody, if it never was.
        () => {
          if (live)
            setPeople((now) =>
              now.has(vault) ? now : new Map(now).set(vault, NO_SYNC_PEOPLE),
            );
        },
      );
    };
    // When each vault was last asked, and its ask waiting for the gap's end.
    const asked = new Map<VaultId, number>();
    const waiting = new Map<VaultId, ReturnType<typeof setTimeout>>();
    const ask = (vault: VaultId) => {
      // An ask covers the changes a waiting one was for: one ask per gap (review finding app-ui#1).
      clearTimeout(waiting.get(vault));
      waiting.delete(vault);
      asked.set(vault, Date.now());
      load(vault);
    };
    const askSoon = (vault: VaultId) => {
      if (waiting.has(vault)) return;
      const wait = (asked.get(vault) ?? -Infinity) + ASK_GAP_MS - Date.now();
      if (wait <= 0) {
        ask(vault);
        return;
      }
      waiting.set(
        vault,
        setTimeout(() => {
          waiting.delete(vault);
          if (live) ask(vault);
        }, wait),
      );
    };
    for (const vault of open) ask(vault);
    const last = new Map<VaultId, string>();
    const stop = core.subscribe((event) => {
      if (
        event.kind === "vaultChanged" &&
        open.includes(event.vault) &&
        event.paths.length > 0
      ) {
        askSoon(event.vault);
        return;
      }
      if (
        event.kind !== "syncStatus" ||
        event.vault === undefined ||
        !open.includes(event.vault)
      )
        return;
      const state = event.status.state;
      // A round of its own goes syncing then synced: only the settled states count.
      if (state === "syncing") return;
      const was = last.get(event.vault);
      last.set(event.vault, state);
      // Synced again after it was not (a sign-in, back online): the server may name more.
      if (state === "synced" && was !== "synced") ask(event.vault);
    });
    return () => {
      live = false;
      for (const timer of waiting.values()) clearTimeout(timer);
      stop();
    };
  }, [api, core, vaultsKey]);
  const value = useMemo(() => {
    const open = (vaultsKey === "" ? [] : vaultsKey.split("\n")) as VaultId[];
    const waiting = new Set(
      api === undefined ? [] : open.filter((vault) => !people.has(vault)),
    );
    return namesFrom(people, waiting);
  }, [api, people, vaultsKey]);
  return <Context value={value}>{children}</Context>;
}

/** Who is who in the open vaults on servers; nobody outside the provider. */
export function useSyncNames(): SyncNames {
  return use(Context);
}
