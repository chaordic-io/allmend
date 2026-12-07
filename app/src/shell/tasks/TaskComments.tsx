// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's comments in its detail panel (R-3.6.162, R-3.6.163; docs/proposals/task-comments-and-
// notes.md step 4; product owner, 2026-12-06: "adding comments to a task ... a good way to record
// the outcome for agents"): the thread, oldest first, each comment with its author and time and its
// links as chips that open; an "Add a comment" box; the app's own comments edited and deleted. The
// core reads and writes the `Comments:` list (R-3.1.89, R-3.10.51): the UI only sends the text.
import { useEffect, useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { CoreError } from "../../core/errors";
import type { LinkRef, ParsedNote, TaskComment, TaskRow, TitleMark } from "../../core/types";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { useKeyboardPlatform } from "../../shortcuts/KeyboardPlatform";
import { AgentMark } from "../agents/AgentMark";
import { agentIn, shownAgentName } from "../agents/agents";
import { useAgents } from "../agents/SharedAgents";
import { useAppState } from "../AppState";
import { actorText, parseActor } from "../changes/describe";
import { formatDue } from "../format";
import { useLinkSuggest } from "../links/useLinkSuggest";
import { useLoad } from "../useLoad";
import { TitleLinkStates, useTitleLinkStates } from "./titleChips";
import { TitleText } from "./TitleText";
import { refOf, useTaskActions, useUndoToast } from "./useTaskActions";

/**
 * The author the app writes its comments as (R-3.10.51), the only one whose comments it edits and
 * deletes, shown as "You": the local app has no person handle (R-3.2.13; assumed 2026-12-07, not
 * confirmed).
 */
export const OWN_AUTHOR = "app";

/** The actor kinds the history names in words; any other author is a person's handle, shown as written. */
const NAMED_KINDS: ReadonlySet<string> = new Set(["user", "device", "cli", "system", "external"]);

/** A comment's `at` (`YYYY-MM-DD HH:MM`, local in the vault's zone) as its date and time, or null when it isn't one. */
export function commentTime(at: string | null): { readonly date: string; readonly time: string } | null {
  const match = at === null ? null : /^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2})$/u.exec(at);
  return match === null ? null : { date: match[1] ?? "", time: match[2] ?? "" };
}

/** The links of a comment's text, as the core's parse found them, in the shape a title's chips take. */
export function commentMarks(parsed: Pick<ParsedNote, "links">): TitleMark[] {
  return parsed.links.map((l) => ({
    kind: "link",
    span: l.span,
    target: l.target,
    link: { kind: l.kind, syntax: l.syntax, target: l.target },
    heading: l.heading,
    text: l.text,
  }));
}

/**
 * The comment an edit is open on, as it was read when the edit began: its place then, its time,
 * author and text. Another comment deleted, or lines moving above, must not move the edit onto
 * another comment, so it is found again by these, never by its place alone.
 */
export interface EditedComment {
  readonly index: number;
  readonly at: string | null;
  readonly author: string | null;
  readonly text: string;
}

/**
 * Where the edited comment is now in `comments`, or null when it is gone: one with its time and
 * author and the text as read (the nearest to where it was), else the only one with its time and
 * author (its text changed meanwhile: the save then meets the conflict, R-3.6.163).
 */
export function editedIndex(comments: readonly TaskComment[], edited: EditedComment): number | null {
  const nearest = (indices: readonly number[]) =>
    indices.reduce<number | null>((best, i) => (best === null || Math.abs(i - edited.index) < Math.abs(best - edited.index) ? i : best), null);
  const same = comments.flatMap((c, i) => (c.at === edited.at && c.author === edited.author ? [i] : []));
  const asRead = same.filter((i) => comments[i]?.text === edited.text);
  if (asRead.length > 0) return nearest(asRead);
  return same.length === 1 ? (same[0] ?? null) : null;
}

/**
 * Each comment's key: its time, author and text with how many came before it alike, never its
 * line or place, so lines moving above (a Context list added, R-3.1.89) or another comment
 * deleted keep every box mounted. The one being edited is keyed apart, so its box keeps its draft
 * even when its text changes underneath.
 */
export function commentKeys(comments: readonly TaskComment[], editing: number | null): string[] {
  const seen = new Map<string, number>();
  return comments.map((c, i) => {
    if (i === editing) return "editing";
    const base = JSON.stringify([c.at, c.author, c.text]);
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return `${base}#${String(n)}`;
  });
}

/**
 * The thread and the add box. `focus` asks for the focus in the add box ("Comment…" in a task's
 * menu, R-3.6.164); `onFocused` says it was given. `onLink` opens a link as the title's do.
 */
export function TaskComments({
  row,
  comments,
  focus = false,
  onFocused,
  onLink,
}: {
  readonly row: TaskRow;
  readonly comments: readonly TaskComment[];
  readonly focus?: boolean;
  readonly onFocused?: (() => void) | undefined;
  readonly onLink: (link: LinkRef) => void;
}) {
  const t = useT();
  const core = useCore();
  const { bump } = useAppState();
  const { apply } = useTaskActions();
  const undoToast = useUndoToast();
  const headingId = useId();
  const [edited, setEdited] = useState<EditedComment | null>(null);
  const editing = edited === null ? null : editedIndex(comments, edited);
  const setEditing = (i: number | null) => {
    const comment = i === null ? undefined : comments[i];
    setEdited(i === null || comment === undefined ? null : { index: i, at: comment.at, author: comment.author, text: comment.text });
  };
  const [changed, setChanged] = useState(false);
  // The edited comment is not found (deleted here or on another device, or changed while another
  // of the app's comments has its time): the edit closes, set while rendering (React's pattern for
  // state that follows props), so it never reopens on another. When comments with its time and
  // author are still there, it was changed meanwhile, and that is said in place as a conflict is
  // (R-3.6.163), so the draft never goes without a word.
  if (edited !== null && editing === null) {
    setEdited(null);
    if (comments.some((c) => c.at === edited.at && c.author === edited.author)) setChanged(true);
  }
  const keys = commentKeys(comments, editing);
  // The links in each comment, from the core's parse of its text (only the core reads markdown).
  const texts = comments.map((c) => c.text);
  const parsed = useLoad(() => Promise.all(texts.map((text) => core.parseNote(row.path, text))), [core, row.path, texts.join("\u0000")]);
  const marks = comments.map((_, i) => (parsed.status === "ready" ? commentMarks(parsed.value[i] ?? { links: [] }) : []));
  const states = useTitleLinkStates(marks.map((title_marks) => ({ vault: row.vault, path: row.path, title_marks })));

  /** A comment changed meanwhile (R-3.6.163): said here, and the thread read again. */
  const conflicted = (error: CoreError) => {
    if (error.code !== "conflict") return false;
    setChanged(true);
    setEditing(null);
    bump();
    return true;
  };
  const add = async (text: string) => {
    setChanged(false);
    return (await apply(row, [{ kind: "add_comment", task: refOf(row), text }])) !== null;
  };
  const edit = async (index: number, expected: string, text: string) => {
    setChanged(false);
    const result = await apply(row, [{ kind: "edit_comment", task: refOf(row), index, text, expected }], conflicted);
    if (result !== null) setEditing(null);
    return result !== null;
  };
  const remove = async (index: number, comment: TaskComment) => {
    setChanged(false);
    const result = await apply(row, [{ kind: "delete_comment", task: refOf(row), index, expected: comment.text }], conflicted);
    if (result !== null) undoToast(row.vault, result, t("comments.deleted"));
  };

  return (
    <section className="detail__section comments" aria-labelledby={headingId}>
      <h3 id={headingId}>{t("comments.title")}</h3>
      {comments.length === 0 ? (
        <p className="detail__empty">{t("comments.none")}</p>
      ) : (
        <TitleLinkStates states={states}>
          <ul className="comments__list" aria-labelledby={headingId}>
            {comments.map((comment, i) => (
              <li key={keys[i]} className="comment">
                {editing === i && edited !== null ? (
                  <CommentBox
                    row={row}
                    initial={edited.text}
                    label={t("comments.editField")}
                    submit={t("comments.save")}
                    // The text as read when the edit began is `expected` (R-3.6.163).
                    onSubmit={(text) => edit(i, edited.text, text)}
                    onCancel={() => {
                      setEditing(null);
                    }}
                    autoFocus
                  />
                ) : (
                  <CommentView
                    row={row}
                    comment={comment}
                    marks={marks[i] ?? []}
                    onLink={onLink}
                    onEdit={() => {
                      setChanged(false);
                      setEditing(i);
                    }}
                    onDelete={() => void remove(i, comment)}
                  />
                )}
              </li>
            ))}
          </ul>
        </TitleLinkStates>
      )}
      {changed && (
        <p className="section__status section__status--error" role="alert">
          {t("comments.changed")}
        </p>
      )}
      <CommentBox row={row} initial="" label={t("comments.add")} submit={t("comments.post")} onSubmit={add} focus={focus} onFocused={onFocused} />
    </section>
  );
}

/** Who wrote a comment (R-3.6.162): "You" for the app's own, an agent by its display name and mark, a person's handle as written. */
function CommentAuthor({ row, author }: { readonly row: TaskRow; readonly author: string }) {
  const t = useT();
  const agents = useAgents();
  const { kind, name } = parseActor(author);
  if (author === OWN_AUTHOR) return <span className="comment__author">{t("comments.you")}</span>;
  if (kind === "agent" && name !== "") {
    const identity = agentIn(agents.status === "ready" ? agents.value : [], row.vault, name);
    const shown = shownAgentName({ name: identity?.name ?? name, label: identity?.label ?? null });
    return (
      <span className="comment__author">
        <AgentMark name={shown} color={identity?.color ?? null} decorative />
        {t("actor.agent", { name: shown })}
      </span>
    );
  }
  return <span className="comment__author">{NAMED_KINDS.has(kind) ? actorText(t, author) : author}</span>;
}

/** One comment as read: author, time, text with its links; Edit and Delete on the app's own. */
function CommentView({
  row,
  comment,
  marks,
  onLink,
  onEdit,
  onDelete,
}: {
  readonly row: TaskRow;
  readonly comment: TaskComment;
  readonly marks: readonly TitleMark[];
  readonly onLink: (link: LinkRef) => void;
  readonly onEdit: () => void;
  readonly onDelete: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const when = commentTime(comment.at);
  const shownTime = when === null ? (comment.at ?? "") : formatDue(intl, when.date, when.time, dateFormat);
  // Only the app's own (R-3.6.163, §Q3 (a)): the core refuses another author's anyway.
  const own = comment.author === OWN_AUTHOR;
  return (
    <>
      {(comment.author !== null || comment.at !== null) && (
        <p className="comment__meta">
          {comment.author !== null && <CommentAuthor row={row} author={comment.author} />}
          {comment.at !== null && <time dateTime={when === null ? undefined : `${when.date}T${when.time}`}>{shownTime}</time>}
        </p>
      )}
      <p className="comment__text">
        <TitleText title={comment.text} marks={marks} place={row} focusable onLink={onLink} />
      </p>
      {own && (
        <div className="comment__actions">
          <button type="button" className="link-button" aria-label={t("comments.editLabel", { time: shownTime })} onClick={onEdit}>
            {t("comments.edit")}
          </button>
          <button type="button" className="link-button" aria-label={t("comments.deleteLabel", { time: shownTime })} onClick={onDelete}>
            {t("comments.delete")}
          </button>
        </div>
      )}
    </>
  );
}

/**
 * A comment's text box (R-3.6.162): several lines, Enter a new line and Ctrl/Cmd+Enter (or the
 * button) saves, `[[` offers the vault's notes and headings as the Outcome field does; Escape
 * cancels an edit. A blank text saves nothing. The add box empties once its comment is written.
 */
function CommentBox({
  row,
  initial,
  label,
  submit,
  onSubmit,
  onCancel,
  autoFocus = false,
  focus = false,
  onFocused,
}: {
  readonly row: TaskRow;
  readonly initial: string;
  readonly label: string;
  readonly submit: string;
  /** Writes the text; whether it was written. */
  readonly onSubmit: (text: string) => Promise<boolean>;
  readonly onCancel?: () => void;
  readonly autoFocus?: boolean;
  readonly focus?: boolean;
  readonly onFocused?: (() => void) | undefined;
}) {
  const t = useT();
  const keyboard = useKeyboardPlatform();
  const inputId = useId();
  const hintId = useId();
  const [busy, setBusy] = useState(false);
  // Notes and headings: a comment links what it is about, as an Outcome does (R-3.6.71).
  const suggest = useLinkSuggest<HTMLTextAreaElement>({ vault: row.vault, initial, tasks: false, label: t("taskNotes.suggestions") });
  const field = suggest.field.ref;
  useEffect(() => {
    if (!autoFocus && !focus) return;
    const box = field.current;
    if (box === null) return;
    box.focus();
    box.setSelectionRange(box.value.length, box.value.length);
    if (focus) {
      box.scrollIntoView({ block: "nearest" });
      onFocused?.();
    }
  }, [autoFocus, focus, onFocused, field]);
  const save = () => {
    const text = suggest.text;
    if (busy || text.trim() === "") return;
    setBusy(true);
    void onSubmit(text).then((done) => {
      setBusy(false);
      if (!done || initial !== "") return;
      // Only the comment written leaves the box: what was typed after it started stays.
      const now = field.current?.value ?? text;
      if (now === text) {
        suggest.edit("", 0);
        suggest.focusAt(0);
      } else if (now.startsWith(text)) {
        const rest = now.slice(text.length);
        suggest.edit(rest, rest.length);
      }
    });
  };
  return (
    <form
      className="comment-box"
      aria-busy={busy}
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
    >
      <label htmlFor={inputId} className="outcome__label">
        {label}
      </label>
      <textarea
        id={inputId}
        {...suggest.field}
        className="outcome__input comment-box__input"
        rows={3}
        aria-describedby={hintId}
        onKeyDown={(event) => {
          if (suggest.onKeyDown(event)) return;
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            save();
          } else if (event.key === "Escape" && onCancel !== undefined) {
            event.preventDefault();
            event.stopPropagation();
            onCancel();
          }
        }}
      />
      {suggest.listbox}
      <p id={hintId} className="dialog__note">
        {t("comments.hint", { mod: keyboard === "mac" ? "⌘" : t("shortcut.mod") })}
      </p>
      <div className="comment-box__actions">
        {onCancel !== undefined && (
          <button type="button" className="button" onClick={onCancel}>
            {t("comments.cancel")}
          </button>
        )}
        <button type="submit" className="button button--primary" disabled={busy || suggest.text.trim() === ""}>
          {submit}
        </button>
      </div>
    </form>
  );
}
