// SPDX-License-Identifier: AGPL-3.0-or-later
// The app's updates (R-3.6.168, docs/proposals/auto-update.md): what the desktop shell's update
// commands answer (app/src-tauri/src/update.rs), checked at the boundary, and the two choices
// kept on this device: whether the app checks on its own, and the version the user skipped.
import { remembered } from "./deviceSettings";

/** What a check found (update.rs `Checked`). */
export type UpdateCheck =
  /** A build that isn't bundled: updates come with installed builds. */
  | { readonly kind: "notBundled" }
  | { readonly kind: "upToDate"; readonly version: string }
  | {
      readonly kind: "available";
      readonly version: string;
      /** The running version. */
      readonly current: string;
      /** The release notes (markdown, shown as text). */
      readonly notes: string | null;
      readonly date: string | null;
      /** Whether this build installs it; else (deb, rpm) the release page is offered. */
      readonly inPlace: boolean;
      /** The release page. */
      readonly page: string;
    };

/** A download's progress (update.rs `Progress`). */
export interface UpdateProgress {
  readonly downloaded: number;
  readonly total: number | null;
}

/** The desktop shell's updates. */
export interface UpdatesApi {
  /** Asks GitHub's latest published release; rejects `unavailable` when it can't be reached. */
  check(): Promise<UpdateCheck>;
  /** Downloads the offered `version` and verifies its signature, reporting progress. */
  download(version: string, onProgress: (progress: UpdateProgress) => void): Promise<void>;
  /** Installs the downloaded `version`, stops the vaults and starts the app again. */
  install(version: string): Promise<void>;
}

/** The first automatic check, after the start (ms). */
export const FIRST_CHECK_MS = 10_000;
/** The automatic checks after it, while the app runs (ms). */
export const CHECK_EVERY_MS = 24 * 60 * 60 * 1000;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

const optionalString = (value: unknown): value is string | null => value === null || value === undefined || typeof value === "string";

/** Checks `update_check`'s reply instead of trusting a cast. */
export function decodeUpdateCheck(raw: unknown): UpdateCheck {
  if (!isRecord(raw)) throw new TypeError("update_check: not an object");
  const { kind } = raw;
  switch (kind) {
    case "notBundled":
      return { kind: "notBundled" };
    case "upToDate": {
      const { version } = raw;
      if (typeof version !== "string") throw new TypeError("update_check: version");
      return { kind: "upToDate", version };
    }
    case "available": {
      const { version, current, notes, date, inPlace, page } = raw;
      if (typeof version !== "string" || typeof current !== "string" || typeof page !== "string") throw new TypeError("update_check: version, current or page");
      if (!optionalString(notes) || !optionalString(date)) throw new TypeError("update_check: notes or date");
      if (typeof inPlace !== "boolean") throw new TypeError("update_check: inPlace");
      return { kind: "available", version, current, notes: notes ?? null, date: date ?? null, inPlace, page };
    }
    default:
      throw new TypeError("update_check: kind");
  }
}

/** Checks a progress message instead of trusting a cast; null for one that isn't. */
export function decodeUpdateProgress(raw: unknown): UpdateProgress | null {
  if (!isRecord(raw)) return null;
  const { downloaded, total } = raw;
  if (typeof downloaded !== "number") return null;
  if (total !== null && total !== undefined && typeof total !== "number") return null;
  return { downloaded, total: total ?? null };
}

/** "Check for updates automatically" (on unless turned off on this device). */
export const autoCheck = remembered<boolean>(
  "allmend.updates.auto",
  true,
  (stored) => stored !== "off",
  (on) => (on ? "on" : "off"),
);

/** The version "Skip this version" set aside: not offered again by an automatic check. */
export const skippedVersion = remembered<string | null>(
  "allmend.updates.skip",
  null,
  (stored) => (stored === null || stored === "" ? null : stored),
  (version) => version ?? "",
);

/** When a check last got an answer from GitHub (ISO 8601), said under "Check now" (R-3.6.168). */
export const lastChecked = remembered<string | null>(
  "allmend.updates.lastChecked",
  null,
  (stored) => (stored === null || stored === "" ? null : stored),
  (at) => at ?? "",
);
