// SPDX-License-Identifier: AGPL-3.0-or-later
// Where the web build keeps a vault: a folder the user picked (held for this page's life; the
// browser asks again after a reload) or the browser's own storage (OPFS), which is remembered.

/** The id of the vault kept in the browser's own storage. */
export const BROWSER_VAULT = "browser";
const REMEMBERED = "web-vault";

const folders = new Map<string, { readonly name: string; readonly storage: unknown }>();
let next = 0;

/**
 * Keeps a picked folder's storage under a key the UI passes to `openVault`, for this page only.
 * The key names the vault while the page is open; what identifies the folder across visits (for
 * its write-ahead copy) is the id kept in the folder (`folderIdOf`).
 */
export function registerFolder(name: string, storage: unknown): string {
  next += 1;
  // The counter always ends the key, after the last `#`, so no folder name can make two keys
  // equal ("Notes#2" picked first is `folder:Notes#2#1`; "Notes" picked next is `folder:Notes#2`).
  const key = `folder:${name}#${String(next)}`;
  folders.set(key, { name, storage });
  return key;
}

/** The folder registered under a key, without taking it: what it holds can be looked at first (R-3.6.149). */
export function peekFolder(key: string): { readonly name: string; readonly storage: unknown } | undefined {
  return folders.get(key);
}

/** The folder registered under a key (its name and storage), once. */
export function takeFolder(key: string): { readonly name: string; readonly storage: unknown } | undefined {
  const folder = folders.get(key);
  folders.delete(key);
  return folder;
}

/** Remembers which vault to open on the next visit (per device; storage may be unavailable). */
export function rememberVault(key: string | null): void {
  try {
    if (key === BROWSER_VAULT) window.localStorage.setItem(REMEMBERED, key);
    else if (key === null) window.localStorage.removeItem(REMEMBERED);
  } catch {
    // Not remembered; the user opens it again next time.
  }
}

export function rememberedVault(): string | null {
  try {
    return window.localStorage.getItem(REMEMBERED);
  } catch {
    return null;
  }
}
