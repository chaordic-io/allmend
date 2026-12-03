// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.82, §Q3 (a): each of the twelve agent colours keeps the agent mark legible in light and
// dark: the mark (--agent-on) on it at 4.5:1 or more, and the colour against the page, the
// surface and the sidebar at 3:1 or more (WCAG 1.4.3, 1.4.11).
import { describe, expect, it } from "vitest";
import { AGENT_COLORS } from "../../core/types";
import { contrast, cssRule, token } from "../../test/css";

describe("R-3.6.82: the agent colours in light and dark", () => {
  for (const [theme, selector] of [
    ["light", ":root"],
    ["dark", ':root[data-theme="dark"]'],
  ] as const) {
    it(`keeps the mark legible on each colour, and each colour visible, in ${theme}`, () => {
      const rule = cssRule(selector);
      const on = token(rule, "agent-on");
      for (const color of AGENT_COLORS) {
        const fill = token(rule, `agent-${color}`);
        expect(contrast(on, fill), `${color}: mark`).toBeGreaterThanOrEqual(4.5);
        for (const around of ["bg", "surface", "sidebar"]) expect(contrast(fill, token(rule, around)), `${color} on --${around}`).toBeGreaterThanOrEqual(3);
      }
    });
  }

  it("has a class for every colour", () => {
    for (const color of AGENT_COLORS) expect(cssRule(`.agent-mark--${color}`)).toContain(`var(--agent-${color})`);
  });
});
