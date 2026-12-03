// SPDX-License-Identifier: AGPL-3.0-or-later
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import type { Token } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import type { MessageKey } from "../../i18n/messages";
import { restoreZoneAfterEach } from "../../test/zone";
import { chipLabel } from "./chips";

const intl = createIntl({ locale: "en-US", messages: en });
const t = (key: MessageKey, values?: Record<string, string | number>) => intl.formatMessage({ id: key }, values);
const token = (key: string, value: string | null): Token => ({ key, value, span: { start: 0, end: 1 } });

describe("R-3.6.19: tokens as chips", () => {
  it("words and formats each token for the locale", () => {
    expect(chipLabel(token("due", "2026-11-28"), intl, t)).toBe("Due Sat, Nov 28");
    // R-3.6.7: date and time through Intl in one call, joined the locale's way (this pinned a
    // bare space before, which no locale's Intl writes).
    expect(chipLabel(token("due", "2026-11-28T15:00"), intl, t)).toBe("Due Sat, Nov 28, 3:00 PM");
    expect(chipLabel(token("start", "someday"), intl, t)).toBe("Starts someday");
    // R-3.6.59 (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md):
    // the level by name; a number of earlier drafts is no level and shows as written.
    expect(chipLabel(token("p", "high"), intl, t)).toBe("Priority: High");
    expect(chipLabel(token("p", "low"), intl, t)).toBe("Priority: Low");
    expect(chipLabel(token("p", "1"), intl, t)).toBe("Priority: 1");
    expect(chipLabel(token("every", "friday"), intl, t)).toBe("↻ friday");
    expect(chipLabel(token("assign", "sam"), intl, t)).toBe("@sam");
    expect(chipLabel(token("project", "website"), intl, t)).toBe("▸ website");
    expect(chipLabel(token("est", "2h"), intl, t)).toBe("est: 2h");
    expect(chipLabel(token("waiting", null), intl, t)).toBe("@waiting");
  });
});

describe("R-3.1.62: a time in UTC shows on the device's clock", () => {
  restoreZoneAfterEach();

  it("shows a Z or offset time in the device's zone and follows a change of zone", () => {
    process.env["TZ"] = "Europe/Berlin";
    expect(chipLabel(token("due", "2026-11-28T12:00Z"), intl, t)).toBe("Due Sat, Nov 28, 1:00 PM");
    expect(chipLabel(token("remind", "2026-11-28T23:30Z"), intl, t)).toContain("Sun, Nov 29, 12:30 AM");
    expect(chipLabel(token("due", "2026-11-28T12:00-05:00"), intl, t)).toBe("Due Sat, Nov 28, 6:00 PM");
    process.env["TZ"] = "America/New_York";
    expect(chipLabel(token("due", "2026-11-28T12:00Z"), intl, t)).toBe("Due Sat, Nov 28, 7:00 AM");
  });

  it("shows a floating time as written in every zone", () => {
    for (const z of ["Europe/Berlin", "America/New_York", "Asia/Kolkata"]) {
      process.env["TZ"] = z;
      expect(chipLabel(token("due", "2026-11-28T15:00"), intl, t)).toBe("Due Sat, Nov 28, 3:00 PM");
      expect(chipLabel(token("due", "2026-11-28"), intl, t)).toBe("Due Sat, Nov 28");
    }
  });
});
