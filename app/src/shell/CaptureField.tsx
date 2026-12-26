// SPDX-License-Identifier: AGPL-3.0-or-later
// The capture field shared by quick capture and every list's "Add task" row (06 "Quick capture",
// "Add task"): the core reads the text as it is typed and its chips are highlighted in place;
// clicking a chip, or its highlighted words, turns it back into plain text. `>` picks a note or project, `@` an assignee and
// `#` a project (R-3.7.15); `[[` offers notes and headings to link, as the editor does, the link
// kept in the title (R-3.6.161). The UI tracks positions only; the core does all the parsing.
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useIntl } from "react-intl";
import type { CoreApi } from "../core/api";
import { useCore } from "../core/CoreProvider";
import { OffsetMap } from "../core/spans";
import type { CaptureField as Field, CapturePreview, CaptureProject, DateOrder, ProjectStatus, Span, VaultId, VaultScope, VaultSummary } from "../core/types";
import { dateOrderOf } from "../i18n/dateFormat";
import { useDateFormat } from "../i18n/I18nProvider";
import { captureGrammarFor } from "../i18n/locales";
import type { MessageKey } from "../i18n/messages";
import { useT } from "../i18n/useT";
import { useKeyboardPlatform } from "../shortcuts/KeyboardPlatform";
import type { Platform } from "../shortcuts/keymap";
import { useAppState, useRevision } from "./AppState";
import { insertPick, pickerAt, rankProjects, shiftIgnored, SIGIL_OF, type PickerKind } from "./capture";
import { arrowStep } from "./commands";
import { linkContext } from "./linkContext";
import { insertLink } from "./links/useLinkSuggest";
import { GLYPHS, handle } from "./format";
import { isClosed, pickableProjects, shownStatus } from "./notes/projectFilter";
import { useProjectStatusWord } from "./notes/ProjectStatus";
import { labelHasHandle, matchPeople, orderPeople, personLabel } from "./people/people";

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

/**
 * The project the text names that does not exist yet (a new `#Name`, or a typed `@project(key)`
 * naming none, R-3.7.15), which saving asks "Create project “Name”?" about, from the preview of the
 * text as it is now; null when it names an existing project or none, or when the preview lags what
 * was typed (the save then makes a new `#Name` at the vault's top level, as before). Under a parent
 * (`under`, "Add subtask", R-3.6.158) a `#Name` is title text: only a token is asked about.
 */
export function unknownProject(state: CaptureState, under = false): CaptureProject | null {
  const project = state.current()?.project ?? null;
  if (project === null || project.exists) return null;
  return under && project.token !== true ? null : project;
}

/** What has been typed so far: the text and the chips clicked back to text. */
export interface CaptureDraft {
  readonly text: string;
  readonly ignored: readonly Span[];
}

interface Suggestion {
  readonly key: string;
  /** What a pick writes after the sigil. */
  readonly name: string;
  /** What the option shows, when not the name (a person's display name and handle, R-3.6.122). */
  readonly label?: string;
}

/** The capture text's state: what is typed, the core's reading of it, and the picker. */
export interface CaptureState {
  readonly vault: VaultSummary | null;
  readonly text: string;
  readonly ignored: readonly Span[];
  readonly preview: CapturePreview | null;
  /** The preview when it answers the text as it is now (the newest request has been answered),
   * else null: a save decides by it, never by an answer that lags what was typed. */
  readonly current: () => CapturePreview | null;
  readonly caret: number;
  readonly grammar: string;
  /** What a save sends as `date_order`: the date format's order, null for the grammar's (R-3.7.12). */
  readonly dateOrder: DateOrder | null;
  readonly suggestions: readonly Suggestion[];
  /** What the suggestions are for: a sigil's picker, a `[[` link (R-3.6.161), or none. */
  readonly picking: PickerKind | "link" | null;
  /** Hides the suggestions until what is typed for them changes (Escape). */
  readonly dismiss: () => void;
  readonly change: (text: string, caret: number) => void;
  readonly setCaret: (caret: number) => void;
  /** Puts the picked name in place of the word being typed (a `[[` link completed with `]]`); the caret after it. */
  readonly pick: (name: string) => number | null;
  readonly ignore: (span: Span) => void;
  /** Empties the field for the next task. */
  readonly clear: () => void;
}

/**
 * The state behind a capture field, previewed by the core in `vault` (whose projects `#` names).
 * With `placement` false ("Add subtask", R-3.6.158: the task goes under its parent), `>Name` and
 * `#Name` are kept as text: their chips are turned back into text as the core reads them, and
 * their pickers are not offered, as the core reads them on save.
 */
export function useCaptureState(
  vault: VaultSummary | null,
  initial?: CaptureDraft,
  onDraft?: (draft: CaptureDraft) => void,
  { placement = true }: { readonly placement?: boolean } = {},
): CaptureState {
  const core = useCore();
  const intl = useIntl();
  const t = useT();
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
  // The suggestions with what they answer (the picker's or link's key): only the answer for what is
  // typed now is offered, never the last picker's or query's while the new one loads, so Enter or
  // Tab never picks a stale row (R-3.6.161), as useLinkSuggest offers only its query's hits.
  const [suggested, setSuggested] = useState<{ readonly key: string; readonly list: readonly Suggestion[] }>({ key: "", list: [] });
  const request = useRef(0);
  /** The newest request answered (0: none) and its answer, kept together so a save never pairs
   * that request with an older preview a render has not caught up with yet. */
  const answered = useRef<{ readonly id: number; readonly preview: CapturePreview | null }>({ id: 0, preview: null });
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
        if (id !== request.current) return;
        // Words that would place the task elsewhere are text here: asked again with them so.
        const placing = placement
          ? []
          : next.chips.filter((c) => (c.field === "target" || c.field === "project") && !ignored.some((s) => s.start === c.span.start && s.end === c.span.end)).map((c) => c.span);
        if (placing.length > 0) {
          setIgnored([...ignored, ...placing]);
          return;
        }
        answered.current = { id, preview: next };
        setPreview(next);
      },
      () => {
        // Without a preview the text is still saved as typed; chips are a convenience.
        if (id !== request.current) return;
        answered.current = { id, preview: null };
        setPreview(null);
      },
    );
  }, [core, vault, text, ignored, grammar, dateOrder, placement]);

  // A `[[` being typed offers notes and headings (R-3.6.161), whatever sigil is inside it.
  const typedLink = linkContext(text.slice(0, caret));
  const link = typedLink === null || typedLink.tasks ? null : typedLink;
  const typed = link === null && typedLink === null ? pickerAt(text, caret) : null;
  // No `>` or `#` picker where the task's place is given (R-3.6.158).
  const picker = typed === null || placement || typed.kind === "assign" ? typed : null;
  const pickerKey = link !== null ? `link:${link.query}` : picker === null ? "" : `${picker.kind}:${picker.query}`;
  useEffect(() => {
    if (vault === null) return;
    if (link === null && picker === null) return;
    let current = true;
    const load: Promise<readonly Suggestion[]> =
      link !== null
        ? // Links resolve in the task's vault only (R-3.2.22): its notes and headings, as `suggest` ranks them.
          core.suggest({ kind: "vault", vault: vault.id }, link.query, ["notes", "headings"]).then((hits) =>
            hits.map((hit) => ({ key: `${hit.kind}:${hit.path}:${hit.insert}`, name: hit.insert, label: hit.label })),
          )
        : picker === null
          ? Promise.resolve([])
          : picker.kind === "assign"
        ? // The people list with names, matched as the assignee combobox matches (any word anywhere, those starting with it first; R-3.6.18, R-3.6.122): a pick writes `@handle`; each handle once across vaults.
          core.people(scope).then((people) => {
            const seen = new Set<string>();
            return matchPeople(orderPeople(people, intl.locale), picker.query, intl.locale)
              .filter((p) => !seen.has(p.handle.toLowerCase()) && Boolean(seen.add(p.handle.toLowerCase())))
              .map((p) => ({ key: p.handle, name: p.handle, label: labelHasHandle(p) ? personLabel(t, p) : `${personLabel(t, p)}${GLYPHS.separator}${handle(p.handle)}` }));
          })
          : picker.kind === "project"
            ? // Only active and paused projects are offered (R-3.6.60); a closed one's exact name still resolves.
              core.listProjects(scope).then((projects) => rankProjects(pickableProjects(projects), picker.query, intl.locale).map((p) => ({ key: `${p.vault}:${p.key}`, name: p.title })))
            : Promise.all([core.suggest(scope, picker.query, ["notes"]), core.listProjects(scope)]).then(([hits, projects]) => {
                // `>` offers no closed project's note either (R-3.6.60).
                const closed = new Set(projects.filter((p) => isClosed(shownStatus(p, projects))).map((p) => `${p.vault}:${p.path}`));
                return hits.filter((hit) => !closed.has(`${hit.vault}:${hit.path}`)).map((hit) => ({ key: `${hit.vault}:${hit.path}`, name: hit.label }));
              });
    const key = pickerKey;
    load.then(
      (list) => {
        if (current) setSuggested({ key, list: list.slice(0, 8) });
      },
      () => {
        if (current) setSuggested({ key, list: [] });
      },
    );
    return () => {
      current = false;
    };
    // pickerKey stands for the picker's kind and query (or the link's), scopeKey for the scope.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `picker`, `link` and `scope` are new objects every render
  }, [core, scopeKey, vault, pickerKey, intl.locale, t]);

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
    const result = link !== null ? insertLink(text, caret, name) : picker === null ? null : insertPick(text, caret, picker.from, SIGIL_OF[picker.kind], name);
    if (result === null) return null;
    change(result.text, result.caret);
    setSuggested({ key: pickerKey, list: [] });
    return result.caret;
  };

  return {
    vault,
    text,
    ignored,
    preview: text.trim() === "" ? null : preview,
    current: () => (text.trim() === "" || answered.current.id !== request.current ? null : answered.current.preview),
    caret,
    grammar,
    dateOrder,
    suggestions: (picker === null && link === null) || suggested.key !== pickerKey ? [] : suggested.list,
    picking: link !== null ? "link" : (picker?.kind ?? null),
    dismiss: () => {
      setSuggested({ key: pickerKey, list: [] });
    },
    change,
    setCaret,
    pick,
    ignore: (span) => {
      setIgnored((list) => (list.some((s) => s.start === span.start && s.end === span.end) ? list : [...list, span]));
    },
    clear: () => {
      setText("");
      setIgnored([]);
      setPreview(null);
      setCaret(0);
    },
  };
}

/** A highlighted phrase: the chip and its UTF-16 range in the text. */
interface Marked {
  readonly chip: CapturePreview["chips"][number];
  readonly from: number;
  readonly to: number;
}

/** The chips whose words are highlighted, in text order, none overlapping. */
function markedChips(text: string, preview: CapturePreview | null): Marked[] {
  const map = new OffsetMap(text);
  const marked: Marked[] = [];
  let at = 0;
  for (const chip of [...(preview?.chips ?? [])].sort((a, b) => a.span.start - b.span.start)) {
    const { from, to } = map.range(chip.span);
    if (from < at || to <= from) continue;
    marked.push({ chip, from, to });
    at = to;
  }
  return marked;
}

/** The typed text with the chips' words highlighted, drawn behind the transparent input. */
function Highlights({ text, marked, backdropRef }: { readonly text: string; readonly marked: readonly Marked[]; readonly backdropRef: React.RefObject<HTMLDivElement | null> }) {
  const parts: React.ReactNode[] = [];
  let at = 0;
  for (const { chip, from, to } of marked) {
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

/** The highlighted phrase drawn under the point (`clientX`, `clientY`), if any: the input lies
 * over the highlights, so the click is hit-tested against the marks behind it (R-3.6.18). */
function markUnder(backdrop: HTMLDivElement | null, marked: readonly Marked[], x: number, y: number): Marked | null {
  const marks = backdrop?.querySelectorAll("mark") ?? [];
  for (const [i, mark] of [...marks].entries()) {
    for (const r of mark.getClientRects()) {
      if (x >= r.left && x < r.right && y >= r.top && y < r.bottom) return marked[i] ?? null;
    }
  }
  return null;
}

/** The highlighted phrase the caret is in or right after (only spaces between), for the key that
 * keeps it as text (R-3.6.18). */
function markBefore<T extends { readonly from: number; readonly to: number }>(text: string, marked: readonly T[], caret: number): T | null {
  for (const m of [...marked].reverse()) {
    if (m.from < caret && (caret <= m.to || text.slice(m.to, caret).trim() === "")) return m;
    if (m.to < caret) return null;
  }
  return null;
}

/** Whether a key press is the one that keeps the phrase before the caret as text: Mod+Shift+Backspace
 * (Cmd on macOS, Ctrl elsewhere). Plain, Mod and Alt+Backspace keep their own meanings: delete a
 * character, a word or to the line's start. */
function isKeepAsTextKey(event: { readonly key: string; readonly shiftKey: boolean; readonly ctrlKey: boolean; readonly metaKey: boolean; readonly altKey: boolean }, platform: Platform): boolean {
  const mod = platform === "mac" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  return event.key === "Backspace" && event.shiftKey && mod && !event.altKey;
}

/** How far the pointer may move between press and release and still count as a click. */
const CLICK_SLOP = 4;

/** The input with its highlights, the picker under it, and the chips (R-3.6.18). */
export function CaptureInput({
  state,
  label,
  placeholder,
  onKeyDown,
  autoFocus = false,
  invalid,
}: {
  readonly state: CaptureState;
  readonly label: string;
  readonly placeholder: string;
  readonly onKeyDown?: (event: React.KeyboardEvent<HTMLInputElement>) => void;
  readonly autoFocus?: boolean;
  /** The id of the message saying what is wrong with the text (a title left empty, R-3.6.167): marks the field invalid. */
  readonly invalid?: string | undefined;
}) {
  const t = useT();
  const inputId = useId();
  const listId = useId();
  const backdrop = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const pressed = useRef<{ readonly x: number; readonly y: number } | null>(null);
  const [overMark, setOverMark] = useState(false);
  const { text, preview, suggestions } = state;
  const marked = markedChips(text, preview);
  // Focus moves into a field the user just opened to type into.
  useEffect(() => {
    if (autoFocus) input.current?.focus();
  }, [autoFocus]);
  const picking = state.picking;
  const showSuggestions = picking !== null && suggestions.length > 0;
  // The `[[` suggestions are a combobox's (R-3.6.161, as the Outcome field's): arrows, Enter or Tab, Escape.
  const [active, setActive] = useState(0);
  const activeIndex = Math.min(active, Math.max(suggestions.length - 1, 0));
  const linking = picking === "link" && showSuggestions;
  const optionId = (i: number) => `${listId}-${String(i)}`;
  // The caret after what a pick put in, once the field shows it: before the next key, so what is
  // typed next goes after it (a frame later would put keys typed meanwhile before it).
  const placing = useRef<number | null>(null);
  /** Picks a suggestion; the field keeps the focus, the caret after what was put in. */
  const choose = (name: string) => {
    placing.current = state.pick(name);
    setActive(0);
  };
  useLayoutEffect(() => {
    const at = placing.current;
    if (at === null) return;
    placing.current = null;
    input.current?.focus();
    input.current?.setSelectionRange(at, at);
  });
  const map = new OffsetMap(text);
  const chips = preview?.chips ?? [];
  const platform = useKeyboardPlatform();
  const project = preview?.project ?? null;
  // R-3.6.60: a `#Name` naming an existing closed project still resolves to it; its chip says so.
  const core = useCore();
  const projectsRev = useRevision("projects");
  const projectKey = project?.exists === true ? project.key : null;
  const vaultId = state.vault?.id;
  const [closedStatus, setClosedStatus] = useState<{ readonly key: string; readonly status: ProjectStatus } | null>(null);
  useEffect(() => {
    if (projectKey === null || vaultId === undefined) return;
    let current = true;
    core.listProjects({ kind: "vault", vault: vaultId }).then(
      (projects) => {
        const named = projects.find((p) => p.key === projectKey);
        const status = named === undefined ? null : shownStatus(named, projects);
        if (current) setClosedStatus(status !== null && isClosed(status) ? { key: projectKey, status } : null);
      },
      () => {
        // The chip then shows the name alone; the save resolves it all the same.
        if (current) setClosedStatus(null);
      },
    );
    return () => {
      current = false;
    };
  }, [core, projectKey, vaultId, projectsRev]);
  const statusWord = useProjectStatusWord();
  const namedStatus = closedStatus !== null && closedStatus.key === projectKey ? statusWord(closedStatus.status) : null;
  const pickerLabel: MessageKey = picking === "link" ? "capture.pickLink" : picking === "assign" ? "capture.pickAssignee" : picking === "project" ? "capture.pickProject" : "capture.pickTarget";
  return (
    <>
      <label htmlFor={inputId} className="visually-hidden">
        {label}
      </label>
      <div className="capture__field">
        <Highlights text={text} marked={marked} backdropRef={backdrop} />
        <input
          id={inputId}
          ref={input}
          className={`capture__input${overMark ? " capture__input--over-mark" : ""}`}
          // Over a highlighted phrase: a click keeps it as text (R-3.6.18).
          title={overMark ? t("capture.keepAsText") : undefined}
          type="text"
          autoComplete="off"
          role="combobox"
          aria-expanded={showSuggestions}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={linking ? optionId(activeIndex) : undefined}
          aria-invalid={invalid === undefined ? undefined : true}
          aria-describedby={invalid}
          placeholder={placeholder}
          value={text}
          disabled={state.vault === null}
          onChange={(event) => {
            setActive(0);
            state.change(event.target.value, event.target.selectionStart ?? event.target.value.length);
          }}
          onSelect={(event) => {
            state.setCaret(event.currentTarget.selectionStart ?? 0);
          }}
          onScroll={(event) => {
            if (backdrop.current !== null) backdrop.current.scrollLeft = event.currentTarget.scrollLeft;
          }}
          onMouseMove={(event) => {
            setOverMark(markUnder(backdrop.current, marked, event.clientX, event.clientY) !== null);
          }}
          onMouseLeave={() => {
            setOverMark(false);
          }}
          onMouseDown={(event) => {
            pressed.current = event.button === 0 ? { x: event.clientX, y: event.clientY } : null;
          }}
          onMouseUp={(event) => {
            // A click (no drag, nothing selected) on a highlighted phrase keeps it as text, as its
            // chip does; the browser has put the caret where the click was. A drag selects as usual.
            const from = pressed.current;
            pressed.current = null;
            const field = event.currentTarget;
            if (from === null || Math.abs(event.clientX - from.x) > CLICK_SLOP || Math.abs(event.clientY - from.y) > CLICK_SLOP) return;
            if (field.selectionStart !== field.selectionEnd) return;
            const hit = markUnder(backdrop.current, marked, event.clientX, event.clientY);
            if (hit === null) return;
            state.ignore(hit.chip.span);
            setOverMark(false);
          }}
          onKeyDown={(event) => {
            if (linking) {
              const next = arrowStep(event.key, activeIndex, suggestions.length);
              const chosen = suggestions[activeIndex];
              if (next !== null) {
                event.preventDefault();
                setActive(next);
                return;
              }
              if ((event.key === "Enter" || event.key === "Tab") && chosen !== undefined) {
                event.preventDefault();
                choose(chosen.name);
                return;
              }
              if (event.key === "Escape") {
                // Closes the suggestions, not the row or dialog the field is in.
                event.preventDefault();
                event.stopPropagation();
                state.dismiss();
                return;
              }
            }
            if (isKeepAsTextKey(event, platform)) {
              const hit = markBefore(text, marked, event.currentTarget.selectionStart ?? text.length);
              if (hit !== null && event.currentTarget.selectionStart === event.currentTarget.selectionEnd) {
                event.preventDefault();
                state.ignore(hit.chip.span);
                return;
              }
            }
            onKeyDown?.(event);
          }}
        />
      </div>
      <ul id={listId} role="listbox" aria-label={t(pickerLabel)} className="picker" hidden={!showSuggestions}>
        {showSuggestions &&
          suggestions.map((s, i) => (
            <li key={s.key} id={optionId(i)} role="option" aria-selected={linking && i === activeIndex}>
              <button
                type="button"
                className={`picker__option${linking && i === activeIndex ? " picker__option--active" : ""}`}
                onMouseDown={(event) => {
                  event.preventDefault();
                  choose(s.name);
                }}
              >
                {s.label ?? (picking === "assign" ? handle(s.name) : s.name)}
              </button>
            </li>
          ))}
      </ul>
      {chips.length > 0 && (
        <div className="capture__chips" role="group" aria-label={t("capture.chips")}>
          {chips.map((chip) => {
            const { from, to } = map.range(chip.span);
            // A closed project's chip names its status: "#Plan a birthday · Archived" (R-3.6.60).
            const words = `${text.slice(from, to)}${chip.field === "project" && namedStatus !== null ? `${GLYPHS.separator}${namedStatus}` : ""}`;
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
