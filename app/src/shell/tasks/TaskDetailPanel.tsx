import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { NotePath, TaskRef } from "../../core/types";
import { AttachmentList, PdfViewer } from "../attachments/Attachments";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useAppState, useInVault } from "../AppState";
import { ActorName, ChangeText } from "../changes/describe";
import { CoreErrorMessage } from "../CoreErrorMessage";

import { formatInstant, GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { TaskFields, TitleField } from "./TaskFields";
import { TitleText } from "./TitleText";
import { isOpened, refOf, useTaskActions, type OpenedTask } from "./useTaskActions";
import { useDateFormat } from "../../i18n/I18nProvider";

/**
 * 06 "Task detail panel": the editable fields (each saves as it changes, §Q9), description,
 * subtasks, backlinks, history; promote to note.
 */
export function TaskDetailPanel({
  task,
  opened,
  onClose,
  onNavigate,
}: {
  readonly task: TaskRef;
  /** The task the panel was opened on: if what loads at `task` is another, it says so. */
  readonly opened: OpenedTask;
  readonly onClose: () => void;
  readonly onNavigate: (hash: string) => void;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const core = useCore();
  const { revision } = useAppState();
  const inVault = useInVault();
  const { apply, toggle } = useTaskActions();
  const titleId = useId();
  const [viewing, setViewing] = useState<NotePath | null>(null);
  const loaded = useLoad(() => core.getTask(task), [core, task.vault, task.path, task.line, task.id, revision]);
  // Never show (or act on) another task that now sits at the old address.
  const detail: typeof loaded =
    loaded.status === "ready" && !isOpened(opened, loaded.value.task)
      ? { status: "error", error: new CoreError("notFound") }
      : loaded;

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
          <TitleField row={detail.value.task} apply={apply} titleId={titleId}>
            <TitleText title={detail.value.task.title} marks={detail.value.task.title_marks} />
          </TitleField>
          <TaskFields detail={detail.value} apply={apply} />
          <dl className="fields">
            <dt>{t("detail.location")}</dt>
            <dd>
              <a href={formatHash({ section: "notes", path: detail.value.task.path, line: detail.value.task.line, ...inVault(detail.value.task.vault) })}>
                {t("detail.locationAt", { note: detail.value.task.note_title, line: detail.value.task.line })}
              </a>
            </dd>
          </dl>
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
          {detail.value.attachments.length > 0 && (
            <section className="detail__section">
              <h3>{t("detail.attachments")}</h3>
              <AttachmentList vault={detail.value.task.vault} paths={detail.value.attachments} onOpenPdf={setViewing} />
            </section>
          )}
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
          <div className="dialog__actions">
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
          </div>
        </>
      )}
    </aside>
  );
}
