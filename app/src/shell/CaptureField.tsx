// The capture field shared by quick capture and every list's "Add task" row (06 "Quick capture",
// "Add task"): the core reads the text as it is typed and its chips are highlighted in place;
// clicking a chip turns it back into plain text. `>` picks a note or project, `@` an assignee and
// `#` a project (R-3.7.15). The UI tracks positions only; the core does all the parsing.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import type { CoreApi } from "../core/api";
import { useCore } from "../core/CoreProvider";
import { OffsetMap } from "../core/spans";
import type { CaptureField as Field, CapturePreview, DateOrder, Span, VaultId, VaultScope, VaultSummary } from "../core/types";
import { dateOrderOf } from "../i18n/dateFormat";
import { useDateFormat } from "../i18n/I18nProvider";
import { captureGrammarFor } from "../i18n/locales";
import type { MessageKey } from "../i18n/messages";
import { useT } from "../i18n/useT";
import { useAppState } from "./AppState";
import { insertPick, pickerAt, rankProjects, shiftIgnored, SIGIL_OF } from "./capture";
import { GLYPHS, handle } from "./format";

const FIELD_LABELS: Readonly<Record<Field, MessageKey>> = {
  due: "capture.field.due",
  start: "capture.field.start",
  remind: "capture.field.remind",
  every: "capture.field.every",
  priority: "capture.field.priority",
  assign: "capture.field.assign",
  target: "capture.field.target",
  project: "capture.field.project",
};

/** The title of the project a save made (R-3.6.18), as the core has it after the save, not from a
 * preview, which can lag what was typed; its key when the projects cannot be listed. */
export async function createdProjectName(core: CoreApi, vault: VaultId, key: string): Promise<string> {
  try {
    const projects = await core.listProjects({ kind: "vault", vault });
    return projects.find((p) => p.key === key)?.title ?? key;
  } catch {
    // The task is saved; the toast names the key rather than fail the save (the call is reported).
    return key;
  }
}

/** What has been typed so far: the text and the chips clicked back to text. */
export interface CaptureDraft {
  readonly text: string;
  readonly ignored: readonly Span[];
}

interface Suggestion {
  readonly key: string;
  readonly name: string;
}

/** The capture text's state: what is typed, the core's reading of it, and the picker. */
export interface CaptureState {
  readonly vault: VaultSummary | null;
  readonly text: string;
  readonly ignored: readonly Span[];
  readonly preview: CapturePreview | null;
  readonly caret: number;
  readonly grammar: string;
  /** What a save sends as `date_order`: the date format's order, null for the grammar's (R-3.7.12). */
  readonly dateOrder: DateOrder | null;
  readonly suggestions: readonly Suggestion[];
  readonly change: (text: string, caret: number) => void;
  readonly setCaret: (caret: number) => void;
  /** Puts the picked name in place of the word being typed; the caret after it. */
  readonly pick: (name: string) => number | null;
  readonly ignore: (span: Span) => void;
  /** Empties the field for the next task. */
  readonly clear: () => void;
}

/** The state behind a capture field, previewed by the core in `vault` (whose projects `#` names). */
export function useCaptureState(vault: VaultSummary | null, initial?: CaptureDraft, onDraft?: (draft: CaptureDraft) => void): CaptureState {
  const core = useCore();
  const intl = useIntl();
  // R-3.7.12: the grammar the core parses with, chosen for the UI locale.
  const grammar = captureGrammarFor(intl.locale);
  // The order numeric dates are typed in (Settings → Date format); null follows the grammar.
  const dateOrder = dateOrderOf(useDateFormat().preference);
  const { scope: appScope } = useAppState();
  // The `#` and `>` pickers offer the vault the task goes to.
  const scope: VaultScope = vault === null ? appScope : { kind: "vault", vault: vault.id };
  const scopeKey = JSON.stringify(scope);
  const [text, setText] = useState(initial?.text ?? "");
  const [ignored, setIgnored] = useState<readonly Span[]>(initial?.ignored ?? []);
  const [preview, setPreview] = useState<CapturePreview | null>(null);
  const [caret, setCaret] = useState(0);
  const [suggestions, setSuggestions] = useState<readonly Suggestion[]>([]);
  const request = useRef(0);
  useEffect(() => {
    onDraft?.({ text, ignored });
  }, [onDraft, text, ignored]);

  // Ask the core how it reads the text; only the newest answer counts.
  useEffect(() => {
    if (vault === null || text.trim() === "") return;
    request.current += 1;
    const id = request.current;
    core.capturePreview(text, ignored, grammar, vault.id, dateOrder).then(
      (next) => {
        if (id === request.current) setPreview(next);
      },
      () => {
        // Without a preview the text is still saved as typed; chips are a convenience.
        if (id === request.current) setPreview(null);
      },
    );
  }, [core, vault, text, ignored, grammar, dateOrder]);

  const picker = pickerAt(text, caret);
  const pickerKey = picker === null ? "" : `${picker.kind}:${picker.query}`;
  useEffect(() => {
    if (picker === null || vault === null) return;
    let current = true;
    const load =
      picker.kind === "assign"
        ? core.listAssignees(scope).then((names) => names.filter((n) => n.toLowerCase().startsWith(picker.query.toLowerCase())).map((name) => ({ key: name, name })))
        : picker.kind === "project"
          ? core.listProjects(scope).then((projects) => rankProjects(projects, picker.query, intl.locale).map((p) => ({ key: `${p.vault}:${p.key}`, name: p.title })))
          : core.search(scope, picker.query, ["notes"]).then((hits) => hits.map((hit) => ({ key: `${hit.vault}:${hit.path}`, name: hit.label })));
    load.then(
      (list) => {
        if (current) setSuggestions(list.slice(0, 8));
      },
      () => {
        if (current) setSuggestions([]);
      },
    );
    return () => {
      current = false;
    };
    // pickerKey stands for the picker's kind and query, scopeKey for the scope.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `picker` and `scope` are new objects every render
  }, [core, scopeKey, vault, pickerKey, intl.locale]);

  const change = useCallback(
    (next: string, nextCaret: number) => {
      setIgnored((list) => shiftIgnored(text, next, list));
      setText(next);
      setCaret(nextCaret);
      if (next.trim() === "") setPreview(null);
    },
    [text],
  );

  const pick = (name: string) => {
    if (picker === null) return null;
    const result = insertPick(text, caret, picker.from, SIGIL_OF[picker.kind], name);
    change(result.text, result.caret);
    setSuggestions([]);
    return result.caret;
  };

  return {
    vault,
    text,
    ignored,
    preview: text.trim() === "" ? null : preview,
    caret,
    grammar,
    dateOrder,
    suggestions: picker === null ? [] : suggestions,
    change,
    setCaret,
    pick,
    ignore: (span) => {
      setIgnored((list) => [...list, span]);
    },
    clear: () => {
      setText("");
      setIgnored([]);
      setPreview(null);
      setCaret(0);
    },
  };
}

/** The typed text with the chips' words highlighted, drawn behind the transparent input. */
function Highlights({ text, preview, backdropRef }: { readonly text: string; readonly preview: CapturePreview | null; readonly backdropRef: React.RefObject<HTMLDivElement | null> }) {
  const map = new OffsetMap(text);
  const parts: React.ReactNode[] = [];
  let at = 0;
  for (const chip of [...(preview?.chips ?? [])].sort((a, b) => a.span.start - b.span.start)) {
    const { from, to } = map.range(chip.span);
    if (from < at || to <= from) continue;
    parts.push(text.slice(at, from));
    parts.push(
      <mark key={from} className={`capture__mark capture__mark--${chip.field}`}>
        {text.slice(from, to)}
      </mark>,
    );
    at = to;
  }
  parts.push(text.slice(at));
  return (
    <div ref={backdropRef} className="capture__backdrop" aria-hidden="true">
      {parts}
    </div>
  );
}

/** The input with its highlights, the picker under it, and the chips (R-3.6.18). */
export function CaptureInput({
  state,
  label,
  placeholder,
  onKeyDown,
  autoFocus = false,
}: {
  readonly state: CaptureState;
  readonly label: string;
  readonly placeholder: string;
  readonly onKeyDown?: (event: React.KeyboardEvent<HTMLInputElement>) => void;
  readonly autoFocus?: boolean;
}) {
  const t = useT();
  const inputId = useId();
  const listId = useId();
  const backdrop = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const { text, preview, suggestions } = state;
  // Focus moves into a field the user just opened to type into.
  useEffect(() => {
    if (autoFocus) input.current?.focus();
  }, [autoFocus]);
  const picker = pickerAt(text, state.caret);
  const showSuggestions = picker !== null && suggestions.length > 0;
  const map = new OffsetMap(text);
  const chips = preview?.chips ?? [];
  const project = preview?.project ?? null;
  const pickerLabel: MessageKey = picker?.kind === "assign" ? "capture.pickAssignee" : picker?.kind === "project" ? "capture.pickProject" : "capture.pickTarget";
  return (
    <>
      <label htmlFor={inputId} className="visually-hidden">
        {label}
      </label>
      <div className="capture__field">
        <Highlights text={text} preview={preview} backdropRef={backdrop} />
        <input
          id={inputId}
          ref={input}
          className="capture__input"
          type="text"
          autoComplete="off"
          role="combobox"
          aria-expanded={showSuggestions}
          aria-controls={listId}
          aria-autocomplete="list"
          placeholder={placeholder}
          value={text}
          disabled={state.vault === null}
          onChange={(event) => {
            state.change(event.target.value, event.target.selectionStart ?? event.target.value.length);
          }}
          onSelect={(event) => {
            state.setCaret(event.currentTarget.selectionStart ?? 0);
          }}
          onScroll={(event) => {
            if (backdrop.current !== null) backdrop.current.scrollLeft = event.currentTarget.scrollLeft;
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      <ul id={listId} role="listbox" aria-label={t(pickerLabel)} className="picker" hidden={!showSuggestions}>
        {showSuggestions &&
          suggestions.map((s) => (
            <li key={s.key} role="option" aria-selected={false}>
              <button
                type="button"
                className="picker__option"
                onMouseDown={(event) => {
                  event.preventDefault();
                  const at = state.pick(s.name);
                  if (at === null) return;
                  requestAnimationFrame(() => {
                    input.current?.focus();
                    input.current?.setSelectionRange(at, at);
                  });
                }}
              >
                {picker.kind === "assign" ? handle(s.name) : s.name}
              </button>
            </li>
          ))}
      </ul>
      {chips.length > 0 && (
        <div className="capture__chips" role="group" aria-label={t("capture.chips")}>
          {chips.map((chip) => {
            const { from, to } = map.range(chip.span);
            const words = text.slice(from, to);
            // An unknown `#Name` is a new project, made when the task is saved (§Q7).
            const isNew = chip.field === "project" && project !== null && !project.exists;
            const field = isNew ? t("capture.field.newProject") : t(FIELD_LABELS[chip.field]);
            const label = isNew ? (
              <span className="chip__field">{t("capture.newProject", { name: project.name })}</span>
            ) : (
              <>
                <span className="chip__field">{field}</span> {words}
              </>
            );
            return (
              <button
                key={`${String(chip.span.start)}-${chip.field}`}
                type="button"
                className={`chip chip--capture capture__mark--${chip.field}${isNew ? " chip--new" : ""}`}
                aria-label={t("capture.chipUndo", { field, words })}
                onClick={() => {
                  state.ignore(chip.span);
                }}
              >
                {label} <span aria-hidden="true">{GLYPHS.remove}</span>
              </button>
            );
          })}
        </div>
      )}
    </>
  );
}
