// SPDX-License-Identifier: AGPL-3.0-or-later
// Find and replace in the open note (R-3.6.56): CodeMirror's search (`@codemirror/search`) with
// a bar of our own above the text: the find field, the match count, previous and next, match case,
// whole word, and replace and replace all. Its words come from the catalogues through
// CodeMirror's phrases (`EditorState.phrases`), the count through the catalogue's plural rules.
// Replacing is CodeMirror's own command, an ordinary transaction: it is undoable and the editor
// saves it as it saves typing.
import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  openSearchPanel,
  replaceAll,
  replaceNext,
  search,
  SearchQuery,
  searchPanelOpen,
  setSearchQuery,
} from "@codemirror/search";
import { EditorState, type Extension } from "@codemirror/state";
import { keymap, runScopeHandlers, type EditorView, type Panel, type ViewUpdate } from "@codemirror/view";
import type { MessageKey } from "../../i18n/messages";
import { matchesChord, type Chord } from "../../shortcuts/keymap";

/** The English phrases the bar and CodeMirror's announcements use, each given in the UI's language. */
export const FIND_PHRASES = [
  "Find",
  "Replace",
  "next",
  "previous",
  "match case",
  "by word",
  "replace",
  "replace all",
  "close",
  "current match",
  "on line",
  "replaced $ matches",
  "replaced match on line $",
] as const;
export type FindPhrase = (typeof FIND_PHRASES)[number];

/** Counts at most this many matches; more show as this many and more. */
export const MAX_COUNTED = 1000;

export interface FindLabels {
  /** Each phrase in the UI's language. */
  readonly phrases: Readonly<Record<FindPhrase, string>>;
  /**
   * The match count: `current` is the selected match's 1-based number (null when the selection
   * is no match), `total` how many there are (`more` when there are over MAX_COUNTED).
   */
  readonly count: (current: number | null, total: number, more: boolean) => string;
}

/** The matches of `query` in `state`: how many, and which one the selection is. */
export function countMatches(state: EditorState, query: SearchQuery): { readonly current: number | null; readonly total: number; readonly more: boolean } {
  if (!query.valid || query.search === "") return { current: null, total: 0, more: false };
  const { from, to } = state.selection.main;
  let total = 0;
  let current: number | null = null;
  const cursor = query.getCursor(state);
  for (let next = cursor.next(); !next.done; next = cursor.next()) {
    if (total === MAX_COUNTED) return { current, total, more: true };
    total += 1;
    if (next.value.from === from && next.value.to === to) current = total;
  }
  return { current, total, more: false };
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Record<string, string>, children: readonly (Node | string)[] = []): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) el.setAttribute(name, value);
  el.append(...children);
  return el;
}

/** The bar above the text (06 "Notes": find in the note). */
class FindPanel implements Panel {
  readonly dom: HTMLElement;
  readonly top = true;
  private readonly find: HTMLInputElement;
  private readonly replace: HTMLInputElement;
  private readonly matchCase: HTMLInputElement;
  private readonly byWord: HTMLInputElement;
  private readonly countText: HTMLElement;
  private query: SearchQuery;
  private readonly view: EditorView;
  private readonly count: FindLabels["count"];

  constructor(view: EditorView, count: FindLabels["count"]) {
    this.view = view;
    this.count = count;
    const phrase = (p: FindPhrase) => view.state.phrase(p);
    this.query = getSearchQuery(view.state);
    const commit = () => {
      this.commit();
    };
    this.find = element("input", { class: "cm-textfield find-bar__field", name: "search", "main-field": "true", "aria-label": phrase("Find"), placeholder: phrase("Find") });
    this.find.value = this.query.search;
    this.replace = element("input", { class: "cm-textfield find-bar__field", name: "replace", "aria-label": phrase("Replace"), placeholder: phrase("Replace") });
    this.replace.value = this.query.replace;
    this.matchCase = element("input", { type: "checkbox", name: "case" });
    this.matchCase.checked = this.query.caseSensitive;
    this.byWord = element("input", { type: "checkbox", name: "word" });
    this.byWord.checked = this.query.wholeWord;
    for (const field of [this.find, this.replace]) {
      field.addEventListener("input", commit);
      field.addEventListener("change", commit);
    }
    for (const box of [this.matchCase, this.byWord]) box.addEventListener("change", commit);
    this.countText = element("span", { class: "find-bar__count", role: "status", "aria-live": "polite" });
    const button = (name: string, label: string, run: () => void, extra: Record<string, string> = {}, text: string = label) => {
      const b = element("button", { type: "button", class: "cm-button find-bar__button", name, ...extra }, [text]);
      b.addEventListener("click", run);
      return b;
    };
    const findRow = element("div", { class: "find-bar__row" }, [
      this.find,
      this.countText,
      button("prev", phrase("previous"), () => findPrevious(view)),
      button("next", phrase("next"), () => findNext(view)),
      element("label", { class: "find-bar__option" }, [this.matchCase, phrase("match case")]),
      element("label", { class: "find-bar__option" }, [this.byWord, phrase("by word")]),
      button("close", phrase("close"), () => closeSearchPanel(view), { "aria-label": phrase("close"), class: "cm-button find-bar__close" }, "×"),
    ]);
    const replaceRow = element("div", { class: "find-bar__row" }, [
      this.replace,
      button("replace", phrase("replace"), () => replaceNext(view)),
      button("replaceAll", phrase("replace all"), () => replaceAll(view)),
    ]);
    this.dom = element("div", { class: "cm-search find-bar" }, view.state.readOnly ? [findRow] : [findRow, replaceRow]);
    this.dom.addEventListener("keydown", (event) => {
      this.keydown(event);
    });
    this.showCount();
  }

  private commit(): void {
    const query = new SearchQuery({
      search: this.find.value,
      replace: this.replace.value,
      caseSensitive: this.matchCase.checked,
      wholeWord: this.byWord.checked,
      // Text as typed, never a pattern or an escape: `C:\temp\new` is found and written as it is
      // (R-3.6.56; review question app-ui-editor#2, product owner 2026-11-28: literal).
      literal: true,
      regexp: false,
    });
    if (query.eq(this.query)) return;
    this.query = query;
    this.view.dispatch({ effects: setSearchQuery.of(query) });
  }

  private keydown(event: KeyboardEvent): void {
    if (runScopeHandlers(this.view, event, "search-panel")) {
      event.preventDefault();
    } else if (event.key === "Enter" && event.target === this.find) {
      event.preventDefault();
      (event.shiftKey ? findPrevious : findNext)(this.view);
    } else if (event.key === "Enter" && event.target === this.replace) {
      event.preventDefault();
      replaceNext(this.view);
    }
  }

  private showCount(): void {
    const { current, total, more } = countMatches(this.view.state, this.query);
    this.countText.textContent = this.query.search === "" ? "" : this.count(current, total, more);
  }

  mount(): void {
    this.find.select();
  }

  update(update: ViewUpdate): void {
    for (const tr of update.transactions)
      for (const effect of tr.effects) {
        if (effect.is(setSearchQuery) && !effect.value.eq(this.query)) {
          this.query = effect.value;
          this.find.value = this.query.search;
          this.replace.value = this.query.replace;
          this.matchCase.checked = this.query.caseSensitive;
          this.byWord.checked = this.query.wholeWord;
        }
      }
    if (update.docChanged || update.selectionSet || update.transactions.some((tr) => tr.effects.some((e) => e.is(setSearchQuery)))) this.showCount();
  }
}

/** Find and replace in a note's editor (R-3.6.56), with its words and count in the UI's language. */
export function findInNote(labels: FindLabels): Extension {
  return [
    EditorState.phrases.of(labels.phrases),
    search({ top: true, createPanel: (view) => new FindPanel(view, labels.count) }),
    // CodeMirror's find keys, without its "go to line" and "select next occurrence" (not in R-3.6.56).
    keymap.of([
      { key: "Mod-f", run: openSearchPanel, scope: "editor search-panel" },
      { key: "F3", run: findNext, shift: findPrevious, scope: "editor search-panel", preventDefault: true },
      { key: "Mod-g", run: findNext, shift: findPrevious, scope: "editor search-panel", preventDefault: true },
      { key: "Escape", run: closeSearchPanel, scope: "editor search-panel" },
    ]),
  ];
}

/** The note's find (R-3.6.56); the editor's own keymap binds it as `Mod-f`. */
const FIND_CHORD: Chord = { key: "f", mod: true };

/**
 * Mod+F anywhere on the page of an open note (outside a dialog) opens the note's find bar
 * (R-3.6.56); elsewhere, and with Shift or Alt, the key is left to the browser and the app.
 * Returns whether it took the key.
 */
export function openFindFromPage(event: KeyboardEvent, view: EditorView | null, mac: boolean): boolean {
  if (view === null || event.defaultPrevented || event.isComposing) return false;
  if (!matchesChord(event, FIND_CHORD, mac ? "mac" : "other")) return false;
  const target = event.composedPath()[0] ?? event.target;
  if (target instanceof Element && target.closest("[aria-modal='true']") !== null) return false;
  event.preventDefault();
  openSearchPanel(view);
  return true;
}

/** Each phrase's catalogue key. */
const PHRASE_KEYS: Readonly<Record<FindPhrase, MessageKey>> = {
  Find: "find.find",
  Replace: "find.replace",
  next: "find.next",
  previous: "find.previous",
  "match case": "find.matchCase",
  "by word": "find.byWord",
  replace: "find.replaceOne",
  "replace all": "find.replaceAll",
  close: "find.close",
  "current match": "find.currentMatch",
  "on line": "find.onLine",
  "replaced $ matches": "find.replacedMatches",
  "replaced match on line $": "find.replacedOnLine",
};

/**
 * The bar's words and count from the catalogue, each read when it is shown (getters), so a bar
 * opened after the language changed or its catalogue loaded speaks it (R-3.6.5).
 */
export function findLabels(t: (key: MessageKey, values?: Record<string, string | number>) => string): FindLabels {
  const phrases = {} as Record<FindPhrase, string>;
  for (const phrase of FIND_PHRASES) Object.defineProperty(phrases, phrase, { enumerable: true, get: () => t(PHRASE_KEYS[phrase]) });
  return {
    phrases,
    count: (current, total, more) =>
      current === null ? t(more ? "find.countMany" : "find.count", { total }) : t(more ? "find.countAtMany" : "find.countAt", { current, total }),
  };
}

export { searchPanelOpen };
