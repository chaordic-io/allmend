// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { matchTaskKey, nextPriority, TASK_KEYS } from "./taskKeys";

const press = (key: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean }> = {}) => ({
  key,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  ...mods,
});

describe("R-3.6.14: the task list's keys", () => {
  it("maps the keys from 06", () => {
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: 1–3
    // name the three levels, 4 is no key any more, and s opens the status menu.
    expect(Object.fromEntries(["j", "k", "x", "e", "t", "m", "d", "1", "2", "3", "4", "s", "Enter", "o", "p"].map((k) => [k, matchTaskKey(press(k))]))).toEqual({
      j: "next",
      k: "previous",
      x: "toggle",
      e: "edit",
      t: "today",
      m: "tomorrow",
      d: "date",
      "1": "high",
      "2": "medium",
      "3": "low",
      "4": null,
      s: "status",
      Enter: "detail",
      o: "source",
      p: "triage",
    });
  });

  it("leaves chords with Ctrl, Cmd or Alt to the app's shortcuts, and unknown keys alone", () => {
    fc.assert(
      fc.property(fc.constantFrom(...Object.keys(TASK_KEYS)), fc.constantFrom("ctrlKey", "metaKey", "altKey"), (key, mod) => {
        expect(matchTaskKey(press(key, { [mod]: true }))).toBeNull();
      }),
    );
    expect(matchTaskKey(press("toString"))).toBeNull();
    expect(matchTaskKey(press("q"))).toBeNull();
  });

  it("R-3.6.59: sets a priority, and pressing the same one again clears it", () => {
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: named levels.
    expect(nextPriority("high", null)).toBe("high");
    expect(nextPriority("medium", "high")).toBe("medium");
    expect(nextPriority("low", "low")).toBeNull();
    const level = fc.constantFrom("high" as const, "medium" as const, "low" as const);
    fc.assert(
      fc.property(level, fc.option(level, { nil: null }), (wanted, current) => {
        const next = nextPriority(wanted, current);
        expect(next).toBe(wanted === current ? null : wanted);
        // Twice from none is none again.
        expect(nextPriority(wanted, nextPriority(wanted, null))).toBeNull();
      }),
    );
  });
});
