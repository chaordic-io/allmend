// SPDX-License-Identifier: AGPL-3.0-or-later
// The sync tools' names as the notice and the conflict card show them (R-3.6.141, R-3.6.142):
// product names, the same in every locale, so data rather than catalogue messages.
import type { SyncTool } from "../core/types";

/** Each tool's product name. */
export const SYNC_TOOL_NAMES: Readonly<Record<SyncTool, string>> = {
  dropbox: "Dropbox",
  syncthing: "Syncthing",
  icloud_drive: "iCloud Drive",
  onedrive: "OneDrive",
  google_drive: "Google Drive",
  git: "git",
};
