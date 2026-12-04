// SPDX-License-Identifier: AGPL-3.0-or-later
// The scope's conflicts, loaded once per change for the whole app: the conflict callouts
// (R-3.6.22) and what sync tools and git left (R-3.6.142). The sidebar's count, the Conflicts page
// and an open note's cards all read these lists, so a change in the vault costs one
// `listConflicts` and one `syncConflicts`, not one per reader.
import { createContext, use, useMemo, type ReactNode } from "react";
import { useCore } from "../core/CoreProvider";
import type { Conflict, SyncConflict, VaultScope, VaultSummary } from "../core/types";
import { useLoad, type Load } from "./useLoad";

export interface ConflictsState {
  readonly callouts: Load<readonly Conflict[]>;
  readonly synced: Load<readonly SyncConflict[]>;
}

const Context = createContext<ConflictsState | null>(null);

/** Loads the conflicts of `scope` on every `revision`; none while no vault is open. */
export function useConflictsSource(vault: VaultSummary | null, scope: VaultScope, revision: number | string): ConflictsState {
  const core = useCore();
  const callouts = useLoad(() => (vault === null ? Promise.resolve([]) : core.listConflicts(scope)), [core, vault, scope, revision]);
  const synced = useLoad(() => (vault === null ? Promise.resolve([]) : core.syncConflicts(scope)), [core, vault, scope, revision]);
  return useMemo(() => ({ callouts, synced }), [callouts, synced]);
}

export function ConflictsProvider({ value, children }: { readonly value: ConflictsState; readonly children: ReactNode }) {
  return <Context value={value}>{children}</Context>;
}

/** The shared conflicts. */
export function useConflicts(): ConflictsState {
  const state = use(Context);
  if (state === null) throw new Error("useConflicts outside ConflictsProvider");
  return state;
}
