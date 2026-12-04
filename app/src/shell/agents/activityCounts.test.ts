// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { ActivityCounts, AgentActivity, VaultId } from "../../core/types";
import { NO_COUNTS, activityByAgent, addCounts, anyCount, grownCounts, todayOf } from "./activityCounts";

const counts = fc.record({ completed: fc.nat(50), created: fc.nat(50), edited: fc.nat(50), asked: fc.nat(5) });
const DAYS = ["2026-11-19", "2026-11-20", "2026-11-21", "2026-11-22", "2026-11-23", "2026-11-24", "2026-11-25"];
const activityOf = (vault: string, name: string, days: readonly ActivityCounts[], week: ActivityCounts): AgentActivity => ({
  vault: vault as VaultId,
  name,
  days: days.map((c, i) => ({ day: DAYS[i] ?? "", ...c })),
  week,
});

describe("R-3.10.37: activity merged per card", () => {
  it("adds an agent's vaults up by day and week, its name in any letter case", () => {
    fc.assert(
      fc.property(fc.array(counts, { minLength: 7, maxLength: 7 }), fc.array(counts, { minLength: 7, maxLength: 7 }), counts, counts, (a, b, wa, wb) => {
        const merged = activityByAgent([activityOf("v1", "claude", a, wa), activityOf("v2", "Claude", b, wb)]);
        expect([...merged.keys()]).toHaveLength(1);
        const card = [...merged.values()][0];
        expect(card?.days.map((d) => d.day)).toEqual(DAYS);
        card?.days.forEach((d, i) => {
          expect({ completed: d.completed, created: d.created, edited: d.edited, asked: d.asked }).toEqual(addCounts(a[i] ?? NO_COUNTS, b[i] ?? NO_COUNTS));
        });
        expect(card?.week).toEqual(addCounts(wa, wb));
        // Today is the last day.
        expect(todayOf(card)).toEqual(addCounts(a[6] ?? NO_COUNTS, b[6] ?? NO_COUNTS));
      }),
    );
  });

  it("keeps agents apart, and gives nothing for an agent with no activity", () => {
    const merged = activityByAgent([activityOf("v1", "claude", [], NO_COUNTS), activityOf("v1", "codex", [], NO_COUNTS)]);
    expect([...merged.keys()].sort()).toEqual(["claude", "codex"]);
    expect(todayOf(undefined)).toEqual(NO_COUNTS);
  });
});

describe("R-3.6.94: what grew between two reads", () => {
  it("is never negative, and null exactly when nothing grew", () => {
    fc.assert(
      fc.property(counts, counts, (before, after) => {
        const grown = grownCounts(before, after);
        const grew = (["completed", "created", "edited", "asked"] as const).some((k) => after[k] > before[k]);
        expect(grown === null).toBe(!grew);
        if (grown !== null) {
          for (const k of ["completed", "created", "edited", "asked"] as const) expect(grown[k]).toBe(Math.max(0, after[k] - before[k]));
          expect(anyCount(grown)).toBe(true);
        }
      }),
    );
  });
});
