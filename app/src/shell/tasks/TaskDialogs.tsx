// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { PlainDate, ProjectSummary, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState, useWeekStart, useRevision } from "../AppState";
import { DatePicker } from "../datepicker/DatePicker";
import { Dialog } from "../Dialog";
import { foldText, matchesWords } from "../commands";
import { CoreError, toCoreError } from "../../core/errors";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { createProject } from "../notes/projects";
import { useLoad } from "../useLoad";
import { useIntl } from "react-intl";
import { pickableProjects } from "../notes/projectFilter";
import { formatDayHeading } from "../format";
import { localDate } from "./dates";
import { rescheduleDays } from "./swipe";

/**
 * `d`: picks a due date, or clears it (R-3.6.14), in the app's own date picker: the date typed
 * in the chosen format, or a day picked in the grid (which saves at once). The core keeps a time
 * the task already has, so only the date changes; Save with the date unchanged closes without a write,
 * and Save while the field holds text that isn't a date saves nothing and keeps the dialog open.
 */
export function DueDialog({
  initial,
  vault,
  onPick,
  onClose,
  title,
  clearable = true,
}: {
  readonly initial: PlainDate | null;
  /** Whether "No due date" is offered: not when the date isn't a task's ("/date" in prose). */
  readonly clearable?: boolean;
  /** The dialog's title and the field's label when it picks some other date ("/date" in a note, R-3.6.99). */
  readonly title?: string;
  /** The task's vault, whose `week_start` the grid starts its weeks on. */
  readonly vault?: string;
  readonly onPick: (due: PlainDate | null) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const titleId = useId();
  const weekStart = useWeekStart(vault);
  const [value, setValue] = useState<PlainDate | null>(initial);
  // Set while the field holds text that isn't a date: read when Save is pressed, which leaves
  // the field (and so reads it) just before.
  const invalid = useRef(false);
  const choose = (due: PlainDate | null) => {
    if (due === initial) onClose();
    else onPick(due);
  };
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--date">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!invalid.current) choose(value);
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {title ?? t("task.dueTitle")}
        </h2>
        <DatePicker
          inline
          label={title ?? t("task.due")}
          value={value}
          weekStart={weekStart}
          onChange={(due, how) => {
            setValue(due);
            if (how !== "typed") choose(due);
          }}
          onInvalidChange={(is) => {
            invalid.current = is;
          }}
        />
        <div className="dialog__actions">
          {clearable && (
            <button
              type="button"
              className="button"
              onClick={() => {
                onPick(null);
              }}
            >
              {t("task.dueClear")}
            </button>
          )}
          <button type="submit" className="button button--primary">
            {t("task.dueSave")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/**
 * A left swipe on a phone (R-3.6.172, 06 "Mobile specifics"): the task's new day, one tap away:
 * today, tomorrow or next week (its first day, by the vault's week start), each with the day it
 * is, or "Choose date", the due-date picker of `d`.
 */
export function RescheduleDialog({
  vault,
  onPick,
  onChoose,
  onClose,
}: {
  /** The task's vault, whose `week_start` next week begins on. */
  readonly vault?: string;
  readonly onPick: (due: PlainDate) => void;
  /** "Choose date": the due-date picker instead. */
  readonly onChoose: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const titleId = useId();
  const weekStart = useWeekStart(vault);
  const days = rescheduleDays(localDate(new Date()), weekStart);
  const choices = [
    { label: t("tasks.group.today"), date: days.today },
    { label: t("tasks.group.tomorrow"), date: days.tomorrow },
    { label: t("task.rescheduleNextWeek"), date: days.nextWeek },
  ];
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--reschedule">
      <h2 id={titleId} className="dialog__title">
        {t("task.reschedule")}
      </h2>
      <ul className="picker reschedule">
        {choices.map((choice) => (
          <li key={choice.label}>
            <button
              type="button"
              className="picker__option reschedule__option"
              onClick={() => {
                onPick(choice.date);
              }}
            >
              <span>{choice.label}</span>
              <span className="reschedule__date">{formatDayHeading(intl, choice.date)}</span>
            </button>
          </li>
        ))}
        <li>
          <button type="button" className="picker__option reschedule__option" onClick={onChoose}>
            <span>{t("date.choose")}</span>
          </button>
        </li>
      </ul>
    </Dialog>
  );
}

/**
 * `p` (triage, 06 "Projects"): picks the project a task belongs to. `vault`: the task's vault;
 * only its projects are offered (a key means nothing in another vault), and only active and paused
 * ones (R-3.6.60). With `onNone` (the task has a project) **No project** comes first, which takes
 * the task out of it; typed text that names no project of the vault offers **Create “text”**,
 * which makes it a top-level project and picks it (docs/proposals/open-vaults-and-unknown-projects.md §3).
 */
export function ProjectDialog({
  vault,
  onPick,
  onNone,
  onClose,
}: {
  readonly vault?: VaultId;
  readonly onPick: (project: ProjectSummary) => void;
  /** The task has a project: offered as "No project". */
  readonly onNone?: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { scope, bump } = useAppState();
  const titleId = useId();
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<CoreError | null>(null);
  const projectsRev = useRevision("projects");
  const projects = useLoad(() => core.listProjects(scope), [core, scope, projectsRev]);
  const inVault = projects.status === "ready" ? projects.value.filter((p) => vault === undefined || p.vault === vault) : [];
  const all = pickableProjects(inVault);
  // A project goes by its title, its key and its folder's name, as a `#Name` names one (R-3.7.15).
  const namesOf = (p: ProjectSummary) => [p.title, p.key, p.folder.slice(p.folder.lastIndexOf("/") + 1)];
  // Listed by any of its names, so text that names a project (and so offers no Create) shows it.
  const shown = all.filter((p) => namesOf(p).some((n) => matchesWords(n, query, intl.locale)));
  const name = query.trim();
  // Any project of the vault the text names, closed ones too (making it again would be refused):
  // by one of its names, ignoring case and accents.
  const folded = foldText(name, intl.locale);
  const named = inVault.some((p) => namesOf(p).some((n) => foldText(n, intl.locale) === folded));
  const offerCreate = vault !== undefined && projects.status === "ready" && name !== "" && !named;
  const create = async (into: VaultId) => {
    setCreating(true);
    setError(null);
    try {
      const made = await createProject(core, into, name);
      bump();
      if (made === null) throw new CoreError("internal", "the new project is not listed");
      onPick(made);
    } catch (raw: unknown) {
      setError(toCoreError(raw));
      setCreating(false);
    }
  };
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="palette">
      <h2 id={titleId} className="dialog__title">
        {t("task.triageTitle")}
      </h2>
      <input
        className="palette__input"
        type="text"
        aria-label={t("task.triageFilter")}
        placeholder={t("task.triageFilter")}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setError(null);
        }}
      />
      {error !== null && <CoreErrorMessage error={error} />}
      <ul className="picker">
        {onNone !== undefined && name === "" && (
          <li>
            <button type="button" className="picker__option" onClick={onNone}>
              {t("task.noProject")}
            </button>
          </li>
        )}
        {projects.status === "ready" && shown.length === 0 && <li className="palette__empty">{t("task.triageEmpty")}</li>}
        {shown.map((project) => (
          <li key={`${project.vault}:${project.key}`}>
            <button
              type="button"
              className="picker__option"
              onClick={() => {
                onPick(project);
              }}
            >
              {project.title}
            </button>
          </li>
        ))}
        {offerCreate && (
          <li>
            <button type="button" className="picker__option" disabled={creating} onClick={() => void create(vault)}>
              {t("task.createProject", { name })}
            </button>
          </li>
        )}
      </ul>
    </Dialog>
  );
}
