// SPDX-License-Identifier: AGPL-3.0-or-later
// The keyboard shortcut layer: one map from actions to key chords, matched per platform
// (06-ux: `Cmd` on macOS, `Ctrl` elsewhere). Task-list keys (j/k/x…) join with the task views.

export type Platform = "mac" | "other";

export interface Chord {
  /** The key, lower case, as in KeyboardEvent.key for a Latin layout. */
  readonly key: string;
  /** Cmd on macOS, Ctrl elsewhere. */
  readonly mod: boolean;
  /** Shift held too; absent is false. */
  readonly shift?: boolean;
  /** Control on every platform, macOS included (Ctrl+Tab), where `mod` is false; absent is false. */
  readonly ctrl?: boolean;
}

export const SHORTCUTS = {
  commandPalette: { key: "k", mod: true },
  quickCapture: { key: "q", mod: false },
  /** The sidebar's tabs (R-3.6.1). */
  tasksTab: { key: "1", mod: true },
  notesTab: { key: "2", mod: true },
  /** Prints the note or task list shown (R-3.6.52). */
  print: { key: "p", mod: true },
  /** In a focused task list, opens the first link in the selected task's title (R-3.6.14); the list handles it. */
  openTitleLink: { key: "enter", mod: true },
  /** Quick open: notes by title and path (R-3.6.54). */
  quickOpen: { key: "o", mod: true },
  /** The search page (R-3.6.55). `Mod+F` is the note editor's own find (R-3.6.56), not here. */
  search: { key: "f", mod: true, shift: true },
  /** Today's note (R-3.6.103): taken from the browser's "Bookmark all tabs" on the web. */
  dailyNote: { key: "d", mod: true, shift: true },
  /** Tabs and split view (R-3.6.107): closes the active tab; desktop only (the browser keeps it on the web). */
  closeTab: { key: "w", mod: true },
  /** The next and previous tab of the active pane; desktop only (the browser keeps them on the web). */
  nextTab: { key: "tab", mod: false, ctrl: true },
  previousTab: { key: "tab", mod: false, ctrl: true, shift: true },
  /** Splits the main area in two panes, or joins them. */
  split: { key: "\\", mod: true },
  /** The vault menu (R-3.6.149): open recent, open folder, close. */
  vaultMenu: { key: "o", mod: true, shift: true },
} as const satisfies Record<string, Chord>;

export type ShortcutAction = keyof typeof SHORTCUTS;

/** The parts of a KeyboardEvent the matcher reads. */
export interface KeyInput {
  readonly key: string;
  readonly code: string;
  readonly metaKey: boolean;
  readonly ctrlKey: boolean;
  readonly altKey: boolean;
  readonly shiftKey: boolean;
  /** Typing in a field: single-key shortcuts must not fire. */
  readonly inEditable: boolean;
}

/**
 * Reads the platform from the browser; Apple platforms use Cmd. The platform field wins over the
 * user agent: WebKit browsers on Linux (GNOME Web, WebKitGTK) send a macOS Safari user agent.
 */
export function detectPlatform(nav: {
  readonly platform?: string;
  readonly userAgent?: string;
  readonly userAgentData?: { readonly platform?: string } | undefined;
}): Platform {
  const apple = /Mac|iPhone|iPad|iPod/i;
  const platform = nav.userAgentData?.platform ?? nav.platform ?? "";
  if (platform !== "") return apple.test(platform) ? "mac" : "other";
  return apple.test(nav.userAgent ?? "") ? "mac" : "other";
}

/** The pressed letter or digit, also on layouts where `key` isn't Latin or a digit needs Shift
 * (French AZERTY's `&` on the 1 key): it falls back to the physical key. Other keys (`Enter`)
 * are their name in lower case. */
function letter(input: Pick<KeyInput, "key" | "code">): string {
  const key = input.key.toLowerCase();
  if (/^[a-z0-9]$/.test(key)) return key;
  // The backslash key by its place, where the layout gives it another character (German `#`).
  if (input.code === "Backslash") return "\\";
  const physical = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(input.code);
  return (physical?.[1] ?? physical?.[2])?.toLowerCase() ?? key;
}

/**
 * Whether the keys pressed are `chord` on `platform` and nothing more: the app's one chord matcher,
 * also for keys outside SHORTCUTS (the note's find, R-3.6.56), so every chord reads layouts alike.
 */
export function matchesChord(input: Omit<KeyInput, "inEditable">, chord: Chord, platform: Platform): boolean {
  if (chord.ctrl === true) return input.ctrlKey && !input.metaKey && !input.altKey && chord.key === letter(input) && (chord.shift ?? false) === input.shiftKey;
  const mod = platform === "mac" ? input.metaKey : input.ctrlKey;
  const otherMod = platform === "mac" ? input.ctrlKey : input.metaKey;
  if (otherMod || input.altKey) return false;
  return chord.key === letter(input) && chord.mod === mod && (chord.shift ?? false) === input.shiftKey;
}

export function matchShortcut(input: KeyInput, platform: Platform): ShortcutAction | null {
  for (const [action, chord] of Object.entries(SHORTCUTS) as [ShortcutAction, Chord][]) {
    if (!matchesChord(input, chord, platform)) continue;
    if (!chord.mod && chord.ctrl !== true && input.inEditable) return null;
    return action;
  }
  return null;
}

/** A chord's key as labelled: a letter in capitals, a named key (`Tab`) by its name. */
function keyName(chord: Chord): string {
  return chord.key.length > 1 ? chord.key.charAt(0).toUpperCase() + chord.key.slice(1) : chord.key.toUpperCase();
}

/**
 * The label shown for a chord: `⌘K` (`⇧⌘F`) on macOS, `Ctrl+K` (`Ctrl+Shift+F`) elsewhere, with
 * the modifiers' names from the catalogue (German keyboards say `Strg` and `Umschalt`).
 */
export function formatChord(chord: Chord, platform: Platform, modLabel: string, shiftLabel = "Shift"): string {
  const key = keyName(chord);
  const shift = chord.shift ?? false;
  // Control itself is "Ctrl" on every keyboard label we ship (its name in the catalogue is Mod's elsewhere).
  if (chord.ctrl === true) return platform === "mac" ? `⌃${shift ? "⇧" : ""}${key}` : `${modLabel}+${shift ? `${shiftLabel}+` : ""}${key}`;
  if (!chord.mod) return shift ? `${platform === "mac" ? "⇧" : `${shiftLabel}+`}${key}` : key;
  if (platform === "mac") return `${shift ? "⇧" : ""}⌘${key}`;
  return `${modLabel}+${shift ? `${shiftLabel}+` : ""}${key}`;
}

/** The chord in the form `aria-keyshortcuts` takes: `Meta+K` on macOS, `Control+Shift+F` elsewhere. */
export function ariaChord(chord: Chord, platform: Platform): string {
  const key = keyName(chord);
  const parts = [...(chord.mod ? [platform === "mac" ? "Meta" : "Control"] : chord.ctrl === true ? ["Control"] : []), ...(chord.shift === true ? ["Shift"] : []), key];
  return parts.join("+");
}

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.isContentEditable ||
    target.closest('[contenteditable="true"], [contenteditable=""]') !== null ||
    ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)
  );
}
