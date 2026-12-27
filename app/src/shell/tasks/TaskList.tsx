// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { useAppState, useInVault } from "../AppState";
import { useReportError } from "../CoreErrorMessage";
import type { CaptureDefaults, NotePath, Op, PlainDate, TaskRef, TaskRow, VaultId, VaultSummary } from "../../core/types";
import { PdfViewer } from "../attachments/Attachments";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { formatDayHeading, GLYPHS } from "../format";
import { addDays, localDate } from "./dates";
import { AddTaskRow } from "./AddTaskRow";
import { AddSubtaskRow, subtaskDefaults } from "./AddSubtaskRow";
import { dayHeading, EMPTY_DAYS_STEP, emptyDays, groupHeading, groupKey, headingDate, headingsFor, type GroupHeading } from "./groups";
import { useHeadingText } from "./headingText";
import { TaskDetailPanel } from "./TaskDetailPanel";
import { DueDialog, ProjectDialog, RescheduleDialog } from "./TaskDialogs";
import { GiveDialog } from "../give/GiveDialog";
import { LinkNoteDialog, useTaskNotes } from "./TaskNotes";
import { pickedNoteOps } from "./TaskBox";
import { useAttachFiles } from "./taskFiles";
import { useTitleProject } from "./titleProject";
import { matchShortcut } from "../../shortcuts/keymap";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { matchTaskKey, nextPriority } from "./taskKeys";
import { firstLink, useOpenTitleLink } from "./titleLinks";
import { TaskListRow, type RowHandlers } from "./TaskListRow";
import { OptimismContext, useOptimisticRows } from "./optimistic";
import { keepSameRows, keepSameTree, useKept } from "./stableRows";
import { TitleLinkStates, useTitleLinkStates } from "./titleChips";
import { rememberedFolds, rememberFolds } from "./statusMemory";
import { rowKey, subtaskFieldAfter, subtreeKeys, taskTree, type TreeRow } from "./tree";
import { countsOpen } from "./TaskRowView";
import { scrollParent, useVirtualList } from "./useVirtualList";
import { usePressHold } from "./pressHold";
import { offerLink, useCopyLink } from "../links/copyLink";
import { isOpened, openedOf, refOf, useChooseStatus, useTaskActions, useUndoToast, type OpenedTask } from "./useTaskActions";
import { asksForMenu } from "../ui/contextMenu";
import type { Point } from "../ui/AnchoredPopover";

type Overlay = { readonly kind: "none" } | { readonly kind: "due" | "reschedule" | "rescheduleDue" | "triage" | "give" | "linkNote"; readonly row: TaskRow };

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
  if (heading === null) return undefined;
  if (heading.kind === "noDate") return null;
  return headingDate(heading, today) ?? undefined;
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

/** What the list shows, in order: each group's heading (R-3.6.30), then its rows, and "Add subtask"'s field under its row's subtree (R-3.6.158). */
type Item =
  /** `row`: the group's first row; -1 for a day without tasks (`empty`, Upcoming's days, R-3.6.30). */
  | { readonly kind: "heading"; readonly heading: GroupHeading; readonly key: string; readonly row: number; readonly empty?: boolean }
  | { readonly kind: "row"; readonly index: number; readonly key: string }
  | { readonly kind: "subtask"; /** The parent's index among the shown rows. */ readonly parent: number; readonly key: string }
  /** After Upcoming's last day: in view, it brings more days (R-3.6.30). */
  | { readonly kind: "moreDays"; readonly key: string };

/** Estimated heights until an item is rendered and measured: a row with its meta line, a heading. */
const ESTIMATE = { row: 58, heading: 36, moreDays: 1 } as const;
/** The drag data type the list sets on its own drags (R-3.6.16), to tell them from outside ones. */
const TASK_DRAG_TYPE = "application/x-vault-task";

/**
 * A keyboard-first task list (06 "Task views") with the detail panel beside it. The keys act on
 * the selected row while the list has focus (./taskKeys.ts). A long list renders only the rows in
 * and near view, but the keys move over all of it (R-3.6.14). Rows can be dragged to reorder only
 * when `reorderable`: the list shows file order, so a drop changes what the user sees (R-3.6.16).
 */
export function TaskList({
  rows: rowsFromCore,
  label,
  reorderable = false,
  reschedule = false,
  days = false,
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
  /** Upcoming in To do: every day from today is headed, days without tasks too, more as the end comes into view (R-3.6.30). */
  readonly days?: boolean;
  /** Given, each group heading offers an "Add task" row of its own (06 "Add task"). */
  readonly addTo?: AddTo | undefined;
  /** What each row shows below its meta line: a search hit's snippet (R-3.6.55). */
  readonly below?: ((row: TaskRow, index: number) => ReactNode) | undefined;
}) {
  const inVault = useInVault();
  const core = useCore();
  const { vaults, bump } = useAppState();
  const reportError = useReportError();
  const t = useT();
  const copyLink = useCopyLink();
  const intl = useIntl();
  const today = localDate(new Date());
  // The writes in flight shown on their rows at once (./optimistic.ts, R-3.6.154).
  const { rows: rowsIn, optimism } = useOptimisticRows(rowsFromCore);
  // R-3.6.67: the parents folded in this list, as the user chose them on this device; the others
  // are open, or folded in a long list. Whether the list is long is decided when it is shown, not
  // on every change: a task completed or added near the limit must not fold or unfold them all.
  // Another request (list, scope, query, status or "Assigned to" choice) shows the list anew, so it
  // is decided again once that request's rows are in.
  const startFolds = (): Folds => ({ list: listKey, start: startKey, map: listKey === undefined ? new Map() : rememberedFolds(listKey), long: rowsIn.length > LONG_LIST });
  const [folds, setFolds] = useState<Folds>(startFolds);
  if (folds.list !== listKey || folds.start !== startKey) setFolds(startFolds());
  const long = folds.long;
  /**
   * The task whose "Add subtask" field is open (R-3.6.158): by its `@id` where it has one, as its
   * fold is, so a line added above it in its note (an agent, a sync) leaves the field under it;
   * a task without one by its line and its title, so the field closes rather than move to another.
   */
  // The task whose Add subtask field is open, as it was when opened: the field stays with it even
  // should the task leave the list while text is typed there (R-3.6.158).
  const [subtaskOf, setSubtaskOf] = useState<{ readonly key: string; readonly title: string; readonly row: TaskRow; readonly level: number } | null>(null);
  // Whether the field holds typed text, which nothing but the user may throw away.
  const [subtaskTyped, setSubtaskTyped] = useState(false);
  // Whether the field was kept for its typed text after its task closed: then it goes only on
  // Escape or Cancel, even once the text is cleared (R-3.6.158).
  const [subtaskKept, setSubtaskKept] = useState(false);
  // Whether this list last showed the field's task completed or cancelled: then the note keeps saying so
  // after the task leaves the list (completed in the Open filter), never the vaguer "no longer in
  // this list" (R-3.6.158: "closed now" is for a task seen completed or cancelled).
  const [subtaskSeenClosed, setSubtaskSeenClosed] = useState(false);
  // R-3.6.154: a reload's unchanged rows keep the objects shown before (./stableRows.ts), so the
  // memoised rows render again only where something changed.
  const rows = useKept(rowsIn, keepSameRows);
  const built = useMemo(
    () => taskTree(rows, { nest, groupOf: (row) => groupKey(groupHeading(row, today)), collapsed: (row) => folds.map.get(foldKey(row)) ?? long }),
    [rows, nest, today, folds, long],
  );
  const tree = useKept(built, keepSameTree);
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
  const subtaskParent = subtaskOf === null ? undefined : tree.find((t) => foldKey(t.row) === subtaskOf.key && (t.row.id !== null || t.row.title === subtaskOf.title));
  // R-3.6.158: a subtask under a closed task would count as closed at once, so the field closes
  // when its task is completed or cancelled while it is open, or leaves the list (completed in the
  // Open filter; an Undo that brings it back does not open the field again). Never with typed text
  // in it, which is never thrown away unasked: the field stays, says why it can't add, and keeps
  // the text until Escape or Cancel (no data loss; review question delta2#1, 2026-12-04).
  const subtaskClosed = subtaskParent === undefined || !countsOpen(subtaskParent.row);
  if (subtaskOf !== null && subtaskClosed && subtaskTyped && !subtaskKept) setSubtaskKept(true);
  // The parent's latest state as shown: reopened (Undo, another device), it is no longer "closed",
  // so a later departure says only that it left the list (review question app-ui-tasks#2).
  const subtaskSeenNow = subtaskParent === undefined ? subtaskSeenClosed : !countsOpen(subtaskParent.row);
  if (subtaskOf !== null && subtaskSeenNow !== subtaskSeenClosed) setSubtaskSeenClosed(subtaskSeenNow);
  const subtaskGone = subtaskClosed && !subtaskTyped && !subtaskKept;
  if (subtaskOf !== null && subtaskGone) setSubtaskOf(null);
  const subtaskKey = subtaskOf === null || subtaskGone ? null : (subtaskParent?.key ?? "");
  // The field's own key stays as the task's subtree changes (its first subtask, a line added
  // above), so what is typed there, and the focus, stay.
  const fieldKey = subtaskOf === null ? "" : `s:${subtaskOf.key}`;
  // Upcoming's days past its last task (R-3.6.30): a week more each time its end comes into view.
  const [extraDays, setExtraDays] = useState(EMPTY_DAYS_STEP);
  const items = useMemo(() => {
    const headings = headingsFor(shown, today);
    const filled = days && shown.some((row) => row.group === "due") ? emptyDays(headings, today, extraDays) : null;
    const out: Item[] = [];
    // The days already headed: a row moved but not yet sorted (a drop shown at once, R-3.6.154)
    // can head its day a second time, which then keys by its row.
    const headed = new Set<PlainDate>();
    const pushDays = (dates: readonly PlainDate[]) => {
      for (const date of dates) {
        headed.add(date);
        out.push({ kind: "heading", heading: dayHeading(date, today), key: `day:${date}`, row: -1, empty: true });
      }
    };
    // A day's heading keeps its key whether or not it has tasks, so its open "Add task" row stays open as a task arrives.
    const headingKey = (heading: GroupHeading, row: TaskRow) => {
      const date = filled === null ? null : headingDate(heading, today);
      if (date === null || headed.has(date)) return `g:${rowKey(row)}`;
      headed.add(date);
      return `day:${date}`;
    };
    const rowItem: number[] = [];
    const parent = subtaskKey === null ? -1 : tree.findIndex((t) => t.key === subtaskKey);
    // Under its task's subtree; at the top when the task has left the list (its text kept).
    const fieldAfter = subtaskKey === null ? -1 : parent === -1 ? -2 : subtaskFieldAfter(tree, subtaskKey);
    if (fieldAfter === -2) out.push({ kind: "subtask", parent, key: fieldKey });
    shown.forEach((row, index) => {
      const heading = headings[index] ?? null;
      if (filled !== null) {
        if (index === filled.endAt) pushDays(filled.end);
        pushDays(filled.before.get(index) ?? []);
      }
      if (heading !== null) out.push({ kind: "heading", heading, key: headingKey(heading, row), row: index });
      rowItem.push(out.length);
      out.push({ kind: "row", index, key: rowKey(row) });
      if (index === fieldAfter) out.push({ kind: "subtask", parent, key: fieldKey });
    });
    if (filled !== null && filled.endAt === shown.length) pushDays(filled.end);
    // Keyed by how far the days reach: each step watches anew, so a short list fills the view.
    if (filled?.more === true) out.push({ kind: "moreDays", key: `more:${String(extraDays)}` });
    // Each row's group, for a drop on it (R-3.6.46).
    const groupOf = shown.map((row) => groupHeading(row, today));
    const field = out.findIndex((item) => item.kind === "subtask");
    return { list: out, keys: out.map((item) => item.key), rowItem, groupOf, field };
  }, [shown, today, tree, subtaskKey, fieldKey, days, extraDays]);
  const estimate = useCallback(
    (i: number) => {
      const kind = items.list[i]?.kind;
      return kind === "heading" ? ESTIMATE.heading : kind === "moreDays" ? ESTIMATE.moreDays : ESTIMATE.row;
    },
    [items],
  );
  // The end of Upcoming's days in view (or within a screen of it) brings a week more; where nothing
  // can tell (no IntersectionObserver), no more come.
  const watchEnd = useCallback(
    (element: HTMLElement | null): (() => void) | undefined => {
      if (element === null || typeof IntersectionObserver === "undefined") return undefined;
      const from = extraDays;
      const observer = new IntersectionObserver(
        (entries) => {
          if (entries.some((entry) => entry.isIntersecting)) {
            observer.disconnect();
            setExtraDays((now) => (now === from ? now + EMPTY_DAYS_STEP : now));
          }
        },
        // The list scrolls inside its own container (.main): the margin applies to it, since a target
        // clipped by a scrolling ancestor intersects no larger root (R-3.6.30).
        { root: scrollParent(element), rootMargin: "100% 0px" },
      );
      observer.observe(element);
      return () => {
        observer.disconnect();
      };
    },
    [extraDays],
  );
  const headingText = useHeadingText(today);
  const { apply, toggle } = useTaskActions(optimism);
  const chooseStatus = useChooseStatus(optimism);
  /** The row whose status menu `s` opened (R-3.6.57), by its key. */
  const [statusMenu, setStatusMenu] = useState<string | null>(null);
  // The row whose "…" menu is open (its button, a right-click or the menu key, R-3.6.148), and
  // whether a key opened it: then closing it gives the list the focus back, as `s` does.
  // A right-click gives where the pointer was: the menu opens there (R-3.6.157).
  const [moreMenu, setMoreMenu] = useState<{ readonly row: string; readonly byKey: boolean; readonly at: Point | null } | null>(null);
  const undoToast = useUndoToast();
  const { newNote } = useTaskNotes();
  // "Attach file…" (R-3.6.39): one picker for the list, for the row it was asked for.
  const attachFiles = useAttachFiles();
  const titleProject = useTitleProject();
  const filePicker = useRef<HTMLInputElement>(null);
  const attachingTo = useRef<TaskRow | null>(null);
  /** The heading whose own "Add task" row is open, by its item key. */
  const [adding, setAdding] = useState<string | null>(null);
  // The selection follows its row when rows above it fold or move; a row that left the list leaves
  // the selection where it was.
  const [selection, setSelection] = useState<{ readonly key: string | null; readonly index: number }>({ key: null, index: 0 });
  const [editing, setEditing] = useState<TaskRef | null>(null);
  // Whether the open edit box holds unsaved changes: asking to edit another task then puts the
  // focus back in the box instead of discarding them (decision
  // 2026-12-13-editing-a-task-in-a-list-opens-the-same-box-as-adding-one-fi; assumed, general#a5).
  const editDirty = useRef(false);
  // The box open as of the last commit, for a save that resolves later: it closes only its own box.
  const editingNow = useRef<TaskRef | null>(null);
  /** Edits `ref`, unless another task's box holds changes: then that box takes the focus back. */
  const startEdit = (ref: TaskRef): boolean => {
    if (editing !== null && !sameRef(editing, ref) && editDirty.current) {
      list.current?.querySelector<HTMLInputElement>(".task-edit input")?.focus();
      return false;
    }
    setEditing(ref);
    return true;
  };
  const [overlay, setOverlay] = useState<Overlay>({ kind: "none" });
  const [detail, setDetail] = useState<OpenedTask | null>(null);
  // "Comment…" (R-3.6.164): the task whose panel's add box takes the focus once it shows.
  const [commentOn, setCommentOn] = useState<OpenedTask | null>(null);
  const commentFocused = useCallback(() => {
    setCommentOn(null);
  }, []);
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
  // The open "Add subtask" field stays rendered too, so what is typed in it is never lost to the window.
  // The row being edited stays rendered too, so its box and what is typed in it outlive a scroll.
  const editedIndex = editing === null ? -1 : shown.findIndex((r) => sameRef(editing, refOf(r)));
  const editedItem = editedIndex < 0 ? undefined : items.rowItem[editedIndex];
  const pinned = [selectedItem, draggedItem, editedItem, items.field < 0 ? undefined : items.field].filter((i): i is number => i !== undefined);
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
    // The list's keys never act on an "Add task" or "Add subtask" row's buttons; the window's
    // listeners (F6, the app's shortcuts) still see them.
    if (event.target instanceof Element && event.target.closest(".add-task") !== null) return;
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
      setMoreMenu({ row: rowKey(current), byKey: true, at: null });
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
        startEdit(refOf(current));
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
      dueSaid(moved, date);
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
  /** Sets the row's due date and says the new day (or that it has none), with Undo (R-3.6.46). */
  const dueSaid = (row: TaskRow, due: PlainDate | null) => {
    void apply(row, [{ kind: "set_due", task: refOf(row), due }]).then((result) => {
      if (result !== null) undoToast(row.vault, result, due === null ? t("task.dueCleared") : t("task.rescheduled", { date: formatDayHeading(intl, due) }));
    });
  };
  /**
   * A day picked after a left swipe (R-3.6.172), a preset or one from "Choose date": said with Undo
   * as a drop on another day is; the day the task already has writes nothing.
   */
  const swipeReschedule = (row: TaskRow, due: PlainDate | null) => {
    closeOverlay();
    if (due !== row.due) dueSaid(row, due);
  };

  // The rows' handlers (./TaskListRow.tsx, R-3.6.154): one object every row gets, set to this
  // render's after each commit, so a memoised row's props stay equal while its handlers still see
  // the list's latest state when an event fires.
  const handlers = useRef<RowHandlers | null>(null);
  useLayoutEffect(() => {
    editingNow.current = editing;
    handlers.current = {
      select: (_row, i) => {
        setSelected(i);
      },
      toggle: (row) => void toggle(row),
      fold: (row, i, expanded) => {
        setSelected(i);
        setFolded(row, expanded);
      },
      // The details the panel will ask for, asked while the pointer is on what opens it: kept for a
      // moment (core/sharedReads.ts), so the panel has them at once (R-3.6.154). A failure is the
      // panel's to say, when it asks.
      prefetch: (row) => {
        core.getTask(refOf(row)).catch(() => undefined);
      },
      open: (row, i) => {
        setSelected(i);
        setDetail(openedOf(row));
      },
      saveEdit: async (row, edit) => {
        // One batch (R-3.6.167): what changed of the title and the description, then
        // the picked notes; the picked files after it. A failure keeps the box and its contents.
        // A new `#Name` in the title naming no project asks "Create project “Name”?" first, and
        // Cancel there keeps the box open (R-3.7.15).
        const task = refOf(row);
        let ops: Op[];
        try {
          const titleOp = edit.title === null ? null : await titleProject.titleOp(row, edit.title);
          if (edit.title !== null && titleOp === null) return false;
          ops = [
            ...(titleOp === null ? [] : [titleOp]),
            ...(edit.description === null ? [] : [{ kind: "set_description" as const, task, lines: edit.description }]),
            ...(await pickedNoteOps(core, row.vault, task, edit.picked)),
          ];
        } catch (raw: unknown) {
          reportError(raw);
          return false;
        }
        // The opened panel follows the task by its title when it has no `@id` (R-3.6.17): it
        // moves to the title as written, where the task is now (`edit_title` takes a project's
        // `#Name` out and may move the task into its project, R-3.7.15). Only the panel open at
        // save time moves: one opened while the write runs keeps its own task.
        const opened = detail !== null && isOpened(detail, row) ? detail : null;
        if (ops.length > 0) {
          const result = await apply(row, ops);
          if (result === null) return false;
          const title = edit.title;
          if (title !== null && opened !== null) {
            const written = await core.getTask(result.task ?? task).then(
              (d) => openedOf(d.task),
              // Not read back: the panel follows the title as typed, as the core trims it.
              () => ({ ...opened, title: title.trim() }),
            );
            setDetail((d) => (d === opened ? written : d));
          }
        }
        // Only this task's box closes: another task's, opened meanwhile, keeps what is typed in it.
        const still = editingNow.current;
        if (still !== null && sameRef(still, task)) {
          editDirty.current = false;
          editingNow.current = null;
          setEditing(null);
          list.current?.focus();
        }
        if (edit.picked.files.length > 0 && (await attachFiles(task, edit.picked.files)) > 0) bump();
        return true;
      },
      cancelEdit: () => {
        editDirty.current = false;
        setEditing(null);
        list.current?.focus();
      },
      editDirty: (dirty) => {
        editDirty.current = dirty;
      },
      openLink: (row, i, link) => {
        setSelected(i);
        openLink(row, link);
      },
      edit: (row, i) => {
        if (startEdit(refOf(row))) setSelected(i);
      },
      moreOpenChange: (row, open, at) => {
        setMoreMenu(open ? { row: rowKey(row), byKey: false, at: at ?? null } : null);
        if (!open && moreMenu?.row === rowKey(row) && moreMenu.byKey) list.current?.focus();
      },
      statusOpenChange: (row, open) => {
        setStatusMenu(open ? rowKey(row) : null);
        // Closed by a choice or Escape: the list's keys go on from the row.
        if (!open && statusMenu === rowKey(row)) list.current?.focus();
      },
      date: (row, i) => {
        setSelected(i);
        setOverlay({ kind: "due", row });
      },
      reschedule: (row, i) => {
        setSelected(i);
        setOverlay({ kind: "reschedule", row });
      },
      status: (row, i, pick) => {
        setSelected(i);
        void chooseStatus(row, pick);
      },
      priority: (row, priority) => void apply(row, [{ kind: "set_priority", task: refOf(row), priority }]),
      project: (row, i) => {
        setSelected(i);
        setOverlay({ kind: "triage", row });
      },
      openNote: (row) => {
        navigate(formatHash({ section: "notes", path: row.path, line: row.line, ...inVault(row.vault) }));
      },
      copyLink: (row) => {
        copyLink({ kind: "task", task: refOf(row) });
      },
      promote: (row) =>
        void apply(row, [{ kind: "promote_to_note", task: refOf(row) }]).then((result) => {
          const created = result?.created ?? null;
          if (created !== null) navigate(formatHash({ section: "notes", path: created, ...inVault(row.vault) }));
        }),
      // R-3.6.70: the conditional claim; a refusal says why in the app's words.
      take: (row) => void apply(row, [{ kind: "claim_task", task: refOf(row) }]),
      release: (row) => void apply(row, [{ kind: "release_claim", task: refOf(row) }]),
      // R-3.6.85: the agent, the context and the ready prompt.
      give: (row, i) => {
        setSelected(i);
        setOverlay({ kind: "give", row });
      },
      // R-3.6.159: the note picker; R-3.6.160: the new note opens once it is made and linked.
      linkNote: (row, i) => {
        setSelected(i);
        setOverlay({ kind: "linkNote", row });
      },
      attachFile: (row) => {
        attachingTo.current = row;
        filePicker.current?.click();
      },
      newNote: (row) =>
        void newNote(row).then((created) => {
          if (created !== null) navigate(formatHash({ section: "notes", path: created, ...inVault(row.vault) }));
        }),
      // R-3.6.164: the details, the focus in the add box once they show.
      comment: (row, i) => {
        setSelected(i);
        const opened = openedOf(row);
        setDetail(opened);
        setCommentOn(opened);
      },
      // R-3.6.67: one change, undone by the toast's Undo.
      completeSubtasks: (row) =>
        void apply(row, [{ kind: "complete_subtasks", task: refOf(row) }]).then((result) => {
          if (result !== null) undoToast(row.vault, result, t("task.subtasksCompleted"));
        }),
      // R-3.6.158: the field under the row's subtree, the row's subtasks shown.
      addSubtask: (row, i) => {
        setSelected(i);
        // Unfolded by choice even while it has no subtasks yet: in a long list, where parents start
        // folded, the first one added would otherwise be hidden at once.
        if (folds.map.get(foldKey(row)) !== false) setFolded(row, false);
        setSubtaskTyped(false);
        setSubtaskKept(false);
        setSubtaskSeenClosed(false);
        setSubtaskOf({ key: foldKey(row), title: row.title, row, level: tree[i]?.level ?? 0 });
      },
      // Undoable through history: the toast's Undo restores the line (06 "Task views").
      remove: (row) =>
        void apply(row, [{ kind: "delete_task", task: refOf(row) }]).then((result) => {
          if (result === null) return;
          if (detail !== null && isOpened(detail, row)) setDetail(null);
          undoToast(row.vault, result, t("task.deleted"));
        }),
      dragStart: (row, event) => {
        offerLink(event.dataTransfer, { kind: "task", task: refOf(row) });
        if (!(reorderable || reschedule)) {
          // A link only: the list takes no drop of it (a drop here would change nothing the user sees).
          event.dataTransfer.effectAllowed = "link";
          return;
        }
        event.dataTransfer.setData(TASK_DRAG_TYPE, rowKey(row));
        setDragging(row);
      },
      dragEnd: () => {
        setDragging(null);
      },
      dragOver: (row, i, event) => {
        if (ownDrag(event) && canDrop(row, i)) event.preventDefault();
      },
      drop: (row, i, event) => {
        event.preventDefault();
        if (!ownDrag(event)) {
          setDragging(null);
          return;
        }
        if (dragging === null || !canDrop(row, i)) return;
        drop({ row, group: items.groupOf[i] });
      },
    };
  });

  return (
    // One `linkStates` for all the titles' links (R-3.6.96), not one per row.
    <OptimismContext value={optimism}>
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
                    className={`task-group task-group--${heading.kind}${item.empty === true ? " task-group--empty" : ""}${target ? " task-drop-day" : ""}`}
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
              if (item.kind === "moreDays") return <li key={item.key} ref={watchEnd} data-vkey={item.key} role="presentation" aria-hidden="true" className="task-days-more" />;
              if (item.kind === "subtask") {
                if (subtaskOf === null) return null;
                // The task as shown now, or as it was when the field opened, should it have left the list.
                const parentRow = shown[item.parent] ?? subtaskOf.row;
                const parentPlace = tree[item.parent];
                // The parent group's defaults, as its "Add task" row has them, the project left out.
                const group = items.groupOf[item.parent];
                const closeField = () => {
                  setSubtaskOf(null);
                  setSubtaskTyped(false);
                  setSubtaskKept(false);
                  setSubtaskSeenClosed(false);
                  if (item.parent >= 0) setSelected(item.parent);
                  list.current?.focus();
                };
                return (
                  // Under its parent, indented as its subtasks are: presentation, so the tree's rows stay its only items.
                  <li
                    key={item.key}
                    ref={virtual.enabled ? virtual.measure : undefined}
                    data-vkey={item.key}
                    role="presentation"
                    className="task-row--sub add-subtask-row"
                    style={{ "--task-level": String(parentPlace?.level ?? subtaskOf.level) } as CSSProperties}
                  >
                    <AddSubtaskRow
                      vault={vaults?.find((v) => v.id === parentRow.vault) ?? null}
                      parent={refOf(parentRow)}
                      parentTitle={parentRow.title}
                      defaults={addTo === undefined ? null : subtaskDefaults(group === null || group === undefined ? addTo.defaults : headingDefaults(group, addTo.defaults, today))}
                      onAdded={() => {
                        if (parentPlace !== undefined && parentPlace.children > 0 && !parentPlace.expanded) setFolded(parentRow, false);
                      }}
                      closed={!subtaskClosed ? undefined : subtaskParent === undefined && !subtaskSeenClosed ? "gone" : "closed"}
                      onTyped={setSubtaskTyped}
                      onClose={closeField}
                    />
                  </li>
                );
              }
              const i = item.index;
              const row = shown[i];
              const place = tree[i];
              if (row === undefined || place === undefined) return null;
              const key = rowKey(row);
              return (
                <TaskListRow
                  key={item.key}
                  vkey={item.key}
                  row={row}
                  index={i}
                  place={place}
                  anyParent={anyParent}
                  selected={i === index}
                  hold={hold.holdOf(`task-${key}`)}
                  editing={editing !== null && sameRef(editing, refOf(row))}
                  moreOpen={moreMenu?.row === key}
                  moreAt={moreMenu?.row === key ? moreMenu.at : null}
                  statusOpen={statusMenu === key}
                  dropClass={canMove(row) ? "task-drop" : canDrop(row, i) ? "task-drop-day" : ""}
                  measure={virtual.enabled ? virtual.measure : undefined}
                  below={below}
                  handlers={handlers}
                  today={today}
                />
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
            focusComment={commentOn !== null && commentOn === detail}
            onCommentFocused={commentFocused}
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
        {titleProject.question}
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
        {overlay.kind === "reschedule" && (
          <RescheduleDialog
            vault={overlay.row.vault}
            onClose={closeOverlay}
            onChoose={() => {
              // The picker of `d`, but a day picked in it is said with Undo as the preset days are (R-3.6.172).
              setOverlay({ kind: "rescheduleDue", row: overlay.row });
            }}
            onPick={(due) => {
              swipeReschedule(overlay.row, due);
            }}
          />
        )}
        {overlay.kind === "rescheduleDue" && (
          <DueDialog
            initial={overlay.row.due}
            vault={overlay.row.vault}
            onClose={closeOverlay}
            onPick={(due) => {
              swipeReschedule(overlay.row, due);
            }}
          />
        )}
        {overlay.kind === "give" && <GiveDialog row={overlay.row} onClose={closeOverlay} />}
        {overlay.kind === "linkNote" && <LinkNoteDialog row={overlay.row} onClose={closeOverlay} />}
        <input
          ref={filePicker}
          type="file"
          multiple
          hidden
          data-testid="row-attach-input"
          onChange={(event) => {
            const files = [...(event.currentTarget.files ?? [])];
            event.currentTarget.value = "";
            const row = attachingTo.current;
            attachingTo.current = null;
            if (row !== null && files.length > 0) {
              void attachFiles(refOf(row), files).then((n) => {
                if (n > 0) bump();
              });
            }
          }}
        />
        {overlay.kind === "triage" && (
          <ProjectDialog
            vault={overlay.row.vault}
            onClose={closeOverlay}
            onPick={(project) => {
              closeOverlay();
              void apply(overlay.row, [{ kind: "set_project", task: refOf(overlay.row), project: project.key }]);
            }}
            {...(overlay.row.project === null
              ? {}
              : {
                  onNone: () => {
                    closeOverlay();
                    void apply(overlay.row, [{ kind: "clear_project", task: refOf(overlay.row) }]);
                  },
                })}
          />
        )}
      </div>
    </TitleLinkStates>
    </OptimismContext>
  );
}
