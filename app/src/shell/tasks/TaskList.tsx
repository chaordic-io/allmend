// SPDX-License-Identifier: AGPL-3.0-or-later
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
import { groupHeading, groupKey, headingsFor, type GroupHeading } from "./groups";
import { useHeadingText } from "./headingText";
import { TaskDetailPanel } from "./TaskDetailPanel";
import { DueDialog, ProjectDialog } from "./TaskDialogs";
import { GiveDialog } from "../give/GiveDialog";
import { matchShortcut } from "../../shortcuts/keymap";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { matchTaskKey, nextPriority } from "./taskKeys";
import { firstLink, useOpenTitleLink } from "./titleLinks";
import { TaskRowView, type RowFold } from "./TaskRowView";
import { TitleLinkStates, useTitleLinkStates } from "./titleChips";
import { rememberedFolds, rememberFolds } from "./statusMemory";
import { rowKey, subtreeKeys, taskTree, type TreeRow } from "./tree";
import { useVirtualList } from "./useVirtualList";
import { usePressHold } from "./pressHold";
import { offerLink, useCopyLink } from "../links/copyLink";
import { isOpened, openedOf, refOf, useChooseStatus, useTaskActions, useUndoToast, type OpenedTask } from "./useTaskActions";
import { asksForMenu } from "../ui/contextMenu";

type Overlay = { readonly kind: "none" } | { readonly kind: "due" | "triage" | "give"; readonly row: TaskRow };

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
/**
 * A list this long starts with its parents folded (R-3.6.67): the length past which only rows in
 * view are rendered (R-3.6.14), 200 rows (assumed 2026-11-29, not confirmed).
 */
export const LONG_LIST = 200;

/** A list's folded parents (R-3.6.67): the user's choices, and whether the list started long. */
interface Folds {
  readonly list: string | undefined;
  /** The query inputs the list was shown with (`startKey`): a change of them is a new start. */
  readonly start: string | undefined;
  readonly map: ReadonlyMap<string, boolean>;
  readonly long: boolean;
}

/** What a parent's fold is remembered by: its `@id`, else its note and line. */
const foldKey = (row: TaskRow) => (row.id === null ? rowKey(row) : `${row.vault}:${row.id}`);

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
  listKey,
  startKey,
  nest = true,
}: {
  readonly rows: readonly TaskRow[];
  readonly label: string;
  /** What the list's folded parents are remembered by on this device (R-3.6.67); none: not remembered. */
  readonly listKey?: string | undefined;
  /**
   * The request the rows were asked for with (the list, its scope, query, status and "Assigned to"
   * choices), carried with the rows: a change of it shows the list anew, so whether it is long is
   * decided again from the rows that request answered (R-3.6.67).
   */
  readonly startKey?: string | undefined;
  /** Subtasks shown under their parents (R-3.6.67); false keeps the core's order (a ranked list), each subtask with its breadcrumb. */
  readonly nest?: boolean;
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
  const copyLink = useCopyLink();
  const intl = useIntl();
  const today = localDate(new Date());
  // R-3.6.67: the parents folded in this list, as the user chose them on this device; the others
  // are open, or folded in a long list. Whether the list is long is decided when it is shown, not
  // on every change: a task completed or added near the limit must not fold or unfold them all.
  // Another request (list, scope, query, status or "Assigned to" choice) shows the list anew, so it
  // is decided again once that request's rows are in.
  const startFolds = (): Folds => ({ list: listKey, start: startKey, map: listKey === undefined ? new Map() : rememberedFolds(listKey), long: rows.length > LONG_LIST });
  const [folds, setFolds] = useState<Folds>(startFolds);
  if (folds.list !== listKey || folds.start !== startKey) setFolds(startFolds());
  const long = folds.long;
  const tree = useMemo(
    () => taskTree(rows, { nest, groupOf: (row) => groupKey(groupHeading(row, today)), collapsed: (row) => folds.map.get(foldKey(row)) ?? long }),
    [rows, nest, today, folds, long],
  );
  /** The rows as shown, in order: the list's keys, selection and drops go by these. */
  const shown = useMemo(() => tree.map((t) => t.row), [tree]);
  /** Whether any row has subtasks in the list: then every row keeps a chevron's place, so the checkboxes line up. */
  const anyParent = tree.some((t) => t.children > 0);
  const setFolded = (row: TaskRow, folded: boolean) => {
    const map = new Map(folds.map);
    // The latest choice last, so the oldest go first when the memory is full.
    map.delete(foldKey(row));
    map.set(foldKey(row), folded);
    setFolds({ list: listKey, start: startKey, map, long });
    if (listKey !== undefined) rememberFolds(listKey, map);
  };
  const items = useMemo(() => {
    const headings = headingsFor(shown, today);
    const out: Item[] = [];
    const rowItem: number[] = [];
    shown.forEach((row, index) => {
      const heading = headings[index] ?? null;
      if (heading !== null) out.push({ kind: "heading", heading, key: `g:${rowKey(row)}`, row: index });
      rowItem.push(out.length);
      out.push({ kind: "row", index, key: rowKey(row) });
    });
    // Each row's group, for a drop on it (R-3.6.46).
    const groupOf = shown.map((row) => groupHeading(row, today));
    return { list: out, keys: out.map((item) => item.key), rowItem, groupOf };
  }, [shown, today]);
  const estimate = useCallback((i: number) => (items.list[i]?.kind === "heading" ? ESTIMATE.heading : ESTIMATE.row), [items]);
  const headingText = useHeadingText(today);
  const { apply, toggle } = useTaskActions();
  const chooseStatus = useChooseStatus();
  /** The row whose status menu `s` opened (R-3.6.57), by its key. */
  const [statusMenu, setStatusMenu] = useState<string | null>(null);
  // The row whose "…" menu is open (its button, a right-click or the menu key, R-3.6.148), and
  // whether a key opened it: then closing it gives the list the focus back, as `s` does.
  const [moreMenu, setMoreMenu] = useState<{ readonly row: string; readonly byKey: boolean } | null>(null);
  const undoToast = useUndoToast();
  /** The heading whose own "Add task" row is open, by its item key. */
  const [adding, setAdding] = useState<string | null>(null);
  // The selection follows its row when rows above it fold or move; a row that left the list leaves
  // the selection where it was.
  const [selection, setSelection] = useState<{ readonly key: string | null; readonly index: number }>({ key: null, index: 0 });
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
  // R-3.6.47: narrow rows keep their layout while the pointer is down, so no click is lost.
  const hold = usePressHold();
  const found = selection.key === null ? -1 : tree.findIndex((t) => t.key === selection.key);
  const index = found >= 0 ? found : Math.min(selection.index, shown.length - 1);
  const current = shown[index];
  const currentTree: TreeRow | undefined = tree[index];
  const setSelected = (i: number) => {
    setSelection({ key: tree[i]?.key ?? null, index: i });
  };
  const selectedItem = items.rowItem[index];
  // The dragged row stays rendered too: a row the window drops would unmount, and its `dragend`
  // would never reach React, leaving the drag set (R-3.6.16).
  const draggedIndex = dragging === null ? -1 : shown.findIndex((r) => rowKey(r) === rowKey(dragging));
  // A parent dragged onto a row of its own subtree moves nowhere (R-3.1.44): those rows are no target.
  const draggedTree = useMemo(() => (dragging === null ? new Set<string>() : subtreeKeys(tree, rowKey(dragging))), [dragging, tree]);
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
    // The menu key and Shift+F10 open the selected row's "…" menu, as a right-click does (R-3.6.148).
    if (asksForMenu(event)) {
      event.preventDefault();
      event.stopPropagation();
      setMoreMenu({ row: rowKey(current), byKey: true });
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
        const next = action === "next" ? Math.min(index + 1, shown.length - 1) : Math.max(index - 1, 0);
        // A move past either end moves nothing, so it scrolls nothing later either.
        reveal.current = next !== index;
        setSelected(next);
        return;
      }
      // R-3.6.67, as a tree's keys: Left folds an open parent, else goes to the row's parent;
      // Right unfolds a folded parent, else goes to its first subtask.
      case "collapse": {
        if (currentTree === undefined) return;
        if (currentTree.expanded) setFolded(current, true);
        else if (currentTree.parentKey !== null) {
          const parent = tree.findIndex((t) => t.key === currentTree.parentKey);
          reveal.current = parent >= 0;
          if (parent >= 0) setSelected(parent);
        }
        return;
      }
      case "expand": {
        if (currentTree === undefined || currentTree.children === 0) return;
        if (!currentTree.expanded) setFolded(current, false);
        else {
          reveal.current = true;
          setSelected(index + 1);
        }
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
  const canMove = (row: TaskRow): boolean => reorderable && dragging !== null && dragging !== row && dragging.vault === row.vault && !draggedTree.has(rowKey(row));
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

  const titleStates = useTitleLinkStates(rows);

  const closeOverlay = () => {
    setOverlay({ kind: "none" });
    list.current?.focus();
  };

  return (
    // One `linkStates` for all the titles' links (R-3.6.96), not one per row.
    <TitleLinkStates states={titleStates}>
      <div className={`tasks${detail === null ? "" : " tasks--detail"}`}>
        {/* A tree for assistive technology (R-3.6.67): each row's level, place among its siblings
            and, for a parent, whether its subtasks are shown. */}
        <ul
          ref={list}
          className="task-list"
          role="tree"
          aria-label={label}
          aria-activedescendant={activeId}
          tabIndex={0}
          onKeyDown={onKeyDown}
          onMouseDownCapture={(event) => {
            if (event.button !== 0) return;
            // The rows whose actions are on their own line now: the selected one, and the one
            // focus is in (a row's button, as a click or a closed dialog leaves it).
            const lines: string[] = [];
            const chosen = shown[index];
            if (chosen !== undefined) lines.push(`task-${rowKey(chosen)}`);
            const focusedRow = document.activeElement?.closest('[role="treeitem"]');
            if (focusedRow !== null && focusedRow !== undefined && list.current?.contains(focusedRow) === true) lines.push(focusedRow.id);
            hold.press(lines);
          }}
        >
          {virtual.runs.flatMap((run) => [
            ...(run.before > 0 ? [<li key={`before:${String(run.start)}`} role="presentation" aria-hidden="true" className="task-spacer" style={{ height: run.before }} />] : []),
            ...items.list.slice(run.start, run.end).map((item) => {
              if (item.kind === "heading") {
                const heading = item.heading;
                const text = headingText(heading);
                const first = shown[item.row];
                const defaults = addTo === undefined ? undefined : headingDefaults(heading, addTo.defaults, today);
                // A project heading's tasks go to that project's vault (an "All vaults" list).
                const vault = heading.kind === "project" && first !== undefined ? (vaults?.find((v) => v.id === first.vault) ?? addTo?.vault ?? null) : (addTo?.vault ?? null);
                const target = rescheduleTo(heading) !== undefined;
                return (
                  // A heading between rows: presentation, so the tree's rows stay its only items.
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
              const row = shown[i];
              const place = tree[i];
              if (row === undefined || place === undefined) return null;
              const fold: RowFold | undefined = !anyParent
                ? undefined
                : place.children === 0
                  ? { kind: "leaf" }
                  : {
                      kind: "parent",
                      expanded: place.expanded,
                      onToggle: () => {
                        setSelected(i);
                        setFolded(row, place.expanded);
                      },
                    };
              const dropClass = canMove(row) ? "task-drop" : canDrop(row, i) ? "task-drop-day" : "";
              return (
                <li
                  key={item.key}
                  id={`task-${rowKey(row)}`}
                  ref={virtual.enabled ? virtual.measure : undefined}
                  data-vkey={item.key}
                  role="treeitem"
                  aria-selected={i === index}
                  aria-level={place.level}
                  aria-setsize={place.setsize}
                  aria-posinset={place.posinset}
                  aria-expanded={place.children === 0 ? undefined : place.expanded}
                  // Every row drags to be linked in a note's text (R-3.6.100); only where the list
                  // reorders or reschedules does it also move (R-3.6.46).
                  draggable
                  className={[dropClass, place.level > 1 ? "task-row--sub" : ""].filter((c) => c !== "").join(" ") || undefined}
                  style={place.level > 1 ? ({ "--task-level": String(place.level - 1) } as React.CSSProperties) : undefined}
                  onDragStart={(event) => {
                    offerLink(event.dataTransfer, { kind: "task", task: refOf(row) });
                    if (!(reorderable || reschedule)) {
                      // A link only: the list takes no drop of it (a drop here would change nothing the user sees).
                      event.dataTransfer.effectAllowed = "link";
                      return;
                    }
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
                    fold={fold}
                    breadcrumb={place.breadcrumb}
                    selected={i === index}
                    hold={hold.holdOf(`task-${rowKey(row)}`)}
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
                    moreOpen={moreMenu?.row === rowKey(row)}
                    onMoreOpenChange={(open) => {
                      setMoreMenu(open ? { row: rowKey(row), byKey: false } : null);
                      if (!open && moreMenu?.row === rowKey(row) && moreMenu.byKey) list.current?.focus();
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
                      onCopyLink: () => {
                        copyLink({ kind: "task", task: refOf(row) });
                      },
                      onPromote: () =>
                        void apply(row, [{ kind: "promote_to_note", task: refOf(row) }]).then((result) => {
                          const created = result?.created ?? null;
                          if (created !== null) navigate(formatHash({ section: "notes", path: created, ...inVault(row.vault) }));
                        }),
                      // R-3.6.70: the conditional claim; a refusal says why in the app's words.
                      onTake: () => void apply(row, [{ kind: "claim_task", task: refOf(row) }]),
                      onRelease: () => void apply(row, [{ kind: "release_claim", task: refOf(row) }]),
                      // R-3.6.85: the agent, the context and the ready prompt.
                      onGive: () => {
                        setSelected(i);
                        setOverlay({ kind: "give", row });
                      },
                      // R-3.6.67: one change, undone by the toast's Undo.
                      onCompleteSubtasks: () =>
                        void apply(row, [{ kind: "complete_subtasks", task: refOf(row) }]).then((result) => {
                          if (result !== null) undoToast(row.vault, result, t("task.subtasksCompleted"));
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
                    {below?.(row, place.index)}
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
            onOpenTask={setDetail}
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
        {overlay.kind === "give" && <GiveDialog row={overlay.row} onClose={closeOverlay} />}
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
    </TitleLinkStates>
  );
}
