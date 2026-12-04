// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { PlainDate, ProjectSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState, useWeekStart, useRevision } from "../AppState";
import { DatePicker } from "../datepicker/DatePicker";
import { Dialog } from "../Dialog";
import { matchesWords } from "../commands";
import { useLoad } from "../useLoad";
import { useIntl } from "react-intl";
import { pickableProjects } from "../notes/projectFilter";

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
 * `p` (triage, 06 "Projects"): picks the project a task belongs to. `vault`: the task's vault;
 * only its projects are offered (a key means nothing in another vault), and only active and paused
 * ones (R-3.6.60).
 */
export function ProjectDialog({
  vault,
  onPick,
  onClose,
}: {
  readonly vault?: string;
  readonly onPick: (project: ProjectSummary) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { scope } = useAppState();
  const titleId = useId();
  const [query, setQuery] = useState("");
  const projectsRev = useRevision("projects");
  const projects = useLoad(() => core.listProjects(scope), [core, scope, projectsRev]);
  const all = projects.status === "ready" ? pickableProjects(projects.value).filter((p) => vault === undefined || p.vault === vault) : [];
  const shown = all.filter((p) => matchesWords(p.title, query, intl.locale));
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
        }}
      />
      <ul className="picker">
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
      </ul>
    </Dialog>
  );
}
