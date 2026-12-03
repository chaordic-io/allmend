// SPDX-License-Identifier: AGPL-3.0-or-later
// "Check for changes by other programs" (SPEC R-3.6.87): a setting of this device, kept with the
// other device settings (never in a vault), and handed to the desktop shell at start and on change.
import { CHANGE_CHECK_CHOICES, DEFAULT_CHANGE_CHECK, type AgentsApi, type ChangeCheckSeconds } from "./agents";
import { readDeviceSetting, writeDeviceSetting } from "./deviceSettings";

export const CHANGE_CHECK_STORAGE_KEY = "change-check";

/** A stored value as an interval offered; anything else is the default. */
export function parseChangeCheck(raw: string | null): ChangeCheckSeconds {
  return CHANGE_CHECK_CHOICES.find((choice) => String(choice) === raw) ?? DEFAULT_CHANGE_CHECK;
}

export function readChangeCheck(): ChangeCheckSeconds {
  return parseChangeCheck(readDeviceSetting(CHANGE_CHECK_STORAGE_KEY));
}

/** Remembers the interval and applies it at once. A shell that refuses reports through `agents`. */
export function applyChangeCheck(agents: AgentsApi, seconds: ChangeCheckSeconds, remember: boolean): Promise<void> {
  if (remember) writeDeviceSetting(CHANGE_CHECK_STORAGE_KEY, String(seconds));
  return agents.setChangeCheck(seconds);
}
