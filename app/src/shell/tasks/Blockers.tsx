// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.69: blockers in the app. A blocked row's "Blocked by …" chip, and the detail panel's
// "Blocked by" (with "Add blocker…") and "Blocks" lists. Blocked is the core's (R-3.2.34): the UI
// only shows `TaskRow.blocked`, `blocked_by` and `TaskDetail.blocks`, and writes through the
// `add_blocker` and `remove_blocker` ops (R-3.10.29).
import { useCallback, useEffect, useId, useRef, useState, type MouseEvent } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { Answer, LinkedTask, Op, TaskDetail, TaskRef, TaskRow, TaskStatus, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { formatHash } from "../../routing/routes";
import { useInVault, useScopedRevision } from "../AppState";
import { arrowStep } from "../commands";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { GLYPHS } from "../format";
import { useSearchAsTyped } from "../search/searchAsTyped";
import { useLoad } from "../useLoad";
import { refOf, type OpenedTask } from "./useTaskActions";

/** How many matches the blocker search lists (assumed 2026-11-29, not confirmed): as many as a short list shows at once. */
export const BLOCKER_MATCHES = 20;

/**
 * The titles of a row's open blockers, in written order (R-3.1.70: closed and missing ones block
 * nothing). Open as the core counts it (R-3.2.41: a blocker closed with its tree is never open).
 */
export function openBlockers(row: TaskRow): readonly string[] {
  return row.blocked_by.flatMap((b) => (b.task?.open === true ? [b.task.title] : []));
}

/**
 * R-3.6.69: a blocked row's chip, beside its status chip and never in its place: "Blocked by
 * <title>" for one open blocker, "Blocked by N tasks" for several; its tooltip, and what screen
 * readers hear, name each open blocker.
 */
export function BlockedChip({ row }: { readonly row: TaskRow }) {
  const t = useT();
  const intl = useIntl();
  if (!row.blocked) return null;
  const titles = openBlockers(row);
  const [first] = titles;
  // The core counts a task blocked only with an open blocker: nothing to name otherwise.
  if (first === undefined) return null;
  const shown = titles.length === 1 ? t("task.blockedBy", { title: first }) : t("task.blockedByMany", { count: titles.length });
  const said = t("task.blockedBy", { title: intl.formatList(titles, { type: "conjunction" }) });
  return (
    <span className="chip chip--blocked" title={said}>
      <span className="chip__text" aria-hidden="true">
        {shown}
      </span>
      <span className="visually-hidden">{said}</span>
    </span>
  );
}

/** A linked task as the panel opens it: its `@id` first, else its note and line (as `useOpenTitleLink`). */
const openedOfLinked = (row: TaskRow, task: LinkedTask): OpenedTask => ({ ref: { vault: row.vault, path: task.path, line: task.line, id: task.id }, id: task.id, title: task.title });

/**
 * The blocker search's query (R-3.6.69): each typed word quoted, so it matches as text in a
 * task's title or description (R-3.2.2) and never reads as a term; open tasks only (R-3.2.4).
 */
export function blockerQuery(text: string): string {
  return text
    .split(/\s+/u)
    .filter((w) => w !== "")
    .map((w) => `"${w.replace(/\\/gu, "\\\\").replace(/"/gu, '\\"')}"`)
    .join(" ");
}

/** A linked task's title, opening its details; a closed blocker's struck through (R-3.6.69). */
function LinkedTitle({ task, struck, onOpen }: { readonly task: LinkedTask; readonly struck: boolean; readonly onOpen: () => void }) {
  return (
    <button type="button" className={`link-button blocker__title${struck ? " blocker__title--closed" : ""}`} onClick={onOpen}>
      {task.title}
    </button>
  );
}

function StateChip({ status }: { readonly status: TaskStatus }) {
  const t = useT();
  return <span className={`chip blocker__state blocker__state--${status}`}>{t("detail.blockerState", { status })}</span>;
}

/**
 * R-3.6.69: "Add blocker…", a search field over the vault's open tasks (each word in the title or
 * description, R-3.2.2), leaving out the task itself and its blockers; a task without an `@id`
 * can be chosen too, the core giving it one (R-3.10.29). A combobox over a listbox:
 * the arrow keys move, Enter or a click adds the one chosen, Escape closes it and focus goes back
 * to the button.
 */
function AddBlocker({ row, onAdd }: { readonly row: TaskRow; readonly onAdd: (blocker: TaskRef) => void }) {
  const t = useT();
  const core = useCore();
  const listId = useId();
  // Set when the field closes: the button, rendered again, takes the focus back.
  const restore = useRef(false);
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [active, setActive] = useState(0);
  const query = text.trim();
  // The core is asked as the text is typed, one search at a time (../search/searchAsTyped.ts), for
  // no more than the list shows plus what it leaves out (the task itself and its blockers), so a
  // short word in a large vault stays cheap.
  const asTyped = useSearchAsTyped(query);
  const settled = asTyped.settled;
  const asked = BLOCKER_MATCHES + row.blocked_by.length + 1;
  const tasksRev = useScopedRevision({ kind: "vault", vault: row.vault }, "notes", "files");
  const found = useLoad(
    () =>
      open && settled !== ""
        ? core
            .queryTasks({ kind: "vault", vault: row.vault }, { kind: "query", text: blockerQuery(settled), limit: asked })
            .then((r) => ({ query: settled, tasks: r.tasks ?? [] }))
        : Promise.resolve({ query: settled, tasks: [] as readonly TaskRow[] }),
    [core, row.vault, open, settled, asked, tasksRev],
  );
  // Only the answer for the text in the field counts: an earlier word's matches are never
  // offered, nor added by Enter or a click, while the new ones are on their way.
  const answered = found.status === "ready" && found.value.query === query;
  const searched = found.status !== "loading" && (found.status !== "ready" || found.value.query === settled);
  const tellSearched = asTyped.answered;
  useEffect(() => {
    tellSearched(searched);
  }, [tellSearched, searched]);
  // The task itself and the tasks it already waits on (R-3.6.69).
  const ids = new Set(row.blocked_by.map((b) => b.id));
  const places = new Set([`${row.path}:${String(row.line)}`, ...row.blocked_by.flatMap((b) => (b.task === null ? [] : [`${b.task.path}:${String(b.task.line)}`]))]);
  const matches = answered
    ? found.value.tasks.filter((hit) => hit.vault === row.vault && !places.has(`${hit.path}:${String(hit.line)}`) && (hit.id === null || !ids.has(hit.id))).slice(0, BLOCKER_MATCHES)
    : [];
  // Focus moves into the field when it opens, and only then: a stable ref, so a re-render (an
  // edit elsewhere in the panel, a sync) never takes the focus back.
  const focusField = useCallback((field: HTMLInputElement | null) => {
    field?.focus();
  }, []);
  const selected = Math.min(active, Math.max(matches.length - 1, 0));
  const current = matches[selected];
  const optionId = (i: number) => `${listId}-${String(i)}`;

  const close = () => {
    setOpen(false);
    setText("");
    setActive(0);
    restore.current = true;
  };
  const add = (hit: TaskRow | undefined) => {
    if (hit === undefined) return;
    onAdd(refOf(hit));
    close();
  };

  if (!open)
    return (
      <button
        ref={(element) => {
          if (element === null || !restore.current) return;
          restore.current = false;
          element.focus();
        }}
        type="button"
        className="button blocker__add"
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("detail.addBlocker")}
      </button>
    );
  const showList = query !== "";
  return (
    <div className="blocker-search">
      <input
        type="text"
        role="combobox"
        className="blocker-search__input"
        autoComplete="off"
        aria-label={t("detail.blockerSearch")}
        placeholder={t("detail.blockerSearch")}
        aria-expanded={showList}
        aria-autocomplete="list"
        aria-controls={listId}
        aria-activedescendant={showList && current !== undefined ? optionId(selected) : undefined}
        value={text}
        ref={focusField}
        onChange={(event) => {
          setText(event.target.value);
          setActive(0);
        }}
        onKeyDown={(event) => {
          // The list's keys (j, k, Enter, Escape…) stay out of the field.
          event.stopPropagation();
          const next = arrowStep(event.key, selected, matches.length);
          if (next !== null) {
            event.preventDefault();
            setActive(next);
          } else if (event.key === "Enter") {
            event.preventDefault();
            add(current);
          } else if (event.key === "Escape") {
            event.preventDefault();
            close();
          }
        }}
      />
      <ul id={listId} role="listbox" aria-label={t("detail.blockerSearch")} className="blocker-search__list" hidden={!showList}>
        {showList &&
          matches.map((hit, i) => (
            <li
              key={`${hit.path}:${String(hit.line)}`}
              id={optionId(i)}
              role="option"
              aria-selected={i === selected}
              className="blocker-search__option"
              onMouseDown={(event) => {
                // The field keeps focus; the click adds the task.
                event.preventDefault();
                add(hit);
              }}
            >
              <span className="blocker-search__title">{hit.title}</span>
              <span className="blocker-search__path">{hit.path}</span>
            </li>
          ))}
      </ul>
      {showList && found.status === "error" && <CoreErrorMessage error={found.error} />}
      {showList && answered && matches.length === 0 && <p className="detail__empty">{t("detail.blockerNoMatch")}</p>}
    </div>
  );
}

/**
 * R-3.6.71: what a blocker's person answered, under it in "Blocked by" (R-3.10.31): its Outcome,
 * the options they ticked, and the notes those link to, each opening the note.
 */
function BlockerAnswer({ answer, vault }: { readonly answer: Answer | undefined; readonly vault: VaultId }) {
  const t = useT();
  const intl = useIntl();
  const inVault = useInVault();
  if (answer === undefined || (answer.outcome === null && answer.ticked.length === 0 && answer.notes.length === 0)) return null;
  return (
    <div className="blocker__answer">
      {answer.outcome !== null && <p className="blocker__outcome">{t("detail.outcome", { text: answer.outcome })}</p>}
      {answer.ticked.length > 0 && (
        <p className="blocker__ticked">
          {t("detail.ticked", {
            options: intl.formatList(
              answer.ticked.map((o) => o.title),
              { type: "unit" },
            ),
          })}
        </p>
      )}
      {answer.notes.length > 0 && (
        <p className="blocker__notes">
          <span className="blocker__notes-label">{t("detail.answerNotes")}</span>
          {answer.notes.map((note, i) => (
            <span key={note.path}>
              {i > 0 && GLYPHS.separator}
              <a href={formatHash({ section: "notes", path: note.path, ...inVault(vault) })}>{note.title === "" ? note.path : note.title}</a>
            </span>
          ))}
        </p>
      )}
    </div>
  );
}

/**
 * Before a blocker's row goes: the focus moves to the next blocker's Remove, else to "Add
 * blocker…" (or its open search field), so a keyboard user carries on where they were.
 */
function focusAfterRemove(event: MouseEvent<HTMLButtonElement>) {
  const item = event.currentTarget.closest("li");
  const next = item?.nextElementSibling?.querySelector<HTMLElement>(".blocker__remove");
  const add = item?.closest(".detail__section")?.querySelector<HTMLElement>(".blocker__add, .blocker-search__input");
  (next ?? add)?.focus();
}

/**
 * R-3.6.69 in the detail panel (R-3.6.17): "Blocked by" (each blocker with its state, its title
 * opening its details, and Remove; a missing one as "Missing task <id>"), "Add blocker…", and
 * "Blocks" (each task waiting on this one). Both are lists headed by their name.
 */
export function BlockerSections({
  detail,
  apply,
  onOpenTask,
}: {
  readonly detail: TaskDetail;
  readonly apply: (row: TaskRow, ops: readonly Op[]) => Promise<unknown>;
  readonly onOpenTask: (task: OpenedTask) => void;
}) {
  const t = useT();
  const blockedById = useId();
  const blocksId = useId();
  const row = detail.task;
  return (
    <>
      <section className="detail__section" aria-labelledby={blockedById}>
        <h3 id={blockedById}>{t("detail.blockedBy")}</h3>
        {row.blocked_by.length > 0 && (
          <ul className="mini-list" aria-labelledby={blockedById}>
            {row.blocked_by.map((blocker) => {
              const linked = blocker.task;
              const name = linked === null ? blocker.id : linked.title;
              return (
                <li key={blocker.id} className="blocker">
                  {linked === null ? (
                    <span className="blocker__missing">{t("detail.missingBlocker", { id: blocker.id })}</span>
                  ) : (
                    <>
                      <LinkedTitle
                        task={linked}
                        struck={linked.status !== "open"}
                        onOpen={() => {
                          onOpenTask(openedOfLinked(row, linked));
                        }}
                      />
                      <StateChip status={linked.status} />
                    </>
                  )}
                  <button
                    type="button"
                    className="chip__remove blocker__remove"
                    aria-label={t("detail.removeBlocker", { title: name })}
                    title={t("detail.removeBlocker", { title: name })}
                    onClick={(event) => {
                      focusAfterRemove(event);
                      void apply(row, [{ kind: "remove_blocker", task: refOf(row), id: blocker.id }]);
                    }}
                  >
                    <span aria-hidden="true">{GLYPHS.remove}</span>
                  </button>
                  {linked !== null && <BlockerAnswer answer={detail.answers.find((a) => a.id === blocker.id)} vault={row.vault} />}
                </li>
              );
            })}
          </ul>
        )}
        <AddBlocker row={row} onAdd={(blocker) => void apply(row, [{ kind: "add_blocker", task: refOf(row), blocker }])} />
      </section>
      {detail.blocks.length > 0 && (
        <section className="detail__section" aria-labelledby={blocksId}>
          <h3 id={blocksId}>{t("detail.blocks")}</h3>
          <ul className="mini-list" aria-labelledby={blocksId}>
            {detail.blocks.map((waiting) => (
              <li key={`${waiting.path}:${String(waiting.line)}`} className="blocker">
                <LinkedTitle
                  task={waiting}
                  struck={false}
                  onOpen={() => {
                    onOpenTask(openedOfLinked(row, waiting));
                  }}
                />
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
