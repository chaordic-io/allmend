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

/** The WCAG contrast ratio of two hex colours. */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
}
