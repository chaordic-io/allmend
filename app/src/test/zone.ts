// SPDX-License-Identifier: AGPL-3.0-or-later
import { afterEach } from "vitest";

/**
 * Puts the process's time zone (`TZ`) back after each test of the calling suite as it was when
 * the suite was set up: unset again when it was unset. Assigning `undefined` to
 * `process.env.TZ` would store the string "undefined", a zone that does not exist, so later
 * tests would silently run in UTC.
 */
export function restoreZoneAfterEach(): void {
  const zone = process.env["TZ"];
  afterEach(() => {
    if (zone === undefined) delete process.env["TZ"];
    else process.env["TZ"] = zone;
  });
}
