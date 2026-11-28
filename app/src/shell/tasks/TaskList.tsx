import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useAppState, useInVault } from "../AppState";
import type { CaptureDefaults, NotePath, PlainDate, TaskRef, TaskRow, VaultId, VaultSummary } from "../../core/types";
import { PdfViewer } from "../attachments/Attachments";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { formatDayHeading, GLYPHS } from "../format";
import { addDays, localDate } from "./dates";
import { AddTaskRow } from "./AddTaskRow";
import { groupHeading, headingsFor, type GroupHeading } from "./groups";
import { useHeadingText } from "./headingText";
import { TaskDetailPanel } from "./TaskDetailPanel";
import { DueDialog, ProjectDialog } from "./TaskDialogs";
import { matchShortcut } from "../../shortcuts/keymap";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { matchTaskKey, nextPriority } from "./taskKeys";
import { firstLink, useOpenTitleLink } from "./titleLinks";
import { TaskRowView } from "./TaskRowView";
import { useVirtualList } from "./useVirtualList";
import { isOpened, openedOf, refOf, useChooseStatus, useTaskActions, useUndoToast, type OpenedTask } from "./useTaskActions";

type Overlay = { readonly kind: "none" } | { readonly kind: "due" | "triage"; readonly row: TaskRow };

const navigate = (hash: string) => {
  window.location.hash = hash;
};

/** Where "Add task" rows write and what they give a new task (06 "Add task"). */
export interface AddTo {
  readonly vault: VaultSummary | null;
  readonly defaults: CaptureDefaults | null;
}

/**
 * The defaults of a heading's own "Add task" row: the list's, with the heading's day or project
 * (06 "Add task": a day in Upcoming means due that day, a project heading that project). Overdue
 * and completion days have none: a new task is never added there.
 */
export function headingDefaults(heading: GroupHeading, base: CaptureDefaults | null, today: PlainDate): CaptureDefaults | null | undefined {
  const without = (key: keyof CaptureDefaults): CaptureDefaults | null =>
    base === null ? null : Object.fromEntries(Object.entries(base).filter(([k]) => k !== key));
  switch (heading.kind) {
    case "overdue":
    case "completed":
      return undefined;
    case "today":
      return { ...base, due: today };
    case "tomorrow":
      return { ...base, due: addDays(today, 1) };
    case "day":
      return { ...base, due: heading.date };
    case "noDate":
      return without("due");
    case "project":
      return { ...base, project: heading.key };
    case "noProject":
      return without("project");
    // R-3.6.57: a status group's "+" adds a task with that status; No status's with none; Done and
    // Cancelled offer none.
    case "noStatus":
      return without("status");
    case "status":
      return { ...base, status: heading.name };
    case "done":
    case "cancelled":
      return undefined;
  }
}

/**
 * R-3.6.46: the due date a drop on a group's section gives (null clears it), or undefined when the
 * group is not a day one can pick: Overdue (no past day), or a list not grouped by due date.
 */
export function dropDate(heading: GroupHeading | null, today: PlainDate): PlainDate | null | undefined {
  switch (heading?.kind) {
    case "today":
      return today;
    case "tomorrow":
      return addDays(today, 1);
    case "day":
      return heading.date;
    case "noDate":
      return null;
    case "overdue":
    case "completed":
    case "project":
    case "noProject":
    case "noStatus":
    case "status":
    case "done":
    case "cancelled":
    case undefined:
      return undefined;
  }
}

const sameRef = (a: TaskRef, b: TaskRef) => a.path === b.path && a.line === b.line && a.vault === b.vault;

/**
 * Where the opened task is now among `rows`: lines move when a task above is added, moved or
 * completed into a next instance. The one row that is it (the one on the old line first), else
 * the old address, which the panel checks against what it loads.
 */
function follow(opened: OpenedTask, rows: readonly TaskRow[]): TaskRef {
  const same = rows.filter((row) => isOpened(opened, row));
  const here = same.find((row) => row.line === opened.ref.line) ?? (same.length === 1 ? same[0] : undefined);
  return here === undefined ? opened.ref : refOf(here);
}
const rowKey = (row: TaskRow) => `${row.vault}:${row.path}:${String(row.line)}`;

/** What the list shows, in order: each group's heading (R-3.6.30), then its rows. */
type Item =
  | { readonly kind: "heading"; readonly heading: GroupHeading; readonly key: string; /** The group's first row. */ readonly row: number }
  | { readonly kind: "row"; readonly index: number; readonly key: string };

/** Estimated heights until an item is rendered and measured: a row with its meta line, a heading. */
const ESTIMATE = { row: 58, heading: 36 } as const;
/** The drag data type the list sets on its own drags (R-3.6.16), to tell them from outside ones. */
const TASK_DRAG_TYPE = "application/x-vault-task";

/**
 * A keyboard-first task list (06 "Task views") with the detail panel beside it. The keys act on
 * the selected row while the list has focus (./taskKeys.ts). A long list renders only the rows in
 * and near view, but the keys move over all of it (R-3.6.14). Rows can be dragged to reorder only
 * when `reorderable`: the list shows file order, so a drop changes what the user sees (R-3.6.16).
 */
export function TaskList({
  rows,
  label,
  reorderable = false,
  reschedule = false,
  addTo,
  below,
}: {
  readonly rows: readonly TaskRow[];
  readonly label: string;
  readonly reorderable?: boolean;
  /** Upcoming: a row dropped on another day's section is rescheduled to that day (R-3.6.46). */
  readonly reschedule?: boolean;
  /** Given, each group heading offers an "Add task" row of its own (06 "Add task"). */
  readonly addTo?: AddTo | undefined;
  /** What each row shows below its meta line: a search hit's snippet (R-3.6.55). */
  readonly below?: ((row: TaskRow, index: number) => ReactNode) | undefined;
}) {
  const inVault = useInVault();
  const { vaults } = useAppState();
  const t = useT();
  const intl = useIntl();
  const today = localDate(new Date());
  const items = useMemo(() => {
    const headings = headingsFor(rows, today);
    const out: Item[] = [];
    const rowItem: number[] = [];
    rows.forEach((row, index) => {
      const heading = headings[index] ?? null;
      if (heading !== null) out.push({ kind: "heading", heading, key: `g:${rowKey(row)}`, row: index });
      rowItem.push(out.length);
      out.push({ kind: "row", index, key: rowKey(row) });
    });
    // Each row's group, for a drop on it (R-3.6.46).
    const groupOf = rows.map((row) => groupHeading(row, today));
    return { list: out, keys: out.map((item) => item.key), rowItem, groupOf };
  }, [rows, today]);
  const estimate = useCallback((i: number) => (items.list[i]?.kind === "heading" ? ESTIMATE.heading : ESTIMATE.row), [items]);
  const headingText = useHeadingText(today);
  const { apply, toggle } = useTaskActions();
  const chooseStatus = useChooseStatus();
  /** The row whose status menu `s` opened (R-3.6.57), by its key. */
  const [statusMenu, setStatusMenu] = useState<string | null>(null);
  const undoToast = useUndoToast();
  /** The heading whose own "Add task" row is open, by its item key. */
  const [adding, setAdding] = useState<string | null>(null);
  const [selected, setSelected] = useState(0);
  const [editing, setEditing] = useState<TaskRef | null>(null);
  const [overlay, setOverlay] = useState<Overlay>({ kind: "none" });
  const [detail, setDetail] = useState<OpenedTask | null>(null);
  const keyboard = useKeyboardPlatform();
  /** The PDF a title link opened in the in-app viewer (R-3.6.37). */
  const [viewing, setViewing] = useState<{ readonly vault: VaultId; readonly path: NotePath } | null>(null);
  const openPdf = useCallback((vault: VaultId, path: NotePath) => {
    setViewing({ vault, path });
  }, []);
  const openLink = useOpenTitleLink(setDetail, openPdf);
  const [dragging, setDragging] = useState<TaskRow | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const index = Math.min(selected, rows.length - 1);
  const current = rows[index];
  const selectedItem = items.rowItem[index];
  // The dragged row stays rendered too: a row the window drops would unmount, and its `dragend`
  // would never reach React, leaving the drag set (R-3.6.16).
  const draggedIndex = dragging === null ? -1 : rows.findIndex((r) => rowKey(r) === rowKey(dragging));
  const draggedItem = draggedIndex < 0 ? undefined : items.rowItem[draggedIndex];
  const pinned = [selectedItem, draggedItem].filter((i): i is number => i !== undefined);
  const virtual = useVirtualList(list, items.keys, estimate, pinned);
  const activeId = current === undefined ? undefined : `task-${rowKey(current)}`;
  // The selected row stays in the DOM (it is pinned), so a key move can bring it into view. Only
  // a key move scrolls: a list shown or clicked leaves the page where it is.
  const reveal = useRef(false);
  useEffect(() => {
    if (!reveal.current || activeId === undefined) return;
    reveal.current = false;
    document.getElementById(activeId)?.scrollIntoView({ block: "nearest" });
  }, [activeId]);

  const onKeyDown = (event: React.KeyboardEvent) => {
    // Keys act on the selection unless the user is typing in the row's title field.
    if (event.target instanceof HTMLInputElement || current === undefined) return;
    // Mod+Enter opens the first link in the title (R-3.6.14); a title without one leaves the
    // chord to the app.
    const chord = { key: event.key, code: event.code, metaKey: event.metaKey, ctrlKey: event.ctrlKey, altKey: event.altKey, shiftKey: event.shiftKey, inEditable: false };
    if (matchShortcut(chord, keyboard) === "openTitleLink") {
      const link = firstLink(current);
      if (link === null) return;
      event.preventDefault();
      event.stopPropagation();
      openLink(current, link);
      return;
    }
    const action = matchTaskKey(event);
    if (action === null) return;
    event.preventDefault();
    event.stopPropagation();
    const today = localDate(new Date());
    switch (action) {
      case "next":
      case "previous": {
        const next = action === "next" ? Math.min(index + 1, rows.length - 1) : Math.max(index - 1, 0);
        // A move past either end moves nothing, so it scrolls nothing later either.
        reveal.current = next !== index;
        setSelected(next);
        return;
      }
      case "toggle":
        void toggle(current);
        return;
      case "edit":
        setEditing(refOf(current));
        return;
      case "today":
        void apply(current, [{ kind: "set_due", task: refOf(current), due: today }]);
        return;
      case "tomorrow":
        void apply(current, [{ kind: "set_due", task: refOf(current), due: addDays(today, 1) }]);
        return;
      case "date":
        setOverlay({ kind: "due", row: current });
        return;
      case "high":
      case "medium":
      case "low":
        void apply(current, [{ kind: "set_priority", task: refOf(current), priority: nextPriority(action, current.priority) }]);
        return;
      case "status":
        setStatusMenu(rowKey(current));
        return;
      case "detail":
        setDetail(openedOf(current));
        return;
      case "source":
        navigate(formatHash({ section: "notes", path: current.path, line: current.line, ...inVault(current.vault) }));
        return;
      case "triage":
        setOverlay({ kind: "triage", row: current });
        return;
    }
  };

  // A task moves only within its own vault (R-3.6.16: into the note of the task it is dropped on),
  // so a row of another vault is never offered as a drop target.
  const canMove = (row: TaskRow): boolean => reorderable && dragging !== null && dragging !== row && dragging.vault === row.vault;
  // R-3.6.46: in Upcoming a drop on another day's section (its heading or a row in it) sets that
  // day; Overdue is no target, and a drop on the task's own day changes nothing.
  const rescheduleTo = (group: GroupHeading | null | undefined): PlainDate | null | undefined => {
    if (!reschedule || dragging === null || group === undefined) return undefined;
    const date = dropDate(group, today);
    return date === undefined || date === dragging.due ? undefined : date;
  };
  const canDrop = (row: TaskRow, index: number): boolean => canMove(row) || rescheduleTo(items.groupOf[index]) !== undefined;
  const drop = (target: { readonly row: TaskRow | null; readonly group: GroupHeading | null | undefined }) => {
    if (dragging === null) return;
    const moved = dragging;
    setDragging(null);
    const date = rescheduleTo(target.group);
    if (date !== undefined) {
      void apply(moved, [{ kind: "set_due", task: refOf(moved), due: date }]).then((result) => {
        if (result !== null) undoToast(moved.vault, result, date === null ? t("task.dueCleared") : t("task.rescheduled", { date: formatDayHeading(intl, date) }));
      });
      return;
    }
    if (target.row !== null && canMove(target.row)) void apply(moved, [{ kind: "move", task: refOf(moved), before: refOf(target.row), note: target.row.path }]);
  };
  // Only the list's own drag moves a task: a file or a text selection dragged in from elsewhere
  // never does, whatever drag the list still remembers.
  const ownDrag = (event: React.DragEvent): boolean => Array.from(event.dataTransfer.types).includes(TASK_DRAG_TYPE);

  const closeOverlay = () => {
    setOverlay({ kind: "none" });
    list.current?.focus();
  };

  return (
    <div className={`tasks${detail === null ? "" : " tasks--detail"}`}>
      <ul
        ref={list}
        className="task-list"
        role="listbox"
        aria-label={label}
        aria-activedescendant={activeId}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        {virtual.runs.flatMap((run) => [
          ...(run.before > 0 ? [<li key={`before:${String(run.start)}`} role="presentation" aria-hidden="true" className="task-spacer" style={{ height: run.before }} />] : []),
          ...items.list.slice(run.start, run.end).map((item) => {
            if (item.kind === "heading") {
              const heading = item.heading;
              const text = headingText(heading);
              const first = rows[item.row];
              const defaults = addTo === undefined ? undefined : headingDefaults(heading, addTo.defaults, today);
              // A project heading's tasks go to that project's vault (an "All vaults" list).
              const vault = heading.kind === "project" && first !== undefined ? (vaults?.find((v) => v.id === first.vault) ?? addTo?.vault ?? null) : (addTo?.vault ?? null);
              const target = rescheduleTo(heading) !== undefined;
              return (
                // A heading between options: presentation, so the listbox's options stay its only items.
                <li
                  key={item.key}
                  ref={virtual.enabled ? virtual.measure : undefined}
                  data-vkey={item.key}
                  role="presentation"
                  className={`task-group task-group--${heading.kind}${target ? " task-drop-day" : ""}`}
                  onDragOver={(event) => {
                    if (ownDrag(event) && target) event.preventDefault();
                  }}
                  onDrop={(event) => {
                    event.preventDefault();
                    if (ownDrag(event)) drop({ row: null, group: heading });
                    else setDragging(null);
                  }}
                >
                  <span className="task-group__title">{text}</span>
                  {defaults !== undefined && adding !== item.key && (
                    <button
                      type="button"
                      tabIndex={-1}
                      className="icon-button task-group__add"
                      aria-label={t("addTask.openIn", { group: text })}
                      onClick={() => {
                        setAdding(item.key);
                      }}
                    >
                      <span aria-hidden="true">{GLYPHS.add}</span>
                    </button>
                  )}
                  {defaults !== undefined && adding === item.key && (
                    <div className="task-group__form">
                      <AddTaskRow
                        vault={vault}
                        defaults={defaults}
                        group={text}
                        open
                        onClose={() => {
                          setAdding(null);
                          list.current?.focus();
                        }}
                      />
                    </div>
                  )}
                </li>
              );
            }
            const i = item.index;
            const row = rows[i];
            if (row === undefined) return null;
            return (
              <li
                key={item.key}
                id={`task-${rowKey(row)}`}
                ref={virtual.enabled ? virtual.measure : undefined}
                data-vkey={item.key}
                role="option"
                aria-selected={i === index}
                aria-setsize={rows.length}
                aria-posinset={i + 1}
                draggable={reorderable || reschedule}
                className={canMove(row) ? "task-drop" : canDrop(row, i) ? "task-drop-day" : undefined}
                onDragStart={(event) => {
                  event.dataTransfer.effectAllowed = "move";
                  event.dataTransfer.setData(TASK_DRAG_TYPE, rowKey(row));
                  setDragging(row);
                }}
                onDragEnd={() => {
                  setDragging(null);
                }}
                onDragOver={(event) => {
                  if (ownDrag(event) && canDrop(row, i)) event.preventDefault();
                }}
                onDrop={(event) => {
                  event.preventDefault();
                  if (!ownDrag(event)) {
                    setDragging(null);
                    return;
                  }
                  if (dragging === null || !canDrop(row, i)) return;
                  drop({ row, group: items.groupOf[i] });
                }}
              >
                <TaskRowView
                  row={row}
                  selected={i === index}
                  editing={editing !== null && sameRef(editing, refOf(row))}
                  onSelect={() => {
                    setSelected(i);
                  }}
                  onToggle={() => void toggle(row)}
                  onOpen={() => {
                    setSelected(i);
                    setDetail(openedOf(row));
                  }}
                  onRename={(title) => {
                    setEditing(null);
                    list.current?.focus();
                    if (title.trim() === "" || title === row.title) return;
                    // The opened panel follows the task by its title when it has no `@id`: it moves to
                    // the new title with the rename (the core writes it trimmed). Only the panel open
                    // at rename time moves: one opened while the write runs keeps its own task.
                    const opened = detail !== null && isOpened(detail, row) ? detail : null;
                    void apply(row, [{ kind: "set_title", task: refOf(row), title }]).then((result) => {
                      if (result !== null && opened !== null) setDetail((d) => (d === opened ? { ...opened, title: title.trim() } : d));
                    });
                  }}
                  onCancelEdit={() => {
                    setEditing(null);
                  }}
                  onOpenLink={(link) => {
                    setSelected(i);
                    openLink(row, link);
                  }}
                  onEdit={() => {
                    setSelected(i);
                    setEditing(refOf(row));
                  }}
                  statusOpen={statusMenu === rowKey(row)}
                  onStatusOpenChange={(open) => {
                    setStatusMenu(open ? rowKey(row) : null);
                    // Closed by a choice or Escape: the list's keys go on from the row.
                    if (!open && statusMenu === rowKey(row)) list.current?.focus();
                  }}
                  actions={{
                    onDate: () => {
                      setSelected(i);
                      setOverlay({ kind: "due", row });
                    },
                    onStatus: (pick) => {
                      setSelected(i);
                      void chooseStatus(row, pick);
                    },
                    onPriority: (priority) => void apply(row, [{ kind: "set_priority", task: refOf(row), priority }]),
                    onProject: () => {
                      setSelected(i);
                      setOverlay({ kind: "triage", row });
                    },
                    onOpenNote: () => {
                      navigate(formatHash({ section: "notes", path: row.path, line: row.line, ...inVault(row.vault) }));
                    },
                    onPromote: () =>
                      void apply(row, [{ kind: "promote_to_note", task: refOf(row) }]).then((result) => {
                        const created = result?.created ?? null;
                        if (created !== null) navigate(formatHash({ section: "notes", path: created, ...inVault(row.vault) }));
                      }),
                    // Undoable through history: the toast's Undo restores the line (06 "Task views").
                    onDelete: () =>
                      void apply(row, [{ kind: "delete_task", task: refOf(row) }]).then((result) => {
                        if (result === null) return;
                        if (detail !== null && isOpened(detail, row)) setDetail(null);
                        undoToast(row.vault, result, t("task.deleted"));
                      }),
                  }}
                >
                  {below?.(row, i)}
                </TaskRowView>
              </li>
            );
          }),
        ])}
        {virtual.after > 0 && <li role="presentation" aria-hidden="true" className="task-spacer" style={{ height: virtual.after }} />}
      </ul>
      {/* The keys it names include Mod+Enter, ⌘ on macOS and the catalogue's Ctrl elsewhere (R-3.6.14). */}
      <p className="visually-hidden">{t("tasks.keysHint", { mod: keyboard === "mac" ? "⌘" : t("shortcut.mod") })}</p>
      {detail !== null && (
        <TaskDetailPanel
          task={follow(detail, rows)}
          opened={detail}
          onClose={() => {
            setDetail(null);
            list.current?.focus();
          }}
          onNavigate={navigate}
        />
      )}
      {viewing !== null && (
        <PdfViewer
          vault={viewing.vault}
          path={viewing.path}
          onClose={() => {
            setViewing(null);
            list.current?.focus();
          }}
        />
      )}
      {overlay.kind === "due" && (
        <DueDialog
          initial={overlay.row.due}
          vault={overlay.row.vault}
          onClose={closeOverlay}
          onPick={(due) => {
            closeOverlay();
            void apply(overlay.row, [{ kind: "set_due", task: refOf(overlay.row), due }]);
          }}
        />
      )}
      {overlay.kind === "triage" && (
        <ProjectDialog
          vault={overlay.row.vault}
          onClose={closeOverlay}
          onPick={(project) => {
            closeOverlay();
            void apply(overlay.row, [{ kind: "set_project", task: refOf(overlay.row), project: project.key }]);
          }}
        />
      )}
    </div>
  );
}
