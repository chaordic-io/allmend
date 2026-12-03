// SPDX-License-Identifier: AGPL-3.0-or-later
// When the note changes under the editor (an agent or another editor wrote the file), the new text
// is applied as one minimal change, so CodeMirror keeps the cursor and scroll position where the
// text around them didn't change.

export interface TextChange {
  readonly from: number;
  readonly to: number;
  readonly insert: string;
}

const isLowSurrogate = (code: number) => code >= 0xdc00 && code <= 0xdfff;

/** The smallest single replacement turning `before` into `after`; null when they are equal. */
export function minimalChange(before: string, after: string): TextChange | null {
  if (before === after) return null;
  let start = 0;
  const max = Math.min(before.length, after.length);
  while (start < max && before.charCodeAt(start) === after.charCodeAt(start)) start += 1;
  // Never split a surrogate pair: a prefix ending between the halves gives the half back, before
  // the suffix is measured, so the suffix can keep the whole following character.
  if (start > 0 && (isLowSurrogate(before.charCodeAt(start)) || isLowSurrogate(after.charCodeAt(start)))) start -= 1;
  let endBefore = before.length;
  let endAfter = after.length;
  while (endBefore > start && endAfter > start && before.charCodeAt(endBefore - 1) === after.charCodeAt(endAfter - 1)) {
    endBefore -= 1;
    endAfter -= 1;
  }
  if (endBefore < before.length && isLowSurrogate(before.charCodeAt(endBefore))) {
    endBefore += 1;
    endAfter += 1;
  }
  return { from: start, to: endBefore, insert: after.slice(start, endAfter) };
}

/** Applies a change to a string (what CodeMirror does to its document). */
export function applyChange(text: string, change: TextChange | null): string {
  return change === null ? text : text.slice(0, change.from) + change.insert + text.slice(change.to);
}
