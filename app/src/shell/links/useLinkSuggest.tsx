// SPDX-License-Identifier: AGPL-3.0-or-later
// `[[` link suggestions in a field (R-3.6.21, R-3.6.98): the Outcome field (R-3.6.71), a task title
// being edited (§Q13) and a task's comment box, a textarea (R-3.6.162). Typing `[[` lists notes and headings from the core's
// `suggest`, `[[@` tasks where the field takes them; a pick completes the link through what the
// core gave (`link_target`, a task's id given when it has none), so it points at what was picked.
import { useId, useLayoutEffect, useRef, useState, type ChangeEvent, type KeyboardEvent, type ReactNode, type RefObject, type SyntheticEvent } from "react";
import { useCore } from "../../core/CoreProvider";
import type { SearchHit, VaultId } from "../../core/types";
import { arrowStep } from "../commands";
import { useReportError } from "../CoreErrorMessage";
import { linkContext } from "../linkContext";
import { SuggestionOption } from "../tasks/SuggestionOption";
import { insertFor } from "./insertFor";

/** How many `[[` suggestions a field offers at once, as the capture pickers do. */
export const FIELD_SUGGESTIONS = 8;

/** The text with the `[[` being typed before `caret` completed as `[[insert]]`, and the caret after it. */
export function insertLink(text: string, caret: number, insert: string): { text: string; caret: number } | null {
  const found = linkContext(text.slice(0, caret));
  if (found === null) return null;
  const rest = text.slice(caret);
  // A `]]` typed already right after the caret is the link's own.
  const tail = rest.startsWith("]]") ? rest.slice(2) : rest;
  const before = `${text.slice(0, found.offset)}${insert}]]`;
  return { text: `${before}${tail}`, caret: before.length };
}

/** The fields that take suggestions: a one-line input, or a textarea (a comment, R-3.6.162). */
type Field = HTMLInputElement | HTMLTextAreaElement;

export interface LinkSuggest<E extends Field = HTMLInputElement> {
  readonly text: string;
  /** Sets the text and the caret, asking for suggestions when a `[[` is being typed. */
  readonly edit: (next: string, caret: number) => void;
  /** Focus back in the field once it has drawn, the caret at `caret` (or where it was). */
  readonly focusAt: (caret: number | null) => void;
  /** The field's combobox attributes, its value and its change and caret handlers. */
  readonly field: {
    readonly ref: RefObject<E | null>;
    readonly role: "combobox";
    readonly "aria-expanded": boolean;
    readonly "aria-controls": string;
    readonly "aria-autocomplete": "list";
    readonly "aria-activedescendant": string | undefined;
    readonly autoComplete: "off";
    readonly value: string;
    readonly onChange: (event: ChangeEvent<E>) => void;
    readonly onSelect: (event: SyntheticEvent<E>) => void;
  };
  /** The suggestions' keys while they show (arrows, Enter or Tab picks, Escape closes them): true when it took the key. */
  readonly onKeyDown: (event: KeyboardEvent<E>) => boolean;
  /** The suggestions' listbox. */
  readonly listbox: ReactNode;
}

export function useLinkSuggest<E extends Field = HTMLInputElement>({
  vault,
  initial,
  tasks,
  label,
}: {
  readonly vault: VaultId;
  readonly initial: string;
  readonly tasks: boolean;
  readonly label: string;
}): LinkSuggest<E> {
  const core = useCore();
  const reportError = useReportError();
  const listId = useId();
  const input = useRef<E>(null);
  const [text, setText] = useState(initial);
  const [caret, setCaret] = useState(initial.length);
  const [hits, setHits] = useState<{ readonly query: string; readonly tasks: boolean; readonly list: readonly SearchHit[] }>({ query: "", tasks: false, list: [] });
  const [active, setActive] = useState(0);
  const asked = useRef(0);
  const link = linkContext(text.slice(0, caret));
  // Only the answer for the `[[` being typed now is offered.
  const shown = link !== null && (tasks || !link.tasks) && hits.query === link.query && hits.tasks === link.tasks ? hits.list : [];
  const selected = Math.min(active, Math.max(shown.length - 1, 0));
  const optionId = (i: number) => `${listId}-${String(i)}`;
  const open = shown.length > 0;

  const edit = (next: string, at: number) => {
    setText(next);
    setCaret(at);
    setActive(0);
    const found = linkContext(next.slice(0, at));
    if (found === null || (found.tasks && !tasks)) return;
    asked.current += 1;
    const id = asked.current;
    // Links resolve in the field's vault only (R-3.2.22), so only its notes and tasks are offered.
    core.suggest({ kind: "vault", vault }, found.query, found.tasks ? ["tasks"] : ["notes", "headings"], null, FIELD_SUGGESTIONS).then(
      (list) => {
        if (id === asked.current) setHits({ query: found.query, tasks: found.tasks, list: list.slice(0, FIELD_SUGGESTIONS) });
      },
      () => {
        // Without suggestions the link is typed by hand; it is still written as typed.
        if (id === asked.current) setHits({ query: found.query, tasks: found.tasks, list: [] });
      },
    );
  };
  // Where the caret goes once the field shows the text it was set with: before the next key, so
  // what is typed next goes after the completed link.
  const placing = useRef<{ readonly caret: number | null } | null>(null);
  useLayoutEffect(() => {
    const want = placing.current;
    const field = input.current;
    if (want === null || field === null) return;
    placing.current = null;
    field.focus();
    if (want.caret !== null) field.setSelectionRange(want.caret, want.caret);
  });
  const focusAt = (at: number | null) => {
    placing.current = { caret: at };
  };
  const complete = (from: string, at: number, insert: string) => {
    const next = insertLink(from, at, insert);
    if (next === null) return;
    focusAt(next.caret);
    edit(next.text, next.caret);
  };
  const pick = (hit: SearchHit | undefined) => {
    if (hit === undefined) return;
    if (hit.insert !== "") {
      complete(text, caret, hit.insert);
      return;
    }
    // A task without an id is given one first (R-3.6.21); the link goes in unless the text changed meanwhile.
    const [before, at] = [text, caret];
    setHits({ query: "", tasks: false, list: [] });
    insertFor(core, hit).then(
      (insert) => {
        if (input.current?.value === before) complete(before, at, insert);
      },
      (raw: unknown) => {
        reportError(raw);
      },
    );
  };
  const onKeyDown = (event: KeyboardEvent<E>): boolean => {
    if (!open) return false;
    const next = arrowStep(event.key, selected, shown.length);
    if (next !== null) {
      event.preventDefault();
      setActive(next);
    } else if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      pick(shown[selected]);
    } else if (event.key === "Escape") {
      // Closes the suggestions, not what the field is in.
      event.preventDefault();
      event.stopPropagation();
      setHits({ query: "", tasks: false, list: [] });
    } else {
      return false;
    }
    return true;
  };
  return {
    text,
    edit,
    focusAt,
    field: {
      ref: input,
      role: "combobox",
      "aria-expanded": open,
      "aria-controls": listId,
      "aria-autocomplete": "list",
      "aria-activedescendant": open ? optionId(selected) : undefined,
      autoComplete: "off",
      value: text,
      onChange: (event) => {
        edit(event.target.value, event.target.selectionStart ?? event.target.value.length);
      },
      onSelect: (event) => {
        setCaret(event.currentTarget.selectionStart ?? 0);
      },
    },
    onKeyDown,
    listbox: (
      <ul id={listId} role="listbox" aria-label={label} className="outcome__list" hidden={!open}>
        {shown.map((hit, i) => (
          <SuggestionOption key={`${hit.kind}:${hit.path}:${hit.insert}:${String(hit.task?.line ?? "")}`} hit={hit} id={optionId(i)} selected={i === selected} onPick={pick} />
        ))}
      </ul>
    ),
  };
}
