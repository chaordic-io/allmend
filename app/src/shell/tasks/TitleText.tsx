import { OffsetMap } from "../../core/spans";
import type { TitleMark } from "../../core/types";

/**
 * A task title with its links and tags shown as the core marked them: a link shows its target
 * without the brackets, a tag keeps its `#`. Marks that overlap or fall outside the title are
 * ignored rather than trusted.
 */
export function TitleText({ title, marks }: { readonly title: string; readonly marks: readonly TitleMark[] }) {
  const map = new OffsetMap(title);
  const parts: React.ReactNode[] = [];
  let at = 0;
  const sorted = [...marks].sort((a, b) => a.span.start - b.span.start);
  for (const mark of sorted) {
    const { from, to } = map.range(mark.span);
    if (from < at || to <= from) continue;
    if (from > at) parts.push(title.slice(at, from));
    parts.push(
      <span key={from} className={mark.kind === "link" ? "mark-link" : "mark-tag"}>
        {mark.kind === "link" ? mark.target : title.slice(from, to)}
      </span>,
    );
    at = to;
  }
  if (at < title.length) parts.push(title.slice(at));
  return <>{parts}</>;
}
