// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, useCallback, type ReactNode } from "react";
import type { CoreError } from "../core/errors";
import type { RecentVault, VaultScope, VaultSummary, WeekdayName } from "../core/types";

/** What every view shares: the mounted vaults and a revision that changes with the vault. */
export interface AppState {
  /** Null until the core has answered. */
  readonly vaults: readonly VaultSummary[] | null;
  /** The vault new things are written to: the first mounted one. */
  readonly vault: VaultSummary | null;
  readonly scope: VaultScope;
  /** Changes whenever the core reports a change, or this app made one. */
  readonly revision: number;
  readonly bump: () => void;
  readonly vaultError: CoreError | null;
  readonly openFolder: () => Promise<void>;
  /** Opens (or starts) the vault kept in the browser's own storage. */
  readonly openBrowserVault: () => Promise<void>;
  readonly closeVault: (vault: VaultSummary) => Promise<void>;
  /** Remembered folders that couldn't be reached at start: not open, still remembered (R-3.6.33). */
  readonly unavailable: readonly string[];
  /** Tries an unavailable folder again; it opens once it can be reached. */
  readonly retryVault: (folder: string) => Promise<void>;
  /** Closes an unavailable folder: it is no longer remembered. */
  readonly forgetVault: (folder: string) => Promise<void>;
  /** The vaults closed on this device, newest first (R-3.6.149); none on the web. */
  readonly recent: readonly RecentVault[];
  /** Opens a recent vault; one that can't be reached is said so and never made a vault. */
  readonly openRecent: (folder: string) => Promise<void>;
  /** Empties "Open recent". */
  readonly clearRecent: () => Promise<void>;
  /** Reads the recent vaults again, with whether each can be reached now (the menu opening). */
  readonly refreshRecent: () => void;
  /**
   * A picked plain folder waiting for the user to say it becomes a vault (R-3.6.149), with what
   * the question names it; null when nothing is asked.
   */
  readonly makeVault: MakeVault | null;
}

/** The question before a plain folder becomes a vault: its name, and the two answers. */
export interface MakeVault {
  readonly name: string;
  readonly confirm: () => void;
  readonly cancel: () => void;
}

const Context = createContext<AppState | null>(null);

export function AppStateProvider({ value, children }: { readonly value: AppState; readonly children: ReactNode }) {
  return <Context value={value}>{children}</Context>;
}

export function useAppState(): AppState {
  const state = use(Context);
  if (state === null) throw new Error("useAppState outside AppStateProvider");
  return state;
}

/**
 * What a route to something in vault `id` carries: the vault, while several vaults are open, so
 * a note of the second vault never opens in the first (one open vault is never ambiguous, and its
 * routes stay as they were).
 */
export function useInVault(): (id: string) => { readonly vault?: string } {
  const { vaults } = useAppState();
  const several = (vaults?.length ?? 0) > 1;
  // The same function while that holds, so the openers built on it keep theirs.
  return useCallback((id: string) => (several ? { vault: id } : {}), [several]);
}

/**
 * The first day of the week in vault `id`'s date pickers (or the vault new things go to): its
 * `week_start` (R-3.3.4); Monday (the config's default) while no vault is open.
 */
export function useWeekStart(id?: string): WeekdayName {
  const { vault, vaults } = useAppState();
  const found = id === undefined ? vault : (vaults?.find((v) => v.id === id) ?? vault);
  return found?.week_start ?? "monday";
}
