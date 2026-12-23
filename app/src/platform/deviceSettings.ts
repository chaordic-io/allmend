// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings remembered per device (the theme, the UI language): kept in the browser's or webview's
// local storage, never in a vault (CLAUDE.md "The markdown files are the source of truth" covers
// vault content; these are UI settings of one device).
import { useSyncExternalStore } from "react";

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

/** One choice remembered on the device (browser storage; a storage that refuses keeps it until
 * the app is reloaded), shared by every component on screen that reads it. */
export function remembered<T>(key: string, fallback: T, parse: (stored: string | null) => T, format: (value: T) => string) {
  const listeners = new Set<() => void>();
  let unstored: { readonly value: T } | null = null;
  const read = (): T => {
    try {
      return parse(window.localStorage.getItem(key));
    } catch {
      return fallback;
    }
  };
  /** Remembers the choice (the default is not stored) and tells every reader on screen. */
  const write = (value: T): void => {
    try {
      if (value === fallback) window.localStorage.removeItem(key);
      else window.localStorage.setItem(key, format(value));
      unstored = null;
    } catch {
      // Not remembered on this device; what is on screen still follows it.
      unstored = { value };
    }
    for (const listener of listeners) listener();
  };
  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  };
  const use = (): [T, (value: T) => void] => [useSyncExternalStore(subscribe, () => (unstored === null ? read() : unstored.value)), write];
  return { read, write, use, subscribe };
}
