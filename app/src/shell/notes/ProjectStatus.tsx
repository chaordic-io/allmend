// Done and archived projects in the UI (R-3.6.60, R-3.6.61;
// docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md): the
// Projects filter, a project's status label, and its menu's actions with their confirmation. The
// core writes the status (`set_project_status`, R-3.1.67).
import { useCallback, useId, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { ProjectStatus, ProjectSummary } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { useReportError } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { GLYPHS } from "../format";
import type { MenuItem } from "../Menu";
import { RowMenu } from "../tasks/RowMenu";
import { useUndoToast } from "../tasks/useTaskActions";
import { actionStatus, closedThrough, PROJECT_FILTERS, projectActions, type ProjectAction, type ProjectFilter } from "./projectFilter";

const FILTER_LABELS: Readonly<Record<ProjectFilter, MessageKey>> = {
  active: "projects.filter.active",
  done: "projects.filter.done",
  archived: "projects.filter.archived",
  all: "projects.filter.all",
};

/** "Active · Done · Archived · All" above the Projects page's list (R-3.6.60), as the task lists' toggle is (R-3.6.45). */
export function ProjectFilterToggle({ value, onChange }: { readonly value: ProjectFilter; readonly onChange: (filter: ProjectFilter) => void }) {
  const t = useT();
  const name = useId();
  return (
    <div className="segmented segmented--bare project-filter" role="radiogroup" aria-label={t("projects.filter.label")}>
      {PROJECT_FILTERS.map((filter) => (
        <label key={filter} className="segmented__option">
          <input
            type="radio"
            name={name}
            value={filter}
            checked={value === filter}
            onChange={() => {
              onChange(filter);
            }}
          />
          <span>{t(FILTER_LABELS[filter])}</span>
        </label>
      ))}
    </div>
  );
}

/**
 * The sidebar's Projects filter (R-3.6.60): the same four choices as a compact menu button reading
 * the current one ("Active ▾"), as four segments never fit the sidebar on one line in every locale.
 * The menu's choices are radio items, moved through with the arrow keys (../Menu.tsx).
 */
export function ProjectFilterMenu({ value, onChange }: { readonly value: ProjectFilter; readonly onChange: (filter: ProjectFilter) => void }) {
  const t = useT();
  const items = PROJECT_FILTERS.map((filter) => ({
    key: filter,
    label: t(FILTER_LABELS[filter]),
    checked: value === filter,
    onSelect: () => {
      onChange(filter);
    },
  }));
  return (
    <RowMenu label={t("projects.filter.menu", { filter: t(FILTER_LABELS[value]) })} items={items} tabbable className="project-filter-menu" buttonClassName="project-filter-menu__button">
      <span>{t(FILTER_LABELS[value])}</span>
      <span aria-hidden="true">{GLYPHS.menu}</span>
    </RowMenu>
  );
}

/** A project's status in words: "Paused", "Done", "Archived" (none for an active one). */
export function useProjectStatusWord(): (status: ProjectStatus) => string | null {
  const t = useT();
  return (status) => (status === "active" ? null : t("project.status", { status }));
}

/** The label beside a project that is not active (R-3.6.60). */
export function ProjectStatusLabel({ status }: { readonly status: ProjectStatus }) {
  const word = useProjectStatusWord()(status);
  return word === null ? null : <span className={`chip chip--project-${status}`}>{word}</span>;
}

const ACTION_LABELS: Readonly<Record<ProjectAction, MessageKey>> = {
  markDone: "project.markDone",
  archive: "project.archive",
  reopen: "project.reopen",
  unarchive: "project.unarchive",
};

const DONE_TOASTS: Readonly<Record<ProjectAction, MessageKey>> = {
  markDone: "project.markedDone",
  archive: "project.archived",
  reopen: "project.reopened",
  unarchive: "project.unarchived",
};

/** The confirmation before marking a project done or archiving it (R-3.6.61). */
export function ProjectStatusDialog({
  project,
  action,
  onConfirm,
  onClose,
}: {
  readonly project: Pick<ProjectSummary, "title" | "open_tasks">;
  readonly action: "markDone" | "archive";
  /** `completeOpen`: complete the project's open tasks first. */
  readonly onConfirm: (completeOpen: boolean) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const titleId = useId();
  const open = project.open_tasks;
  const done = action === "markDone";
  return (
    <Dialog labelledBy={titleId} onClose={onClose} initialFocus="button[type='submit']">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onConfirm(false);
        }}
      >
        <h2 id={titleId} className="dialog__title">
          {t(done ? "project.confirmDoneTitle" : "project.confirmArchiveTitle", { title: project.title })}
        </h2>
        <p className="dialog__note">{t(done ? "project.confirmDoneBody" : "project.confirmArchiveBody")}</p>
        {open > 0 && <p className="dialog__note">{t("project.hiddenTasks", { count: open })}</p>}
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("capture.cancel")}
          </button>
          {open > 0 && (
            <button
              type="button"
              className="button"
              onClick={() => {
                onConfirm(true);
              }}
            >
              {t("project.completeOpen")}
            </button>
          )}
          <button type="submit" className="button button--primary">
            {open > 0 ? t("project.keepOpen") : t(done ? "project.doMarkDone" : "project.doArchive")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

/**
 * A project's menu actions (R-3.6.61), for its row in the sidebar, its page and its folder in the
 * notes tree: `items(project, all)` to put in a menu (`all`, the projects it may roll up into),
 * and `dialog`, the confirmation to render. Each change shows a toast whose Undo takes back every
 * change it made, newest first. A project closed only through an outer one offers none: one line,
 * not chosen, names the project that closes it (docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md).
 */
export function useProjectMenu(): { readonly items: (project: ProjectSummary, all: readonly ProjectSummary[]) => MenuItem[]; readonly dialog: ReactNode } {
  const t = useT();
  const core = useCore();
  const { bump } = useAppState();
  const report = useReportError();
  const undoToast = useUndoToast();
  const [asking, setAsking] = useState<{ readonly project: ProjectSummary; readonly action: "markDone" | "archive" } | null>(null);

  const run = useCallback(
    (project: ProjectSummary, action: ProjectAction, completeOpen: boolean) => {
      core.applyOps(project.vault, [{ kind: "set_project_status", folder: project.folder, status: actionStatus(action), complete_open: completeOpen }]).then(
        (result) => {
          bump();
          undoToast(project.vault, result, t(DONE_TOASTS[action], { title: project.title }));
        },
        (raw: unknown) => {
          report(raw);
        },
      );
    },
    [core, bump, undoToast, report, t],
  );

  const items = (project: ProjectSummary, all: readonly ProjectSummary[]): MenuItem[] => {
    const outer = closedThrough(project, all);
    if (outer !== null) {
      return [{ key: "closedThrough", label: t("project.closedThrough", { status: outer.status, outer: outer.title }), onSelect: () => undefined, disabled: true }];
    }
    return projectActions(project.status).map((action) => ({
      key: action,
      label: t(ACTION_LABELS[action]),
      onSelect: () => {
        // Marking done and archiving are confirmed first; reopening and unarchiving ask nothing.
        if (action === "markDone" || action === "archive") setAsking({ project, action });
        else run(project, action, false);
      },
    }));
  };

  const dialog =
    asking === null ? null : (
      <ProjectStatusDialog
        project={asking.project}
        action={asking.action}
        onClose={() => {
          setAsking(null);
        }}
        onConfirm={(completeOpen) => {
          setAsking(null);
          run(asking.project, asking.action, completeOpen);
        }}
      />
    );
  return { items, dialog };
}
