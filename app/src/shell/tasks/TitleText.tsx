import { OffsetMap } from "../../core/spans";
import type { LinkRef, TitleMark } from "../../core/types";
import { useT } from "../../i18n/useT";
import { openableLink } from "./titleLinks";

/**
 * A task title with its links and tags shown as the core marked them: a link shows its target
 * without the brackets, a tag keeps its `#`. Marks that overlap or fall outside the title are
 * ignored rather than trusted. With `onLink`, each link that opens is a real link (R-3.6.13): a
 * click on it, Ctrl/Cmd+click included, calls `onLink` and goes no further, so the title around
 * it still edits on a click. Without it (the detail panel, print), links are marked text.
 */
export function TitleText({ title, marks, onLink }: { readonly title: string; readonly marks: readonly TitleMark[]; readonly onLink?: (link: LinkRef) => void }) {
  const t = useT();
  const map = new OffsetMap(title);
  const parts: React.ReactNode[] = [];
  let at = 0;
  const sorted = [...marks].sort((a, b) => a.span.start - b.span.start);
  for (const mark of sorted) {
    const { from, to } = map.range(mark.span);
    if (from < at || to <= from) continue;
    if (from > at) parts.push(title.slice(at, from));
    const text = mark.kind === "link" ? mark.target : title.slice(from, to);
    const link = onLink === undefined ? null : openableLink(mark);
    if (link !== null && onLink !== undefined) {
      parts.push(
        <a
          key={from}
          className="mark-link mark-link--open"
          // A web address is its own href (copy link, a middle click in a browser); the others
          // open in the app, so they have none and are links by role.
          {...(link.kind === "external" ? { href: link.target, target: "_blank", rel: "noopener noreferrer" } : { role: "link" })}
          // The row's own keys open it (Mod+Enter); Tab stays on the list.
          tabIndex={-1}
          title={t("task.openLink", { target: mark.target })}
          onClick={(event) => {
            event.preventDefault();
            event.stopPropagation();
            onLink(link);
          }}
        >
          {text}
        </a>,
      );
    } else {
      parts.push(
        <span key={from} className={mark.kind === "link" ? "mark-link" : "mark-tag"}>
          {text}
        </span>,
      );
    }
    at = to;
  }
  if (at < title.length) parts.push(title.slice(at));
  return <>{parts}</>;
}
