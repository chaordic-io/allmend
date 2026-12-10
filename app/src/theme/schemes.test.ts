// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.155: every colour scheme, in light and dark, is a complete token set that meets WCAG 2.2
// contrast (SC 1.4.3 text 4.5:1, 7:1 in High contrast; SC 1.4.11 UI components and focus 3:1), and
// keeps the priority and overdue colours visible and apart from its accent (the agent colours:
// src/shell/agents/colors.test.ts, per scheme too).
import { describe, expect, it } from "vitest";
import { colourDistance, contrast, cssRule, schemeTokens, STYLES, token } from "../test/css";
import { DEFAULT_SCHEME, SCHEMES } from "./theme";

const MODES = ["light", "dark"] as const;
/** The tokens a scheme sets: each scheme sets all of them, in both modes. */
const SCHEME_TOKENS = ["bg", "paper", "surface", "sidebar", "text", "muted", "border", "accent", "accent-text", "accent-soft", "focus", "sidebar-hover", "sidebar-current", "nav-icon"];
/** The grounds text and the accent are drawn on: the page, a note's paper, surfaces, the sidebar and its hovered and current rows, and the accent's soft fill (chips, selections). */
const GROUNDS = ["bg", "paper", "surface", "sidebar", "sidebar-hover", "sidebar-current", "accent-soft"];
/** Apart from the accent at least this far (CIE76 ΔE): read as another colour, not a shade of it. */
const APART = 25;
/** Apart from the sidebar's tab track at least this far (CIE76 ΔE): the selected tab's pill is plainly seen. */
const PILL_APART = 8;

/** Each rule's selector and declarations in the stylesheet (rules inside @media blocks included). */
const rules = [...STYLES.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({ selector: (m[1] ?? "").trim().replace(/\s+/g, " "), body: m[2] ?? "" }));
/** The scheme token a rule fills its background with, if it is exactly `var(--token)`. */
const fill = (body: string) => /(?:^|[;\s])background(?:-color)?:\s*var\(--([a-z-]+)\);/.exec(body)?.[1];

const names = (rule: string) => [...rule.matchAll(/--([a-z-]+):/g)].map((m) => m[1]).sort();

describe("R-3.6.155: the colour schemes", () => {
  it("are the stylesheet's schemes, each with a light and a dark block that set the same tokens", () => {
    const inCss = [...new Set([...STYLES.matchAll(/^\[data-scheme="([a-z]+)"\]/gm)].map((m) => m[1]))];
    expect(inCss).toEqual([...SCHEMES]);
    for (const scheme of SCHEMES) {
      expect(names(cssRule(`[data-scheme="${scheme}"]`)), `${scheme} light`).toEqual([...SCHEME_TOKENS].sort());
      expect(names(cssRule(`[data-scheme="${scheme}"][data-theme="dark"]`)), `${scheme} dark`).toEqual([...SCHEME_TOKENS].sort());
    }
  });

  it("leaves the scheme's tokens to the schemes: the root sets none of them, so DEFAULT_SCHEME alone sets the default", () => {
    expect(SCHEMES).toContain(DEFAULT_SCHEME);
    for (const rule of [cssRule(":root"), cssRule(':root[data-theme="dark"]')]) for (const name of SCHEME_TOKENS) expect(names(rule)).not.toContain(name);
  });

  it("draws hovered and focused items only on grounds whose contrast is checked here (no --border fill under text)", () => {
    const states = rules.filter((r) => /:hover|:focus-visible/.test(r.selector) && !r.selector.includes("::"));
    const filled = states.map((r) => ({ selector: r.selector, ground: fill(r.body) })).filter((r) => r.ground !== undefined);
    expect(filled.length).toBeGreaterThan(0);
    for (const { selector, ground } of filled) expect(GROUNDS, selector).toContain(ground);
  });

  // Product owner, 2026-12-10: "notes in particular, unless using dark mode or a darkmode-type
  // theme, should always have a white background".
  it("puts a note on white in every light scheme and on the page's own ground in every dark one", () => {
    for (const scheme of SCHEMES) {
      expect(token(schemeTokens(scheme, "light"), "paper"), `${scheme} light`).toBe("#ffffff");
      const dark = schemeTokens(scheme, "dark");
      expect(token(dark, "paper"), `${scheme} dark`).toBe(token(dark, "bg"));
    }
    const rule = rules.find((r) => r.selector.includes(".pane:has(") && r.selector.includes(".note"));
    expect(rule?.selector).toContain(".main:has(.workspace--single");
    expect(fill(rule?.body ?? "")).toBe("paper");
    expect(rule?.body).toMatch(/--bg: var\(--paper\);/);
  });

  it("prints a note on white in every scheme, dark ones included: the print block resets the paper with the page", () => {
    const print = rules.find((r) => r.selector === ':root, :root[data-theme="dark"]');
    for (const ground of ["bg", "paper", "surface"]) expect(print?.body, ground).toMatch(new RegExp(`--${ground}: #ffffff;`));
  });

  it("marks a keyboard-focused notes-tree row with the focus ring, not only a fill", () => {
    const rule = cssRule(".tree__row:focus-visible");
    expect(GROUNDS).toContain(fill(rule));
    expect(rule).toMatch(/outline: 2px solid var\(--focus\);/);
  });

  for (const scheme of SCHEMES)
    for (const mode of MODES)
      describe(`${scheme}, ${mode}`, () => {
        const tokens = schemeTokens(scheme, mode);
        const hex = (name: string) => token(tokens, name);
        const atLeast = (fg: string, bg: string, min: number) => {
          expect(contrast(hex(fg), hex(bg)), `--${fg} on --${bg}`).toBeGreaterThanOrEqual(min);
        };

        it("has text, muted text and the accent at 4.5:1 on every ground (7:1 for text in High contrast)", () => {
          for (const ground of GROUNDS) {
            atLeast("text", ground, scheme === "contrast" ? 7 : 4.5);
            atLeast("muted", ground, 4.5);
            atLeast("accent", ground, 4.5);
          }
          atLeast("accent-text", "accent", 4.5);
        });

        it("has the focus ring, the sidebar's icons and the current item's bar at 3:1", () => {
          for (const ground of ["bg", "surface", "sidebar", "sidebar-hover", "sidebar-current"]) atLeast("focus", ground, 3);
          for (const ground of ["sidebar", "sidebar-hover", "sidebar-current"]) atLeast("nav-icon", ground, 3);
          atLeast("accent", "sidebar-current", 3);
        });

        it("sets the selected sidebar tab's pill apart from the tab track", () => {
          const track = fill(cssRule(".sidebar__tabs"));
          const selected = fill(cssRule(mode === "dark" ? '[data-theme="dark"] .sidebar__tab[aria-selected="true"]' : '.sidebar__tab[aria-selected="true"]'));
          if (track === undefined || selected === undefined) throw new Error("the tab track and the selected tab each fill with a scheme token");
          expect(GROUNDS).toContain(selected);
          expect(colourDistance(hex(selected), hex(track)), `--${selected} from --${track}`).toBeGreaterThanOrEqual(PILL_APART);
        });

        if (scheme === "contrast")
          it("has borders at 3:1 too", () => {
            for (const ground of ["bg", "surface", "sidebar"]) atLeast("border", ground, 3);
          });

        it("keeps overdue and the status colours legible (the sidebar shows the sync and conflict lines), and the priority rings and the empty ring visible where tasks are listed", () => {
          for (const ground of ["bg", "surface", "sidebar"]) for (const status of ["danger", "ok", "warn"]) atLeast(status, ground, 4.5);
          for (const ground of ["bg", "surface"]) for (const ring of ["p-high", "p-medium", "p-low", "check"]) atLeast(ring, ground, 3);
        });

        it("keeps overdue (and a missing link) and the priority rings apart from the accent and from each other", () => {
          expect(colourDistance(hex("danger"), hex("accent")), "--danger from --accent").toBeGreaterThanOrEqual(APART);
          const rings = ["p-high", "p-medium", "p-low"];
          for (const [i, a] of rings.entries()) for (const b of rings.slice(i + 1)) expect(colourDistance(hex(a), hex(b)), `--${a} from --${b}`).toBeGreaterThanOrEqual(APART);
        });
      });
});
