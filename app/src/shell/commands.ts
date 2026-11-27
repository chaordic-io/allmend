// The command palette's commands and its filter (06-ux: Cmd/Ctrl-K for every action).

export interface Command {
  readonly id: string;
  readonly group: "navigate" | "actions";
  readonly label: string;
  readonly run: () => void;
  /** The command's own shortcut, shown beside it (`Ctrl+1`). */
  readonly shortcut?: string;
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
