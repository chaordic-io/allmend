// SPDX-License-Identifier: AGPL-3.0-or-later
// A task list as it prints (R-3.6.52): its status choice is in the header; here its groups and each
// task's checkbox, title, due date, priority and project. Static: no buttons, menus or hover
// actions. A `query` block in a printed or embedded note prints as one (./ReadOnlyNote.tsx).
import type { ReactNode } from "react";
import { useIntl } from "react-intl";
import type { TaskRow } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { formatDue } from "../format";
import { localDate } from "../tasks/dates";
import { groupHeading, groupKey, headingsFor } from "../tasks/groups";
import { taskTree } from "../tasks/tree";
import { useHeadingText } from "../tasks/headingText";
import { TitleText } from "../tasks/TitleText";

/** The checkbox's marks on paper. */
const BOX = { checked: "\u2611", open: "\u2610" } as const;

export function Checkbox({ checked }: { readonly checked: boolean }) {
  const t = useT();
  return (
    <span
      className={`print-checkbox${checked ? " print-checkbox--checked" : ""}`}
      role="img"
      aria-label={t(checked ? "print.checked" : "print.unchecked")}
    >
      {checked ? BOX.checked : BOX.open}
    </span>
  );
}

function TaskRows({ rows }: { readonly rows: readonly TaskRow[] }) {
  const t = useT();
  const intl = useIntl();
  const { preference } = useDateFormat();
  const today = localDate(new Date());
  // Nested as the list shows them (R-3.6.67), every parent unfolded on paper.
  const tree = taskTree(rows, {
    groupOf: (row) => groupKey(groupHeading(row, today)),
  });
  const shown = tree.map((place) => place.row);
  const headings = headingsFor(shown, today);
  const headingText = useHeadingText(today);
  const out: ReactNode[] = [];
  tree.forEach((place, i) => {
    const row = place.row;
    const heading = headings[i] ?? null;
    if (heading !== null)
      out.push(
        <li key={`h${String(i)}`} className="print-tasks__heading">
          {headingText(heading)}
        </li>,
      );
    const done = row.status !== "open";
    out.push(
      <li
        key={`r${String(i)}`}
        className={`print-task${done ? " print-task--done" : ""}${place.level > 1 ? " print-task--sub" : ""}`}
        style={
          place.level > 1
            ? ({
                "--task-level": String(place.level - 1),
              } as React.CSSProperties)
            : undefined
        }
      >
        <Checkbox checked={done} />
        <span className="print-task__title">
          <TitleText title={row.title} marks={row.title_marks} />
        </span>
        <span className="print-task__meta">
          {[
            // R-3.6.58: a cancelled task says so; an open one names its status (R-3.6.57).
            ...(row.status === "cancelled" ? [t("status.cancelled")] : []),
            ...(row.status === "open" && row.status_name !== null
              ? [row.status_name]
              : []),
            ...(row.due === null
              ? []
              : [formatDue(intl, row.due, row.due_time, preference)]),
            ...(row.priority === null
              ? []
              : [t("task.priority", { p: row.priority })]),
            ...(row.progress === null
              ? []
              : [
                  t("task.progress", {
                    done: row.progress.done,
                    total: row.progress.total,
                  }),
                ]),
            ...(place.breadcrumb === null
              ? []
              : [t("task.inParent", { title: place.breadcrumb })]),
            row.project === null
              ? t("task.from", { note: row.note_title })
              : row.project.title,
          ].join(" · ")}
        </span>
      </li>,
    );
  });
  return <ul className="print-tasks">{out}</ul>;
}

/**
 * A task list as shown (R-3.6.52): the vaults its query failed in (R-3.6.31), then its groups and
 * tasks, or "No tasks." (its status choice is in the header).
 */
export function TaskListPrint({
  rows,
  notices = [],
}: {
  readonly rows: readonly TaskRow[];
  readonly notices?: readonly string[];
}) {
  const t = useT();
  return (
    <div className="print-list">
      {notices.map((notice) => (
        <p key={notice} className="print-list__failed">
          {notice}
        </p>
      ))}
      {rows.length === 0 ? (
        <p className="print-list__empty">{t("print.noTasks")}</p>
      ) : (
        <TaskRows rows={rows} />
      )}
    </div>
  );
}
