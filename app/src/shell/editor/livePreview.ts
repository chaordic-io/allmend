// CodeMirror 6 live preview built only from the core's spans (./specs.ts). Markdown is never
// parsed here (E12). The line(s) the cursor is on show their raw syntax; elsewhere checkboxes are
// clickable, tokens are chips, `@id` is hidden and `query` blocks render as live task lists.
import { type EditorState, type Extension, MapMode, RangeSetBuilder, StateEffect, StateField, type Transaction } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { LinkKind, LinkRef, LinkSyntax, Token } from "../../core/types";
import { CODE_LANGUAGES, highlightRuns, pickerChoice } from "./codeHighlight";
import type { DecoSpec } from "./specs";

/** Replaces the specs (after the core parsed the current text). */
export const setSpecs = StateEffect.define<readonly DecoSpec[]>();
/** Turns the raw-source view on or off (06 "A raw source toggle is always available"). */
export const setRaw = StateEffect.define<boolean>();

export interface LivePreviewHooks {
  /** A checkbox was clicked: the task's index in the parse, and its current line. */
  readonly onToggleTask: (task: number, line: number) => void;
  /** A token's chip text, worded and formatted for the UI's locale. */
  readonly chipLabel: (token: Token) => string;
  /** Renders a `query` block's live results into the container; returns a cleanup. */
  readonly renderQuery: (container: HTMLElement, query: string) => () => void;
  /** Accessible names for the checkbox widget. */
  readonly checkboxLabel: (checked: boolean) => string;
  /** Renders an embedded file (an image or a card) into the container; returns a cleanup. */
  readonly renderEmbed: (container: HTMLElement, link: LinkRef, alt: string) => () => void;
  /** Draws a Mermaid diagram into the container (R-3.6.48); returns a cleanup. */
  readonly renderDiagram: (container: HTMLElement, code: string) => () => void;
  /** The code block's language picker's name and its "Plain text" choice (R-3.6.53). */
  readonly codeLabels: { readonly language: string; readonly plain: string };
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

/**
 * Each query (and embed) widget's cleanup, by its DOM node. CodeMirror reuses an equal widget's DOM for a new
 * instance and then destroys only the instance it holds (findWidget, Reused.DOM), so a cleanup
 * kept on the instance that drew the node would never run; the node outlives both.
 */
const queryCleanups = new WeakMap<HTMLElement, () => void>();

class QueryWidget extends WidgetType {
  readonly query: string;
  readonly hooks: LivePreviewHooks;
  constructor(query: string, hooks: LivePreviewHooks) {
    super();
    this.query = query;
    this.hooks = hooks;
  }
  override eq(other: QueryWidget): boolean {
    return other.query === this.query;
  }
  toDOM(): HTMLElement {
    const container = document.createElement("div");
    container.className = "cm-query";
    queryCleanups.set(container, this.hooks.renderQuery(container, this.query));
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

/** The specs, kept in step with edits until the core parses the new text. */
const LINK_KINDS: readonly string[] = ["note", "heading", "task", "embed", "external"] satisfies readonly LinkKind[];
const LINK_SYNTAXES: readonly string[] = ["wiki", "markdown"] satisfies readonly LinkSyntax[];

/** A mark's data attributes: its target and, for a link, what kind it is and how it was written. */
function markAttributes(target: string, link: LinkRef | undefined): Record<string, string> {
  return link === undefined ? { "data-target": target } : { "data-target": target, "data-kind": link.kind, "data-syntax": link.syntax };
}

/** The link a `.cm-link` element marks, as the core parsed it, or null when it carries none. */
export function linkOf(element: HTMLElement): LinkRef | null {
  const { target, kind, syntax } = element.dataset;
  if (target === undefined || kind === undefined || syntax === undefined) return null;
  if (!LINK_KINDS.includes(kind) || !LINK_SYNTAXES.includes(syntax)) return null;
  return { target, kind: kind as LinkKind, syntax: syntax as LinkSyntax };
}

function mapSpecs(specs: readonly DecoSpec[], tr: Transaction): readonly DecoSpec[] {
  if (!tr.docChanged) return specs;
  const out: DecoSpec[] = [];
  for (const spec of specs) {
    if (spec.type === "line") {
      const from = tr.changes.mapPos(spec.from, -1, MapMode.TrackDel);
      if (from !== null) out.push({ ...spec, from });
      continue;
    }
    const from = tr.changes.mapPos(spec.from, 1);
    const to = tr.changes.mapPos(spec.to, -1);
    if (to > from) out.push({ ...spec, from, to });
  }
  return out;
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

/** The decorations for the current state: pure, so it is tested without a DOM. */
export function decorate(state: EditorState, specs: readonly DecoSpec[], raw: boolean, hooks: LivePreviewHooks): DecorationSet {
  if (raw) return Decoration.none;
  const length = state.doc.length;
  const active = activeLines(state);
  const ranges: { from: number; to: number; deco: Decoration; replace?: boolean }[] = [];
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
      case "diagram":
        // On the cursor's lines the code shows as typed, highlighted by its marks.
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new DiagramWidget(spec.code, hooks), block: true }), replace: true });
        break;
      case "codeblock":
        // On the cursor's lines the code shows as typed, in its lines' code style.
        if (live)
          ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new CodeBlockWidget(spec.code, spec.language, spec.infoFrom, hooks), block: true }), replace: true });
        break;
      case "query":
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new QueryWidget(spec.query, hooks), block: true }), replace: true });
        else ranges.push({ from: spec.from, to: spec.to, deco: Decoration.mark({ class: "cm-code" }) });
        break;
    }
  }
  // A replacement starting inside a replaced one is dropped: replacements must not overlap. Marks
  // may span replacements (a done task's strike-through starts at its hidden `- `), so they stay.
  ranges.sort((a, b) => a.from - b.from || a.deco.startSide - b.deco.startSide);
  const builder = new RangeSetBuilder<Decoration>();
  let replacedTo = -1;
  for (const { from, to, deco, replace } of ranges) {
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
  readonly decorations: DecorationSet;
}

/** The live-preview extension. */
export function livePreview(hooks: LivePreviewHooks, initial: readonly DecoSpec[]): Extension {
  const field = StateField.define<PreviewState>({
    create: (state) => ({ specs: initial, raw: false, decorations: decorate(state, initial, false, hooks) }),
    update(value, tr) {
      let { specs, raw } = value;
      specs = mapSpecs(specs, tr);
      for (const effect of tr.effects) {
        if (effect.is(setSpecs)) specs = effect.value;
        if (effect.is(setRaw)) raw = effect.value;
      }
      if (specs === value.specs && raw === value.raw && !tr.selection) return value;
      return { specs, raw, decorations: decorate(tr.state, specs, raw, hooks) };
    },
    provide: (f) => EditorView.decorations.from(f, (v) => v.decorations),
  });
  return field;
}
