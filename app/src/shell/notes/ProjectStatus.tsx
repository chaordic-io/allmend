// SPDX-License-Identifier: AGPL-3.0-or-later
// Done and archived projects in the UI (R-3.6.60, R-3.6.61;
// docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md,
// docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md): the
// Projects page's filter, a project's status label, its menu's actions and the page's status menu,
// with their confirmation. The core writes the status (`set_project_status`, R-3.1.67).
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
import { actionStatus, closedThrough, PROJECT_FILTERS, projectActions, shownStatus, type ProjectAction, type ProjectFilter } from "./projectFilter";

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

/** The statuses the Projects page's status menu offers, in its order (R-3.6.60). */
const STATUSES: readonly ProjectStatus[] = ["active", "paused", "done", "archived"];

/** The toast after the status menu sets `to` on a project that was `from`. */
function statusToast(from: ProjectStatus, to: ProjectStatus): MessageKey {
  if (to === "paused") return "project.paused";
  if (to === "done") return "project.markedDone";
  if (to === "archived") return "project.archived";
  return from === "done" ? "project.reopened" : from === "archived" ? "project.unarchived" : "project.resumed";
}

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

/** What `useProjectMenu` gives a project's menus. */
export interface ProjectMenu {
  /** The "…" menu's lines (R-3.6.61): `all`, the projects `project` may roll up into. */
  readonly items: (project: ProjectSummary, all: readonly ProjectSummary[]) => MenuItem[];
  /** The Projects page's status menu (R-3.6.60): Active, Paused, Done and Archived, its own checked. */
  readonly statusItems: (project: ProjectSummary, all: readonly ProjectSummary[]) => MenuItem[];
  /** The confirmation to render. */
  readonly dialog: ReactNode;
}

/**
 * A project's menu actions (R-3.6.61), for its row in the sidebar, its page and its folder in the
 * notes tree, and the Projects page's status menu (R-3.6.60): `items` and `statusItems` to put in
 * a menu, and `dialog`, the confirmation to render. Marking done and archiving are confirmed
 * first; the rest switch at once. Each change shows a toast whose Undo takes back every change it
 * made, newest first. A project closed only through an outer one offers none: one line, not
 * chosen, names the project that closes it (docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md).
 */
export function useProjectMenu(): ProjectMenu {
  const t = useT();
  const core = useCore();
  const { bump, scope } = useAppState();
  const report = useReportError();
  const undoToast = useUndoToast();
  const [asking, setAsking] = useState<{ readonly project: ProjectSummary; readonly action: "markDone" | "archive"; readonly toast: MessageKey } | null>(null);

  const run = useCallback(
    (project: ProjectSummary, status: ProjectStatus, completeOpen: boolean, toast: MessageKey) => {
      core.applyOps(project.vault, [{ kind: "set_project_status", folder: project.folder, status, complete_open: completeOpen }]).then(
        (result) => {
          bump();
          undoToast(project.vault, result, t(toast, { title: project.title }));
        },
        (raw: unknown) => {
          report(raw);
        },
      );
    },
    [core, bump, undoToast, report, t],
  );

  /** The one line of a project closed only through an outer one, or null. */
  const closedLine = (project: ProjectSummary, all: readonly ProjectSummary[]): MenuItem[] | null => {
    const outer = closedThrough(project, all);
    return outer === null ? null : [{ key: "closedThrough", label: t("project.closedThrough", { status: outer.status, outer: outer.title }), onSelect: () => undefined, disabled: true }];
  };

  /**
   * Sets `status`: marking done and archiving are confirmed first, the rest ask nothing. The
   * confirmation names the open tasks the project holds now: the menu's summary may be from
   * before a tick (the lists it came from reload for a change of the projects only), so the
   * current one is asked for as it opens.
   */
  const choose = (project: ProjectSummary, status: ProjectStatus, toast: MessageKey) => {
    if (status !== "done" && status !== "archived") {
      run(project, status, false, toast);
      return;
    }
    setAsking({ project, action: status === "done" ? "markDone" : "archive", toast });
    const same = (p: ProjectSummary) => p.vault === project.vault && p.key === project.key;
    core.listProjects(scope).then(
      (now) => {
        const current = now.find(same);
        if (current !== undefined) setAsking((asked) => (asked !== null && same(asked.project) ? { ...asked, project: current } : asked));
      },
      (raw: unknown) => {
        report(raw);
      },
    );
  };

  const items = (project: ProjectSummary, all: readonly ProjectSummary[]): MenuItem[] =>
    closedLine(project, all) ??
    projectActions(project.status).map((action) => ({
      key: action,
      label: t(ACTION_LABELS[action]),
      onSelect: () => {
        choose(project, actionStatus(action), DONE_TOASTS[action]);
      },
    }));

  const statusItems = (project: ProjectSummary, all: readonly ProjectSummary[]): MenuItem[] =>
    closedLine(project, all) ??
    STATUSES.map((status) => ({
      key: status,
      label: t("project.status", { status }),
      checked: project.status === status,
      onSelect: () => {
        // Its own status again changes nothing.
        if (status !== project.status) choose(project, status, statusToast(project.status, status));
      },
    }));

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
          run(asking.project, actionStatus(asking.action), completeOpen, asking.toast);
        }}
      />
    );
  return { items, statusItems, dialog };
}

/**
 * A project's status menu on the Projects page (R-3.6.60): a small button naming its shown status
 * (Active, Paused, Done, Archived) whose menu sets it, as `menu.statusItems` says.
 */
export function ProjectStatusMenu({ project, all, menu }: { readonly project: ProjectSummary; readonly all: readonly ProjectSummary[]; readonly menu: ProjectMenu }) {
  const t = useT();
  const word = t("project.status", { status: shownStatus(project, all) });
  return (
    <RowMenu
      label={t("project.statusMenu", { title: project.title, status: word })}
      items={menu.statusItems(project, all)}
      tabbable
      className="project-status-menu list__row-action"
      buttonClassName="project-status-menu__button"
    >
      <span>{word}</span>
      <span aria-hidden="true">{GLYPHS.menu}</span>
    </RowMenu>
  );
}
