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
