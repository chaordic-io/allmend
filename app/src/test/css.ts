// SPDX-License-Identifier: AGPL-3.0-or-later
// The app's stylesheet, for the tests that pin a rule's declarations where jsdom lays nothing out.
import { readFileSync } from "node:fs";
import { join } from "node:path";

/** The text of src/styles.css. */
export const STYLES = readFileSync(join(import.meta.dirname, "..", "styles.css"), "utf8");

/**
 * The declarations of the rule that starts a line with `selector {` in `css` (by default the app's
 * stylesheet), up to its closing brace. A selector that starts no rule there is an error, so a
 * renamed or moved rule fails the test by name instead of with an empty string.
 */
export function cssRule(selector: string, css: string = STYLES): string {
  const opening = `${selector} {`;
  const start = css.startsWith(opening) ? 0 : css.indexOf(`\n${opening}`);
  if (start < 0) throw new Error(`no rule starts a line with "${opening}"`);
  const end = css.indexOf("}", start);
  if (end < 0) throw new Error(`the rule "${opening}" has no closing brace`);
  return css.slice(start, end);
}

/**
 * The rules inside the first `@media <query> {` block of `css` that starts a line and holds a
 * rule for `selector`, dedented so `cssRule` reads them. Several blocks may share a query; a query
 * with no block holding `selector` is an error.
 */
export function cssMedia(query: string, selector: string, css: string = STYLES): string {
  const opening = `@media ${query} {\n`;
  for (let from = 0; ; ) {
    const at = from === 0 && css.startsWith(opening) ? 0 : css.indexOf(`\n${opening}`, from);
    if (at < 0) throw new Error(`no "@media ${query}" block holds a rule for "${selector}"`);
    const start = css.indexOf("{\n", at) + 2;
    const end = css.indexOf("\n}", start);
    if (end < 0) throw new Error(`the block "@media ${query}" has no closing brace`);
    const body = css.slice(start, end).replace(/^ {2}/gm, "");
    if (body.startsWith(`${selector} {`) || body.includes(`\n${selector} {`)) return body;
    from = end;
  }
}

/**
 * The tokens in force for a colour scheme in a mode (R-3.6.155): the scheme's own block, then the
 * mode's base tokens (dark falls back to the light root's for the ones it doesn't set), as one
 * text `token` reads in that order.
 */
export function schemeTokens(scheme: string, mode: "light" | "dark", css: string = STYLES): string {
  const own = mode === "dark" ? cssRule(`[data-scheme="${scheme}"][data-theme="dark"]`, css) : cssRule(`[data-scheme="${scheme}"]`, css);
  return [own, ...(mode === "dark" ? [cssRule(':root[data-theme="dark"]', css)] : []), cssRule(":root", css)].join("\n");
}

/** The hex value of `--name` in a rule's declarations. */
export function token(rule: string, name: string): string {
  const match = new RegExp(`--${name}:\\s*(#[0-9a-f]{6});`).exec(rule);
  if (match?.[1] === undefined) throw new Error(`no --${name} in the rule`);
  return match[1];
}

function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const lin = (c: number) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/** A hex colour in CIELAB (D65). */
function lab(hex: string): readonly [number, number, number] {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const f = (t: number) => (t > 216 / 24389 ? Math.cbrt(t) : ((24389 / 27) * t + 16) / 116);
  const fx = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
  const fy = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
  const fz = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
  return [116 * fy - 16, 500 * (fx - fy), 200 * (fy - fz)];
}

/** How far apart two hex colours look: the CIE76 difference ΔE*ab (about 2.3 is just noticeable; 25 or more reads as another colour). */
export function colourDistance(a: string, b: string): number {
  const [x, y] = [lab(a), lab(b)];
  return Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]);
}

/** The WCAG contrast ratio of two hex colours. */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
}
