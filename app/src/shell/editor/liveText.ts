// SPDX-License-Identifier: AGPL-3.0-or-later
// The bridge of a live session (R-3.6.176; docs/proposals/app-sync.md §3.15 "Outside edits during
// a session"): the file stays the truth, so a change that reaches the note from outside the
// session (an agent, another editor, a device not in it) is taken in as edits, never written
// over. The change is the difference between the text the session last wrote (its base) and the
// file now, and it is moved over what the session typed since that base, so both are kept: text
// either side added is never dropped (the property tests pin it, liveText.test.ts).
import { ChangeSet, type ChangeSpec } from "@codemirror/state";
import { minimalChange } from "./merge";

/** Beyond this many differing lines, a difference is taken as one replacement (still exact). */
const MAX_DIFF = 2000;

/** `text` as its lines, each with its line break (the last may have none). */
function linesOf(text: string): string[] {
  return text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
}

/** The common runs of `a` and `b` as `[i, j, n]` (a[i..i+n] = b[j..j+n]), in order: Myers' greedy diff. */
function commonRuns(a: readonly string[], b: readonly string[]): [number, number, number][] | null {
  const n = a.length;
  const m = b.length;
  const max = n + m;
  const offset = max + 1;
  let v = new Int32Array(2 * max + 3);
  const trace: Int32Array[] = [];
  let found = false;
  for (let d = 0; d <= max && d <= MAX_DIFF; d += 1) {
    trace.push(v.slice());
    const next = v.slice();
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && (v[offset + k - 1] ?? 0) < (v[offset + k + 1] ?? 0)) ? (v[offset + k + 1] ?? 0) : (v[offset + k - 1] ?? 0) + 1;
      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x += 1;
        y += 1;
      }
      next[offset + k] = x;
      if (x >= n && y >= m) {
        found = true;
        break;
      }
    }
    v = next;
    if (found) break;
  }
  if (!found) return null;
  // Back from the end through the saved rounds.
  const runs: [number, number, number][] = [];
  let x = n;
  let y = m;
  for (let d = trace.length - 1; d >= 0; d -= 1) {
    const before = trace[d] ?? new Int32Array(0);
    const k = x - y;
    const down = k === -d || (k !== d && (before[offset + k - 1] ?? 0) < (before[offset + k + 1] ?? 0));
    const prevK = down ? k + 1 : k - 1;
    const prevX = d === 0 ? 0 : (before[offset + prevK] ?? 0);
    const prevY = prevX - prevK;
    const startX = d === 0 ? 0 : down ? prevX : prevX + 1;
    const startY = d === 0 ? 0 : startX - k;
    if (x > startX) runs.push([startX, startY, x - startX]);
    x = d === 0 ? 0 : prevX;
    y = d === 0 ? 0 : prevY;
  }
  return runs.reverse();
}

/**
 * The change from `before` to `after` as edits: line by line where lines differ, each narrowed to
 * the characters that differ, so edits elsewhere in the note move around it untouched.
 */
export function textDiff(before: string, after: string): ChangeSet {
  const a = linesOf(before);
  const b = linesOf(after);
  const runs = commonRuns(a, b);
  const specs: ChangeSpec[] = [];
  const change = (fromLine: number, toLine: number, fromB: number, toB: number, at: number) => {
    const removed = a.slice(fromLine, toLine).join("");
    const added = b.slice(fromB, toB).join("");
    const narrow = minimalChange(removed, added);
    if (narrow !== null) specs.push({ from: at + narrow.from, to: at + narrow.to, insert: narrow.insert });
  };
  if (runs === null) {
    const whole = minimalChange(before, after);
    return ChangeSet.of(whole === null ? [] : [whole], before.length);
  }
  let i = 0;
  let j = 0;
  const offsets: number[] = [0];
  for (const line of a) offsets.push((offsets[offsets.length - 1] ?? 0) + line.length);
  for (const [ri, rj, n] of [...runs, [a.length, b.length, 0] as [number, number, number]]) {
    if (ri > i || rj > j) change(i, ri, j, rj, offsets[i] ?? 0);
    i = ri + n;
    j = rj + n;
  }
  return ChangeSet.of(specs, before.length);
}

/** What taking an outside change into a session does. */
export interface Bridged {
  /** The edits to apply to the session's text now. */
  readonly apply: ChangeSet;
  /** What the session typed, now against the file's text: the new base's changes since. */
  readonly since: ChangeSet;
}

/**
 * Takes the file's new text `outside` into a session whose base was `base` and which has typed
 * `since` on it: the outside change moved over the session's edits, and the session's edits moved
 * onto the file. Applying `apply` to the session's text gives what applying `since` to `outside`
 * gives, which holds every insertion of both.
 */
export function bridge(base: string, outside: string, since: ChangeSet): Bridged {
  const change = textDiff(base, outside);
  // Where both inserted at one place, the file's insertion goes first: it is whole lines (a task
  // an agent added, a line another device wrote), so the session's typing after it stays on its
  // own line rather than running the file's line onto the end of what was typed.
  return { apply: change.map(since, true), since: since.map(change) };
}
