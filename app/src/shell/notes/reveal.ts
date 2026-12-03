// SPDX-License-Identifier: AGPL-3.0-or-later
// "Show in notes tree" (R-3.6.148): a recent note's menu asks the notes tree of its vault to show
// it: the folders it is in open, and its row gets the focus. The vault menu asks for a vault's
// tree itself (the path "", R-3.6.149): its first row gets the focus. The sidebar's trees listen;
// a tree that mounts just after the request (the sidebar switching to its Notes tab) still gets
// it, for a moment; a request no tree takes does nothing.
export interface RevealRequest {
  readonly vault: string;
  readonly path: string;
}

/** How long a request waits for a tree to mount and take it. */
const WAITS_MS = 2000;

const listeners = new Set<(request: RevealRequest) => boolean>();
let pending: { readonly request: RevealRequest; readonly at: number } | null = null;

/** Asks the notes tree of `vault` to show the note at `path` (or, for "", the tree itself). */
export function revealInTree(vault: string, path: string): void {
  const request = { vault, path };
  pending = { request, at: Date.now() };
  for (const listener of listeners) if (listener(request)) pending = null;
}

/**
 * Calls `listener` with every request, and at once with one made a moment ago that no tree took;
 * it answers whether it took the request. Returns the cleanup.
 */
export function onRevealInTree(listener: (request: RevealRequest) => boolean): () => void {
  listeners.add(listener);
  if (pending !== null && Date.now() - pending.at < WAITS_MS && listener(pending.request)) pending = null;
  return () => {
    listeners.delete(listener);
  };
}
