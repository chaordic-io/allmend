// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { NotePath, TaskDetail, TaskRef, TaskRow } from "../../core/types";
import { PdfViewer } from "../attachments/Attachments";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useInVault, useScopedRevision } from "../AppState";
import { ActorName, ChangeText } from "../changes/describe";
import { CoreErrorMessage } from "../CoreErrorMessage";

import { formatInstant, GLYPHS } from "../format";
import { useLoad, type Load } from "../useLoad";
import { TaskDescriptionSection } from "./TaskDescriptionSection";
import { TaskFields, TitleField } from "./TaskFields";
import { TitleText } from "./TitleText";
import { TitleLinkStates, useTitleLinkStates } from "./titleChips";
import { useOpenTaskNote, useOpenTitleLink } from "./titleLinks";
import { BlockerSections } from "./Blockers";
import { RunSection } from "./RunSection";
import { isOpened, refOf, useTaskActions, type OpenedTask } from "./useTaskActions";
import { canRelease, canTake, holdShown } from "./claims";
import { HoldChip } from "./Hold";
import { useDateFormat } from "../../i18n/I18nProvider";
import { TaskContext, useAttachedTier } from "../give/TaskContext";
import { TaskComments } from "./TaskComments";
import { useCopyLink } from "../links/copyLink";

/** Whether `task` is the address `before` with an `@id` it didn't have: the same place, an id given by a write. */
const gainedId = (before: TaskRef, task: TaskRef) => before.id === null && task.id !== null && before.vault === task.vault && before.path === task.path && before.line === task.line;

/**
 * Whether `task` is where the list followed the opened task to from `before` (TaskList's `follow`):
 * the same note and `@id`, another line, and not the address it was opened at (opening another
 * task shows it loading).
 */
const followed = (before: TaskRef, task: TaskRef, opened: OpenedTask) =>
  before.vault === task.vault && before.path === task.path && before.id === task.id && before.line !== task.line && !sameRef(task, opened.ref);
const sameRef = (a: TaskRef, b: TaskRef) => a.vault === b.vault && a.path === b.path && a.line === b.line && a.id === b.id;

/**
 * 06 "Task detail panel": the editable fields (each saves as it changes, §Q9), description,
 * subtasks, "Blocked by" and "Blocks" (R-3.6.69), backlinks, history; who holds it and since when
 * (the row's chip, R-3.6.70), "Take this" or "Release claim", promote to note; its Context and
 * "Give this to an agent" (R-3.6.85); its comments (R-3.6.162).
 */
export function TaskDetailPanel({
  task,
  opened,
  onClose,
  onNavigate,
  onOpenTask,
  focusComment = false,
  onCommentFocused,
}: {
  readonly task: TaskRef;
  /** The task the panel was opened on: if what loads at `task` is another, it says so. */
  readonly opened: OpenedTask;
  readonly onClose: () => void;
  readonly onNavigate: (hash: string) => void;
  /** Opens another task's details in the panel: a blocker, or a task it blocks (R-3.6.69). */
  readonly onOpenTask: (task: OpenedTask) => void;
  /** "Comment…" in a task's menu (R-3.6.164): the add box takes the focus once it shows; `onCommentFocused` says it did. */
  readonly focusComment?: boolean;
  readonly onCommentFocused?: () => void;
}) {
  const t = useT();
  const copyLink = useCopyLink();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const core = useCore();
  const inVault = useInVault();
  const { apply, toggle } = useTaskActions();
  const titleId = useId();
  const [viewing, setViewing] = useState<NotePath | null>(null);
  // The address each answer is for: opening another task (a blocker, R-3.6.69) shows it loading,
  // never the last task's details judged against the new one as "not found".
  const at = `${task.vault}\n${task.path}\n${String(task.line)}\n${task.id ?? ""}`;
  // Its own vault's changes only (R-3.6.154).
  const taskRev = useScopedRevision({ kind: "vault", vault: task.vault }, "notes", "files", "projects", "settings");
  const loaded = useLoad(() => core.getTask(task).then((value) => ({ at, ref: task, value })), [core, at, taskRev]);
  // Never show (or act on) another task that now sits at the old address. The one task whose
  // address changed only by the `@id` a write gave it (Give, R-3.10.34) stays shown while it loads
  // again, so what is open in the panel (the Give dialog's ready prompt) stays open. So does the
  // opened task followed to another line of its note (a line added above it): what is being typed
  // in the panel (a comment, R-3.6.162) stays, and its writes go to the line it is on now.
  const detail: Load<TaskDetail> =
    loaded.status !== "ready"
      ? loaded
      : loaded.value.at !== at
        ? gainedId(loaded.value.ref, task) && isOpened(opened, loaded.value.value.task)
          ? { status: "ready", value: loaded.value.value }
          : followed(loaded.value.ref, task, opened) && isOpened(opened, loaded.value.value.task)
            ? { status: "ready", value: { ...loaded.value.value, task: { ...loaded.value.value.task, line: task.line } } }
            : { status: "loading" }
        : isOpened(opened, loaded.value.value.task)
          ? { status: "ready", value: loaded.value.value }
          : { status: "error", error: new CoreError("notFound") };

  // The title's links: one `linkStates` for them (R-3.6.96); a task link opens its details here, a
  // PDF in the viewer, as a row's do (R-3.6.13).
  const titleStates = useTitleLinkStates(detail.status === "ready" ? [detail.value.task] : []);
  const openTitleLink = useOpenTitleLink(onOpenTask, (_vault, path) => {
    setViewing(path);
  });
  const openTaskNote = useOpenTaskNote();
  // The task's `Context:` list, read once for its Context section and its attached cards.
  const pack = useAttachedTier(detail.status === "ready" ? detail.value.task : task);

  return (
    <aside className="detail" aria-labelledby={titleId}>
      <div className="detail__bar">
        <button type="button" className="icon-button" aria-label={t("detail.close")} onClick={onClose}>
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M6 6l12 12M18 6L6 18" />
          </svg>
        </button>
      </div>
      {detail.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {detail.status === "error" && (
        <CoreErrorMessage error={detail.error} />
      )}
      {detail.status === "ready" && (
        <>
          <TitleLinkStates states={titleStates}>
            <TitleField row={detail.value.task} apply={apply} titleId={titleId}>
              {/* Its links are chips that open, reached by Tab, with their card on focus (R-3.6.96, R-3.6.97). */}
              <TitleText
                title={detail.value.task.title}
                marks={detail.value.task.title_marks}
                place={detail.value.task}
                focusable
                onLink={(link) => {
                  openTitleLink(detail.value.task, link);
                }}
                onOpenNote={openTaskNote}
              />
            </TitleField>
          </TitleLinkStates>
          <TaskFields detail={detail.value} apply={apply} />
          {/* The description, read first, with the task's files under it (R-3.6.167, R-3.6.39). */}
          <TaskDescriptionSection
            detail={detail.value}
            pack={pack}
            apply={apply}
            onLink={(link) => {
              openTitleLink(detail.value.task, link);
            }}
            onOpenPdf={setViewing}
          />
          <dl className="fields">
            <dt>{t("detail.location")}</dt>
            <dd>
              <a href={formatHash({ section: "notes", path: detail.value.task.path, line: detail.value.task.line, ...inVault(detail.value.task.vault) })}>
                {t("detail.locationAt", { note: detail.value.task.note_title, line: detail.value.task.line })}
              </a>
            </dd>
          </dl>
          {/* The run it is in (R-3.6.120): how far along, what it waits on, and "Continue the run". */}
          <RunSection detail={detail.value} onOpenTask={onOpenTask} />
          {detail.value.subtasks.length > 0 && (
            <section className="detail__section">
              <h3>{t("detail.subtasks")}</h3>
              <ul className="mini-list">
                {detail.value.subtasks.map((sub) => (
                  <li key={`${sub.path}:${String(sub.line)}`}>
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={sub.status !== "open"}
                      className="task__check task__check--small"
                      aria-label={t(sub.status === "open" ? "task.complete" : "task.reopen", { title: sub.title })}
                      onClick={() => void toggle(sub)}
                    >
                      <svg viewBox="0 0 16 16" aria-hidden="true">
                        <path d="M4 8.5l2.5 2.5L12 5.5" />
                      </svg>
                    </button>
                    <span>{sub.title}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
          <BlockerSections detail={detail.value} apply={apply} onOpenTask={onOpenTask} />
          <TaskContext row={detail.value.task} pack={pack} />
          <TaskComments
            row={detail.value.task}
            comments={detail.value.comments}
            focus={focusComment}
            onFocused={onCommentFocused}
            onLink={(link) => {
              openTitleLink(detail.value.task, link);
            }}
          />
          {viewing !== null && (
            <PdfViewer
              vault={detail.value.task.vault}
              path={viewing}
              onClose={() => {
                setViewing(null);
              }}
            />
          )}
          <section className="detail__section">
            <h3>{t("detail.backlinks")}</h3>
            {detail.value.backlinks.length === 0 ? (
              <p className="detail__empty">{t("detail.noBacklinks")}</p>
            ) : (
              <ul className="mini-list">
                {detail.value.backlinks.map((link) => (
                  <li key={`${link.path}:${String(link.line)}`}>
                    <a href={formatHash({ section: "notes", path: link.path, line: link.line, ...inVault(link.vault) })}>{link.title}</a>
                    <span className="list__detail">{link.excerpt}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
          <section className="detail__section">
            <h3>{t("detail.history")}</h3>
            {detail.value.history.length === 0 ? (
              <p className="detail__empty">{t("detail.noHistory")}</p>
            ) : (
              <ul className="mini-list">
                {detail.value.history.map((entry) => (
                  <li key={entry.id}>
                    <span>
                      <ActorName actor={entry.actor} />
                      {GLYPHS.separator}
                      {formatInstant(intl, entry.at, dateFormat)}
                    </span>
                    <span className="list__detail">
                      <ChangeText entry={entry} />
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </section>
          <HeldLine row={detail.value.task} />
          <div className="dialog__actions">
            {canTake(detail.value.task) && (
              <button type="button" className="button" onClick={() => void apply(detail.value.task, [{ kind: "claim_task", task: refOf(detail.value.task) }])}>
                {t("task.take")}
              </button>
            )}
            {canRelease(detail.value.task) && (
              <button type="button" className="button" onClick={() => void apply(detail.value.task, [{ kind: "release_claim", task: refOf(detail.value.task) }])}>
                {t("task.releaseClaim")}
              </button>
            )}
            <a className="button" href={formatHash({ section: "notes", path: detail.value.task.path, line: detail.value.task.line, ...inVault(detail.value.task.vault) })}>
              {t("detail.openNote")}
            </a>
            <button
              type="button"
              className="button"
              onClick={() =>
                void apply(detail.value.task, [{ kind: "promote_to_note", task: refOf(detail.value.task) }]).then((result) => {
                  const created = result?.created ?? null;
                  if (created !== null) onNavigate(formatHash({ section: "notes", path: created, ...inVault(detail.value.task.vault) }));
                })
              }
            >
              {t("detail.promote")}
            </button>
            {/* "Copy link" (R-3.6.100). */}
            <button
              type="button"
              className="button"
              onClick={() => {
                copyLink({ kind: "task", task: refOf(detail.value.task) });
              }}
            >
              {t("link.copy")}
            </button>
          </div>
        </>
      )}
    </aside>
  );
}

/**
 * R-3.6.70: who holds the task, as its row's chip says (the same chip, shown when the row shows
 * one), and since when the claim was made when history knows it.
 */
function HeldLine({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const hold = row.hold;
  if (!holdShown(hold)) return null;
  return (
    <p className="detail__held">
      <HoldChip row={row} />
      {hold.since !== null && <span className="list__detail">{t("task.heldSince", { time: formatInstant(intl, hold.since, dateFormat) })}</span>}
    </p>
  );
}
