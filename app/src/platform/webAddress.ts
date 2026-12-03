// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * An absolute `http` or `https` address with a host: the only web links `openWebLink` opens, on
 * the web as in the desktop shell, which refuses the others itself (R-3.6.13, R-3.10.13).
 */
export function isWebAddress(target: string): boolean {
  try {
    const url = new URL(target);
    return (url.protocol === "https:" || url.protocol === "http:") && url.hostname !== "";
  } catch {
    return false;
  }
}
