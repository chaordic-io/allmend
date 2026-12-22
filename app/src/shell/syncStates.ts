// SPDX-License-Identifier: AGPL-3.0-or-later
// The sync state of every open vault as the UI knows it (R-3.4.35, R-3.6.9): the core's summary,
// with each vault's `syncStatus` events over it. The sidebar's indicator shows the most urgent of
// them, its popover and Settings → Vaults each vault's own.
import { useEffect, useState } from "react";
import { useCore } from "../core/CoreProvider";
import type { SyncStatus, SyncSummary, VaultId } from "../core/types";
import { urgency } from "../core/syncUrgency";
import type { MessageKey } from "../i18n/messages";

/** The words for a state (R-3.6.9): signed out and access lost are states of their own, not "offline". */
export function syncLabelKey(status: SyncStatus): MessageKey {
  switch (status.state) {
    case "local":
      return "sync.local";
    case "synced":
      return "sync.synced";
    case "syncing":
      return "sync.syncing";
    case "offline":
      return status.reason === "signedOut" ? "sync.signedOut" : status.reason === "accessLost" ? "sync.accessLost" : "sync.offline";
    case "error":
      return "sync.error";
  }
}

/** The class a state is drawn with: signed out and access lost as offline, a normal state; only error as a problem. */
export function syncClass(status: SyncStatus): string {
  return `sync--${status.state}`;
}

/** What the UI knows: each vault's own state where the shell names vaults, else the one state. */
export type Known = { readonly kind: "one"; readonly status: SyncStatus } | { readonly kind: "vaults"; readonly vaults: ReadonlyMap<VaultId, SyncStatus>; readonly fallback: SyncStatus };

/** `summary` as known, with the vaults' events that came while it was on its way (newer than it) over it. */
function fromSummary(summary: SyncSummary, now: Known | null): Known {
  if (now?.kind === "one") return now;
  if (summary.vaults === undefined) return now ?? { kind: "one", status: summary };
  const vaults = new Map<VaultId, SyncStatus>(summary.vaults.map((v) => [v.vault, v]));
  for (const [vault, status] of now?.vaults ?? []) vaults.set(vault, status);
  return { kind: "vaults", vaults, fallback: summary };
}

/** The state to show: the most urgent across the vaults (the first of equals), or the one state. */
export function shownStatus(known: Known): SyncStatus {
  if (known.kind === "one") return known.status;
  let shown: SyncStatus | null = null;
  for (const status of known.vaults.values()) if (shown === null || urgency(status) > urgency(shown)) shown = status;
  return shown ?? known.fallback;
}

/** `known` after one vault's event (the desktop shell names it), or replaced by an event naming none (the web client). */
function withEvent(known: Known | null, vault: VaultId | undefined, status: SyncStatus): Known {
  if (vault === undefined) return { kind: "one", status };
  const vaults = new Map(known?.kind === "vaults" ? known.vaults : []);
  vaults.set(vault, status);
  return { kind: "vaults", vaults, fallback: status };
}

/**
 * `known` without the vaults that are no longer open: a closed vault's link has stopped, so its
 * last state (an error, offline with changes waiting) no longer counts towards the one indicator,
 * as the shell's summary ranks only the open vaults (R-3.4.35). `open` is `null` while the list
 * loads, and nothing is dropped then.
 */
function withOpen(known: Known | null, open: readonly VaultId[] | null): Known | null {
  if (known?.kind !== "vaults" || open === null) return known;
  const vaults = new Map([...known.vaults].filter(([vault]) => open.includes(vault)));
  if (vaults.size === known.vaults.size) return known;
  return { kind: "vaults", vaults, fallback: vaults.size === 0 ? { state: "local" } : known.fallback };
}

/**
 * The open vaults' sync as known (null until the core answered): one vault's event updates only
 * that vault's state, and a vault that is closed (not in `open`) no longer counts.
 */
export function useSyncStates(open: readonly VaultId[] | null): Known | null {
  const core = useCore();
  const [known, setKnown] = useState<Known | null>(null);

  useEffect(() => {
    let current = true;
    core.syncStatus().then(
      (next) => {
        if (current) setKnown((now) => fromSummary(next, now));
      },
      () => {
        if (current) setKnown((now) => now ?? { kind: "one", status: { state: "error" } });
      },
    );
    const stop = core.subscribe((event) => {
      if (event.kind === "syncStatus") {
        const { vault, status } = event;
        setKnown((now) => withEvent(now, vault, status));
      }
    });
    return () => {
      current = false;
      stop();
    };
  }, [core]);

  // A vault opened since the summary (Open from server, Open folder) has no state until its
  // first event, which a vault on this device only never sends: the summary is asked again,
  // once for each set of vaults it is missing.
  const missing = known?.kind === "vaults" && open !== null ? open.filter((vault) => !known.vaults.has(vault)).join("\n") : "";
  useEffect(() => {
    if (missing === "") return undefined;
    let current = true;
    core.syncStatus().then(
      (next) => {
        if (current) setKnown((now) => fromSummary(next, now));
      },
      () => undefined, // The vaults stay unknown; the first summary's failure was shown already.
    );
    return () => {
      current = false;
    };
  }, [core, missing]);

  // A vault closed (or forgotten) since: its last state is dropped, so a vault reopened later
  // starts from its own new events and the summary, not from the state it was closed in. Adjusted
  // while rendering, as React advises for state that follows a prop.
  const openKey = open === null ? null : open.join("\n");
  const [prunedFor, setPrunedFor] = useState(openKey);
  if (prunedFor !== openKey) {
    setPrunedFor(openKey);
    setKnown(withOpen(known, open));
  }
  return withOpen(known, open);
}

/**
 * One vault's state as known: its own, else the one state the web client tells. Null while it is
 * not known (before the core answered, or for a vault its summary didn't list yet): never `local`
 * by default, which would offer Upload and Link for a vault that already syncs (R-3.6.170).
 */
export function stateOf(known: Known | null, vault: VaultId): SyncStatus | null {
  if (known === null) return null;
  if (known.kind === "one") return known.status;
  return known.vaults.get(vault) ?? null;
}
