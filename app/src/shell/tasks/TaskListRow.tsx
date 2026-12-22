// SPDX-License-Identifier: AGPL-3.0-or-later
// One row of the task list (./TaskList.tsx), memoised (R-3.6.154): a row renders again only when
// what it shows changes (its task, its place in the tree, whether it is selected, held, edited,
// a drop target, or has a menu open), not on every change of the list's state. A selection
// moved by a click or a key renders the two rows it moves between, not every row in view
// (docs/decisions/2026-12-04-task-rows-are-memoised-the-list-hands-them-stable-handlers.md).
//
// So that the row's props stay equal between renders, the list hands every row the same
// `handlers` object: a ref whose current value the list sets after each commit, read only when
// an event fires (never while rendering), so a handler always sees the list's latest state.
import { memo, useCallback, type CSSProperties, type DragEvent, type ReactNode, type RefObject } from "react";
import type { LinkRef, PlainDate, Priority, TaskRow } from "../../core/types";
import type { StatusPick } from "./statusPicks";
import type { RowHold } from "./pressHold";
import type { TaskEdit } from "./TaskEditBox";
import { TaskRowView, type RowActions, type RowFold } from "./TaskRowView";
import { rowKey, type TreeRow } from "./tree";
import type { Point } from "../ui/AnchoredPopover";
import { useT } from "../../i18n/useT";
import { useRowSwipe } from "./swipe";

/** What a row's events do, given the row and its index among the shown rows. */
export interface RowHandlers {
  readonly select: (row: TaskRow, index: number) => void;
  readonly toggle: (row: TaskRow) => void;
  readonly fold: (row: TaskRow, index: number, expanded: boolean) => void;
  readonly open: (row: TaskRow, index: number) => void;
  /** Asks for the row's details ahead of opening them (R-3.6.154). */
  readonly prefetch: (row: TaskRow) => void;
  /** Writes the edit box's changes (R-3.6.167); resolves to whether they were written. */
  readonly saveEdit: (row: TaskRow, edit: TaskEdit) => Promise<boolean>;
  readonly cancelEdit: () => void;
  /** Whether the open edit box holds unsaved changes. */
  readonly editDirty: (dirty: boolean) => void;
  readonly openLink: (row: TaskRow, index: number, link: LinkRef) => void;
  readonly edit: (row: TaskRow, index: number) => void;
  /** Its "…" menu opens or closes; `at` where a right-click opened it (R-3.6.157). */
  readonly moreOpenChange: (row: TaskRow, open: boolean, at?: Point) => void;
  readonly statusOpenChange: (row: TaskRow, open: boolean) => void;
  readonly date: (row: TaskRow, index: number) => void;
  /** A left swipe on a phone (R-3.6.172): today, tomorrow, next week or a picked day. */
  readonly reschedule: (row: TaskRow, index: number) => void;
  readonly status: (row: TaskRow, index: number, pick: StatusPick) => void;
  readonly priority: (row: TaskRow, priority: Priority | null) => void;
  readonly project: (row: TaskRow, index: number) => void;
  readonly openNote: (row: TaskRow) => void;
  readonly copyLink: (row: TaskRow) => void;
  readonly promote: (row: TaskRow) => void;
  readonly take: (row: TaskRow) => void;
  readonly release: (row: TaskRow) => void;
  readonly give: (row: TaskRow, index: number) => void;
  /** "Link a note…" (R-3.6.159): the note picker for the row. */
  readonly linkNote: (row: TaskRow, index: number) => void;
  /** "New note for this task" (R-3.6.160). */
  readonly newNote: (row: TaskRow) => void;
  /** "Attach file…" (R-3.6.39): the file picker for the row. */
  readonly attachFile: (row: TaskRow) => void;
  /** "Comment…" (R-3.6.164): the row's details, focused on the add box. */
  readonly comment: (row: TaskRow, index: number) => void;
  readonly completeSubtasks: (row: TaskRow) => void;
  /** Opens the "Add subtask" field under the row (R-3.6.158). */
  readonly addSubtask: (row: TaskRow, index: number) => void;
  readonly remove: (row: TaskRow) => void;
  readonly dragStart: (row: TaskRow, event: DragEvent) => void;
  readonly dragEnd: () => void;
  readonly dragOver: (row: TaskRow, index: number, event: DragEvent) => void;
  readonly drop: (row: TaskRow, index: number, event: DragEvent) => void;
}

export interface TaskListRowProps {
  /** The windowed list's key for the item (`data-vkey`). */
  readonly vkey: string;
  readonly row: TaskRow;
  readonly index: number;
  readonly place: TreeRow;
  /** Whether any row of the list has subtasks: then every row keeps a chevron's place. */
  readonly anyParent: boolean;
  readonly selected: boolean;
  readonly hold: RowHold | undefined;
  readonly editing: boolean;
  readonly moreOpen: boolean;
  /** Where the right-click that opened its "…" menu was (R-3.6.157); null when none did. */
  readonly moreAt: Point | null;
  readonly statusOpen: boolean;
  /** "task-drop", "task-drop-day" or "". */
  readonly dropClass: string;
  /** The windowed list's measuring ref, when the list is windowed. */
  readonly measure: ((el: HTMLElement | null) => (() => void) | undefined) | undefined;
  /** What the row shows below its meta line (a search hit's snippet). */
  readonly below: ((row: TaskRow, index: number) => ReactNode) | undefined;
  readonly handlers: RefObject<RowHandlers | null>;
  /** The list's today (its group headings' too): a new day renders every row again. */
  readonly today: PlainDate;
}

export const TaskListRow = memo(function TaskListRow({
  vkey,
  row,
  index: i,
  place,
  anyParent,
  selected,
  hold,
  editing,
  moreOpen,
  moreAt,
  statusOpen,
  dropClass,
  measure,
  below,
  handlers,
  today,
}: TaskListRowProps) {
  /** The list's handlers as they are now: only ever called from an event. */
  const h = (): RowHandlers => {
    const current = handlers.current;
    if (current === null) throw new Error("a task row's event before its list committed");
    return current;
  };
  // Stable, so the edit box's effect that reports it runs only when the box's state changes.
  const editDirty = useCallback(
    (dirty: boolean) => {
      handlers.current?.editDirty(dirty);
    },
    [handlers],
  );
  const t = useT();
  // On a phone a finger swipes the row: right completes it, left reschedules it (R-3.6.172).
  const swipe = useRowSwipe({
    enabled: !editing,
    canComplete: row.status === "open",
    labels: { complete: t("task.swipeComplete"), reschedule: t("task.reschedule") },
    onSwipe: (action) => {
      if (action === "complete") h().toggle(row);
      else h().reschedule(row, i);
    },
  });
  const fold: RowFold | undefined = !anyParent
    ? undefined
    : place.children === 0
      ? { kind: "leaf" }
      : {
          kind: "parent",
          expanded: place.expanded,
          onToggle: () => {
            h().fold(row, i, place.expanded);
          },
        };
  const actions: RowActions = {
    onDate: () => {
      h().date(row, i);
    },
    onStatus: (pick) => {
      h().status(row, i, pick);
    },
    onPriority: (priority) => {
      h().priority(row, priority);
    },
    onProject: () => {
      h().project(row, i);
    },
    onOpenNote: () => {
      h().openNote(row);
    },
    onCopyLink: () => {
      h().copyLink(row);
    },
    onPromote: () => {
      h().promote(row);
    },
    onTake: () => {
      h().take(row);
    },
    onRelease: () => {
      h().release(row);
    },
    onGive: () => {
      h().give(row, i);
    },
    onLinkNote: () => {
      h().linkNote(row, i);
    },
    onNewNote: () => {
      h().newNote(row);
    },
    onAttachFile: () => {
      h().attachFile(row);
    },
    onComment: () => {
      h().comment(row, i);
    },
    onCompleteSubtasks: () => {
      h().completeSubtasks(row);
    },
    onAddSubtask: () => {
      h().addSubtask(row, i);
    },
    onDelete: () => {
      h().remove(row);
    },
  };
  return (
    <li
      id={`task-${rowKey(row)}`}
      ref={measure}
      data-vkey={vkey}
      role="treeitem"
      aria-selected={selected}
      aria-level={place.level}
      aria-setsize={place.setsize}
      aria-posinset={place.posinset}
      aria-expanded={place.children === 0 ? undefined : place.expanded}
      // Every row drags to be linked in a note's text (R-3.6.100); only where the list
      // reorders or reschedules does it also move (R-3.6.46).
      draggable
      className={[dropClass, place.level > 1 ? "task-row--sub" : ""].filter((c) => c !== "").join(" ") || undefined}
      style={place.level > 1 ? ({ "--task-level": String(place.level - 1) } as CSSProperties) : undefined}
      onDragStart={(event) => {
        h().dragStart(row, event);
      }}
      onDragEnd={() => {
        h().dragEnd();
      }}
      onDragOver={(event) => {
        h().dragOver(row, i, event);
      }}
      onDrop={(event) => {
        h().drop(row, i, event);
      }}
      {...swipe}
    >
      <TaskRowView
        row={row}
        fold={fold}
        breadcrumb={place.breadcrumb}
        selected={selected}
        hold={hold}
        editing={editing}
        onSelect={() => {
          h().select(row, i);
        }}
        onToggle={() => {
          h().toggle(row);
        }}
        onPrefetch={() => {
          h().prefetch(row);
        }}
        onOpen={() => {
          h().open(row, i);
        }}
        onSaveEdit={(edit) => h().saveEdit(row, edit)}
        onEditDirty={editDirty}
        onCancelEdit={() => {
          h().cancelEdit();
        }}
        onOpenLink={(link) => {
          h().openLink(row, i, link);
        }}
        onEdit={() => {
          h().edit(row, i);
        }}
        moreOpen={moreOpen}
        moreAt={moreAt}
        onMoreOpenChange={(open, at) => {
          h().moreOpenChange(row, open, at);
        }}
        statusOpen={statusOpen}
        onStatusOpenChange={(open) => {
          h().statusOpenChange(row, open);
        }}
        actions={actions}
        today={today}
      >
        {below?.(row, place.index)}
      </TaskRowView>
    </li>
  );
});
