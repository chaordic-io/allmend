import { useIntl } from "react-intl";
import type { PlainDate, TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatDue, formatPlainDate, formatTime, GLYPHS } from "../format";
import { addDays, dueState, localDate } from "./dates";
import { describeRule } from "./recurrence";
import { RowMenu } from "./RowMenu";
import { TitleText } from "./TitleText";
import { useDateFormat } from "../../i18n/I18nProvider";

function initials(handle: string): string {
  return handle.slice(0, 2).toLocaleUpperCase();
}

/** What a row's hover and focus actions do (06 "Task views": date, priority, project, "…"). */
export interface RowActions {
  readonly onDate: () => void;
  readonly onPriority: (priority: 1 | 2 | 3 | 4 | null) => void;
  readonly onProject: () => void;
  readonly onOpenNote: () => void;
  readonly onPromote: () => void;
  readonly onDelete: () => void;
}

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
 * One task row (06 "Task views"): checkbox, title (a click edits it in place), due chip,
 * repeat chip, priority colour, place, assignees, and actions on hover or focus.
 */
export function TaskRowView({
  row,
  selected,
  editing,
  onToggle,
  onOpen,
  onSelect,
  onEdit,
  onRename,
  onCancelEdit,
  actions,
}: {
  readonly row: TaskRow;
  readonly selected: boolean;
  readonly editing: boolean;
  readonly onToggle: () => void;
  /** Opens the detail panel. */
  readonly onOpen: () => void;
  readonly onSelect: () => void;
  /** Starts editing the title in place. */
  readonly onEdit: () => void;
  readonly onRename: (title: string) => void;
  readonly onCancelEdit: () => void;
  readonly actions: RowActions;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const done = row.status !== "open";
  const today = localDate(new Date());
  const title = row.title;
  return (
    <div className={`task${selected ? " task--selected" : ""}${done ? " task--done" : ""}`} onMouseDown={onSelect}>
      <button
        type="button"
        role="checkbox"
        aria-checked={done}
        tabIndex={-1}
        className={`task__check${row.priority === null ? "" : ` task__check--p${String(row.priority)}`}`}
        aria-label={t(done ? "task.reopen" : "task.complete", { title })}
        onClick={onToggle}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 8.5l2.5 2.5L12 5.5" />
        </svg>
      </button>
      <div className="task__body">
        {editing ? (
          <input
            className="task__edit"
            aria-label={t("task.editTitle")}
            defaultValue={title}
            // Focus moves into the field the user just asked to edit.
            ref={(field) => {
              field?.focus();
            }}
            onKeyDown={(event) => {
              event.stopPropagation();
              if (event.key === "Enter") onRename(event.currentTarget.value);
              if (event.key === "Escape") onCancelEdit();
            }}
            onBlur={onCancelEdit}
          />
        ) : (
          <button type="button" tabIndex={-1} className="task__title" aria-label={t("task.editTitleOf", { title })} onClick={onEdit}>
            <TitleText title={title} marks={row.title_marks} />
          </button>
        )}
        {/* The meta line opens the details, as Enter does: the title edits on click. */}
        <div className="task__meta" onClick={onOpen}>
          {row.due !== null && <span className={`chip chip--due chip--${done ? "future" : dueState(row.due, today)}`}>{formatDue(intl, row.due, row.due_time, dateFormat)}</span>}
          <RecurrenceChip row={row} />
          <ClosedChip row={row} today={today} />
          {row.priority !== null && <span className="visually-hidden">{t("task.priority", { p: row.priority })}</span>}
          <span className="task__place">{row.project === null ? t("task.from", { note: row.note_title }) : row.project.title}</span>
          {row.assignees.map((handle) => (
            <span key={handle} className="avatar" title={handle} aria-label={t("task.assignedTo", { name: handle })} role="img">
              {initials(handle)}
            </span>
          ))}
        </div>
      </div>
      <div className="task__actions">
        <button type="button" tabIndex={-1} className="icon-button" aria-label={t("task.action.date", { title })} title={t("task.action.dateShort")} onClick={actions.onDate}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <rect x="4" y="5" width="16" height="15" rx="2" />
            <path d="M4 10h16M9 3v4M15 3v4" />
          </svg>
        </button>
        <RowMenu
          label={t("task.action.priority", { title })}
          items={[
            ...([1, 2, 3, 4] as const).map((p) => ({ key: `p${String(p)}`, label: t("task.priority", { p }), checked: row.priority === p, onSelect: () => {
                actions.onPriority(p);
              },
            })),
            { key: "none", label: t("task.noPriority"), checked: row.priority === null, onSelect: () => {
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
        <button type="button" tabIndex={-1} className="icon-button" aria-label={t("task.openDetails", { title })} title={t("task.openDetailsShort")} onClick={onOpen}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M4 6h16M4 12h16M4 18h10" />
          </svg>
        </button>
        <RowMenu
          label={t("task.action.more", { title })}
          items={[
            { key: "note", label: t("detail.openNote"), onSelect: actions.onOpenNote },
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
