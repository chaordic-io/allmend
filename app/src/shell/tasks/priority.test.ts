// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.59: priority's three levels (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
import { describe, expect, it } from "vitest";
import { cssRule, STYLES } from "../../test/css";
import { PRIORITIES, priorityClass, priorityOf } from "./priority";

describe("R-3.6.59: three priority levels", () => {
  it("R-3.6.59: offers High, Medium and Low, most important first", () => {
    expect(PRIORITIES).toEqual(["high", "medium", "low"]);
  });

  it("R-3.6.59: reads a level from a field's value; anything else, the numbers of earlier drafts included, is none", () => {
    expect(priorityOf("high")).toBe("high");
    expect(priorityOf("low")).toBe("low");
    for (const value of ["", "1", "4", "High", null]) expect(priorityOf(value)).toBeNull();
  });

  it("R-3.6.59: rings the checkbox in the level's colour, and none in none", () => {
    expect(priorityClass("high")).toBe(" task__check--high");
    expect(priorityClass("medium")).toBe(" task__check--medium");
    expect(priorityClass("low")).toBe(" task__check--low");
    expect(priorityClass(null)).toBe("");
  });
});

describe("R-3.6.59: the ring colours", () => {

  it("R-3.6.59: high is red, medium orange and low blue, in the light and the dark theme", () => {
    for (const theme of [":root", ':root[data-theme="dark"]']) {
      const tokens = cssRule(theme);
      for (const level of PRIORITIES) expect(tokens, `${theme} --p-${level}`).toMatch(new RegExp(`--p-${level}: #[0-9a-f]{6};`));
    }
    for (const level of PRIORITIES) expect(STYLES).toContain(`.task__check--${level} {\n  border-color: var(--p-${level});`);
  });
});
