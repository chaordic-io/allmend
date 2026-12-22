// SPDX-License-Identifier: AGPL-3.0-or-later
// Which vault's sync the one indicator shows (R-3.4.35): the shell's ranking, shared by the UI
// (shell/syncStates.ts) and the web core's summary (core/webSync.ts).
import type { SyncStatus } from "./types";

/** How urgent a state is for the one indicator, as the shell's `SyncView::urgency` ranks it (R-3.4.35). */
export function urgency(status: SyncStatus): number {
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
