// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useState } from "react";
import { useCore } from "../core/CoreProvider";
import type { SyncStatus, SyncSummary, VaultId } from "../core/types";
import { useT } from "../i18n/useT";
import type { MessageKey } from "../i18n/messages";

const LABELS: Readonly<Record<SyncStatus["state"], MessageKey>> = {
  local: "sync.local",
  synced: "sync.synced",
  syncing: "sync.syncing",
  offline: "sync.offline",
  error: "sync.error",
};

/** How urgent a state is for the one indicator, as the shell's `SyncView::urgency` ranks it (R-3.4.35). */
function urgency(status: SyncStatus): number {
  switch (status.state) {
    case "error":
      return 6;
    case "offline":
      return status.reason === "accessLost" ? 5 : status.reason === "signedOut" ? 4 : 3;
    case "syncing":
      return 2;
    case "synced":
      return 1;
    case "local":
      return 0;
  }
}

/** What the indicator knows: each vault's own state where the shell names vaults, else the one state. */
type Known = { readonly kind: "one"; readonly status: SyncStatus } | { readonly kind: "vaults"; readonly vaults: ReadonlyMap<VaultId, SyncStatus>; readonly fallback: SyncStatus };

/** `summary` as known, with the vaults' events that came while it was on its way (newer than it) over it. */
function fromSummary(summary: SyncSummary, now: Known | null): Known {
  if (now?.kind === "one") return now;
  if (summary.vaults === undefined) return now ?? { kind: "one", status: summary };
  const vaults = new Map<VaultId, SyncStatus>(summary.vaults.map((v) => [v.vault, v]));
  for (const [vault, status] of now?.vaults ?? []) vaults.set(vault, status);
  return { kind: "vaults", vaults, fallback: summary };
}

/** The state to show: the most urgent across the vaults (the first of equals), or the one state. */
function shownStatus(known: Known): SyncStatus {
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
 * 06-ux "Sync status": synced, syncing, offline (n pending changes) or error; `local` for a vault
 * without a server. Offline is a normal state, styled like the others; only error stands out. With
 * several vaults on servers, the most urgent state across them (R-3.4.35): one vault's event updates
 * only that vault's state, and a vault that is closed no longer counts.
 */
export function SyncStatusIndicator({ open = null }: { readonly open?: readonly VaultId[] | null }) {
  const core = useCore();
  const t = useT();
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

  // A vault closed (or forgotten) since: its last state is dropped, so a vault reopened later
  // starts from its own new events and the summary, not from the state it was closed in. Adjusted
  // while rendering, as React advises for state that follows a prop.
  const openKey = open === null ? null : open.join("\n");
  const [prunedFor, setPrunedFor] = useState(openKey);
  if (prunedFor !== openKey) {
    setPrunedFor(openKey);
    setKnown(withOpen(known, open));
  }

  const shown = withOpen(known, open);
  if (shown === null) return null;
  const status = shownStatus(shown);
  const label = t(LABELS[status.state], status.state === "offline" ? { pending: status.pending } : undefined);
  return (
    <p className={`sync sync--${status.state}`} role="status" aria-label={t("sync.label")}>
      <span className="sync__dot" aria-hidden="true" />
      {label}
    </p>
  );
}
