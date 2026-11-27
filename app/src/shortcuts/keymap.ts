// The keyboard shortcut layer: one map from actions to key chords, matched per platform
// (06-ux: `Cmd` on macOS, `Ctrl` elsewhere). Task-list keys (j/k/x…) join with the task views.

export type Platform = "mac" | "other";

export interface Chord {
  /** The key, lower case, as in KeyboardEvent.key for a Latin layout. */
  readonly key: string;
  /** Cmd on macOS, Ctrl elsewhere. */
  readonly mod: boolean;
}

export const SHORTCUTS = {
  commandPalette: { key: "k", mod: true },
  quickCapture: { key: "q", mod: false },
  /** The sidebar's tabs (R-3.6.1). */
  tasksTab: { key: "1", mod: true },
  notesTab: { key: "2", mod: true },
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
 * (French AZERTY's `&` on the 1 key): it falls back to the physical key. */
function letter(input: KeyInput): string {
  const key = input.key.toLowerCase();
  if (/^[a-z0-9]$/.test(key)) return key;
  const physical = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(input.code);
  return (physical?.[1] ?? physical?.[2])?.toLowerCase() ?? key;
}

export function matchShortcut(input: KeyInput, platform: Platform): ShortcutAction | null {
  const mod = platform === "mac" ? input.metaKey : input.ctrlKey;
  const otherMod = platform === "mac" ? input.ctrlKey : input.metaKey;
  if (otherMod || input.altKey || input.shiftKey) return null;
  const pressed = letter(input);
  for (const [action, chord] of Object.entries(SHORTCUTS) as [ShortcutAction, Chord][]) {
    if (chord.key !== pressed || chord.mod !== mod) continue;
    if (!chord.mod && input.inEditable) return null;
    return action;
  }
  return null;
}

/**
 * The label shown for a chord: `⌘K` on macOS, `Ctrl+K` elsewhere, with the modifier's name from
 * the catalogue (German keyboards say `Strg`).
 */
export function formatChord(chord: Chord, platform: Platform, modLabel: string): string {
  const key = chord.key.toUpperCase();
  if (!chord.mod) return key;
  return platform === "mac" ? `⌘${key}` : `${modLabel}+${key}`;
}

/** The chord in the form `aria-keyshortcuts` takes: `Meta+K` on macOS, `Control+K` elsewhere. */
export function ariaChord(chord: Chord, platform: Platform): string {
  const key = chord.key.toUpperCase();
  if (!chord.mod) return key;
  return `${platform === "mac" ? "Meta" : "Control"}+${key}`;
}

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return (
    target.isContentEditable ||
    target.closest('[contenteditable="true"], [contenteditable=""]') !== null ||
    ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)
  );
}
