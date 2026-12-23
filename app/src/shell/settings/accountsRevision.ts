// SPDX-License-Identifier: AGPL-3.0-or-later
// The accounts' revision, shared by every part of Settings that lists something per server
// (R-3.6.169, R-3.4.36): Accounts bumps it after a sign-in, a sign-out or a device revoked, and
// Settings → Agents' server tokens read their servers again, so both always show the same servers.
import { useSyncExternalStore } from "react";

let revision = 0;
const listeners = new Set<() => void>();

/** Says that the accounts changed: every part that lists them reads them again. */
export function accountsChanged(): void {
  revision += 1;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

const current = () => revision;

/** The accounts' revision: changes after every sign-in, sign-out and device revoked. */
export function useAccountsRevision(): number {
  return useSyncExternalStore(subscribe, current);
}
