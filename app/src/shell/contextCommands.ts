// SPDX-License-Identifier: AGPL-3.0-or-later
// Commands that exist only where something is selected or focused (06-ux: Cmd/Ctrl-K for every
// action; R-3.6.3): the table's actions while the cursor is in a table (R-3.6.65), and later
// features' commands for what is selected (the "Lists → tasks" proposal's "Make into tasks"). Each
// owner (an editor's feature) publishes its commands while they apply and withdraws them after;
// the one field (R-3.6.54) lists them with the app's own, in its Actions group. An owner that
// publishes again moves to the end; a command id published by two owners (two panes) is the later
// one's.
import { useSyncExternalStore } from "react";
import type { Command } from "./commands";

const owners = new Map<string, readonly Command[]>();
const listeners = new Set<() => void>();
let snapshot: readonly Command[] = [];

function changed() {
  const byId = new Map<string, Command>();
  for (const commands of owners.values()) for (const command of commands) byId.set(command.id, command);
  snapshot = [...byId.values()];
  for (const listener of listeners) listener();
}

/** Publishes `owner`'s commands (an empty list or null withdraws them). */
export function publishContextCommands(owner: string, commands: readonly Command[] | null): void {
  const had = owners.has(owner);
  owners.delete(owner);
  if (commands !== null && commands.length > 0) owners.set(owner, commands);
  else if (!had) return;
  changed();
}

/** The commands every owner publishes now. */
export function contextCommands(): readonly Command[] {
  return snapshot;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The published commands, following every change. */
export function useContextCommands(): readonly Command[] {
  return useSyncExternalStore(subscribe, contextCommands, contextCommands);
}
