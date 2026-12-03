// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's side of styling on every edit, the formatting toolbar and the list keys
// (R-3.6.49 to R-3.6.51): the core's latest parse of the editor's text, kept in the editor state
// with the document it is of; a re-parse after every edit (one at a time, the latest text next);
// and the commands, which act only on a parse of the text they change.
import { insertNewlineAndIndent } from "@codemirror/commands";
import { ChangeSet, type EditorState, Prec, StateEffect, StateField, type Text, type TransactionSpec, type Extension } from "@codemirror/state";
import { type EditorView, keymap } from "@codemirror/view";
import type { InlineKind, ParsedNote } from "../../core/types";
import { minimalChange } from "./merge";
import { closeFence, continueList, indentItem, makeIntoTasks, ParseModel, setHeading, tasksToMake, toggleCodeBlock, toggleInline, toggleLink, toggleList, toggleQuote, type ListKind } from "./formatting";

/** What Enter makes of the line (R-3.6.51, R-3.6.53): a code fence closed, a list continued; null when it does what it always does. */
function enterEdit(state: EditorState, model: ParseModel): TransactionSpec | null {
  return closeFence(state, model) ?? continueList(state, model);
}

/** The core parsed the document now in the editor. */
export const setParse = StateEffect.define<ParsedNote>();

interface ParseState {
  /** The document `parsed` is of: the parse is current while the editor holds this document. */
  readonly doc: Text;
  readonly parsed: ParsedNote;
}

export const parseField = StateField.define<ParseState | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setParse)) return { doc: tr.newDoc, parsed: effect.value };
    return value;
  },
});

const models = new WeakMap<ParseState, ParseModel>();

/** The core's parse of the editor's text, or null while the core hasn't parsed the latest edit. */
export function freshParse(state: EditorState): ParsedNote | null {
  const current = state.field(parseField, false) ?? null;
  return current?.doc === state.doc ? current.parsed : null;
}

/** The parse model of the editor's text, or null while the core hasn't parsed the latest edit. */
export function freshModel(state: EditorState): ParseModel | null {
  const current = state.field(parseField, false) ?? null;
  if (current?.doc !== state.doc) return null;
  let model = models.get(current);
  if (model === undefined) {
    model = new ParseModel(current.parsed, state);
    models.set(current, model);
  }
  return model;
}

/** How the editor gets the core's parse, and what it does with one (styles, toolbar). */
export interface Parser {
  /** The core's parse of the text (CoreApi.parseNote). */
  readonly parse: (text: string) => Promise<ParsedNote>;
  /** Puts a parse of `doc` into the editor, if it still holds `doc`. */
  readonly apply: (view: EditorView, doc: Text, parsed: ParsedNote) => void;
}

interface Pending {
  running: Promise<void> | null;
  again: boolean;
}

const pending = new WeakMap<EditorView, Pending>();

/**
 * Has the core parse the editor's text (R-3.6.49): at once, or, while a parse runs, once more
 * after it with the text as it is then, so a burst of typing costs one parse per answer.
 * Resolves when the latest text is parsed (or the parse failed: the styles stay as they were;
 * the core reports an internal error itself).
 */
export function requestParse(view: EditorView, parser: Parser): Promise<void> {
  let state = pending.get(view);
  if (state === undefined) {
    state = { running: null, again: false };
    pending.set(view, state);
  }
  const own = state;
  if (own.running !== null) {
    own.again = true;
    return own.running;
  }
  const run = async () => {
    do {
      own.again = false;
      const doc = view.state.doc;
      try {
        parser.apply(view, doc, await parser.parse(doc.toString()));
      } catch {
        // Kept as they were; withErrorReports reported an internal failure (R-3.6.35).
      }
      // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- set by a requestParse call made while this parse was awaited
    } while (own.again);
    own.running = null;
  };
  own.running = run();
  return own.running;
}

/**
 * Runs `run` on a current parse: now, or once the core has parsed the latest edit. `onGiveUp`
 * runs instead when no current parse comes after a few tries (the core's parse keeps failing), so
 * a caller waiting on it always hears back.
 */
export function whenParsed(
  view: EditorView,
  parser: Parser,
  run: (state: EditorState, model: ParseModel) => void,
  onGiveUp: () => void = () => undefined,
  attempts = 3,
): void {
  const model = freshModel(view.state);
  if (model !== null) {
    run(view.state, model);
    return;
  }
  void requestParse(view, parser).then(() => {
    if (freshModel(view.state) !== null) whenParsed(view, parser, run, onGiveUp, 0);
    else if (attempts > 0) whenParsed(view, parser, run, onGiveUp, attempts - 1);
    else onGiveUp();
  });
}

/** Runs a command on a current parse: now, or once the core has parsed the latest edit. */
function withModel(view: EditorView, parser: Parser, command: (state: EditorState, model: ParseModel) => TransactionSpec | null): boolean {
  const dispatch = (state: EditorState, model: ParseModel): boolean => {
    const spec = command(state, model);
    if (spec === null) return false;
    view.dispatch({ ...spec, userEvent: "input.format" });
    return true;
  };
  const model = freshModel(view.state);
  if (model !== null) return dispatch(view.state, model);
  whenParsed(view, parser, dispatch);
  return true;
}

// ---- Enter while the latest edit isn't parsed yet --------------------------------------------

/** Enter was pressed on text not parsed yet: what was typed since its plain line break. */
const trackSince = StateEffect.define<number>();
const dropSince = StateEffect.define<number>();

const sinceField = StateField.define<ReadonlyMap<number, ChangeSet>>({
  create: () => new Map(),
  update(value, tr) {
    let next = value;
    if (tr.docChanged && value.size > 0) next = new Map([...value].map(([id, since]) => [id, since.compose(tr.changes)]));
    for (const effect of tr.effects) {
      if (effect.is(trackSince)) next = new Map(next).set(effect.value, ChangeSet.empty(tr.newDoc.length));
      if (effect.is(dropSince)) {
        next = new Map(next);
        (next as Map<number, ChangeSet>).delete(effect.value);
      }
    }
    return next;
  },
});

let nextEnter = 0;

/**
 * Enter on text the core hasn't parsed yet (typed a moment ago): the line break goes in at once,
 * so keys typed after it stay after it; once the core has parsed the text as it was, the break
 * becomes what Enter would have made of it then (a continued list item, an ended list, or the
 * line's indentation), mapped over what was typed since.
 */
function enterAhead(view: EditorView, parser: Parser): boolean {
  const before = view.state;
  const { from, to } = before.selection.main;
  const id = (nextEnter += 1);
  const plain = before.changes({ from, to, insert: "\n" });
  view.dispatch({ changes: plain, selection: { anchor: from + 1 }, effects: trackSince.of(id), userEvent: "input", scrollIntoView: true });
  const typed = view.state.doc.toString();
  void parser.parse(before.doc.toString()).then(
    (parsed) => {
      const model = new ParseModel(parsed, before);
      const out: { intended: TransactionSpec | null } = { intended: enterEdit(before, model) };
      if (out.intended === null) {
        insertNewlineAndIndent({
          state: before,
          dispatch: (tr) => {
            out.intended = { changes: tr.changes, selection: tr.selection };
          },
        });
      }
      const { intended } = out;
      const since = view.state.field(sinceField).get(id);
      // The note was closed meanwhile: its editor is gone.
      if (intended === null || since === undefined || !view.dom.isConnected) return;
      // The text Enter would have made, as one change to the text with the plain break; typing
      // since then comes after what it inserts.
      const meant = before.update(intended).state;
      const change = minimalChange(typed, meant.doc.toString());
      const fix = ChangeSet.of(change === null ? [] : [change], typed.length).map(since, true);
      view.dispatch({
        changes: fix,
        effects: dropSince.of(id),
        // Nothing typed since: the cursor goes where Enter would have put it.
        ...(since.empty ? { selection: meant.selection } : {}),
        userEvent: "input",
      });
    },
    () => {
      if (view.dom.isConnected) view.dispatch({ effects: dropSince.of(id) });
    },
  );
  return true;
}

// ---- The commands ------------------------------------------------------------------------------

export type FormatAction =
  | { readonly kind: "heading"; readonly level: number; readonly toggle?: boolean }
  | { readonly kind: "inline"; readonly style: InlineKind }
  | { readonly kind: "link" }
  | { readonly kind: "list"; readonly list: ListKind }
  | { readonly kind: "quote" }
  | { readonly kind: "codeBlock" }
  | { readonly kind: "table" };

/** Runs a toolbar action (or its shortcut) on the editor: a plain text edit, saved as typing is. */
export function runFormat(view: EditorView, parser: Parser, action: FormatAction): boolean {
  // "Insert table" opens the size picker (R-3.6.66), which the note editor shows; it inserts
  // through the core's table (./tableGrid.ts `insertTable`).
  if (action.kind === "table") return false;
  return withModel(view, parser, (state, model) => {
    switch (action.kind) {
      case "heading":
        return setHeading(state, model, action.level, action.toggle);
      case "inline":
        return toggleInline(state, model, action.style);
      case "link":
        return toggleLink(state, model);
      case "list":
        return toggleList(state, model, action.list);
      case "quote":
        return toggleQuote(state, model);
      case "codeBlock":
        return toggleCodeBlock(state, model);
    }
  });
}

/**
 * "Make into tasks" (R-3.6.136) on the editor's selection, on a current parse: now, or once the
 * core has parsed the latest edit. `done` hears how many items it made tasks (0: none).
 */
export function runMakeIntoTasks(view: EditorView, parser: Parser, done: (count: number) => void): void {
  whenParsed(view, parser, (state, model) => {
    const count = tasksToMake(state, model).length;
    const spec = makeIntoTasks(state, model);
    if (spec !== null) view.dispatch({ ...spec, userEvent: "input.format", scrollIntoView: true });
    done(spec === null ? 0 : count);
  });
}

/**
 * The shortcuts (R-3.6.50) and the list keys (R-3.6.51), ahead of the default keymap. `onLink`
 * is Mod+K: the "Link to…" picker (R-3.6.98); without it Mod+K toggles a link as the Link action does.
 */
export function formatKeymap(parser: Parser, onLink?: (view: EditorView) => boolean): Extension {
  const run = (action: FormatAction) => (view: EditorView) => runFormat(view, parser, action);
  return [
    parseField,
    sinceField,
    Prec.high(
      keymap.of([
        { key: "Mod-b", run: run({ kind: "inline", style: "strong" }) },
        { key: "Mod-i", run: run({ kind: "inline", style: "emphasis" }) },
        { key: "Mod-k", run: onLink ?? run({ kind: "link" }) },
        { key: "Mod-Alt-1", run: run({ kind: "heading", level: 1, toggle: true }) },
        { key: "Mod-Alt-2", run: run({ kind: "heading", level: 2, toggle: true }) },
        { key: "Mod-Alt-3", run: run({ kind: "heading", level: 3, toggle: true }) },
        { key: "Mod-Shift-8", run: run({ kind: "list", list: "bullet" }) },
        { key: "Mod-Shift-7", run: run({ kind: "list", list: "ordered" }) },
        { key: "Mod-Shift-9", run: run({ kind: "list", list: "task" }) },
        { key: "Mod-Alt-c", run: run({ kind: "codeBlock" }) },
        {
          key: "Enter",
          run: (view) => {
            const model = freshModel(view.state);
            if (model === null) return enterAhead(view, parser);
            const spec = enterEdit(view.state, model);
            if (spec === null) return false;
            view.dispatch({ ...spec, userEvent: "input" });
            return true;
          },
        },
        { key: "Tab", run: (view) => withModel(view, parser, (state, model) => indentItem(state, model, false)) },
        { key: "Shift-Tab", run: (view) => withModel(view, parser, (state, model) => indentItem(state, model, true)) },
      ]),
    ),
  ];
}
