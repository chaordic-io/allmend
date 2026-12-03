// SPDX-License-Identifier: AGPL-3.0-or-later
// The app's own date picker (R-3.6.14, R-3.6.17; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md),
// in place of the browser's date input, which some webviews show in US order whatever the
// language: a text field with the date in the chosen format (Settings → Date format) and a
// calendar grid after the WAI-ARIA date-picker dialog pattern, its weeks starting on the vault's
// `week_start` (R-3.3.4). Everything is worded and formatted with Intl in the UI's locale.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { useIntl } from "react-intl";
import type { PlainDate, WeekdayName } from "../../core/types";
import { formatNumericDate, parseNumericDate } from "../../i18n/dateFormat";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { Dialog } from "../Dialog";
import { localDate } from "../tasks/dates";
import { addMonths, monthWeeks, moveByKey, sameMonth } from "./calendar";
import { useTypedDateOrder } from "./useTypedDateOrder";

/** How a date was chosen: typed and left, typed and Enter pressed, or picked in the grid. */
export type DateChoice = "typed" | "entered" | "picked";

const utc = (date: PlainDate) => new Date(`${date}T00:00:00Z`);

/** The month grid: a heading with the month, buttons for the months and years around it, and the days. */
export function CalendarGrid({
  selected,
  weekStart,
  onPick,
  autoFocus = false,
}: {
  readonly selected: PlainDate | null;
  readonly weekStart: WeekdayName;
  readonly onPick: (date: PlainDate) => void;
  /** Takes focus on the selected day (or today) when shown: the popup's grid. */
  readonly autoFocus?: boolean;
}) {
  const t = useT();
  const intl = useIntl();
  const headingId = useId();
  const today = localDate(new Date());
  const [focused, setFocused] = useState<PlainDate>(selected ?? today);
  // A date chosen in the field shows its month, as the WAI-ARIA pattern does (during render,
  // no effect).
  const [selectedBefore, setSelectedBefore] = useState(selected);
  if (selectedBefore !== selected) {
    setSelectedBefore(selected);
    if (selected !== null && !sameMonth(selected, focused)) setFocused(selected);
  }
  const cells = useRef(new Map<PlainDate, HTMLTableCellElement>());
  // Set when a key moved the focused day, so the cell itself takes focus once drawn.
  const follow = useRef(autoFocus);
  useEffect(() => {
    if (!follow.current) return;
    follow.current = false;
    cells.current.get(focused)?.focus();
  }, [focused]);

  const weeks = monthWeeks(focused, weekStart);
  const days = weeks[0] ?? [];
  const month = intl.formatDate(utc(focused), { timeZone: "UTC", month: "long", year: "numeric" });

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      event.stopPropagation();
      onPick(focused);
      return;
    }
    const next = moveByKey(focused, event.key, event.shiftKey, weekStart);
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    follow.current = true;
    setFocused(next);
  };

  const step = (months: number, label: string) => (
    <button
      type="button"
      className="datepicker__step"
      aria-label={label}
      title={label}
      onClick={() => {
        setFocused(addMonths(focused, months));
      }}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d={Math.abs(months) === 12 ? (months < 0 ? "M12 6l-6 6 6 6M18 6l-6 6 6 6" : "M12 6l6 6-6 6M6 6l6 6-6 6") : months < 0 ? "M15 6l-6 6 6 6" : "M9 6l6 6-6 6"} />
      </svg>
    </button>
  );

  return (
    <div className="datepicker">
      <div className="datepicker__header">
        {step(-12, t("date.prevYear"))}
        {step(-1, t("date.prevMonth"))}
        <h3 id={headingId} className="datepicker__month" aria-live="polite">
          {month}
        </h3>
        {step(1, t("date.nextMonth"))}
        {step(12, t("date.nextYear"))}
      </div>
      <table className="datepicker__grid" role="grid" aria-labelledby={headingId} onKeyDown={onKeyDown}>
        <thead>
          <tr>
            {days.map((day) => (
              <th key={day} scope="col" abbr={intl.formatDate(utc(day), { timeZone: "UTC", weekday: "long" })}>
                {intl.formatDate(utc(day), { timeZone: "UTC", weekday: "narrow" })}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {weeks.map((week) => (
            <tr key={week[0]}>
              {week.map((day) => (
                <td
                  key={day}
                  ref={(element) => {
                    if (element === null) cells.current.delete(day);
                    else cells.current.set(day, element);
                  }}
                  role="gridcell"
                  tabIndex={day === focused ? 0 : -1}
                  aria-selected={day === selected}
                  aria-current={day === today ? "date" : undefined}
                  aria-label={intl.formatDate(utc(day), { timeZone: "UTC", weekday: "long", day: "numeric", month: "long", year: "numeric" })}
                  className={`datepicker__day${sameMonth(day, focused) ? "" : " datepicker__day--outside"}`}
                  onClick={() => {
                    setFocused(day);
                    onPick(day);
                  }}
                >
                  {intl.formatDate(utc(day), { timeZone: "UTC", day: "numeric" })}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * A date field: the date in the chosen format, typed in that order (read when the field is left
 * or Enter is pressed), and a calendar grid, inline (the `d` dialog) or behind a button (the
 * detail panel). An emptied field chooses no date; text that isn't a date says how to write one
 * and chooses nothing, and `onInvalidChange` tells the form, so that it saves nothing while the
 * field shows that.
 */
export function DatePicker({
  id,
  label,
  value,
  weekStart,
  onChange,
  onInvalidChange,
  inline = false,
  disabled = false,
}: {
  readonly id?: string;
  /** The field's name, for a field that has no `<label>` of its own. */
  readonly label?: string;
  readonly value: PlainDate | null;
  readonly weekStart: WeekdayName;
  readonly onChange: (value: PlainDate | null, how: DateChoice) => void;
  /** Whether the field holds text that isn't a date, each time that changes. */
  readonly onInvalidChange?: (invalid: boolean) => void;
  readonly inline?: boolean;
  readonly disabled?: boolean;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: format } = useDateFormat();
  const order = useTypedDateOrder();
  const hintId = useId();
  const dialogTitle = useId();
  const shown = value === null ? "" : formatNumericDate(intl.locale, format, value);
  // What is typed, reset whenever the value or its format changes (during render, no effect).
  const [typed, setTyped] = useState({ shown, text: shown, invalid: false });
  const current = typed.shown === shown ? typed : { shown, text: shown, invalid: false };
  if (typed.shown !== shown) setTyped(current);
  const [open, setOpen] = useState(false);
  // Sets what is typed, telling the form when whether it is a date changes.
  const type = (next: { shown: string; text: string; invalid: boolean }) => {
    setTyped(next);
    if (next.invalid !== current.invalid) onInvalidChange?.(next.invalid);
  };

  const commit = (how: DateChoice) => {
    const text = current.text.trim();
    if (text === "") {
      if (value !== null) onChange(null, how);
      else if (how === "entered") onChange(null, how);
      return;
    }
    const parsed = parseNumericDate(text, order, localDate(new Date()));
    if (parsed === null) {
      type({ ...current, invalid: true });
      return;
    }
    type({ shown, text: formatNumericDate(intl.locale, format, parsed), invalid: false });
    if (parsed !== value || how === "entered") onChange(parsed, how);
  };

  const pick = (date: PlainDate) => {
    setOpen(false);
    type({ shown, text: formatNumericDate(intl.locale, format, date), invalid: false });
    onChange(date, "picked");
  };

  return (
    <div className={`datefield${inline ? " datefield--inline" : ""}`}>
      <div className="datefield__row">
        <input
          id={id}
          type="text"
          // No inputMode: a phone's numeric pad (iOS has only 0-9) lacks the separators a typed
          // date needs (R-3.6.14), and "decimal" gives "," in de and fr, which isn't one.
          autoComplete="off"
          className="datefield__input"
          aria-label={label}
          aria-invalid={current.invalid || undefined}
          aria-describedby={current.invalid ? hintId : undefined}
          disabled={disabled}
          value={current.text}
          onChange={(event) => {
            type({ shown, text: event.target.value, invalid: false });
          }}
          onKeyDown={(event) => {
            // Escape and Tab are the dialog's or panel's around the field (closing it, keeping
            // the focus in it); every other key typed here is the field's, never the task
            // list's shortcuts.
            if (event.key === "Escape" || event.key === "Tab") return;
            event.stopPropagation();
            if (event.key !== "Enter") return;
            event.preventDefault();
            commit("entered");
          }}
          onBlur={() => {
            commit("typed");
          }}
        />
        {!inline && (
          <button
            type="button"
            className="datefield__open"
            aria-label={t("date.choose")}
            title={t("date.choose")}
            aria-haspopup="dialog"
            aria-expanded={open}
            disabled={disabled}
            onClick={() => {
              setOpen(true);
            }}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M5 6h14v14H5zM5 10h14M9 3v4M15 3v4" />
            </svg>
          </button>
        )}
      </div>
      {current.invalid && (
        <p id={hintId} className="datefield__hint" role="alert">
          {t("date.invalid", { example: formatNumericDate(intl.locale, format, localDate(new Date())) })}
        </p>
      )}
      {inline && <CalendarGrid selected={value} weekStart={weekStart} onPick={pick} />}
      {open && (
        <Dialog
          labelledBy={dialogTitle}
          className="datepicker-dialog"
          initialFocus='[role="gridcell"][tabindex="0"]'
          onClose={() => {
            setOpen(false);
          }}
        >
          <h2 id={dialogTitle} className="visually-hidden">
            {t("date.choose")}
          </h2>
          <CalendarGrid selected={value} weekStart={weekStart} onPick={pick} />
        </Dialog>
      )}
    </div>
  );
}
