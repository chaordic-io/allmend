// SPDX-License-Identifier: AGPL-3.0-or-later
// The agents of the scope, loaded once per change for the whole app (R-3.6.82 to R-3.6.84): the
// sidebar's badge, the Agents page, the Changes feed's names and colours and a note's "edited by"
// all read this one list, so a change in the vault costs one `listAgents`, not one per reader.
import { createContext, use, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { AgentSummary, VaultScope, VaultSummary } from "../../core/types";
import { useAppState } from "../AppState";
import { useLoad, type Load } from "../useLoad";

export interface AgentsState {
  readonly agents: Load<readonly AgentSummary[]>;
  /** Reads the agents again now (the Agents page's timer, R-3.6.82). */
  readonly reload: () => void;
}

const Context = createContext<AgentsState | null>(null);

/** Loads the agents of `scope` on every `revision` and on `reload`; none while no vault is open. */
export function useAgentsSource(vault: VaultSummary | null, scope: VaultScope, revision: number | string): AgentsState {
  const core = useCore();
  const [tick, setTick] = useState(0);
  const reload = useCallback(() => {
    setTick((n) => n + 1);
  }, []);
  const agents = useLoad(() => (vault === null ? Promise.resolve([]) : core.listAgents(scope)), [core, vault, scope, revision, tick]);
  return useMemo(() => ({ agents, reload }), [agents, reload]);
}

export function AgentsProvider({ value, children }: { readonly value: AgentsState; readonly children: ReactNode }) {
  return <Context value={value}>{children}</Context>;
}

/** An [`AgentsProvider`] loading for the app state around it (for views shown on their own). */
export function SharedAgents({ children }: { readonly children: ReactNode }) {
  const { vault, scope, revision } = useAppState();
  return <AgentsProvider value={useAgentsSource(vault, scope, revision)}>{children}</AgentsProvider>;
}

/** The shared agents; with `every`, read again on that timer while the caller is shown. */
export function useAgents(every?: number): Load<readonly AgentSummary[]> {
  const state = use(Context);
  if (state === null) throw new Error("useAgents outside AgentsProvider");
  const { agents, reload } = state;
  useEffect(() => {
    if (every === undefined) return;
    const timer = setInterval(reload, every);
    return () => {
      clearInterval(timer);
    };
  }, [every, reload]);
  return agents;
}
