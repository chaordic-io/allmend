// The preview card (R-3.6.97; docs/proposals/friendlier-linking.md §3.3): what a link points at,
// from the core's `link_preview`, below the chip or the link the cursor rests on. It never takes
// focus (its buttons are for the pointer; Mod+Enter opens from the keyboard), it stays while the
// pointer is over it, and it fetches nothing from the web (R-3.6.36).
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { LinkPreview, LinkRef, NotePath, PreviewPart, TaskRow, VaultId } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import type { CardAnchor } from "../editor/linkCard";
import { statusWords } from "../editor/linkChips";
import { formatDue, GLYPHS } from "../format";
import { BlockedChip } from "../tasks/Blockers";
import { HoldChip } from "../tasks/Hold";
import { StatusChip } from "../tasks/StatusMenu";
import { Avatar } from "../tasks/TaskRowView";
import { useLoad } from "../useLoad";
import { refOf } from "../tasks/useTaskActions";
import { useCopyLink } from "./copyLink";

/** The card's width (CSS `.link-card`), so it stays inside the window. */
const CARD_WIDTH = 320;
const GAP = 4;
/** The most a preview card takes: its title, folder and five lines. */
const CARD_HEIGHT = 220;

/** The window's size, in CSS pixels. */
export interface Viewport {
  readonly width: number;
  readonly height: number;
}

export const windowViewport = (): Viewport => ({ width: window.innerWidth, height: window.innerHeight });

/** Where a box goes, as CSS for a fixed box: its left edge, and its top or (above the anchor) its bottom edge. */
export type CardPlace = { readonly left: number; readonly top: number } | { readonly left: number; readonly bottom: number };

/**
 * Where the card (or the picker, `height` its most) goes: below the anchor, moved left to stay
 * inside the window; above it when it wouldn't fit below and there is more room above, as the
 * editor's own suggestions do (the cursor is often on the last lines in view).
 */
export function cardPosition(anchor: CardAnchor, viewport: Viewport, height: number = CARD_HEIGHT): CardPlace {
  const left = Math.max(GAP, Math.min(anchor.left, viewport.width - CARD_WIDTH - GAP));
  const below = viewport.height - anchor.bottom - GAP;
  const above = anchor.top - GAP;
  if (below < height && above > below) return { left, bottom: viewport.height - anchor.top + GAP };
  return { left, top: anchor.bottom + GAP };
}

function Line({ parts }: { readonly parts: readonly PreviewPart[] }) {
  return (
    <p className="link-card__line">
      {parts.map((part, i) => {
        switch (part.kind) {
          case "text":
            return <span key={i}>{part.text}</span>;
          case "link":
            return (
              <span key={i} className="mark-link">
                {part.text}
              </span>
            );
          case "embed":
            return (
              <span key={i} className="link-card__embed">
                {part.name}
              </span>
            );
        }
      })}
    </p>
  );
}

function Body({
  vault,
  preview,
  target,
  onOpen,
  onOpenNote,
}: {
  readonly vault: VaultId;
  readonly preview: LinkPreview | null;
  readonly target: string;
  readonly onOpen: () => void;
  readonly onOpenNote: ((row: TaskRow) => void) | undefined;
}) {
  const t = useT();
  const copyLink = useCopyLink();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const button = (label: string, open: () => void = onOpen) => (
    // A pointer's button: it never takes focus, so the editor keeps the cursor (WCAG 1.4.13).
    <button
      type="button"
      tabIndex={-1}
      className="link-card__open"
      onMouseDown={(event) => {
        event.preventDefault();
      }}
      onClick={open}
    >
      {label}
    </button>
  );
  if (preview === null) return <p className="link-card__missing">{t("link.chip.missing", { target })}</p>;
  switch (preview.kind) {
    case "note":
      return (
        <>
          <p className="link-card__title">{preview.title}</p>
          {preview.folder !== null && <p className="link-card__folder">{preview.folder}</p>}
          {preview.lines.map((parts, i) => (
            <Line key={i} parts={parts} />
          ))}
          <span className="link-card__actions">
            {button(t("link.card.open"))}
            {/* "Copy link" (R-3.6.100). */}
            {button(t("link.copy"), () => {
              copyLink({ kind: "note", vault, path: preview.path });
            })}
          </span>
        </>
      );
    case "task": {
      const row = preview.task.task;
      // Its state in words after the title, as the chip's name says it (R-3.6.96): the box is drawn only.
      const closed = statusWords(row.status, t).map((word) => `, ${word}`).join("");
      return (
        <>
          <p className="link-card__title">
            <span className={`cm-link-chip__check cm-link-chip__check--${row.status}`} aria-hidden="true" />
            {row.title}
            {closed !== "" && <span className="visually-hidden">{closed}</span>}
          </p>
          <div className="link-card__meta">
            {row.due !== null && <span className="chip chip--due">{formatDue(intl, row.due, row.due_time, preference)}</span>}
            <StatusChip row={row} />
            <BlockedChip row={row} />
            <HoldChip row={row} />
            {row.priority !== null && <span className="chip">{t("priority.level", { p: row.priority })}</span>}
            {row.assignees.map((handle) => (
              <Avatar key={handle} handle={handle} />
            ))}
          </div>
          <p className="link-card__folder">{[row.project?.title, t("task.from", { note: row.note_title })].filter((s) => s !== undefined).join(GLYPHS.separator)}</p>
          {/* Beside a task list, "Open" opens its details and "Open note" its note at its line; in a
              note, where no details panel is, its note at its line, as Ctrl/Cmd+click does
              (R-3.6.97; decision 2026-11-27-ctrl-click-on-a-task-link-…). */}
          <span className="link-card__actions">
            {onOpenNote === undefined ? (
              button(t("detail.openNote"))
            ) : (
              <>
                {button(t("link.card.open"))}
                {button(t("detail.openNote"), () => {
                  onOpenNote(row);
                })}
              </>
            )}
            {button(t("link.copy"), () => {
              copyLink({ kind: "task", task: refOf(row) });
            })}
          </span>
        </>
      );
    }
    case "file":
      return (
        <>
          <p className="link-card__title">{preview.path.split("/").at(-1) ?? preview.path}</p>
          <p className="link-card__folder">{preview.path}</p>
          {button(t("link.card.open"))}
        </>
      );
    case "web":
      return (
        <>
          <p className="link-card__address">{preview.address}</p>
          {button(t("link.card.openBrowser"))}
        </>
      );
  }
}

/**
 * The card for `link`, written in `from`, below `anchor`. `onOpen` opens the link as Ctrl/Cmd+click
 * does; `onPointer` says when the pointer enters or leaves it, so the host keeps it open meanwhile.
 * Key it by the link, so a new link starts empty instead of showing the last one's preview.
 */
export function LinkCard({
  vault,
  from,
  link,
  anchor,
  onOpen,
  onOpenNote,
  onPointer,
}: {
  readonly vault: VaultId;
  readonly from: NotePath;
  readonly link: LinkRef;
  readonly anchor: CardAnchor;
  readonly onOpen: () => void;
  /** Beside a task list: a task's card opens its details with "Open" and its note with "Open note". */
  readonly onOpenNote?: (row: TaskRow) => void;
  readonly onPointer: (over: boolean) => void;
}) {
  const core = useCore();
  const t = useT();
  const preview = useLoad(() => core.linkPreview(vault, from, { ...link, heading: null }), [core, vault, from, link.kind, link.syntax, link.target]);
  // Nothing until the preview comes: a card that fills in after showing would flicker; an error shows no card.
  if (preview.status !== "ready") return null;
  const place = cardPosition(anchor, windowViewport());
  return (
    <div
      className="link-card"
      role="group"
      aria-label={t("link.card.label", { target: link.target })}
      style={place}
      onMouseEnter={() => {
        onPointer(true);
      }}
      onMouseLeave={() => {
        onPointer(false);
      }}
      // Over a task title (a portal in its tree): a click on the card never edits the title.
      onClick={(event) => {
        event.stopPropagation();
      }}
    >
      <Body vault={vault} preview={preview.value} target={link.target} onOpen={onOpen} onOpenNote={onOpenNote} />
    </div>
  );
}
