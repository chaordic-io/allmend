// SPDX-License-Identifier: AGPL-3.0-or-later
// The command palette's commands and its filter (06-ux: Cmd/Ctrl-K for every action).

export interface Command {
  readonly id: string;
  readonly group: "navigate" | "actions";
  readonly label: string;
  readonly run: () => void;
  /** The command's own shortcut, shown beside it (`Ctrl+1`). */
  readonly shortcut?: string;
  /**
   * Why it can't run now ("Select a list first"), shown beside it: it is listed, marked
   * unavailable, and choosing it does nothing (R-3.6.136).
   */
  readonly disabled?: string;
}

/**
 * Whether `label` contains every word of `query`, ignoring case and accents. An empty query
 * matches everything.
 */
export function matchesWords(label: string, query: string, locale: string): boolean {
  const folded = foldText(label, locale);
  return foldText(query, locale)
    .split(/\s+/)
    .filter((word) => word !== "")
    .every((word) => folded.includes(word));
}

/** `text` with case and accents folded, as every name match in the UI compares it. */
export function foldText(text: string, locale: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase(locale);
}

/** Commands whose label contains every word of the query ([`matchesWords`]), in their order. */
export function filterCommands(commands: readonly Command[], query: string, locale: string): readonly Command[] {
  return commands.filter((command) => matchesWords(command.label, query, locale));
}

/**
 * The option an arrow key selects in a list of `count` (the palette's, quick open's): Down the
 * next, Up the one before, round the ends; null for any other key.
 */
export function arrowStep(key: string, selected: number, count: number): number | null {
  if (key !== "ArrowDown" && key !== "ArrowUp") return null;
  const step = key === "ArrowDown" ? 1 : -1;
  return (selected + step + count) % Math.max(count, 1);
}
