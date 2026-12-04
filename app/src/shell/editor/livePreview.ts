// SPDX-License-Identifier: AGPL-3.0-or-later
// CodeMirror 6 live preview built only from the core's spans (./specs.ts). Markdown is never
// parsed here (E12). The line(s) the cursor is on show their raw syntax; elsewhere checkboxes are
// clickable, tokens are chips, `@id` is hidden and `query` blocks render as live task lists.
import { type EditorState, type Extension, RangeSetBuilder, StateField, type Transaction } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { LinkRef, LinkState, StatsBlock, Token } from "../../core/types";
import { LinkChipWidget, linkKey, linkStatesField, setLinkStates, type ChipView, type LinkSpecData } from "./linkChips";
import { CODE_LANGUAGES, highlightRuns, pickerChoice } from "./codeHighlight";
import type { DecoSpec } from "./specs";
import { asTextField, setAsText, tableGrid, TableWidget, type TableHooks } from "./tableGrid";
import { markAttributes, widgetCleanups } from "./widgetDom";

export { cellOffset, linkOf } from "./widgetDom";

import { mapSpecs, setRaw, setSpecs, specsField } from "./previewState";

export { setRaw, setSpecs } from "./previewState";


export interface LivePreviewHooks {
  /** A checkbox was clicked: the task's index in the parse, and its current line. */
  readonly onToggleTask: (task: number, line: number) => void;
  /** A token's chip text, worded and formatted for the UI's locale. */
  readonly chipLabel: (token: Token) => string;
  /** Renders a `query` block's live results into the container; returns a cleanup. */
  readonly renderQuery: (container: HTMLElement, query: string) => () => void;
  /** Renders a `stats` block's numbers into the container, read-only (R-3.6.131); returns a cleanup. */
  readonly renderStats: (container: HTMLElement, block: StatsBlock) => () => void;
  /** Accessible names for the checkbox widget. */
  readonly checkboxLabel: (checked: boolean) => string;
  /** Renders an embedded file (an image or a card) into the container; returns a cleanup. */
  readonly renderEmbed: (container: HTMLElement, link: LinkRef, alt: string) => () => void;
  /**
   * Draws an embedded note into the container (R-3.6.106): read-only, with its header and "Open";
   * returns a cleanup.
   */
  readonly renderNoteEmbed: (container: HTMLElement, embed: NoteEmbedSpec) => () => void;
  /** Draws a Mermaid diagram into the container (R-3.6.48); returns a cleanup. */
  readonly renderDiagram: (container: HTMLElement, code: string) => () => void;
  /** Draws a formula into the container (R-3.6.102): `tex`, or `source` if it can't be; returns a cleanup. */
  readonly renderMath: (container: HTMLElement, tex: string, source: string, display: boolean) => () => void;
  /** The code block's language picker's name and its "Plain text" choice (R-3.6.53). */
  readonly codeLabels: { readonly language: string; readonly plain: string };
  /**
   * A link drawn inside a widget (a table cell) was Ctrl/Cmd-clicked: open it as the editor's own
   * Ctrl/Cmd-click does (R-3.6.19), since CodeMirror delivers no click inside a widget.
   */
  readonly onOpenLink: (link: LinkRef) => void;
  /** What a link's chip shows and says, from its state (R-3.6.96). */
  readonly chipView: (spec: LinkSpecData, state: LinkState | undefined) => ChipView;
  /**
   * Editing tables in place (R-3.6.65): the core's table ops, menus, words and announcements. A
   * view without them (a table cell's own editor, a test of what the preview draws) draws tables
   * read-only.
   */
  readonly table?: TableHooks;
}

class CheckboxWidget extends WidgetType {
  readonly checked: boolean;
  readonly task: number;
  readonly hooks: LivePreviewHooks;
  constructor(checked: boolean, task: number, hooks: LivePreviewHooks) {
    super();
    this.checked = checked;
    this.task = task;
    this.hooks = hooks;
  }
  override eq(other: CheckboxWidget): boolean {
    return other.checked === this.checked && other.task === this.task;
  }
  toDOM(view: EditorView): HTMLElement {
    const box = document.createElement("button");
    box.type = "button";
    box.className = `cm-checkbox${this.checked ? " cm-checkbox--checked" : ""}`;
    box.setAttribute("role", "checkbox");
    box.setAttribute("aria-checked", String(this.checked));
    box.setAttribute("aria-label", this.hooks.checkboxLabel(this.checked));
    box.addEventListener("mousedown", (event) => {
      event.preventDefault();
      const line = view.state.doc.lineAt(view.posAtDOM(box)).number;
      this.hooks.onToggleTask(this.task, line);
    });
    return box;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

class ChipWidget extends WidgetType {
  readonly label: string;
  constructor(label: string) {
    super();
    this.label = label;
  }
  override eq(other: ChipWidget): boolean {
    return other.label === this.label;
  }
  toDOM(): HTMLElement {
    const chip = document.createElement("span");
    chip.className = "cm-chip";
    chip.textContent = this.label;
    return chip;
  }
}

class BulletWidget extends WidgetType {
  override eq(): boolean {
    return true;
  }
  toDOM(): HTMLElement {
    const bullet = document.createElement("span");
    bullet.className = "cm-bullet";
    bullet.setAttribute("aria-hidden", "true");
    return bullet;
  }
}

const BULLET = new BulletWidget();

/** Each widget's cleanup, by its DOM node (./widgetDom.ts). */
const queryCleanups = widgetCleanups;

/**
 * A block drawn by the app into its own container (a query's results, a `stats` block's numbers):
 * equal to another of its kind with the same `key`, its cleanup kept by DOM node, read-only.
 */
abstract class ReactBlockWidget extends WidgetType {
  readonly hooks: LivePreviewHooks;
  readonly key: string;
  constructor(hooks: LivePreviewHooks, key: string) {
    super();
    this.hooks = hooks;
    this.key = key;
  }
  /** The container's class. */
  protected abstract readonly className: string;
  /** Draws the block into `container`; returns its cleanup. */
  protected abstract render(container: HTMLElement): () => void;
  override eq(other: ReactBlockWidget): boolean {
    return other.className === this.className && other.key === this.key;
  }
  toDOM(): HTMLElement {
    const container = document.createElement("div");
    container.className = this.className;
    queryCleanups.set(container, this.render(container));
    return container;
  }
  override destroy(dom: HTMLElement): void {
    queryCleanups.get(dom)?.();
    queryCleanups.delete(dom);
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

class QueryWidget extends ReactBlockWidget {
  protected readonly className = "cm-query";
  readonly query: string;
  constructor(query: string, hooks: LivePreviewHooks) {
    super(hooks, query);
    this.query = query;
  }
  protected render(container: HTMLElement): () => void {
    return this.hooks.renderQuery(container, this.query);
  }
}

/** A `stats` block (R-3.6.131): its numbers, read-only; equal while the core reads the block the same way. */
class StatsWidget extends ReactBlockWidget {
  protected readonly className = "cm-stats";
  readonly block: StatsBlock;
  constructor(block: StatsBlock, hooks: LivePreviewHooks) {
    super(hooks, JSON.stringify([block.request, block.error]));
    this.block = block;
  }
  protected render(container: HTMLElement): () => void {
    return this.hooks.renderStats(container, this.block);
  }
}

/**
 * An embedded file (R-3.6.36). Its cleanup (which revokes the image's blob: URL) is kept by DOM
 * node, as the query widget's is.
 */
class EmbedWidget extends WidgetType {
  readonly link: LinkRef;
  readonly alt: string;
  readonly hooks: LivePreviewHooks;
  constructor(link: LinkRef, alt: string, hooks: LivePreviewHooks) {
    super();
    this.link = link;
    this.alt = alt;
    this.hooks = hooks;
  }
  override eq(other: EmbedWidget): boolean {
    return other.link.target === this.link.target && other.link.syntax === this.link.syntax && other.alt === this.alt;
  }
  toDOM(): HTMLElement {
    const container = document.createElement("span");
    container.className = "cm-embed";
    queryCleanups.set(container, this.hooks.renderEmbed(container, this.link, this.alt));
    return container;
  }
  override destroy(dom: HTMLElement): void {
    queryCleanups.get(dom)?.();
    queryCleanups.delete(dom);
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/** A note embed alone on its line (R-3.6.106). */
export type NoteEmbedSpec = Extract<DecoSpec, { type: "noteEmbed" }>;

/**
 * An embedded note drawn in place of its line (R-3.6.106): read-only, so no cursor goes into it
 * and the editor takes none of its events (its "Open", links and double-click are its own); the
 * cursor moving onto its line shows the embed as typed. Only hover reaches the editor, for the
 * header's preview card (R-3.6.97). Equal by what it embeds, so typing elsewhere keeps it; its
 * cleanup is kept by DOM node, as the query widget's is.
 */
class NoteEmbedWidget extends WidgetType {
  readonly spec: NoteEmbedSpec;
  readonly hooks: LivePreviewHooks;
  constructor(spec: NoteEmbedSpec, hooks: LivePreviewHooks) {
    super();
    this.spec = spec;
    this.hooks = hooks;
  }
  override eq(other: NoteEmbedWidget): boolean {
    const a = this.spec;
    const b = other.spec;
    return a.link.target === b.link.target && a.link.syntax === b.link.syntax && a.heading === b.heading && a.text === b.text;
  }
  toDOM(): HTMLElement {
    const container = document.createElement("div");
    container.className = "cm-note-embed";
    container.setAttribute("contenteditable", "false");
    queryCleanups.set(container, this.hooks.renderNoteEmbed(container, this.spec));
    return container;
  }
  override destroy(dom: HTMLElement): void {
    queryCleanups.get(dom)?.();
    queryCleanups.delete(dom);
  }
  override ignoreEvent(event: Event): boolean {
    return event.type !== "mouseover" && event.type !== "mouseout";
  }
}

/**
 * A Mermaid block drawn as its diagram (R-3.6.48). A click puts the cursor in the block, where its
 * code shows for editing. Its cleanup is kept by DOM node, as the query widget's is.
 */
class DiagramWidget extends WidgetType {
  readonly code: string;
  readonly hooks: LivePreviewHooks;
  constructor(code: string, hooks: LivePreviewHooks) {
    super();
    this.code = code;
    this.hooks = hooks;
  }
  override eq(other: DiagramWidget): boolean {
    return other.code === this.code;
  }
  toDOM(view: EditorView): HTMLElement {
    const container = document.createElement("div");
    container.className = "cm-diagram";
    container.addEventListener("mousedown", (event) => {
      event.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(container) } });
      view.focus();
    });
    queryCleanups.set(container, this.hooks.renderDiagram(container, this.code));
    return container;
  }
  override destroy(dom: HTMLElement): void {
    queryCleanups.get(dom)?.();
    queryCleanups.delete(dom);
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/**
 * A formula drawn by KaTeX (R-3.6.102): in the line, or as a centred block in place of its lines.
 * Equal by what it draws, so one KaTeX call per changed formula. A click puts the cursor at it,
 * where its source shows for editing. Its cleanup is kept by DOM node, as the query widget's is.
 */
class MathWidget extends WidgetType {
  readonly tex: string;
  readonly source: string;
  readonly display: boolean;
  readonly block: boolean;
  readonly hooks: LivePreviewHooks;
  constructor(spec: Extract<DecoSpec, { type: "math" }>, hooks: LivePreviewHooks) {
    super();
    this.tex = spec.tex;
    this.source = spec.source;
    this.display = spec.display;
    this.block = spec.block;
    this.hooks = hooks;
  }
  override eq(other: MathWidget): boolean {
    return other.tex === this.tex && other.source === this.source && other.display === this.display && other.block === this.block;
  }
  toDOM(view: EditorView): HTMLElement {
    const container = document.createElement(this.block ? "div" : "span");
    container.className = this.block ? "cm-math cm-math--block" : "cm-math";
    container.addEventListener("mousedown", (event) => {
      event.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(container) } });
      view.focus();
    });
    queryCleanups.set(container, this.hooks.renderMath(container, this.tex, this.source, this.display));
    return container;
  }
  override destroy(dom: HTMLElement): void {
    queryCleanups.get(dom)?.();
    queryCleanups.delete(dom);
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/**
 * A code block drawn as one (R-3.6.53): its code as typed, in the code font, kept as it is
 * spaced, scrolling sideways when a line is long, highlighted for its language once that
 * language's parser has loaded; a fenced block has a language picker in its corner, which
 * rewrites only the opening fence's info string. A click elsewhere in it puts the cursor in the
 * block, where its text shows for editing.
 */
class CodeBlockWidget extends WidgetType {
  readonly code: string;
  readonly language: string | null;
  readonly infoFrom: number | null;
  readonly hooks: LivePreviewHooks;
  constructor(code: string, language: string | null, infoFrom: number | null, hooks: LivePreviewHooks) {
    super();
    this.code = code;
    this.language = language;
    this.infoFrom = infoFrom;
    this.hooks = hooks;
  }
  override eq(other: CodeBlockWidget): boolean {
    return other.code === this.code && other.language === this.language && other.infoFrom === this.infoFrom;
  }
  toDOM(view: EditorView): HTMLElement {
    const container = document.createElement("div");
    container.className = "cm-codeblock";
    const pre = document.createElement("pre");
    pre.className = "cm-codeblock__pre";
    const code = document.createElement("code");
    code.textContent = this.code;
    pre.append(code);
    container.append(pre);
    container.addEventListener("mousedown", (event) => {
      if (event.target instanceof HTMLSelectElement || event.target instanceof HTMLOptionElement) return;
      event.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(container) } });
      view.focus();
    });
    if (this.infoFrom !== null) container.prepend(this.picker(view, container));
    const drawn = this.code;
    void highlightRuns(this.code, this.language).then((runs) => {
      if (runs === null || code.textContent !== drawn) return;
      code.replaceChildren(
        ...runs.map((run) => {
          if (run.cls === "") return document.createTextNode(run.text);
          const span = document.createElement("span");
          span.className = run.cls;
          span.textContent = run.text;
          return span;
        }),
      );
    });
    return container;
  }
  /** The language picker: the languages highlighted, Mermaid and plain text (and an unknown one as written). */
  private picker(view: EditorView, container: HTMLElement): HTMLSelectElement {
    const select = document.createElement("select");
    select.className = "cm-codeblock__language";
    select.setAttribute("aria-label", this.hooks.codeLabels.language);
    const options: (readonly [string, string])[] = [["", this.hooks.codeLabels.plain], ...CODE_LANGUAGES];
    const chosen = pickerChoice(this.language);
    if (chosen !== "" && !options.some(([id]) => id === chosen)) options.splice(1, 0, [chosen, chosen]);
    for (const [id, name] of options) {
      const option = document.createElement("option");
      option.value = id;
      option.textContent = name;
      select.append(option);
    }
    select.value = chosen;
    const infoFrom = this.infoFrom ?? 0;
    select.addEventListener("change", () => {
      // Where the block starts now: the opening fence's line, from its fence run to its end.
      const start = view.posAtDOM(container);
      const line = view.state.doc.lineAt(start);
      const from = Math.min(start + infoFrom, line.to);
      view.dispatch({ changes: { from, to: line.to, insert: select.value }, userEvent: "input.language" });
    });
    return select;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/** The lines the selection touches: their syntax shows as typed. */
function activeLines(state: EditorState): Set<number> {
  const lines = new Set<number>();
  for (const range of state.selection.ranges) {
    const first = state.doc.lineAt(range.from).number;
    const last = state.doc.lineAt(range.to).number;
    for (let n = first; n <= last; n += 1) lines.add(n);
  }
  return lines;
}

function touchesActive(state: EditorState, from: number, to: number, active: Set<number>): boolean {
  const first = state.doc.lineAt(from).number;
  const last = state.doc.lineAt(Math.max(from, to)).number;
  for (let n = first; n <= last; n += 1) if (active.has(n)) return true;
  return false;
}

/** Whether a selection range is inside `[from, to]` or at either edge: that link shows its syntax (R-3.6.96). */
function cursorAt(state: EditorState, from: number, to: number): boolean {
  return state.selection.ranges.some((r) => r.to >= from && r.from <= to);
}

/** The decorations for the current state: pure, so it is tested without a DOM. */
export function decorate(state: EditorState, specs: readonly DecoSpec[], raw: boolean, hooks: LivePreviewHooks): DecorationSet {
  if (raw) return Decoration.none;
  const length = state.doc.length;
  const active = activeLines(state);
  const states = state.field(linkStatesField, false) ?? new Map<string, LinkState>();
  const ranges: { from: number; to: number; deco: Decoration; replace?: boolean; block?: boolean }[] = [];
  /** The tables drawn so far, counted for each grid's name ("Table 2 in …"). */
  let tableIndex = 0;
  for (const spec of specs) {
    if (spec.from > length || (spec.type !== "line" && spec.to > length)) continue;
    if (spec.type === "line") {
      if (state.doc.lineAt(spec.from).from === spec.from) ranges.push({ from: spec.from, to: spec.from, deco: Decoration.line({ class: spec.cls }) });
      continue;
    }
    const live = !touchesActive(state, spec.from, spec.to, active);
    switch (spec.type) {
      case "mark":
        ranges.push({
          from: spec.from,
          to: spec.to,
          deco: Decoration.mark({ class: spec.cls, ...(spec.target === undefined ? {} : { attributes: markAttributes(spec.target, spec.link) }) }),
        });
        break;
      case "checkbox":
        ranges.push({
          from: spec.from,
          to: spec.to,
          deco: live ? Decoration.replace({ widget: new CheckboxWidget(spec.checked, spec.task, hooks) }) : Decoration.mark({ class: "cm-syntax" }),
          replace: live,
        });
        break;
      case "chip":
        ranges.push({
          from: spec.from,
          to: spec.to,
          deco: live ? Decoration.replace({ widget: new ChipWidget(hooks.chipLabel(spec.token)) }) : Decoration.mark({ class: "cm-token" }),
          replace: live,
        });
        break;
      case "link":
        // Only the link the cursor is inside or beside unfolds, not its whole line (R-3.6.96).
        if (!cursorAt(state, spec.from, spec.to)) {
          const view = hooks.chipView(spec, states.get(linkKey({ ...spec.link, heading: spec.heading })));
          ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new LinkChipWidget(view, markAttributes(spec.link.target, spec.link)) }), replace: true });
        }
        break;
      case "bullet":
        ranges.push({ from: spec.from, to: spec.to, deco: live ? Decoration.replace({ widget: BULLET }) : Decoration.mark({ class: "cm-syntax" }), replace: live });
        break;
      case "delim":
        ranges.push({ from: spec.from, to: spec.to, deco: live ? Decoration.replace({}) : Decoration.mark({ class: "cm-syntax" }), replace: live });
        break;
      case "hide":
        ranges.push({ from: spec.from, to: spec.to, deco: live ? Decoration.replace({}) : Decoration.mark({ class: "cm-token cm-token--id" }), replace: live });
        break;
      case "embed":
        // On the cursor's line the link shows as typed, as its mark (R-3.6.36).
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new EmbedWidget(spec.link, spec.alt, hooks) }), replace: true });
        break;
      case "noteEmbed":
        // On the cursor's line the embed shows as typed, as a file's does (R-3.6.106, R-3.6.36).
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new NoteEmbedWidget(spec, hooks), block: true }), replace: true, block: true });
        break;
      case "math":
        // A block shows its source on the cursor's lines (as a diagram does); a formula in the
        // line only while the cursor is inside or beside it (as a link's chip, R-3.6.96).
        if (spec.block ? live : !cursorAt(state, spec.from, spec.to))
          ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new MathWidget(spec, hooks) }), replace: true });
        break;
      case "diagram":
        // On the cursor's lines the code shows as typed, highlighted by its marks.
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new DiagramWidget(spec.code, hooks), block: true }), replace: true });
        break;
      case "codeblock":
        // On the cursor's lines the code shows as typed, in its lines' code style.
        if (live)
          ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new CodeBlockWidget(spec.code, spec.language, spec.infoFrom, hooks), block: true }), replace: true });
        break;
      case "table": {
        // Drawn as a grid wherever the cursor is (R-3.6.65), its cells edited in place; only the
        // table switched to "Edit as text" shows as typed, while the cursor is on its lines.
        const asText = state.field(asTextField, false) ?? null;
        if (asText !== null && asText >= spec.from && asText <= spec.to) break;
        tableIndex += 1;
        ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new TableWidget(spec, hooks, states, tableIndex), block: true }), replace: true, block: true });
        break;
      }
      case "query":
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new QueryWidget(spec.query, hooks), block: true }), replace: true });
        else ranges.push({ from: spec.from, to: spec.to, deco: Decoration.mark({ class: "cm-code" }) });
        break;
      case "stats":
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new StatsWidget(spec.block, hooks), block: true }), replace: true });
        else ranges.push({ from: spec.from, to: spec.to, deco: Decoration.mark({ class: "cm-code" }) });
        break;
    }
  }
  // A replacement starting inside a replaced one is dropped: replacements must not overlap. Marks
  // may span replacements (a done task's strike-through starts at its hidden `- `), so they stay.
  ranges.sort((a, b) => a.from - b.from || a.deco.startSide - b.deco.startSide);
  // A table's grid wins over the inline syntax in it, even where that starts at its first
  // character (a cell's `**` at the start of a row without its outer pipe).
  const blocks = ranges.filter((r) => r.block === true);
  const inBlock = (r: (typeof ranges)[number]) => r.replace === true && r.block !== true && blocks.some((b) => r.from >= b.from && r.from < b.to);
  const builder = new RangeSetBuilder<Decoration>();
  let replacedTo = -1;
  for (const { from, to, deco, replace } of ranges.filter((r) => !inBlock(r))) {
    if (replace === true) {
      if (from < replacedTo) continue;
      replacedTo = to;
    }
    builder.add(from, to, deco);
  }
  return builder.finish();
}

interface PreviewState {
  readonly specs: readonly DecoSpec[];
  readonly raw: boolean;
  /** What else the decorations were drawn for (cursorKey). */
  readonly cursor: string;
  readonly decorations: DecorationSet;
}

/** A link spec: a link that shows as a chip off the cursor (R-3.6.96). */
export type LinkSpec = Extract<DecoSpec, { type: "link" }>;

/** The link specs, and each note embed's line as its link (Mod+Enter on it opens the note, R-3.6.106). */
const linksOf = (specs: readonly DecoSpec[]): readonly LinkSpec[] =>
  specs.flatMap((s): LinkSpec[] => (s.type === "link" ? [s] : s.type === "noteEmbed" ? [{ ...s, type: "link" }] : []));

/** The note's link specs, kept where the text puts them, for what acts on the link at the cursor (R-3.6.97). */
export const linkSpecsField = StateField.define<readonly LinkSpec[]>({
  create: () => [],
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setSpecs)) return linksOf(effect.value);
    return tr.docChanged ? linksOf(mapSpecs(value, tr)) : value;
  },
});

/** The link the position is inside or beside (as a chip unfolds, R-3.6.96): the one it is inside first. */
export function linkAt(state: EditorState, pos: number): LinkSpec | null {
  const links = state.field(linkSpecsField, false) ?? [];
  return links.find((l) => l.from < pos && pos < l.to) ?? links.find((l) => l.from === pos || l.to === pos) ?? null;
}

/** The live-preview extension. */
export function livePreview(hooks: LivePreviewHooks, initial: readonly DecoSpec[]): Extension {
  const field = StateField.define<PreviewState>({
    create: (state) => ({ specs: initial, raw: false, cursor: cursorKey(state, initial), decorations: decorate(state, initial, false, hooks) }),
    update(value, tr) {
      let { raw } = value;
      const mapped = mapSpecs(value.specs, tr);
      let specs = mapped;
      let parsed = false;
      let states = false;
      for (const effect of tr.effects) {
        if (effect.is(setSpecs)) {
          specs = effect.value;
          parsed = true;
        }
        if (effect.is(setRaw)) raw = effect.value;
        // New link states, or a table switched to or from "Edit as text" (R-3.6.65), draw again.
        if (effect.is(setLinkStates) || effect.is(setAsText)) states = true;
      }
      if (specs === value.specs && raw === value.raw && !tr.selection && !states) return value;
      // R-3.6.154: the parse of every edit (R-3.6.49) mostly says what the kept specs already
      // say (plain text typed); then nothing is drawn again for it.
      if (parsed && sameSpecs(mapped, specs)) {
        specs = mapped;
        parsed = false;
      }
      const cursor = cursorKey(tr.state, specs);
      if (!parsed && !states && raw === value.raw && cursor === value.cursor) {
        // The same lines active and the same links and formulas at the cursor: what is drawn
        // depends on nothing that changed. A cursor move keeps it; an edit within the active lines
        // moves it with the text (the next parse draws anything new).
        if (!tr.docChanged) return { ...value, specs };
        if (editsWithinActive(tr)) return { specs, raw, cursor, decorations: value.decorations.map(tr.changes) };
      }
      return { specs, raw, cursor, decorations: decorate(tr.state, specs, raw, hooks) };
    },
    provide: (f) => EditorView.decorations.from(f, (v) => v.decorations),
  });
  return [field, linkSpecsField.init(() => linksOf(initial)), specsField.init(() => initial), hooks.table === undefined ? [] : tableGrid(hooks.table, (specs) => livePreview(withoutTables(hooks), specs))];
}

/**
 * What the drawn decorations depend on besides the specs and the text: the active lines (the
 * syntax shown on them), and which links and inline formulas the cursor is in or beside (only
 * those unfold, R-3.6.96). Such a spec is on an active line, so only those are looked at.
 */
export function cursorKey(state: EditorState, specs: readonly DecoSpec[]): string {
  const active = [...activeLines(state)].sort((a, b) => a - b);
  const bounds = active.map((n) => state.doc.line(n));
  const at: number[] = [];
  specs.forEach((spec, i) => {
    if (spec.type !== "link" && !(spec.type === "math" && !spec.block)) return;
    if (!bounds.some((line) => spec.to >= line.from && spec.from <= line.to)) return;
    if (cursorAt(state, spec.from, spec.to)) at.push(i);
  });
  return `${active.join(",")}|${at.join(",")}`;
}

/** Whether every change of `tr` lies on lines active before it and after it. */
function editsWithinActive(tr: Transaction): boolean {
  const before = activeLines(tr.startState);
  const after = activeLines(tr.state);
  let inside = true;
  tr.changes.iterChangedRanges((fromA, toA, fromB, toB) => {
    if (!inside) return;
    const a1 = tr.startState.doc.lineAt(fromA).number;
    const a2 = tr.startState.doc.lineAt(toA).number;
    const b1 = tr.state.doc.lineAt(fromB).number;
    const b2 = tr.state.doc.lineAt(toB).number;
    for (let n = a1; n <= a2; n += 1) if (!before.has(n)) inside = false;
    for (let n = b1; n <= b2; n += 1) if (!after.has(n)) inside = false;
    // A new line, or one removed, moves the lines below: drawn again.
    if (a2 - a1 !== b2 - b1) inside = false;
  });
  return inside;
}

/** Whether two spec lists say the same (same order, same fields). */
export function sameSpecs(a: readonly DecoSpec[], b: readonly DecoSpec[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i] as unknown as Record<string, unknown>;
    const y = b[i] as unknown as Record<string, unknown>;
    if (x["type"] !== y["type"] || x["from"] !== y["from"] || x["to"] !== y["to"]) return false;
    const keys = Object.keys(x);
    if (keys.length !== Object.keys(y).length) return false;
    for (const key of keys) {
      const u = x[key];
      const v = y[key];
      if (u === v) continue;
      if (typeof u !== "object" || typeof v !== "object" || u === null || v === null) return false;
      if (JSON.stringify(u) !== JSON.stringify(v)) return false;
    }
  }
  return true;
}

/** The hooks a table cell's own editor draws with: no tables in a cell (R-3.1.69). */
function withoutTables(hooks: LivePreviewHooks): LivePreviewHooks {
  const { table, ...rest } = hooks;
  return table === undefined ? hooks : rest;
}
