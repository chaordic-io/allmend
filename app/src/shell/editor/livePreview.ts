// CodeMirror 6 live preview built only from the core's spans (./specs.ts). Markdown is never
// parsed here (E12). The line(s) the cursor is on show their raw syntax; elsewhere checkboxes are
// clickable, tokens are chips, `@id` is hidden and `query` blocks render as live task lists.
import { type EditorState, type Extension, MapMode, RangeSetBuilder, StateEffect, StateField, type Transaction } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { Alignment, LinkKind, LinkRef, LinkState, LinkSyntax, StatsBlock, Token } from "../../core/types";
import { LinkChipWidget, linkKey, linkStatesField, setLinkStates, type ChipView, type LinkSpecData } from "./linkChips";
import { CODE_LANGUAGES, highlightRuns, pickerChoice } from "./codeHighlight";
import type { InlinePart } from "./inlineParts";
import type { DecoSpec, TableCellSpec } from "./specs";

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

/** Where a click in a table's cell puts the cursor, from the table's start (R-3.6.65). */
export function cellOffset(cell: TableCellSpec, part: number | null, offset: number): number {
  const at = part === null ? undefined : cell.parts[part];
  if (at?.kind === "text" && at.from !== undefined) return Math.min(at.from + Math.max(0, Math.min(offset, at.text.length)), cell.to);
  // A link's chip: the cursor goes to the link's start, which unfolds it (R-3.6.96).
  if (at?.kind === "link" && at.from !== undefined) return at.from;
  return cell.to;
}

/** The caret's text node and offset at a point, where the browser can tell (inside the editor's shadow root too). */
function caretAt(root: Node, x: number, y: number): { readonly node: Node; readonly offset: number } | null {
  const doc = document as Document & { caretPositionFromPoint?: (x: number, y: number, options?: { shadowRoots?: ShadowRoot[] }) => { offsetNode: Node; offset: number } | null };
  if (typeof doc.caretPositionFromPoint !== "function") return null;
  const position = doc.caretPositionFromPoint(x, y, root instanceof ShadowRoot ? { shadowRoots: [root] } : undefined);
  return position === null ? null : { node: position.offsetNode, offset: position.offset };
}

const ALIGN: Readonly<Record<Alignment, string>> = { none: "", left: "left", center: "center", right: "right" };

/** The interactive elements an embed may draw, whose clicks a table cell leaves to them. */
const EMBED_CONTROLS = "button, a, select, input, textarea, [role=button]";

/**
 * A pipe table drawn as a grid (R-3.6.65): a real table for screen readers, its columns aligned
 * as the delimiter row says, its cells' inline markup drawn; a wide one scrolls sideways inside
 * the note. A click in a cell puts the cursor in that cell's text, at the character clicked where
 * the browser can tell, else at the end of the cell's text; the table's lines then show as typed.
 */
class TableWidget extends WidgetType {
  readonly alignments: readonly Alignment[];
  readonly rows: readonly (readonly TableCellSpec[])[];
  readonly hooks: LivePreviewHooks;
  readonly states: ReadonlyMap<string, LinkState>;
  private readonly key: string;
  constructor(alignments: readonly Alignment[], rows: readonly (readonly TableCellSpec[])[], hooks: LivePreviewHooks, states: ReadonlyMap<string, LinkState>) {
    super();
    this.alignments = alignments;
    this.rows = rows;
    this.hooks = hooks;
    this.states = states;
    // The states of its links are part of what it shows: a new state redraws the grid.
    const keys = rows.flatMap((row) => row.flatMap((cell) => cell.parts.flatMap((p) => (p.kind === "link" ? [linkKey({ ...p.link, heading: p.heading })] : []))));
    this.key = JSON.stringify([alignments, rows, keys.map((k) => states.get(k) ?? null)]);
  }
  override eq(other: TableWidget): boolean {
    return other.key === this.key;
  }
  toDOM(view: EditorView): HTMLElement {
    const container = document.createElement("div");
    container.className = "cm-table";
    const table = document.createElement("table");
    table.className = "cm-table__grid";
    const cleanups: (() => void)[] = [];
    const rowOf = (cells: readonly TableCellSpec[], header: boolean, r: number) => {
      const tr = document.createElement("tr");
      cells.forEach((cell, c) => {
        const td = document.createElement(header ? "th" : "td");
        if (header) td.setAttribute("scope", "col");
        const align = ALIGN[this.alignments[c] ?? "none"];
        if (align !== "") td.style.textAlign = align;
        td.dataset["row"] = String(r);
        td.dataset["cell"] = String(c);
        // Text parts a hidden escape split (`` `a\|b` ``) draw as one styled run, each part its own
        // span in it, so a click still maps through its part.
        let run: { readonly el: HTMLElement; readonly key: string } | null = null;
        cell.parts.forEach((part, p) => {
          const node = this.partNode(part, cleanups);
          if (node === null) return;
          node.dataset["part"] = String(p);
          if (part.kind !== "text") {
            run = null;
            td.append(node);
            return;
          }
          const key = JSON.stringify([part.classes, part.link ?? null]);
          let current = run;
          if (current?.key !== key) {
            const el = document.createElement("span");
            if (part.classes.length > 0) el.className = part.classes.join(" ");
            if (part.link !== undefined) for (const [name, value] of Object.entries(markAttributes(part.link.target, part.link))) el.setAttribute(name, value);
            current = { el, key };
            run = current;
            td.append(el);
          }
          current.el.append(node);
        });
        tr.append(td);
      });
      return tr;
    };
    const [head, ...body] = this.rows;
    if (head !== undefined) {
      const thead = document.createElement("thead");
      thead.append(rowOf(head, true, 0));
      table.append(thead);
    }
    if (body.length > 0) {
      const tbody = document.createElement("tbody");
      body.forEach((cells, i) => {
        tbody.append(rowOf(cells, false, i + 1));
      });
      table.append(tbody);
    }
    container.append(table);
    container.addEventListener("mousedown", (event) => {
      if (!(event.target instanceof Element)) return;
      // An embed's own controls (a remote image's "Load", a card's open action or link) keep the
      // click: moving the cursor would turn the grid into source and destroy them before it lands
      // (R-3.6.65, R-3.6.36). A click elsewhere on an embed goes to the end of the cell's text.
      if (event.target.closest(".cm-embed") !== null && event.target.closest(EMBED_CONTROLS) !== null) return;
      // Ctrl/Cmd-click on a cell's link opens it, as it does anywhere in the live view (R-3.6.19).
      const linkEl = event.ctrlKey || event.metaKey ? event.target.closest<HTMLElement>(".cm-link") : null;
      if (linkEl !== null) {
        event.preventDefault();
        const link = linkOf(linkEl);
        if (link !== null) this.hooks.onOpenLink(link);
        return;
      }
      const td = event.target.closest<HTMLElement>("td, th");
      event.preventDefault();
      const start = view.posAtDOM(container);
      const cell = td === null ? undefined : this.rows[Number(td.dataset["row"])]?.[Number(td.dataset["cell"])];
      let anchor = start;
      if (td !== null && cell !== undefined) {
        const caret = caretAt(container.getRootNode(), event.clientX, event.clientY);
        const partEl = caret !== null && td.contains(caret.node) ? (caret.node instanceof Element ? caret.node : caret.node.parentElement)?.closest<HTMLElement>("[data-part]") : null;
        const part = partEl === null || partEl === undefined ? null : Number(partEl.dataset["part"]);
        anchor = start + cellOffset(cell, part, caret?.node.nodeType === Node.TEXT_NODE ? caret.offset : Number.MAX_SAFE_INTEGER);
      }
      view.dispatch({ selection: { anchor: Math.min(anchor, view.state.doc.length) } });
      view.focus();
    });
    queryCleanups.set(container, () => {
      for (const cleanup of cleanups) cleanup();
    });
    return container;
  }
  private partNode(part: InlinePart, cleanups: (() => void)[]): HTMLElement | null {
    switch (part.kind) {
      case "text": {
        const span = document.createElement("span");
        span.textContent = part.text;
        return span;
      }
      case "embed": {
        const container = document.createElement("span");
        container.className = "cm-embed";
        cleanups.push(this.hooks.renderEmbed(container, part.link, part.alt));
        return container;
      }
      case "math": {
        // A formula in a cell, drawn as in the text (R-3.6.102).
        const container = document.createElement("span");
        container.className = "cm-math";
        cleanups.push(this.hooks.renderMath(container, part.tex, part.source, part.display));
        return container;
      }
      case "chip": {
        const chip = document.createElement("span");
        chip.className = "cm-chip";
        chip.textContent = this.hooks.chipLabel(part.token);
        return chip;
      }
      case "link": {
        // The same chip as in the text (R-3.6.96).
        const view = this.hooks.chipView(part, this.states.get(linkKey({ ...part.link, heading: part.heading })));
        return new LinkChipWidget(view, markAttributes(part.link.target, part.link)).toDOM();
      }
      case "bullet":
      case "checkbox":
      case "target":
        // A table holds no list item or task (R-3.1.69); a link's target shows only in print.
        return null;
    }
  }
  override destroy(dom: HTMLElement): void {
    queryCleanups.get(dom)?.();
    queryCleanups.delete(dom);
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
      case "table":
        // On the cursor's lines the table shows as typed, its cells' markup styled by their marks.
        if (live) ranges.push({ from: spec.from, to: spec.to, deco: Decoration.replace({ widget: new TableWidget(spec.alignments, spec.rows, hooks, states), block: true }), replace: true, block: true });
        break;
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
    create: (state) => ({ specs: initial, raw: false, decorations: decorate(state, initial, false, hooks) }),
    update(value, tr) {
      let { specs, raw } = value;
      specs = mapSpecs(specs, tr);
      let states = false;
      for (const effect of tr.effects) {
        if (effect.is(setSpecs)) specs = effect.value;
        if (effect.is(setRaw)) raw = effect.value;
        if (effect.is(setLinkStates)) states = true;
      }
      if (specs === value.specs && raw === value.raw && !tr.selection && !states) return value;
      return { specs, raw, decorations: decorate(tr.state, specs, raw, hooks) };
    },
    provide: (f) => EditorView.decorations.from(f, (v) => v.decorations),
  });
  return [field, linkSpecsField.init(() => linksOf(initial))];
}
