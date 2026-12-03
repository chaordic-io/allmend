// SPDX-License-Identifier: AGPL-3.0-or-later
// The last sandbox check of each agent on this device (SPEC R-3.3.93, R-3.6.82): kept with the other
// device settings, never in a vault, so an agent's card can say whether its sandbox was checked.
import type { SandboxCheckResult } from "../../platform/agents";
import { readDeviceSetting, writeDeviceSetting } from "../../platform/deviceSettings";
import { agentKey } from "./agents";

export const SANDBOX_CHECKS_KEY = "sandbox-checks";
/** The most checks remembered; the oldest go first. */
const MAX_CHECKS = 50;

export interface RememberedCheck {
  /** When it ran, ISO 8601. */
  readonly at: string;
  readonly allPass: boolean;
  /** False when the vault's write lock didn't reach across the mount (Q-7.1: warned, not blocked). */
  readonly locksShared: boolean;
}

/** The cards are grouped by `agentKey`, so a check is kept under the same fold (E1). */
const keyOf = (vault: string, agent: string) => `${vault}\n${agentKey(agent)}`;

function load(): Record<string, RememberedCheck> {
  try {
    const parsed: unknown = JSON.parse(readDeviceSetting(SANDBOX_CHECKS_KEY) ?? "{}");
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    const out: Record<string, RememberedCheck> = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (typeof value !== "object" || value === null) continue;
      const v = value as Record<string, unknown>;
      if (typeof v["at"] === "string" && typeof v["allPass"] === "boolean" && typeof v["locksShared"] === "boolean") {
        out[key] = { at: v["at"], allPass: v["allPass"], locksShared: v["locksShared"] };
      }
    }
    return out;
  } catch {
    return {};
  }
}

/** Remembers a finished check of `agent`'s sandbox on `vault`. */
export function rememberCheck(vault: string, agent: string, result: SandboxCheckResult, at: Date): void {
  const all = load();
  all[keyOf(vault, agent)] = {
    at: at.toISOString(),
    allPass: [result.sameVault, result.writesReachApp, result.locksShared, result.ownedByYou].every((line) => line === "pass"),
    locksShared: result.locksShared !== "fail",
  };
  const kept = Object.entries(all)
    .sort(([, a], [, b]) => b.at.localeCompare(a.at))
    .slice(0, MAX_CHECKS);
  writeDeviceSetting(SANDBOX_CHECKS_KEY, JSON.stringify(Object.fromEntries(kept)));
}

/** The newest check of `agent`'s sandbox in any of `vaults`, or null. */
export function lastCheck(vaults: readonly string[], agent: string): RememberedCheck | null {
  const all = load();
  return (
    vaults
      .map((vault) => all[keyOf(vault, agent)])
      .filter((check): check is RememberedCheck => check !== undefined)
      .sort((a, b) => b.at.localeCompare(a.at))[0] ?? null
  );
}
