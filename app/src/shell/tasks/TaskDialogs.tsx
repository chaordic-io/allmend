import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { PlainDate, ProjectSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { Dialog } from "../Dialog";
import { matchesWords } from "../commands";
import { useLoad } from "../useLoad";
import { useIntl } from "react-intl";

/**
 * `d`: picks a due date, or clears it (R-3.6.14). The core keeps a time the task already has, so
 * only the date changes; Save with the date unchanged closes without a write.
 */
export function DueDialog({
  initial,
  onPick,
  onClose,
}: {
  readonly initial: PlainDate | null;
  readonly onPick: (due: PlainDate | null) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const titleId = useId();
  const [value, setValue] = useState<string>(initial ?? "");
  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const due = value === "" ? null : (value as PlainDate);
          if (due === initial) onClose();
          else onPick(due);
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {t("task.dueTitle")}
        </h2>
        <input
          type="date"
          className="capture__input"
          aria-label={t("task.due")}
          value={value}
          onChange={(event) => {
            setValue(event.target.value);
          }}
        />
        <div className="dialog__actions">
          <button
            type="button"
            className="button"
            onClick={() => {
              onPick(null);
            }}
          >
            {t("task.dueClear")}
          </button>
          <button type="submit" className="button button--primary">
            {t("task.dueSave")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/** `p` (triage, 06 "Projects"): picks the project a task belongs to. */
/** `vault`: the task's vault; only its projects are offered (a key means nothing in another vault). */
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
  const { scope, revision } = useAppState();
  const titleId = useId();
  const [query, setQuery] = useState("");
  const projects = useLoad(() => core.listProjects(scope), [core, scope, revision]);
  const all = projects.status === "ready" ? projects.value.filter((p) => vault === undefined || p.vault === vault) : [];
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
