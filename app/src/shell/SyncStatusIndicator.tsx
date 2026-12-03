// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useState } from "react";
import { useCore } from "../core/CoreProvider";
import type { SyncStatus } from "../core/types";
import { useT } from "../i18n/useT";
import type { MessageKey } from "../i18n/messages";

const LABELS: Readonly<Record<SyncStatus["state"], MessageKey>> = {
  local: "sync.local",
  synced: "sync.synced",
  syncing: "sync.syncing",
  offline: "sync.offline",
  error: "sync.error",
};

/**
 * 06-ux "Sync status": synced, syncing, offline (n pending changes) or error; `local` for a vault
 * without a server. Offline is a normal state, styled like the others; only error stands out.
 */
export function SyncStatusIndicator() {
  const core = useCore();
  const t = useT();
  const [status, setStatus] = useState<SyncStatus | null>(null);

  useEffect(() => {
    let current = true;
    core.syncStatus().then(
      (next) => {
        if (current) setStatus(next);
      },
      () => {
        if (current) setStatus({ state: "error" });
      },
    );
    const stop = core.subscribe((event) => {
      if (event.kind === "syncStatus") setStatus(event.status);
    });
    return () => {
      current = false;
      stop();
    };
  }, [core]);

  if (status === null) return null;
  const label = t(LABELS[status.state], status.state === "offline" ? { pending: status.pending } : undefined);
  return (
    <p className={`sync sync--${status.state}`} role="status" aria-label={t("sync.label")}>
      <span className="sync__dot" aria-hidden="true" />
      {label}
    </p>
  );
}
