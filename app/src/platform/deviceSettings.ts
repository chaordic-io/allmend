// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings remembered per device (the theme, the UI language): kept in the browser's or webview's
// local storage, never in a vault (CLAUDE.md "The markdown files are the source of truth" covers
// vault content; these are UI settings of one device).

/** The stored value, or null when there is none or storage is missing or throws (private windows, blocked site data). */
export function readDeviceSetting(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** Remembers a value; where storage is unavailable the choice still applies until the app closes. */
export function writeDeviceSetting(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Not remembered on this device.
  }
}

/** Forgets a value, so the default applies again; where storage is unavailable there is nothing to forget. */
export function removeDeviceSetting(key: string): void {
  try {
    window.localStorage.removeItem(key);
  } catch {
    // Nothing kept on this device.
  }
}
