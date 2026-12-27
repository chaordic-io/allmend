// SPDX-License-Identifier: AGPL-3.0-or-later
// 06 "Editable detail panel": every field of a task, each saving as it changes (§Q9) through the
// core's ops (`set_title`, `set_due`, `set_status`, `set_priority`, `set_project`, `set_repeat`, `update_task`,
// `set_description`), so nothing here writes markdown. Undo is the Changes feed's.
import { useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import type { DateValueText, FieldChange, Op, PlainDate, RuleNth, RuleRepeat, RuleWeekday, TaskDetail, TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useWeekStart } from "../AppState";
import { DatePicker } from "../datepicker/DatePicker";
import { formatDateValue, GLYPHS, handle } from "../format";
import { localDate } from "./dates";
import { describeRule, RULE_WEEK, weekdayName } from "./recurrence";
import { ProjectDialog } from "./TaskDialogs";
import { refOf, useChooseStatus } from "./useTaskActions";
import { PRIORITIES, priorityOf } from "./priority";
import { currentPick } from "./statusPicks";
import { TaskStatusMenu, useStatusLabel } from "./StatusMenu";
import { TitleInput } from "./TitleInput";
import { useTitleProject } from "./titleProject";
import { useReportError } from "../CoreErrorMessage";
import { AssigneePicker } from "../people/AssigneePicker";

type Apply = (row: TaskRow, ops: readonly Op[]) => Promise<unknown>;

/** A field's value as typed, reset whenever the saved value changes (the panel reloads after a write). */
function useSynced<T>(saved: T): [T, (value: T) => void] {
  const key = JSON.stringify(saved);
  const [state, setState] = useState({ key, value: saved });
  // A new saved value replaces what was typed, during render (no effect, no extra paint).
  if (state.key !== key) setState({ key, value: saved });
  return [state.key === key ? state.value : saved, (value) => {
    setState({ key, value });
  }];
}

/** A date field of the detail panel (R-3.6.17): the app's own date picker, saving each date as it
 * is picked, or typed and left; an emptied field saves no date. */
function DateField({
  id,
  label,
  value,
  vault,
  onSave,
}: {
  readonly id?: string;
  readonly label?: string;
  readonly value: string;
  readonly vault: string;
  readonly onSave: (value: string) => void;
}) {
  const weekStart = useWeekStart(vault);
  return (
    <DatePicker
      {...(id === undefined ? {} : { id })}
      {...(label === undefined ? {} : { label })}
      value={value === "" ? null : (value as PlainDate)}
      weekStart={weekStart}
      onChange={(next) => {
        const text = next ?? "";
        if (text !== value) onSave(text);
      }}
    />
  );
}

/** Replaces every token of `key` with `values`, in order (`@assign`, `@remind`). */
const replaceAll = (key: string, values: readonly string[]): FieldChange[] => [{ kind: "remove", key }, ...values.map((value) => ({ kind: "add" as const, key, value }))];

const WEEKDAY_OF_DATE: readonly RuleWeekday[] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

const NTHS: readonly RuleNth[] = ["first", "second", "third", "fourth", "last"];

/** A month rule: on a day, the last day or an ordinal weekday of every `every`th month (R-3.1.32). */
type MonthRepeat = Extract<RuleRepeat, { kind: "month_on" | "month_last" | "month_weekday" }>;
type MonthPosition = "day" | "last" | "weekday";

const isMonthly = (repeat: RuleRepeat): repeat is MonthRepeat => repeat.kind === "month_on" || repeat.kind === "month_last" || repeat.kind === "month_weekday";

/** The repeat control's choice for a rule: the month rules share one ("Monthly or every few months"). */
const choiceOf = (repeat: RuleRepeat): RuleRepeat["kind"] => (isMonthly(repeat) ? "month_on" : repeat.kind);

const positionOf = (repeat: MonthRepeat): MonthPosition => (repeat.kind === "month_on" ? "day" : repeat.kind === "month_last" ? "last" : "weekday");

/** A month rule at `position`, every `every` months, taken from the task's due date (or today). */
function monthRule(position: MonthPosition, every: number, from: PlainDate): MonthRepeat {
  const d = new Date(`${from}T00:00:00Z`);
  switch (position) {
    case "day":
      return { kind: "month_on", every, day: d.getUTCDate() };
    case "last":
      return { kind: "month_last", every };
    case "weekday":
      // The date's own place among the month's weekdays: the 5th is the last.
      return { kind: "month_weekday", every, nth: NTHS[Math.min(Math.floor((d.getUTCDate() - 1) / 7), 4)] ?? "first", day: WEEKDAY_OF_DATE[d.getUTCDay()] ?? "mon" };
  }
}

/** A first rule of a kind picked in the repeat control, taken from the task's due date (or today). */
function startRule(kind: RuleRepeat["kind"], from: PlainDate): RuleRepeat {
  const d = new Date(`${from}T00:00:00Z`);
  switch (kind) {
    case "day":
    case "weekday":
      return { kind };
    case "weekdays":
      return { kind, days: [WEEKDAY_OF_DATE[d.getUTCDay()] ?? "mon"] };
    case "interval":
      return { kind, n: 2, unit: "week" };
    case "month_on":
      return monthRule("day", 1, from);
    case "month_last":
      return monthRule("last", 1, from);
    case "month_weekday":
      return monthRule("weekday", 1, from);
    case "year_on":
      return { kind, month: d.getUTCMonth() + 1, day: d.getUTCDate() };
  }
}

function RepeatField({ row, apply }: { readonly row: TaskRow; readonly apply: Apply }) {
  const t = useT();
  const intl = useIntl();
  const id = useId();
  const recurrence = row.recurrence;
  const from = row.due ?? localDate(new Date());
  const [count, setCount] = useSynced(recurrence?.repeat.kind === "interval" ? recurrence.repeat.n : 2);
  const [monthDay, setMonthDay] = useSynced(recurrence?.repeat.kind === "month_on" ? recurrence.repeat.day : 1);
  const [months, setMonths] = useSynced(recurrence !== null && isMonthly(recurrence.repeat) ? recurrence.repeat.every : 1);
  const save = (repeat: RuleRepeat | null, fromCompletion = recurrence?.from_completion ?? false) =>
    void apply(row, [{ kind: "set_repeat", task: refOf(row), repeat, from_completion: fromCompletion }]);
  const repeat = recurrence?.repeat ?? null;
  return (
    <div className="field-stack">
      <select
        id={id}
        aria-label={t("detail.repeat")}
        value={repeat === null ? "none" : choiceOf(repeat)}
        onChange={(event) => {
          const kind = event.target.value;
          save(kind === "none" ? null : startRule(kind as RuleRepeat["kind"], from));
        }}
      >
        <option value="none">{t("detail.repeat.none")}</option>
        <option value="day">{t("rule.day")}</option>
        <option value="weekday">{t("rule.weekday")}</option>
        <option value="weekdays">{t("detail.repeat.weekdays")}</option>
        <option value="interval">{t("detail.repeat.interval")}</option>
        <option value="month_on">{t("detail.repeat.monthOn")}</option>
        <option value="year_on">{t("detail.repeat.yearOn")}</option>
      </select>
      {repeat?.kind === "weekdays" && (
        <div className="weekdays" role="group" aria-label={t("detail.repeat.weekdays")}>
          {RULE_WEEK.map((day) => {
            const on = repeat.days.includes(day);
            return (
              <button
                key={day}
                type="button"
                className="weekdays__day"
                aria-pressed={on}
                // The last day stays: a weekly rule needs one.
                disabled={on && repeat.days.length === 1}
                onClick={() => {
                  save({ kind: "weekdays", days: on ? repeat.days.filter((d) => d !== day) : [...repeat.days, day] });
                }}
              >
                {weekdayName(intl, day)}
              </button>
            );
          })}
        </div>
      )}
      {repeat?.kind === "interval" && (
        <div className="field-row">
          <input
            type="number"
            min={1}
            className="field-number"
            aria-label={t("detail.repeat.count")}
            value={count}
            onChange={(event) => {
              setCount(Number(event.target.value));
            }}
            onBlur={() => {
              if (Number.isInteger(count) && count >= 1 && count !== repeat.n) save({ ...repeat, n: count });
            }}
          />
          <select
            aria-label={t("detail.repeat.unitLabel")}
            value={repeat.unit}
            onChange={(event) => {
              // The count as shown, typed or saved: the unit's labels already use it.
              const n = Number.isInteger(count) && count >= 1 ? count : repeat.n;
              save({ ...repeat, n, unit: event.target.value as typeof repeat.unit });
            }}
          >
            {(["day", "week", "month", "year"] as const).map((unit) => (
              <option key={unit} value={unit}>
                {t("detail.repeat.unit", { unit, n: count })}
              </option>
            ))}
          </select>
        </div>
      )}
      {repeat !== null && isMonthly(repeat) && (
        <>
          <div className="field-row">
            <input
              type="number"
              min={1}
              max={9999}
              className="field-number"
              aria-label={t("detail.repeat.monthEvery")}
              value={months}
              onChange={(event) => {
                setMonths(Number(event.target.value));
              }}
              onBlur={() => {
                if (Number.isInteger(months) && months >= 1 && months <= 9999 && months !== repeat.every) save({ ...repeat, every: months });
              }}
            />
            <span>{t("detail.repeat.unit", { unit: "month", n: months })}</span>
          </div>
          <select
            aria-label={t("detail.repeat.monthPosition")}
            value={positionOf(repeat)}
            onChange={(event) => {
              save(monthRule(event.target.value as MonthPosition, repeat.every, from));
            }}
          >
            {(["day", "last", "weekday"] as const).map((position) => (
              <option key={position} value={position}>
                {t("detail.repeat.position", { position })}
              </option>
            ))}
          </select>
        </>
      )}
      {repeat?.kind === "month_on" && (
        <input
          type="number"
          min={1}
          max={31}
          className="field-number"
          aria-label={t("detail.repeat.monthDay")}
          value={monthDay}
          onChange={(event) => {
            setMonthDay(Number(event.target.value));
          }}
          onBlur={() => {
            if (Number.isInteger(monthDay) && monthDay >= 1 && monthDay <= 31 && monthDay !== repeat.day) save({ ...repeat, day: monthDay });
          }}
        />
      )}
      {repeat?.kind === "month_weekday" && (
        <div className="field-row">
          <select
            aria-label={t("detail.repeat.nth")}
            value={repeat.nth}
            onChange={(event) => {
              save({ ...repeat, nth: event.target.value as RuleNth });
            }}
          >
            {NTHS.map((nth) => (
              <option key={nth} value={nth}>
                {t("detail.repeat.nthOption", { nth })}
              </option>
            ))}
          </select>
          <select
            aria-label={t("detail.repeat.weekdayLabel")}
            value={repeat.day}
            onChange={(event) => {
              save({ ...repeat, day: event.target.value as RuleWeekday });
            }}
          >
            {RULE_WEEK.map((day) => (
              <option key={day} value={day}>
                {weekdayName(intl, day)}
              </option>
            ))}
          </select>
        </div>
      )}
      {repeat?.kind === "year_on" && (
        <DateField
          label={t("detail.repeat.yearDate")}
          vault={row.vault}
          // Any year: only the month and day are the rule's.
          value={`2024-${String(repeat.month).padStart(2, "0")}-${String(repeat.day).padStart(2, "0")}`}
          onSave={(value) => {
            const [, month, day] = value.split("-").map(Number);
            if (month !== undefined && day !== undefined && !Number.isNaN(month) && !Number.isNaN(day) && (month !== repeat.month || day !== repeat.day)) save({ kind: "year_on", month, day });
          }}
        />
      )}
      {repeat !== null && (
        <label className="field-check">
          <input
            type="checkbox"
            checked={recurrence?.from_completion ?? false}
            onChange={(event) => {
              save(repeat, event.target.checked);
            }}
          />
          {t("detail.repeat.fromCompletion")}
        </label>
      )}
      {recurrence !== null && <span className="field-hint">{describeRule(t, intl, recurrence)}</span>}
    </div>
  );
}

function ListField({
  values,
  render,
  removeLabel,
  onChange,
  children,
}: {
  readonly values: readonly string[];
  readonly render: (value: string) => string;
  readonly removeLabel: (shown: string) => string;
  readonly onChange: (values: readonly string[]) => void;
  readonly children: React.ReactNode;
}) {
  return (
    <div className="field-stack">
      {values.length > 0 && (
        <ul className="field-chips">
          {values.map((value, i) => (
            <li key={`${value}:${String(i)}`} className="chip">
              {render(value)}
              <button
                type="button"
                className="chip__remove"
                aria-label={removeLabel(render(value))}
                onClick={() => {
                  onChange(values.filter((_, j) => j !== i));
                }}
              >
                <span aria-hidden="true">{GLYPHS.remove}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {children}
    </div>
  );
}

/**
 * The panel's title, edited in place on click (Enter or leaving the field saves, Escape cancels).
 * A new `#Name` naming no project asks "Create project “Name”?" first; Cancel there saves nothing
 * (R-3.7.15).
 */
export function TitleField({ row, apply, titleId, children }: { readonly row: TaskRow; readonly apply: Apply; readonly titleId: string; readonly children: React.ReactNode }) {
  const [editing, setEditing] = useState(false);
  const titleProject = useTitleProject();
  const reportError = useReportError();
  // A save is being prepared (the project is read, or asked about): the field stays, with its
  // text, and the blur the question's dialog causes is no second save.
  const saving = useRef(false);
  const save = (value: string) => {
    if (saving.current) return;
    if (value.trim() === "" || value === row.title) {
      setEditing(false);
      return;
    }
    saving.current = true;
    titleProject.titleOp(row, value).then(
      (op) => {
        saving.current = false;
        // Cancel in the question: back to the text, unsaved (R-3.6.18).
        if (op === null) return;
        setEditing(false);
        void apply(row, [op]);
      },
      (raw: unknown) => {
        // A preview that failed saves nothing: the text stays to try again.
        saving.current = false;
        reportError(raw);
      },
    );
  };
  return (
    <>
      {/* The panel is named by the title's text: the heading while it is edited. */}
      <h2 id={editing ? titleId : undefined} className="detail__title">
        {editing ? (
          <TitleInput
            row={row}
            onEnter={save}
            onEscape={() => {
              setEditing(false);
            }}
            onBlur={save}
          />
        ) : (
          // A click on the title edits it; its links open, and are reached by Tab (R-3.6.97). The
          // edit button lies under the text, as in a row, so no link sits inside a button.
          <span
            className="task__title detail__title-view"
            onClick={() => {
              setEditing(true);
            }}
          >
            <button type="button" className="task__title-edit" aria-labelledby={titleId} />
            <span id={titleId} className="task__title-text">
              {children}
            </span>
          </span>
        )}
      </h2>
      {titleProject.question}
    </>
  );
}

/** The editable fields of the detail panel (06 "Editable detail panel"). */
export function TaskFields({ detail, apply }: { readonly detail: TaskDetail; readonly apply: Apply }) {
  const t = useT();
  const intl = useIntl();
  const row = detail.task;
  const ref = refOf(row);
  const ids = { due: useId(), time: useId(), start: useId(), priority: useId(), assign: useId(), remind: useId() };
  const [time, setTime] = useSynced(row.due_time ?? "");
  const [reminderDate, setReminderDate] = useState<PlainDate | null>(null);
  // Set while the reminder's date field holds text that isn't a date: Add is off then.
  const [reminderInvalid, setReminderInvalid] = useState(false);
  const [reminderTime, setReminderTime] = useState("");
  const weekStart = useWeekStart(row.vault);
  const [triage, setTriage] = useState(false);
  const chooseStatus = useChooseStatus();
  const statusWord = useStatusLabel();
  // What the status field shows: the checked choice; none for an open task without one or a done task (R-3.6.57).
  const picked = currentPick(row);
  const statusShown = picked === null ? null : statusWord(picked);
  const update = (changes: readonly FieldChange[]) => void apply(row, [{ kind: "update_task", task: ref, changes }]);
  const reminders = detail.reminders;
  const showReminder = (value: string) => formatDateValue(intl, value);

  return (
    <>
      <dl className="fields fields--edit">
        <dt>
          <label htmlFor={ids.due}>{t("task.due")}</label>
        </dt>
        <dd className="field-row">
          <DateField
            id={ids.due}
            vault={row.vault}
            value={row.due ?? ""}
            onSave={(value) => {
              const due = value === "" ? null : (value as PlainDate);
              // `set_due` keeps a time the task has (R-3.6.14).
              if (due !== row.due) void apply(row, [{ kind: "set_due", task: ref, due }]);
            }}
          />
          <input
            id={ids.time}
            type="time"
            aria-label={t("detail.time")}
            disabled={row.due === null}
            value={time}
            onChange={(event) => {
              setTime(event.target.value);
            }}
            onBlur={() => {
              if (row.due === null || time === (row.due_time ?? "")) return;
              // The core reads the time on the device's clock and stores it in UTC, keeping the date (R-3.1.62).
              void apply(row, [{ kind: "set_due_time", task: ref, time: time === "" ? null : time }]);
            }}
          />
        </dd>
        <dt>
          <label htmlFor={ids.start}>{t("detail.start")}</label>
        </dt>
        <dd>
          <DateField
            id={ids.start}
            vault={row.vault}
            value={row.start ?? ""}
            onSave={(start) => {
              if (start === (row.start ?? "")) return;
              update([start === "" ? { kind: "remove", key: "start" } : { kind: "set", key: "start", value: start }]);
            }}
          />
        </dd>
        {/* R-3.6.17, R-3.6.57: the status menu, as on the row. */}
        <dt>{t("detail.status")}</dt>
        <dd>
          <TaskStatusMenu
            row={row}
            label={statusShown === null ? t("detail.changeStatusNone") : t("detail.changeStatus", { status: statusShown })}
            onPick={(pick) => void chooseStatus(row, pick)}
            tabbable
            buttonClassName="field-button"
            className="field-menu"
          >
            {statusShown ?? t("status.none")}
          </TaskStatusMenu>
        </dd>
        <dt>
          <label htmlFor={ids.priority}>{t("detail.priority")}</label>
        </dt>
        <dd>
          {/* R-3.6.59: High, Medium, Low and None. */}
          <select
            id={ids.priority}
            value={row.priority ?? ""}
            onChange={(event) => {
              void apply(row, [{ kind: "set_priority", task: ref, priority: priorityOf(event.target.value) }]);
            }}
          >
            <option value="">{t("priority.level", { p: "none" })}</option>
            {PRIORITIES.map((p) => (
              <option key={p} value={p}>
                {t("priority.level", { p })}
              </option>
            ))}
          </select>
        </dd>
        <dt>{t("detail.project")}</dt>
        <dd>
          <button
            type="button"
            className="field-button"
            aria-label={t("detail.changeProject", { project: row.project?.title ?? t("detail.none") })}
            onClick={() => {
              setTriage(true);
            }}
          >
            {row.project?.title ?? t("detail.none")}
          </button>
        </dd>
        <dt>
          <label htmlFor={ids.assign}>{t("detail.assignees")}</label>
        </dt>
        <dd>
          <ListField values={row.assignees} render={handle} removeLabel={(name) => t("detail.removeAssignee", { name })} onChange={(next) => {
              update(replaceAll("assign", next));
            }}>
            <AssigneePicker
              id={ids.assign}
              vault={row.vault}
              assigned={row.assignees}
              placeholder={t("detail.addAssignee")}
              onAssign={(name) => {
                if (row.assignees.includes(name)) return;
                update([{ kind: "add", key: "assign", value: name }]);
              }}
            />
          </ListField>
        </dd>
        <dt>{t("detail.repeat")}</dt>
        <dd>
          <RepeatField row={row} apply={apply} />
        </dd>
        <dt>
          <label htmlFor={ids.remind}>{t("detail.reminders")}</label>
        </dt>
        <dd>
          <ListField values={reminders} render={showReminder} removeLabel={(when) => t("detail.removeReminder", { when })} onChange={(next) => {
              update(replaceAll("remind", next));
            }}>
            <div className="field-row">
              <DatePicker
                id={ids.remind}
                value={reminderDate}
                weekStart={weekStart}
                onChange={(date) => {
                  setReminderDate(date);
                }}
                onInvalidChange={setReminderInvalid}
              />
              <input
                type="time"
                aria-label={t("detail.reminderTime")}
                value={reminderTime}
                onChange={(event) => {
                  setReminderTime(event.target.value);
                }}
              />
              <button
                type="button"
                className="button"
                disabled={reminderDate === null || reminderInvalid || reminderTime === ""}
                onClick={() => {
                  if (reminderDate === null || reminderInvalid || reminderTime === "") return;
                  // `YYYY-MM-DDTHH:MM` on the device's clock; the core stores it in UTC (R-3.1.62).
                  const value = `${reminderDate}T${reminderTime}` as DateValueText;
                  setReminderDate(null);
                  setReminderTime("");
                  update([{ kind: "add", key: "remind", value }]);
                }}
              >
                {t("detail.addReminder")}
              </button>
            </div>
          </ListField>
        </dd>
      </dl>
      {triage && (
        <ProjectDialog
          vault={row.vault}
          onClose={() => {
            setTriage(false);
          }}
          onPick={(project) => {
            setTriage(false);
            void apply(row, [{ kind: "set_project", task: ref, project: project.key }]);
          }}
          {...(row.project === null
            ? {}
            : {
                onNone: () => {
                  setTriage(false);
                  void apply(row, [{ kind: "clear_project", task: ref }]);
                },
              })}
        />
      )}
    </>
  );
}
