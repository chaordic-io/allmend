// SPDX-License-Identifier: AGPL-3.0-or-later
import type { ReactNode } from "react";
import { useIntl } from "react-intl";
import type { LinkRef, PlainDate, Priority, TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatDue, formatPlainDate, formatTime, GLYPHS } from "../format";
import { addDays, dueState } from "./dates";
import { describeRule } from "./recurrence";
import { RowMenu } from "./RowMenu";
import type { RowHold } from "./pressHold";
import { PRIORITIES, priorityClass } from "./priority";
import type { StatusPick } from "./statusPicks";
import { StatusChip, TaskStatusMenu } from "./StatusMenu";
import { TitleText } from "./TitleText";
import { descriptionText } from "./description";
import { PaperclipIcon } from "./TaskFileControls";
import { TaskEditBox, type TaskEdit } from "./TaskEditBox";
import { useOpenTaskNote } from "./titleLinks";
import { BlockedChip } from "./Blockers";
import { HoldChip } from "./Hold";
import { canRelease, canTake } from "./claims";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useRest } from "./rest";
import { isAgent, shownName } from "./assignees";
import { AgentGlyph } from "../agents/AgentMark";
import { inEditableText } from "../ui/contextMenu";
import type { Point } from "../ui/AnchoredPopover";

function initials(handle: string): string {
  return handle.slice(0, 2).toLocaleUpperCase();
}

/**
 * R-3.6.13, R-3.2.33: an assignee's avatar: a person's initials, an agent marked as one (the
 * `agent:` prefix) with its name in the tooltip.
 */
export function Avatar({ handle }: { readonly handle: string }) {
  const t = useT();
  if (!isAgent(handle))
    return (
      <span className="avatar" title={handle} aria-label={t("task.assignedTo", { name: handle })} role="img">
        {initials(handle)}
      </span>
    );
  const name = shownName(handle);
  return (
    <span className="avatar avatar--agent" title={t("tasks.assign.agent", { name })} aria-label={t("task.assignedToAgent", { name })} role="img">
      <AgentGlyph />
    </span>
  );
}

/** How a row sits in a list that shows nesting (R-3.6.67): a parent's chevron, or the space it takes. */
export type RowFold = { readonly kind: "leaf" } | { readonly kind: "parent"; readonly expanded: boolean; readonly onToggle: () => void };

/** What a row's hover and focus actions do (06 "Task views": date, status, priority, project, "…"; R-3.6.47). */
export interface RowActions {
  readonly onDate: () => void;
  /** A status menu's choice (R-3.6.57). */
  readonly onStatus: (pick: StatusPick) => void;
  readonly onPriority: (priority: Priority | null) => void;
  readonly onProject: () => void;
  readonly onOpenNote: () => void;
  /** "Copy link" (R-3.6.100). */
  readonly onCopyLink: () => void;
  readonly onPromote: () => void;
  readonly onDelete: () => void;
  /** "Take this" (R-3.6.70): offered on an open task nobody holds. */
  readonly onTake: () => void;
  /** "Release claim" (R-3.6.70): offered on a held task, whoever holds it. */
  readonly onRelease: () => void;
  /** "Complete all subtasks" (R-3.6.67): offered on a parent with open subtasks. */
  readonly onCompleteSubtasks?: (() => void) | undefined;
  /** "Give this to an agent" (R-3.6.85): offered on an open task. */
  readonly onGive?: (() => void) | undefined;
  /** "Add subtask" (R-3.6.158): offered on a task that counts as open (R-3.2.41). */
  readonly onAddSubtask?: (() => void) | undefined;
  /** "Link a note…" (R-3.6.159): a note picked into the task's `Context:` list. */
  readonly onLinkNote?: (() => void) | undefined;
  /** "New note for this task" (R-3.6.160): a note titled after it, linked into its `Context:` list, opened. */
  readonly onNewNote?: (() => void) | undefined;
  /** "Attach file…" (R-3.6.39): the system's file picker for the row. */
  readonly onAttachFile?: (() => void) | undefined;
  /** "Comment…" (R-3.6.164): the task's details, the focus in its "Add a comment" box. */
  readonly onComment?: (() => void) | undefined;
}

/**
 * Whether a row counts as open (R-3.2.41): its own checkbox open, and not closed with a done or
 * cancelled task above it (then it carries that task's completion, R-3.10.28).
 */
export const countsOpen = (row: TaskRow): boolean => row.status === "open" && row.done === null && row.cancelled === null;

/** R-3.6.13: a recurring task's chip: "↻ every Monday", the next instance's date in its tooltip. */
export function RecurrenceChip({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  if (row.recurrence === null) {
    if (!row.recurring) return null;
    // A rule the core couldn't read: the mark alone.
    return (
      <span className="chip chip--repeat" title={t("task.recurring")}>
        <span aria-hidden="true">{GLYPHS.repeat}</span>
        <span className="visually-hidden">{t("task.recurring")}</span>
      </span>
    );
  }
  const rule = describeRule(t, intl, row.recurrence);
  const next = row.recurrence.next;
  const tip = next === null ? t("task.repeats", { rule }) : t("task.repeatsNext", { rule, date: formatPlainDate(intl, next, dateFormat) });
  return (
    <span className="chip chip--repeat" title={tip}>
      <span aria-hidden="true">{GLYPHS.repeat}</span> <span aria-hidden="true">{rule}</span>
      <span className="visually-hidden">{tip}</span>
    </span>
  );
}

/**
 * One task row (06 "Task views"): checkbox, title (a click edits it in place, a click on one of
 * its links opens the link), due chip, repeat chip, status chip (R-3.6.57), a blocked task's
 * "Blocked by …" chip beside it (R-3.6.69), a held task's "Taken by …" or "Stale" chip
 * (R-3.6.70), priority colour
 * (R-3.6.59), place, assignees, and actions on hover or focus. A cancelled task is greyed and
 * struck through, and screen readers hear "Cancelled" with its title (R-3.6.58).
 */
export function TaskRowView({
  row,
  selected,
  hold,
  editing,
  onToggle,
  onOpen,
  onPrefetch,
  onSelect,
  onEdit,
  onSaveEdit,
  onCancelEdit,
  onEditDirty,
  onOpenLink,
  actions,
  statusOpen,
  onStatusOpenChange,
  moreOpen,
  moreAt = null,
  onMoreOpenChange,
  fold,
  breadcrumb = null,
  today,
  children,
}: {
  readonly row: TaskRow;
  readonly selected: boolean;
  /** While the pointer is down in the list, how the row's actions lay when it went down (R-3.6.47, ./pressHold.ts). */
  readonly hold?: RowHold | undefined;
  readonly editing: boolean;
  readonly onToggle: () => void;
  /** Opens the detail panel. */
  readonly onOpen: () => void;
  /** The pointer rests on what opens the detail panel: its details may be asked for ahead (R-3.6.154). */
  readonly onPrefetch?: (() => void) | undefined;
  readonly onSelect: () => void;
  /** Starts editing the title in place. */
  readonly onEdit: () => void;
  /** Writes what the edit box changed (R-3.6.167); resolves to whether it was written. */
  readonly onSaveEdit: (edit: TaskEdit) => Promise<boolean>;
  readonly onCancelEdit: () => void;
  /** Whether the edit box holds anything a cancel would discard. */
  readonly onEditDirty?: ((dirty: boolean) => void) | undefined;
  /** Opens a link of the title (R-3.6.13). */
  readonly onOpenLink: (link: LinkRef) => void;
  readonly actions: RowActions;
  /** The row's status menu is open as the list says (`s`, R-3.6.57); it opens on its own otherwise. */
  readonly statusOpen?: boolean;
  readonly onStatusOpenChange?: (open: boolean) => void;
  /** The row's "…" menu is open (a right-click on the row, or the menu key in the list, R-3.6.148). */
  readonly moreOpen: boolean;
  /** Where the right-click that opened it was: the menu opens there (R-3.6.157); null below its "…". */
  readonly moreAt?: Point | null;
  /** Its "…" menu opens or closes; `at`, the pointer's point, when a right-click opens it. */
  readonly onMoreOpenChange: (open: boolean, at?: Point) => void;
  /** In a list that shows nesting (R-3.6.67): the row's chevron, or its place; none elsewhere. */
  readonly fold?: RowFold | undefined;
  /** A subtask shown without its parent: the parent's title, shown as "in: <title>" (R-3.6.67). */
  readonly breadcrumb?: string | null;
  /**
   * The list's today, for the due chip and "Done today": a prop, not read here, so that the
   * memoised rows render again once the day changes.
   */
  readonly today: PlainDate;
  /** More below the meta line: a search hit's snippet (R-3.6.55). */
  readonly children?: ReactNode;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const done = row.status !== "open";
  const cancelled = row.status === "cancelled";
  const title = row.title;
  const openTaskNote = useOpenTaskNote();
  // Asked ahead only once the pointer rests on what opens the details (R-3.6.154).
  const prefetch = useRest(onPrefetch);
  // Edited in place, the row is the box adding a task shows, filled in (R-3.6.14, R-3.6.167);
  // what is under the row ("Add subtask"'s field) stays under it.
  if (editing)
    return (
      <div className="task task--editing">
        <div className="task__body">
          <TaskEditBox row={row} onSave={onSaveEdit} onCancel={onCancelEdit} onDirty={onEditDirty} />
          {children}
        </div>
      </div>
    );
  return (
    <div
      className={`task${selected ? " task--selected" : ""}${hold === undefined ? "" : ` task--hold-${hold}`}${done ? " task--done" : ""}${cancelled ? " task--cancelled" : ""}`}
      onMouseDown={onSelect}
      onContextMenu={(event) => {
        if (inEditableText(event.nativeEvent)) return;
        event.preventDefault();
        // Already open: the browser's own `contextmenu` that follows the menu key (it lands on the
        // menu's focused item) must not turn a key-opened menu into a mouse-opened one, or Escape
        // would leave the focus on the row's "…" instead of the list.
        if (moreOpen) return;
        // A right-click on the row opens its "…" menu (R-3.6.148), where the pointer is
        // (R-3.6.157); in its title being edited, the text field's own menu stays.
        onSelect();
        onMoreOpenChange(true, { x: event.clientX, y: event.clientY });
      }}
    >
      {fold?.kind === "parent" && (
        <button
          type="button"
          tabIndex={-1}
          className={`task__fold${fold.expanded ? " task__fold--open" : ""}`}
          aria-label={t(fold.expanded ? "task.collapse" : "task.expand", { title })}
          title={t(fold.expanded ? "task.collapseShort" : "task.expandShort")}
          onClick={fold.onToggle}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M6 4l4 4-4 4" />
          </svg>
        </button>
      )}
      {fold?.kind === "leaf" && <span className="task__fold task__fold--leaf" aria-hidden="true" />}
      <button
        type="button"
        role="checkbox"
        aria-checked={done}
        tabIndex={-1}
        className={`task__check${priorityClass(row.priority)}`}
        aria-label={t(done ? "task.reopen" : "task.complete", { title })}
        onClick={onToggle}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 8.5l2.5 2.5L12 5.5" />
        </svg>
      </button>
      <div className="task__body">
        {/* A click on the title edits the task, the space after the text included; a click on one
            of its links opens the link instead (R-3.6.13). The edit button lies under the text,
            across the whole title, so no link sits inside a button; its click, and a click on the
            text, reach this one handler. */}
        <div className="task__title" onClick={onEdit}>
          <button type="button" tabIndex={-1} className="task__title-edit" aria-label={t("task.editTitleOf", { title })} />
          <span className="task__title-text">
            {cancelled && <span className="visually-hidden">{t("task.cancelledPrefix")} </span>}
            <TitleText title={title} marks={row.title_marks} onLink={onOpenLink} place={row} onOpenNote={openTaskNote} />
          </span>
        </div>
        {/* The description's first line (R-3.6.167), small and muted; like the meta line, it opens
            the details. */}
        {row.description.length > 0 && (
          <div className="task__description" title={descriptionText(row.description)} onClick={onOpen}>
            {descriptionText(row.description)}
          </div>
        )}
        {/* The meta line opens the details, as Enter does: the title edits on click. */}
        <div className="task__meta" onClick={onOpen} {...prefetch}>
          {row.due !== null && <span className={`chip chip--due chip--${done ? "future" : dueState(row.due, today)}`}>{formatDue(intl, row.due, row.due_time, dateFormat)}</span>}
          <RecurrenceChip row={row} />
          <ProgressChip row={row} />
          <StatusChip row={row} />
          <BlockedChip row={row} />
          <HoldChip row={row} />
          <ClosedChip row={row} today={today} />
          {/* Its files (R-3.6.39): a paperclip and how many, said in words to assistive technology. */}
          {row.attachments > 0 && (
            <span className="chip chip--files" title={t("task.attachments", { count: row.attachments })}>
              <PaperclipIcon />
              <span aria-hidden="true">{row.attachments}</span>
              <span className="visually-hidden">{t("task.attachments", { count: row.attachments })}</span>
            </span>
          )}
          {row.priority !== null && <span className="visually-hidden">{t("task.priority", { p: row.priority })}</span>}
          {breadcrumb !== null && <span className="task__parent">{t("task.inParent", { title: breadcrumb })}</span>}
          <span className="task__place">{row.project === null ? t("task.from", { note: row.note_title }) : row.project.title}</span>
          {row.assignees.map((handle) => (
            <Avatar key={handle} handle={handle} />
          ))}
        </div>
        {children}
      </div>
      <div className="task__actions">
        <button type="button" tabIndex={-1} className="icon-button" aria-label={t("task.action.date", { title })} title={t("task.action.dateShort")} onClick={actions.onDate}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <rect x="4" y="5" width="16" height="15" rx="2" />
            <path d="M4 10h16M9 3v4M15 3v4" />
          </svg>
        </button>
        <TaskStatusMenu
          row={row}
          onPick={actions.onStatus}
          title={t("status.menuShort")}
          {...(statusOpen === undefined ? {} : { open: statusOpen })}
          {...(onStatusOpenChange === undefined ? {} : { onOpenChange: onStatusOpenChange })}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="12" cy="12" r="8" />
            <path d="M12 4a8 8 0 0 1 0 16z" />
          </svg>
        </TaskStatusMenu>
        <RowMenu
          label={t("task.action.priority", { title })}
          items={[
            ...PRIORITIES.map((p) => ({ key: p, label: t("priority.level", { p }), checked: row.priority === p, onSelect: () => {
                actions.onPriority(p);
              },
            })),
            { key: "none", label: t("priority.level", { p: "none" }), checked: row.priority === null, onSelect: () => {
                actions.onPriority(null);
              },
            },
          ]}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M6 21V4M6 4h11l-2 4 2 4H6" />
          </svg>
        </RowMenu>
        <button type="button" tabIndex={-1} className="icon-button" aria-label={t("task.action.project", { title })} title={t("task.action.projectShort")} onClick={actions.onProject}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M3 7h7l2 2h9v10H3z" />
          </svg>
        </button>
        <button type="button" tabIndex={-1} className="icon-button" aria-label={t("task.openDetails", { title })} title={t("task.openDetailsShort")} onClick={onOpen} {...prefetch}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M4 6h16M4 12h16M4 18h10" />
          </svg>
        </button>
        <RowMenu
          open={moreOpen}
          at={moreAt}
          onOpenChange={(open) => {
            onMoreOpenChange(open);
          }}
          label={t("task.action.more", { title })}
          items={[
            ...(actions.onAddSubtask !== undefined && countsOpen(row) ? [{ key: "addSubtask", label: t("task.addSubtask"), onSelect: actions.onAddSubtask }] : []),
            ...(canTake(row) ? [{ key: "take", label: t("task.take"), onSelect: actions.onTake }] : []),
            ...(canRelease(row) ? [{ key: "release", label: t("task.releaseClaim"), onSelect: actions.onRelease }] : []),
            ...(actions.onGive !== undefined && row.status === "open" ? [{ key: "give", label: t("give.action"), onSelect: actions.onGive }] : []),
            ...(actions.onAttachFile === undefined ? [] : [{ key: "attachFile", label: t("attach.button"), onSelect: actions.onAttachFile }]),
            ...(actions.onLinkNote === undefined ? [] : [{ key: "linkNote", label: t("taskNotes.link"), onSelect: actions.onLinkNote }]),
            ...(actions.onNewNote === undefined ? [] : [{ key: "newNote", label: t("taskNotes.new"), onSelect: actions.onNewNote }]),
            ...(actions.onComment === undefined ? [] : [{ key: "comment", label: t("comments.menu"), onSelect: actions.onComment }]),
            { key: "note", label: t("detail.openNote"), onSelect: actions.onOpenNote },
            { key: "copyLink", label: t("link.copy"), onSelect: actions.onCopyLink },
            ...(actions.onCompleteSubtasks !== undefined && row.progress !== null && row.progress.done < row.progress.total
              ? [{ key: "subtasks", label: t("task.completeSubtasks"), onSelect: actions.onCompleteSubtasks }]
              : []),
            { key: "promote", label: t("detail.promote"), onSelect: actions.onPromote },
            { key: "delete", label: t("task.delete"), danger: true, onSelect: actions.onDelete },
          ]}
        >
          <span aria-hidden="true">{GLYPHS.more}</span>
        </RowMenu>
      </div>
    </div>
  );
}

/** R-3.6.67: a parent's progress, "2/3": its done and cancelled direct subtasks of how many (R-3.2.32). */
export function ProgressChip({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const intl = useIntl();
  if (row.progress === null) return null;
  const { done, total } = row.progress;
  const said = t("task.progress", { done, total });
  return (
    <span className={`chip chip--progress${done === total ? " chip--progress-done" : ""}`} title={said}>
      <span aria-hidden="true">{[intl.formatNumber(done), intl.formatNumber(total)].join("/")}</span>
      <span className="visually-hidden">{said}</span>
    </span>
  );
}

/**
 * When a done or cancelled task was closed, on the device's clock (R-3.1.46, R-3.1.62): "Done
 * today 17:52", "Done yesterday", "Done Fri 20 Nov"; a cancelled task without a date says only
 * that it is cancelled.
 */
export function ClosedChip({ row, today }: { readonly row: TaskRow; readonly today: PlainDate }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const [date, time] = row.status === "done" ? [row.done, row.done_time] : row.status === "cancelled" ? [row.cancelled, row.cancelled_time] : [null, null];
  if (row.status === "cancelled" && date === null) return <span className="chip chip--cancelled">{t("task.cancelled")}</span>;
  if (date === null) return null;
  const day = date === today ? "today" : date === addDays(today, -1) ? "yesterday" : "other";
  const values = { day, date: formatPlainDate(intl, date, dateFormat), time: time === null ? "" : formatTime(intl, time) };
  const key = row.status === "done" ? (time === null ? "task.doneOn" : "task.doneAt") : time === null ? "task.cancelledOn" : "task.cancelledAt";
  return <span className={`chip chip--closed${row.status === "cancelled" ? " chip--cancelled" : ""}`}>{t(key, values)}</span>;
}
