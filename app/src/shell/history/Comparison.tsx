// SPDX-License-Identifier: AGPL-3.0-or-later
// Two versions compared line by line, as the core compares them (`DiffLine`): a version and the
// current text (R-3.6.112), or the two versions of a sync tool's conflict (R-3.6.142).
import type { DiffLine } from "../../core/types";

/** The sign before a compared line, drawn only: screen readers hear where the line is in words. */
const SIGNS = { same: "\u2002\u2002", removed: "\u2212\u2002", added: "+\u2002" } as const;

/** What a comparison calls its two sides, in the words of where it is shown. */
export interface ComparisonLabels {
  /** Shown instead when every line is in both. */
  readonly same: string;
  /** The legend of lines only in the first version (`removed`). */
  readonly removed: string;
  /** The legend of lines only in the second (`added`). */
  readonly added: string;
  /** A line only in the first, for screen readers. */
  readonly removedLine: (line: string) => string;
  /** A line only in the second, for screen readers. */
  readonly addedLine: (line: string) => string;
}

/** The comparison's lines, each marked for screen readers as well as by colour, sign and weight. */
export function Comparison({ lines, labels }: { readonly lines: readonly DiffLine[]; readonly labels: ComparisonLabels }) {
  if (lines.every((l) => l.kind === "same")) return <p className="detail__empty">{labels.same}</p>;
  return (
    <>
      <p className="history__legend">
        <span className="history__diff history__diff--removed">{labels.removed}</span>
        <span className="history__diff history__diff--added">{labels.added}</span>
      </p>
      <ol className="history__compare">
        {lines.map((line, i) =>
          // Lines have no id; a comparison never changes while shown.
          line.kind === "same" ? (
            <li key={i} className="history__diff history__diff--same">
              <span aria-hidden="true">{SIGNS.same}</span>
              {line.text}
            </li>
          ) : (
            <li key={i} className={`history__diff history__diff--${line.kind}`}>
              <span className="visually-hidden">{line.kind === "removed" ? labels.removedLine(line.text) : labels.addedLine(line.text)}</span>
              <span aria-hidden="true">
                {SIGNS[line.kind]}
                {line.text}
              </span>
            </li>
          ),
        )}
      </ol>
    </>
  );
}
