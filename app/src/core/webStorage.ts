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

const SERVER_VAULTS = "web-server-vaults";

/** What starts the page's key of a server vault's download. */
const SERVER_KEY = "server:";

/** The page's key for the server vault `vaultId` downloaded into this browser (R-3.12.12). */
export function serverVaultKey(vaultId: string): string {
  return `${SERVER_KEY}${vaultId}`;
}

/** The server vault a page key names, the inverse of `serverVaultKey`; null for any other key. */
export function serverVaultOf(key: string): string | null {
  return key.startsWith(SERVER_KEY) ? key.slice(SERVER_KEY.length) : null;
}

/** The server vaults downloaded into this browser that open on the next visit. */
export function rememberedServerVaults(): string[] {
  try {
    const raw: unknown = JSON.parse(window.localStorage.getItem(SERVER_VAULTS) ?? "[]");
    return Array.isArray(raw) ? raw.filter((id): id is string => typeof id === "string") : [];
  } catch {
    return [];
  }
}

/** Opens the server vault `vaultId` on the next visit, or (`keep` false) no longer. */
export function rememberServerVault(vaultId: string, keep: boolean): void {
  const others = rememberedServerVaults().filter((id) => id !== vaultId);
  try {
    window.localStorage.setItem(SERVER_VAULTS, JSON.stringify(keep ? [...others, vaultId] : others));
  } catch {
    // Not remembered; it is opened from the server again next time.
  }
}

const DOWNLOADS = "web-server-downloads";

/** The server vaults whose download into this browser started and has not finished. */
function unfinishedDownloads(): string[] {
  try {
    const raw: unknown = JSON.parse(window.localStorage.getItem(DOWNLOADS) ?? "[]");
    return Array.isArray(raw) ? raw.filter((id): id is string => typeof id === "string") : [];
  } catch {
    return [];
  }
}

/**
 * Whether the download of the server vault `vaultId` started and did not finish: only then is
 * what its browser folder holds the server's, and fetched again whole (R-3.12.12, E13).
 */
export function downloadUnfinished(vaultId: string): boolean {
  return unfinishedDownloads().includes(vaultId);
}

/** Marks the download of the server vault `vaultId` as started (`running`) or as finished. */
export function markDownload(vaultId: string, running: boolean): void {
  const others = unfinishedDownloads().filter((id) => id !== vaultId);
  try {
    window.localStorage.setItem(DOWNLOADS, JSON.stringify(running ? [...others, vaultId] : others));
  } catch {
    // Not marked: a download that then fails leaves a folder that opens as it is, never one cleared.
  }
}
