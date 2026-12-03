// SPDX-License-Identifier: AGPL-3.0-or-later
// The Context section of "Give this to an agent" and of "Edit context" (R-3.6.85; decision
// 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links): the core's pack for
// the task (R-3.10.34), the person's notes and links and the links found, each with its reason;
// what the person keeps, pins, adds, writes and removes becomes the task's `Context:` list
// (R-3.1.72) when they give it or save. The agent opens the links it needs.
import { useId, useRef, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { ContextEntry, ContextPack, ContextTextCheck, SearchHit, TaskRef } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { SuggestionOption } from "../tasks/SuggestionOption";
import { useList, useT } from "../../i18n/useT";
import { arrowStep } from "../commands";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { insertFor } from "../links/insertFor";
import { errorReason } from "../errors";
import { useLoad, type Load } from "../useLoad";
import { contextLink, contextName, itemKey, pickedItem, reasonText, type ContextItem } from "./context";

/** How many suggestions "Attach a note or task…" offers at once, as the Outcome field does. */
export const ATTACH_SUGGESTIONS = 8;

/** A note or task the person attached before writing, found with "Attach a note or task…". */
export interface AddedItem {
  readonly key: string;
  readonly link: string;
  readonly title: string;
}

/** What the person chose: the pack, and what they removed, pinned, attached and wrote. */
export interface ContextChoice {
  readonly pack: Load<ContextPack>;
  /** Items removed: left out of the pack (`exclude`) and of the list, until put back. */
  readonly removed: readonly ContextItem[];
  readonly pinned: ReadonlySet<string>;
  readonly added: readonly AddedItem[];
  /** Notes for the agent the person wrote, each a bullet without a link ("Add a note for the agent"). */
  readonly notes: readonly string[];
  readonly remove: (item: ContextItem) => void;
  readonly putBack: (item: ContextItem) => void;
  readonly pin: (item: ContextItem) => void;
  readonly unpin: (item: ContextItem) => void;
  readonly add: (item: AddedItem) => void;
  readonly dropAdded: (key: string) => void;
  readonly addNote: (text: string) => void;
  readonly dropNote: (text: string) => void;
  /** Whether anything differs from the task's list as written. */
  readonly changed: boolean;
}

const isAttached = (item: Pick<ContextEntry, "tier">) => item.tier === "attached";
const isFound = (item: Pick<ContextEntry, "tier">) => item.tier !== "task" && item.tier !== "attached";

/** The pack for `task`, read again whenever an item is removed or put back. */
export function useContextChoice(task: TaskRef): ContextChoice {
  const core = useCore();
  const [removed, setRemoved] = useState<readonly ContextItem[]>([]);
  const [pinned, setPinned] = useState<ReadonlySet<string>>(new Set());
  const [added, setAdded] = useState<readonly AddedItem[]>([]);
  const [notes, setNotes] = useState<readonly string[]>([]);
  const exclude = promptItems({ removed }).exclude.map(contextName);
  const pack = useLoad(() => core.getTaskContext(task, { exclude }), [core, task.vault, task.path, task.line, task.id, exclude.join("\n")]);
  return {
    pack,
    removed,
    pinned,
    added,
    notes,
    remove: (item) => {
      setRemoved((list) => [...list, item]);
    },
    putBack: (item) => {
      setRemoved((list) => list.filter((r) => itemKey(r) !== itemKey(item)));
    },
    pin: (item) => {
      setPinned((set) => new Set([...set, itemKey(item)]));
    },
    unpin: (item) => {
      setPinned((set) => new Set([...set].filter((k) => k !== itemKey(item))));
    },
    add: (item) => {
      setAdded((list) => (list.some((a) => a.key === item.key || a.link === item.link) ? list : [...list, item]));
    },
    dropAdded: (key) => {
      setAdded((list) => list.filter((a) => a.key !== key));
    },
    addNote: (text) => {
      const note = text.trim();
      if (note !== "") setNotes((list) => (list.includes(note) ? list : [...list, note]));
    },
    dropNote: (text) => {
      setNotes((list) => list.filter((n) => n !== text));
    },
    changed: removed.length > 0 || pinned.size > 0 || added.length > 0 || notes.length > 0,
  };
}

/**
 * The items the list shows from a pack: its items without those removed here and those an added
 * item already stands for, the task first.
 */
export function shownItems(choice: Pick<ContextChoice, "removed" | "added">, pack: ContextPack): readonly ContextEntry[] {
  const hidden = new Set(choice.removed.map(itemKey));
  const added = new Set(choice.added.map((a) => a.link));
  return pack.items.filter((i) => !hidden.has(itemKey(i)) && !(i.tier !== "task" && added.has(contextLink(i) ?? "")));
}

/**
 * What the choice changes in the task's `Context:` list (R-3.6.85): `add`, the items pinned and
 * those attached, each once; `add_text`, the notes written for the agent; `remove`, the entries
 * of the items removed (a text bullet by its text). Everything else the list has stays as
 * written (decision 2026-11-30-give-and-edit-context-send-what-to-add-and-remove). An item with
 * no stable link is skipped.
 */
export function contextEdit(
  choice: Pick<ContextChoice, "pinned" | "added" | "removed" | "notes">,
  pack: ContextPack,
): { add: string[]; add_text: string[]; remove: string[] } {
  const hidden = new Set(choice.removed.map(itemKey));
  const pinned = pack.items.filter((i) => isFound(i) && choice.pinned.has(itemKey(i)) && !hidden.has(itemKey(i)));
  const linked = (items: readonly ContextItem[]) => items.map(contextLink).filter((l): l is string => l !== null);
  const add = [...new Set([...linked(pinned), ...choice.added.map((a) => a.link)])];
  return { add, add_text: [...choice.notes], remove: [...new Set(linked(choice.removed))] };
}

/**
 * The items the pack is asked without, and the ready prompt names as `exclude`: those removed,
 * but a change from history (named by its file's path, which would leave the note out too) and
 * a text bullet (only ever in the attached tier, which `exclude` never touches; it is taken off
 * the list by its text, and its `path:line` name may name a task below it once Give has written).
 */
export function promptItems(choice: Pick<ContextChoice, "removed">): { exclude: ContextItem[] } {
  return { exclude: choice.removed.filter((r) => r.kind !== "change" && r.kind !== "text") };
}

/** How many items are the person's (their list, pins, attachments and notes) and how many were found. */
export function counts(choice: Pick<ContextChoice, "pinned" | "added" | "notes">, items: readonly ContextEntry[]): { yours: number; found: number } {
  const pinned = items.filter((i) => isFound(i) && choice.pinned.has(itemKey(i))).length;
  const attached = items.filter(isAttached).length;
  const found = items.filter((i) => isFound(i) && !choice.pinned.has(itemKey(i))).length;
  return { yours: attached + pinned + choice.added.length + choice.notes.length, found };
}

function PinMark() {
  const t = useT();
  return (
    <span className="context-item__pin" role="img" aria-label={t("give.pinned")} title={t("give.pinned")}>
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M9 4h6l-1 6 3 3H7l3-3zM12 13v7" />
      </svg>
    </span>
  );
}

/**
 * One item of the list: the task (its title opens a preview of its text), a note the person wrote
 * (its text), or a link (its title, and the words after it or a task's Outcome); its reason, pin
 * mark and actions.
 */
function Item({ item, choice, previewing, onPreview }: { readonly item: ContextEntry; readonly choice: ContextChoice; readonly previewing: boolean; readonly onPreview: () => void }) {
  const t = useT();
  const list = useList();
  const previewId = useId();
  const key = itemKey(item);
  const attached = isAttached(item);
  const pinned = choice.pinned.has(key);
  const isTask = item.tier === "task";
  const isText = item.kind === "text";
  const shown = isText ? item.text : item.title;
  return (
    <li className="context-item">
      <div className="context-item__head">
        {isTask ? (
          <button type="button" className="context-item__title" aria-expanded={previewing} aria-controls={previewId} onClick={onPreview}>
            {item.title}
          </button>
        ) : (
          <span className={isText ? "context-item__text" : "context-item__title context-item__title--plain"}>{shown}</span>
        )}
        {(attached || pinned) && <PinMark />}
      </div>
      {!isTask && !isText && item.text !== "" && <p className="context-item__why">{item.text}</p>}
      <p className="context-item__meta">{reasonText(t, list, item.reason)}</p>
      {!isTask && (
        <div className="context-item__actions">
          {!attached && contextLink(item) !== null && (
            <button
              type="button"
              className="button button--small"
              aria-pressed={pinned}
              aria-label={t(pinned ? "give.unpinThis" : "give.pinThis", { title: shown })}
              onClick={() => {
                if (pinned) choice.unpin(item);
                else choice.pin(item);
              }}
            >
              {t(pinned ? "give.unpin" : "give.pin")}
            </button>
          )}
          <button
            type="button"
            className="button button--small"
            aria-label={t("give.removeThis", { title: shown })}
            onClick={() => {
              choice.unpin(item);
              choice.remove(item);
            }}
          >
            {t("give.remove")}
          </button>
        </div>
      )}
      {isTask && previewing && (
        <pre id={previewId} className="context-item__preview" role="region" aria-label={t("give.previewOf", { title: item.title })} tabIndex={0}>
          {item.text}
        </pre>
      )}
    </li>
  );
}

/** Why "Add a note for the agent" did not list a text: the core's verdict, in words. */
const REFUSAL = {
  empty: "give.noteRefused.empty",
  link: "give.noteRefused.link",
  markdown: "give.noteRefused.markdown",
  line_break: "give.noteRefused.lineBreak",
} as const satisfies Record<Exclude<ContextTextCheck["kind"], "text">, MessageKey>;

/**
 * "Add a note for the agent": a line the list keeps as written, which the agent gets word for
 * word. Add asks the core how the text would be written (R-3.1.72): a text it would refuse, or
 * one that would write nothing, is not listed, and the field says why under it (review question
 * app-ui#2, assumed 2026-11-30, not confirmed).
 */
function AddNote({ onAdd }: { readonly onAdd: (text: string) => void }) {
  const t = useT();
  const list = useList();
  const core = useCore();
  const inputId = useId();
  const whyId = useId();
  const [text, setText] = useState("");
  const [why, setWhy] = useState<MessageKey | CoreError | null>(null);
  const asked = useRef(0);
  const add = () => {
    if (text.trim() === "") return;
    asked.current += 1;
    const id = asked.current;
    core.contextText(text).then(
      (check) => {
        if (id !== asked.current) return;
        if (check.kind === "text") {
          onAdd(check.text);
          setText("");
          setWhy(null);
        } else setWhy(REFUSAL[check.kind]);
      },
      (raw: unknown) => {
        if (id === asked.current) setWhy(toCoreError(raw));
      },
    );
  };
  const refused = why !== null;
  return (
    <div className="context__note-field">
      <label htmlFor={inputId} className="context__label">
        {t("give.note")}
      </label>
      <div className="context__note-row">
        <input
          id={inputId}
          type="text"
          className="outcome__input"
          autoComplete="off"
          value={text}
          aria-invalid={refused}
          aria-describedby={refused ? whyId : undefined}
          onChange={(event) => {
            // A newer text: an answer about the one before is no longer its answer.
            asked.current += 1;
            setText(event.target.value.replace(/[\r\n]+/gu, " "));
            setWhy(null);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              add();
            }
          }}
        />
        <button type="button" className="button button--small" disabled={text.trim() === ""} onClick={add}>
          {t("give.noteAdd")}
        </button>
      </div>
      {why !== null && (
        <p id={whyId} className="dialog__note dialog__note--error" role="alert">
          {typeof why === "string" ? t(why, { attach: t("give.attach") }) : errorReason(t, list, why)}
        </p>
      )}
    </div>
  );
}

/** "Attach a note or task…": the link suggestions (R-3.6.21) over the task's vault; a pick is added to the list. */
function Attach({ task, onPick }: { readonly task: TaskRef; readonly onPick: (item: AddedItem, hit: SearchHit) => void }) {
  const t = useT();
  const core = useCore();
  const reportError = useReportError();
  const inputId = useId();
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [hits, setHits] = useState<readonly SearchHit[]>([]);
  const [active, setActive] = useState(0);
  const asked = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const search = (next: string) => {
    setText(next);
    setActive(0);
    asked.current += 1;
    const id = asked.current;
    if (next.trim() === "") {
      setHits([]);
      return;
    }
    // Links resolve in the task's vault only (R-3.2.22), so only its notes and tasks are offered.
    core.suggest({ kind: "vault", vault: task.vault }, next, ["notes", "headings", "tasks"]).then(
      (list) => {
        if (id === asked.current) setHits(list.slice(0, ATTACH_SUGGESTIONS));
      },
      () => {
        if (id === asked.current) setHits([]);
      },
    );
  };
  const pick = (hit: SearchHit | undefined) => {
    if (hit === undefined) return;
    // A task without an id is given one first, so it is attached by its id (R-3.6.21).
    void insertFor(core, hit).then(
      (insert) => {
        // The hit as it is now: with the id it was just given.
        onPick({ key: `s:${insert}`, link: `[[${insert}]]`, title: hit.label }, { ...hit, insert });
        setText("");
        setHits([]);
        input.current?.focus();
      },
      (raw: unknown) => {
        reportError(raw);
      },
    );
  };
  if (!open)
    return (
      <button
        type="button"
        className="button context__attach"
        onClick={() => {
          setOpen(true);
          requestAnimationFrame(() => input.current?.focus());
        }}
      >
        {t("give.attach")}
      </button>
    );
  const selected = Math.min(active, Math.max(hits.length - 1, 0));
  const optionId = (i: number) => `${listId}-${String(i)}`;
  const shown = hits.length > 0;
  return (
    <div className="context__attach-field">
      <label htmlFor={inputId} className="context__label">
        {t("give.attachSearch")}
      </label>
      <input
        id={inputId}
        ref={input}
        type="text"
        className="outcome__input"
        autoComplete="off"
        role="combobox"
        aria-expanded={shown}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={shown ? optionId(selected) : undefined}
        value={text}
        onChange={(event) => {
          search(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape" && (shown || text !== "")) {
            // Closes the suggestions, not the dialog.
            event.preventDefault();
            event.stopPropagation();
            setHits([]);
            return;
          }
          if (!shown) return;
          const next = arrowStep(event.key, selected, hits.length);
          if (next !== null) {
            event.preventDefault();
            setActive(next);
          } else if (event.key === "Enter") {
            event.preventDefault();
            pick(hits[selected]);
          }
        }}
      />
      <ul id={listId} role="listbox" aria-label={t("give.attachSuggestions")} className="outcome__list" hidden={!shown}>
        {hits.map((hit, i) => (
            <SuggestionOption key={`${hit.kind}:${hit.path}:${String(hit.task?.line ?? "")}:${hit.insert}`} hit={hit} id={optionId(i)} selected={i === selected} onPick={pick} />
          ))}
      </ul>
      {text.trim() !== "" && !shown && <p className="dialog__note">{t("give.attachNone")}</p>}
    </div>
  );
}

/** The Context section: the count, the list, what was left out, Attach and "Add a note for the agent". */
export function ContextSection({ task, choice, headingLevel = 3 }: { readonly task: TaskRef; readonly choice: ContextChoice; readonly headingLevel?: 2 | 3 }) {
  const t = useT();
  const headingId = useId();
  const [previewing, setPreviewing] = useState<string | null>(null);
  const Heading = headingLevel === 2 ? "h2" : "h3";
  const Sub = headingLevel === 2 ? "h3" : "h4";
  const { pack } = choice;
  const value = pack.status === "ready" ? pack.value : null;
  const items = value === null ? [] : shownItems(choice, value);
  const count = counts(choice, items);
  return (
    <section className="context" aria-labelledby={headingId}>
      <Heading id={headingId} className="context__title">
        {t("give.context")}
      </Heading>
      {pack.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {pack.status === "error" && <CoreErrorMessage error={pack.error} />}
      {value !== null && (
        <>
          <p className="context__count">{t("give.count", count)}</p>
          <p className="dialog__note">{t("give.contextHint")}</p>
          <ul className="context__list" aria-labelledby={headingId}>
            {items.map((item) => (
              <Item
                key={itemKey(item)}
                item={item}
                choice={choice}
                previewing={previewing === itemKey(item)}
                onPreview={() => {
                  setPreviewing((p) => (p === itemKey(item) ? null : itemKey(item)));
                }}
              />
            ))}
            {choice.added.map((a) => (
              <AddedRow
                key={a.key}
                shown={a.title}
                onRemove={() => {
                  choice.dropAdded(a.key);
                }}
              />
            ))}
            {choice.notes.map((n) => (
              <AddedRow
                key={`n:${n}`}
                shown={n}
                text
                onRemove={() => {
                  choice.dropNote(n);
                }}
              />
            ))}
          </ul>
          {choice.removed.length > 0 && (
            <section className="context__group" aria-labelledby={`${headingId}-removed`}>
              <Sub id={`${headingId}-removed`} className="context__subtitle">
                {t("give.removed")}
              </Sub>
              <ul className="context__list">
                {choice.removed.map((r) => {
                  const shown = r.kind === "text" ? (r.text ?? r.title) : r.title;
                  return (
                    <li key={itemKey(r)} className="context-item">
                      <div className="context-item__head">
                        <span className="context-item__title context-item__title--plain">{shown}</span>
                      </div>
                      <div className="context-item__actions">
                        <button
                          type="button"
                          className="button button--small"
                          aria-label={t("give.putBackThis", { title: shown })}
                          onClick={() => {
                            choice.putBack(r);
                          }}
                        >
                          {t("give.putBack")}
                        </button>
                      </div>
                    </li>
                  );
                })}
              </ul>
            </section>
          )}
          <Attach
            task={task}
            onPick={(picked, hit) => {
              // Already listed, found by what it resolves to: found, it is pinned; attached or
              // the task itself: nothing to do.
              const there = pickedItem(hit, items);
              if (there === undefined) choice.add(picked);
              else if (isFound(there)) choice.pin(there);
            }}
          />
          <AddNote onAdd={choice.addNote} />
        </>
      )}
    </section>
  );
}

/** Something the person attached or wrote here, before writing: pinned, with Remove. */
function AddedRow({ shown, text = false, onRemove }: { readonly shown: string; readonly text?: boolean; readonly onRemove: () => void }) {
  const t = useT();
  return (
    <li className="context-item">
      <div className="context-item__head">
        <span className={text ? "context-item__text" : "context-item__title context-item__title--plain"}>{shown}</span>
        <PinMark />
      </div>
      <p className="context-item__meta">{t("give.reason.addedNow")}</p>
      <div className="context-item__actions">
        <button type="button" className="button button--small" aria-label={t("give.removeThis", { title: shown })} onClick={onRemove}>
          {t("give.remove")}
        </button>
      </div>
    </li>
  );
}
