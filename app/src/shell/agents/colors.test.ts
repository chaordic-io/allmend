// R-3.6.82, §Q3 (a): each of the twelve agent colours keeps the agent mark legible in light and
// dark: the mark (--agent-on) on it at 4.5:1 or more, and the colour against the page, the
// surface and the sidebar at 3:1 or more (WCAG 1.4.3, 1.4.11).
import { describe, expect, it } from "vitest";
import { AGENT_COLORS } from "../../core/types";
import { cssRule } from "../../test/css";

function token(rule: string, name: string): string {
  const match = new RegExp(`--${name}:\\s*(#[0-9a-f]{6});`).exec(rule);
  if (match?.[1] === undefined) throw new Error(`no --${name} in the rule`);
  return match[1];
}

function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const lin = (c: number) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
}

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
