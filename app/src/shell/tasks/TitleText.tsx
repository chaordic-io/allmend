// SPDX-License-Identifier: AGPL-3.0-or-later
import { createPortal } from "react-dom";
import { OffsetMap } from "../../core/spans";
import type { LinkRef, NotePath, TaskRow, TitleMark, VaultId } from "../../core/types";
import { useList, useT } from "../../i18n/useT";
import { chipView, linkKey, type ChipView } from "../editor/linkChips";
import { LinkCard } from "../links/LinkCard";
import { useHoverCard } from "../links/useHoverCard";
import { useTitleLinkState } from "./titleChips";
import { openableLink } from "./titleLinks";

/** A chip's parts, as the editor's chip draws them (linkChips.ts `LinkChipWidget`): icon or box, text, marks. */
export function ChipParts({ view }: { readonly view: ChipView }) {
  return (
    <>
      <span className={view.check === null ? "cm-link-chip__icon" : `cm-link-chip__check cm-link-chip__check--${view.check}`} aria-hidden="true" />
      <span className="cm-link-chip__text" aria-hidden="true">
        {view.text}
      </span>
      {view.marks.map((mark) => (
        <span key={mark} className="cm-link-chip__mark" aria-hidden="true">
          {mark}
        </span>
      ))}
    </>
  );
}

/** Where the title is written, for its links' states and preview cards. */
export interface TitlePlace {
  readonly vault: VaultId;
  readonly path: NotePath;
}

/**
 * A task title with its links and tags shown as the core marked them. Marks that overlap or fall
 * outside the title are ignored rather than trusted. With `onLink` (a list's row, the detail
 * panel), each link is a chip as in the editor (R-3.6.96): its text, else what it points at (the
 * list's `linkStates`, ./titleChips.tsx), a task's box and state; each one that opens is a real
 * link (R-3.6.13): a click on it, Ctrl/Cmd+click included, calls `onLink` and goes no further, so
 * the title around it still edits on a click, and a hover shows its preview card (R-3.6.97). In
 * rows the chips are left out of Tab (the row's keys, Mod+Enter, open them); with `focusable`
 * (the detail panel) they are reached by Tab and show the card on focus. Without `onLink`
 * (print), a link is marked text naming its target, a tag keeps its `#`.
 */
export function TitleText({
  title,
  marks,
  onLink,
  place,
  focusable = false,
  onOpenNote,
}: {
  readonly title: string;
  readonly marks: readonly TitleMark[];
  readonly onLink?: (link: LinkRef) => void;
  readonly place?: TitlePlace;
  readonly focusable?: boolean;
  /** A task card's "Open note" (its details open with "Open"). */
  readonly onOpenNote?: (row: TaskRow) => void;
}) {
  const t = useT();
  const list = useList();
  const stateOf = useTitleLinkState();
  const hover = useHoverCard<"hover" | "focus">();
  const map = new OffsetMap(title);
  const parts: React.ReactNode[] = [];
  let at = 0;
  const sorted = [...marks].sort((a, b) => a.span.start - b.span.start);
  for (const mark of sorted) {
    const { from, to } = map.range(mark.span);
    if (from < at || to <= from) continue;
    if (from > at) parts.push(title.slice(at, from));
    if (mark.kind === "link" && mark.link !== undefined && onLink !== undefined) {
      const view = chipView({ link: mark.link, heading: mark.heading ?? null, text: mark.text ?? null }, place === undefined ? undefined : stateOf(place.vault, place.path, mark), t, list);
      const chipClass = `cm-link-chip cm-link-chip--${view.kind}`;
      const link = openableLink(mark);
      if (link === null) {
        // A link that opens nothing here (`mailto:`): its chip, not a link.
        parts.push(
          <span key={from} className={`mark-link ${chipClass}`} role="img" aria-label={view.label} title={view.text}>
            <ChipParts view={view} />
          </span>,
        );
      } else {
        parts.push(
          <a
            key={from}
            className={`mark-link mark-link--open ${chipClass}`}
            // A web address is its own href (copy link, a middle click in a browser); the others
            // open in the app, so they have none and are links by role.
            {...(link.kind === "external" ? { href: link.target, target: "_blank", rel: "noopener noreferrer" } : { role: "link" })}
            aria-label={view.label}
            // In a row, the row's own keys open it (Mod+Enter); Tab stays on the list.
            tabIndex={focusable ? 0 : -1}
            title={t("task.openLink", { target: mark.target })}
            onClick={(event) => {
              event.preventDefault();
              event.stopPropagation();
              // Opening: no card comes after it.
              hover.leave("hover");
              hover.setCard(null);
              onLink(link);
            }}
            {...(place === undefined
              ? {}
              : {
                  onMouseEnter: (event: React.MouseEvent<HTMLElement>) => {
                    hover.hover(link, event.currentTarget, "hover");
                  },
                  onMouseLeave: () => {
                    hover.leave("hover");
                  },
                  ...(focusable
                    ? {
                        onFocus: (event: React.FocusEvent<HTMLElement>) => {
                          const box = event.currentTarget.getBoundingClientRect();
                          hover.setCard({ link, anchor: { left: box.left, top: box.top, bottom: box.bottom }, source: "focus" });
                        },
                        onBlur: () => {
                          hover.leave("focus");
                        },
                        onKeyDown: (event: React.KeyboardEvent) => {
                          // Escape closes the card, and only the card (WCAG 1.4.13).
                          if (event.key === "Escape" && hover.close()) event.stopPropagation();
                        },
                      }
                    : {}),
                })}
          >
            <ChipParts view={view} />
          </a>,
        );
      }
    } else {
      parts.push(
        <span key={from} className={mark.kind === "link" ? "mark-link" : "mark-tag"}>
          {mark.kind === "link" ? mark.target : title.slice(from, to)}
        </span>,
      );
    }
    at = to;
  }
  if (at < title.length) parts.push(title.slice(at));
  const card = hover.card;
  return (
    <>
      {parts}
      {card !== null &&
        place !== undefined &&
        onLink !== undefined &&
        createPortal(
          <LinkCard
            key={linkKey(card.link)}
            vault={place.vault}
            from={place.path}
            link={card.link}
            anchor={card.anchor}
            onOpen={() => {
              hover.setCard(null);
              onLink(card.link);
            }}
            {...(onOpenNote === undefined
              ? {}
              : {
                  onOpenNote: (row: TaskRow) => {
                    hover.setCard(null);
                    onOpenNote(row);
                  },
                })}
            onClose={() => {
              hover.setCard(null);
            }}
            onPointer={hover.pointer}
          />,
          document.body,
        )}
    </>
  );
}
