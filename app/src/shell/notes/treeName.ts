// SPDX-License-Identifier: AGPL-3.0-or-later
// How a notes-tree row fits a long name and a deep folder into the sidebar (R-3.6.152): the name
// shortened in its middle, so its end (a date, a number, an extension) stays in view, and the
// indent per level smaller after the first few levels.

/** Names up to this many characters are never split: they shorten at their end, as any text. */
export const SPLIT_FROM = 16;
/** The most characters kept whole at a long name's end. */
export const TAIL_MAX = 10;

/**
 * A row's name in parts: the head, shortened with an ellipsis when the row is too narrow, the
 * spaces between (if the seam falls on any), and the tail, always shown. Together they are the
 * name, unchanged. Counted and cut by user-perceived character (grapheme cluster), so no
 * character is split in two: an accent written apart from its letter (as macOS file names often
 * are), an emoji sequence or a flag stays whole on one side of the seam. A short name is all head.
 */
export function splitName(name: string): { readonly head: string; readonly space: string; readonly tail: string } {
  const chars = Array.from(graphemes.segment(name), (part) => part.segment);
  if (chars.length < SPLIT_FROM) return { head: name, space: "", tail: "" };
  // Spaces at the seam are kept apart, between the parts: an accessible name is put together
  // from each part's text trimmed, so a space at a part's end would be lost ("meeting2026").
  let start = chars.length - Math.min(TAIL_MAX, Math.floor(chars.length / 3));
  let end = start;
  while (start > 0 && isSpace(chars[start - 1])) start--;
  while (end < chars.length && isSpace(chars[end])) end++;
  if (end >= chars.length || start === 0) return { head: name, space: "", tail: "" };
  return { head: chars.slice(0, start).join(""), space: chars.slice(start, end).join(""), tail: chars.slice(end).join("") };
}

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

const isSpace = (char: string | undefined) => char !== undefined && /^\s+$/u.test(char);

/** Levels indented by the full step. */
export const FULL_LEVELS = 3;
/** The indent per level for the first FULL_LEVELS levels, then per deeper level, in CSS pixels. */
export const FULL_STEP = 14;
export const DEEP_STEP = 6;

/** A row's start padding at `depth` (0 for the top level), in CSS pixels. */
export function indentOf(depth: number): number {
  const full = Math.min(depth, FULL_LEVELS);
  return 4 + full * FULL_STEP + Math.max(0, depth - FULL_LEVELS) * DEEP_STEP;
}

/** A row's tooltip: its name, and its path in the vault when that says more. */
export function rowTooltip(name: string, path: string): string {
  return path === name || path === "" ? name : `${name}\n${path}`;
}
