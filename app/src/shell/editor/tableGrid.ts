// SPDX-License-Identifier: AGPL-3.0-or-later
// Pipe tables edited in place as a grid (R-3.6.65; docs/proposals/visual-tables.md §3.2–§3.10;
// docs/decisions/2026-12-02-table-cells-are-edited-in-a-nested-editor-inside-the-drawn-g.md).
//
// The table stays drawn as a grid (a WAI-ARIA grid) wherever the cursor is. A cell is either
// focused (navigating: the arrows move between cells) or edited: then it holds a small CodeMirror
// editor of its own whose document is the cell's text, every change in it dispatched to the main
// editor as the same change at the cell's place, so the main document stays the one truth (saving,
// the other panes, undo). Structural changes (rows, columns, alignment, tidying, paste) are the
// core's table ops (R-3.1.69), one edit and one undo step each; the only syntax written here is a
// typed `|`, written `\|`, which the core reads as text in the cell (E12).
import { isolateHistory, redo, undo } from "@codemirror/commands";
import { Annotation, EditorSelection, EditorState, type Extension, Facet, Prec, RangeSetBuilder, StateEffect, StateField, Transaction } from "@codemirror/state";
import { Decoration, EditorView, keymap, ViewPlugin, type ViewUpdate, WidgetType } from "@codemirror/view";
import { defaultKeymap } from "@codemirror/commands";
import { CoreError } from "../../core/errors";
import { OffsetMap } from "../../core/spans";
import type { Alignment, LinkState, TableEdit, TableOp } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import type { Command } from "../commands";
import type { MenuItem } from "../Menu";
import { anchorOf, type Anchor } from "../ui/AnchoredPopover";
import { onLongPress } from "../ui/touch";
import type { InlinePart } from "./inlineParts";
import { LinkChipWidget, linkKey } from "./linkChips";
import type { LivePreviewHooks } from "./livePreview";
import { setRaw, setSpecs, specsField } from "./previewState";
import type { DecoSpec, TableCellSpec } from "./specs";
import { placeTable } from "./formatting";
import { clipboardCells, isTableSized, oneLine, toTsv, type Cells } from "./tableClipboard";
import { clickOffset, linkOf, markAttributes, widgetCleanups } from "./widgetDom";

/** A table's spec: its range, its columns' alignments and its rows' cells (the header first). */
export type TableSpec = Extract<DecoSpec, { type: "table" }>;

/** What the grid needs from the app. */
export interface TableHooks {
  /** A text in the UI's language. */
  readonly say: (key: MessageKey, values?: Record<string, string | number>) => string;
  /** The core's table op on the text (R-3.1.69): one replacement and the cell to focus after. */
  readonly edit: (text: string, tableLine: number, op: TableOp) => Promise<TableEdit>;
  /** The core's new empty table of a size (R-3.1.69), its first row the header. */
  readonly newTable: (columns: number, rows: number) => Promise<string>;
  /** Opens the app's menu at `anchor`; `onClose(true)` when the focus should come back. */
  readonly openMenu: (anchor: Anchor, label: string, items: readonly MenuItem[], onClose: (refocus: boolean) => void) => void;
  /** Says `text` in the note's polite live region (R-3.6.65 announcements). */
  readonly announce: (text: string) => void;
  /** A format key the main editor owns, pressed in a cell (Mod+B, Mod+I, Mod+K). */
  readonly format: (view: EditorView, key: FormatKey) => void;
  /** Copies text to the clipboard ("Copy as markdown"). */
  readonly copy: (text: string) => void;
  /** The note's title, for each grid's name ("Table 2 in Plan"). */
  readonly noteTitle: () => string;
  /** The palette's table commands while a cell is focused or edited, null when none is (R-3.6.54). */
  readonly onCommands: (view: EditorView, commands: readonly Command[] | null) => void;
  /** A failure no op expects (a bridge or core error), sent to the app's error reporting (E9). */
  readonly report: (raw: unknown) => void;
}

export type FormatKey = "Mod-b" | "Mod-i" | "Mod-k";

/** A cell: its row (0 is the header) and column. */
export interface CellAt {
  readonly row: number;
  readonly col: number;
}

/** Marks the main editor's transactions that come from a cell's own editor (typing, its caret). */
const fromCell = Annotation.define<boolean>();

// ---- "Edit as text" -----------------------------------------------------------------------------

/** Switches one table to its source ("Edit as text"), at a position in it, or back (null). */
export const setAsText = StateEffect.define<number | null>();

/** The table shown as typed ("Edit as text"): a position in it, kept in place through edits. */
export const asTextField = StateField.define<number | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setAsText)) return effect.value;
    return value === null || !tr.docChanged ? value : tr.changes.mapPos(value, -1);
  },
});

// ---- Pure helpers -----------------------------------------------------------------------------

/** The tables of the current specs, in order. */
export function tablesOf(state: EditorState): readonly TableSpec[] {
  return (state.field(specsField, false) ?? []).filter((s): s is TableSpec => s.type === "table");
}

/** The table drawn at `pos` (its start to its end, both included), if any. */
export function tableAt(state: EditorState, pos: number): TableSpec | null {
  return tablesOf(state).find((t) => t.from <= pos && pos <= t.to) ?? null;
}

/** Whether the table is drawn as a grid now (not raw, not "Edit as text"). */
function drawn(state: EditorState, table: TableSpec, raw: boolean): boolean {
  if (raw) return false;
  const asText = state.field(asTextField, false) ?? null;
  return !(asText !== null && asText >= table.from && asText <= table.to);
}

/** The cell whose text holds `pos` (counted in the main text), its text's start and end included. */
export function cellAtPos(table: TableSpec, pos: number): CellAt | null {
  for (let row = 0; row < table.rows.length; row += 1) {
    const cells = table.rows[row] ?? [];
    for (let col = 0; col < cells.length; col += 1) {
      const cell = cells[col];
      if (cell !== undefined && table.from + cell.from <= pos && pos <= table.from + cell.to) return { row, col };
    }
  }
  return null;
}

/** The row whose line holds `pos`: the header 0, the delimiter row's line read as the header's. */
function rowAtPos(state: EditorState, table: TableSpec, pos: number): number {
  const line = state.doc.lineAt(pos).number;
  const first = state.doc.lineAt(table.from).number;
  // Line `first` is the header, `first + 1` the delimiter row, then a row per line.
  return Math.max(0, Math.min(table.rows.length - 1, line - first - (line - first >= 1 ? 1 : 0)));
}

/** A cell's text range in the main text. */
function cellRange(table: TableSpec, at: CellAt): { from: number; to: number } | null {
  const cell = table.rows[at.row]?.[at.col];
  return cell === undefined ? null : { from: table.from + cell.from, to: table.from + cell.to };
}

/** The plain text a cell shows: its text parts and chips' texts, as copying it gives. */
export function cellText(cell: TableCellSpec): string {
  return cell.parts.map((p) => (p.kind === "text" ? p.text : p.kind === "link" ? (p.text ?? p.link.target) : p.kind === "math" ? p.source : "")).join("");
}

/**
 * The text a cell's own editor writes for typed or pasted text (R-3.6.65): line breaks become
 * spaces (a pipe table has no multi-line cell) and a `|` not already escaped becomes `\|`, so the
 * row keeps its cells. `before` is the character before where it goes.
 */
export function cellInput(text: string, before: string): string {
  let out = "";
  let prev = before;
  for (const ch of text.replace(/\r\n|\r|\n/gu, " ")) {
    out += ch === "|" && prev !== "\\" ? "\\|" : ch;
    prev = ch;
  }
  return out;
}

/** The cell's label for its editor and screen readers: "Row 3 of 5, Cost" (the header row is row 1). */
function cellLabel(hooks: TableHooks, table: TableSpec, at: CellAt): string {
  const header = table.rows[0]?.[at.col];
  const name = header === undefined ? "" : cellText(header).trim();
  const column = name === "" ? hooks.say("table.column", { n: at.col + 1 }) : name;
  return hooks.say("table.cellLabel", { row: at.row + 1, rows: table.rows.length, column });
}

// ---- The widget ---------------------------------------------------------------------------------

const ALIGN: Readonly<Record<Alignment, string>> = { none: "", left: "left", center: "center", right: "right" };

/** The interactive elements an embed may draw, whose clicks a table cell leaves to them. */
const EMBED_CONTROLS = "button, a, select, input, textarea, [role=button]";

const SVG = "http://www.w3.org/2000/svg";

/** A handle's icon: "+" or "⋯", drawn, so a cell's text never holds it. */
function icon(kind: "plus" | "more"): SVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", "cm-table__icon");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", kind === "plus" ? "M8 3v10M3 8h10" : "M3.5 8h.01M8 8h.01M12.5 8h.01");
  svg.append(path);
  return svg;
}

/** A handle: a button with a label, its icon and what it does. Never takes the focus on a press. */
function handle(className: string, label: string, kind: "plus" | "more", run: (button: HTMLButtonElement) => void, tabbable = false): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = `cm-table__handle ${className}`;
  button.setAttribute("aria-label", label);
  button.title = label;
  button.tabIndex = tabbable ? 0 : -1;
  button.append(icon(kind));
  button.addEventListener("mousedown", (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    run(button);
  });
  return button;
}

/**
 * A pipe table drawn as a grid (R-3.6.65): a WAI-ARIA grid for screen readers, its columns
 * aligned as the delimiter row says, its cells' inline markup drawn, a wide one scrolling sideways;
 * "+" handles on its edges and between its rows and columns, a "⋯" menu per row, per column and
 * for the table. A new parse patches its cells in place (`updateDOM`), so the cell being edited
 * keeps its editor and its focus.
 */
export class TableWidget extends WidgetType {
  readonly spec: TableSpec;
  readonly hooks: LivePreviewHooks;
  readonly states: ReadonlyMap<string, LinkState>;
  /** Its place among the note's drawn tables, from 1. */
  readonly index: number;
  private readonly key: string;
  constructor(spec: TableSpec, hooks: LivePreviewHooks, states: ReadonlyMap<string, LinkState>, index: number) {
    super();
    this.spec = spec;
    this.hooks = hooks;
    this.states = states;
    this.index = index;
    // The states of its links are part of what it shows: a new state redraws the grid.
    const keys = spec.rows.flatMap((row) => row.flatMap((cell) => cell.parts.flatMap((p) => (p.kind === "link" ? [linkKey({ ...p.link, heading: p.heading })] : []))));
    this.key = JSON.stringify([spec.alignments, spec.rows, index, keys.map((k) => states.get(k) ?? null)]);
  }
  override eq(other: TableWidget): boolean {
    return other.key === this.key;
  }
  toDOM(view: EditorView): HTMLElement {
    const container = document.createElement("div");
    container.className = "cm-table";
    const frame = document.createElement("div");
    frame.className = "cm-table__frame";
    const grid = document.createElement("table");
    grid.className = "cm-table__grid";
    frame.append(grid);
    container.append(frame);
    const table = this.hooks.table;
    if (table !== undefined) container.classList.add("cm-table--editable");
    const cleanups: (() => void)[] = [];
    // Its own listeners' cleanups and every cell's (embeds, formulas).
    widgetCleanups.set(container, () => {
      for (const cleanup of cleanups.splice(0)) cleanup();
      for (const cell of container.querySelectorAll<HTMLElement>("td, th")) dropCell(cell);
    });
    this.fill(container, view);
    // The widget drawn in the container now, not this one: a new parse reuses the DOM (`updateDOM`),
    // and this one's spec keeps the size it was first drawn at, so a press on a row or column added
    // since would find no cell (docs/tasks/review-answers-2026-12-21/09).
    container.addEventListener("mousedown", (event) => {
      (drawnWidgets.get(container) ?? this).onMouseDown(view, container, event);
    });
    if (table !== undefined) {
      frame.prepend(
        handle("cm-table__corner", table.say("table.tableMenu"), "more", (button) => {
          controllerOf(view)?.tableMenu(posOf(view, container), anchorOf(button));
        }),
      );
      frame.append(
        handle("cm-table__add-column", table.say("table.addColumn"), "plus", () => void controllerOf(view)?.addAtEdge(posOf(view, container), "column"), true),
        handle("cm-table__add-row", table.say("table.addRow"), "plus", () => void controllerOf(view)?.addAtEdge(posOf(view, container), "row"), true),
      );
      container.addEventListener("keydown", (event) => {
        controllerOf(view)?.onGridKey(posOf(view, container), event);
      });
      container.addEventListener("focusin", (event) => {
        controllerOf(view)?.onGridFocus(posOf(view, container), event);
      });
      container.addEventListener("copy", (event) => {
        controllerOf(view)?.onGridCopy(posOf(view, container), event);
      });
      // A long press on a cell opens its row's menu (§3.10).
      cleanups.push(
        onLongPress(container, (target) => {
          const td = target.closest<HTMLElement>("td, th");
          if (td !== null) controllerOf(view)?.rowMenu(posOf(view, container), Number(td.dataset["row"]), anchorOf(td));
        }),
      );
    }
    return container;
  }
  override updateDOM(dom: HTMLElement, view: EditorView): boolean {
    if (!dom.classList.contains("cm-table")) return false;
    this.fill(dom, view);
    return true;
  }
  /** Draws the cells again from this spec (a cell's editor closed). */
  redraw(container: HTMLElement, view: EditorView): void {
    this.fill(container, view);
  }
  /** Brings the grid's rows and cells to this spec, in place; the cell being edited keeps its editor. */
  private fill(container: HTMLElement, view: EditorView): void {
    const table = container.querySelector<HTMLTableElement>(".cm-table__grid");
    if (table === null) return;
    const hooks = this.hooks.table;
    const rows = this.spec.rows;
    const columns = this.spec.alignments.length;
    const controller = controllerOf(view);
    const at = controller?.activeIn(this.spec.from) ?? null;
    if (hooks !== undefined) {
      table.setAttribute("role", "grid");
      table.setAttribute("aria-label", hooks.say("table.gridLabel", { n: this.index, title: hooks.noteTitle() }));
      table.setAttribute("aria-rowcount", String(rows.length));
      table.setAttribute("aria-colcount", String(columns));
    }
    const head = table.tHead ?? table.createTHead();
    const body = table.tBodies[0] ?? table.createTBody();
    const want = (section: HTMLTableSectionElement, count: number) => {
      while (section.rows.length > count) {
        for (const cell of section.rows[section.rows.length - 1]?.cells ?? []) dropCell(cell);
        section.deleteRow(-1);
      }
      while (section.rows.length < count) section.insertRow();
    };
    want(head, rows.length > 0 ? 1 : 0);
    want(body, Math.max(0, rows.length - 1));
    if (body.rows.length === 0) body.remove();
    else if (body.parentElement === null) table.append(body);
    rows.forEach((cells, r) => {
      const tr = r === 0 ? head.rows[0] : body.rows[r - 1];
      if (tr === undefined) return;
      if (hooks !== undefined) {
        tr.setAttribute("role", "row");
        tr.setAttribute("aria-rowindex", String(r + 1));
      }
      const tag = r === 0 ? "TH" : "TD";
      while (tr.cells.length > cells.length) {
        const last = tr.cells[tr.cells.length - 1];
        if (last !== undefined) dropCell(last);
        tr.deleteCell(-1);
      }
      while (tr.cells.length < cells.length) tr.append(document.createElement(tag));
      cells.forEach((cell, c) => {
        let td = tr.cells[c];
        if (td === undefined) return;
        if (td.tagName !== tag) {
          const next = document.createElement(tag === "TH" ? "th" : "td");
          dropCell(td);
          td.replaceWith(next);
          td = next;
        }
        this.cellDOM(view, td, cell, r, c, at);
      });
    });
    drawnWidgets.set(container, this);
    controller?.afterDraw(this.spec.from, container);
  }
  /** One cell: its content (unless it is being edited), its alignment, roles and handles. */
  private cellDOM(view: EditorView, td: HTMLTableCellElement, cell: TableCellSpec, r: number, c: number, active: CellAt | null): void {
    const hooks = this.hooks.table;
    const header = r === 0;
    if (header) td.setAttribute("scope", "col");
    const align = ALIGN[this.spec.alignments[c] ?? "none"];
    td.style.textAlign = align;
    td.dataset["row"] = String(r);
    td.dataset["cell"] = String(c);
    if (hooks !== undefined) {
      td.setAttribute("role", header ? "columnheader" : "gridcell");
      td.setAttribute("aria-colindex", String(c + 1));
      td.setAttribute("aria-label", cellLabel(hooks, this.spec, { row: r, col: c }));
      td.tabIndex = -1;
    }
    let content = td.querySelector<HTMLElement>(":scope > .cm-table__content");
    if (content === null) {
      content = document.createElement("div");
      content.className = "cm-table__content";
      td.replaceChildren(content);
      if (hooks !== undefined) this.handles(view, td, r, c);
    }
    const editing = active !== null && active.row === r && active.col === c && content.querySelector(".cm-table__cell-editor") !== null;
    if (editing) return;
    // Drawn again only when what it shows changed, so an embed in another cell isn't loaded again on every keystroke.
    const states = cell.parts.flatMap((p) => (p.kind === "link" ? [this.states.get(linkKey({ ...p.link, heading: p.heading })) ?? null] : []));
    const key = JSON.stringify([cell.parts, states]);
    if (drawnCells.get(td) === key) return;
    dropCell(td);
    const cleanups: (() => void)[] = [];
    content.replaceChildren(...this.partNodes(cell, cleanups));
    drawnCells.set(td, key);
    cellCleanups.set(td, cleanups);
  }
  /** The handles a cell carries: a column's "⋯" and "+" on a header cell, a row's on a row's first cell. */
  private handles(view: EditorView, td: HTMLTableCellElement, r: number, c: number): void {
    const hooks = this.hooks.table;
    if (hooks === undefined) return;
    const at = () => ({ row: Number(td.dataset["row"]), col: Number(td.dataset["cell"]) });
    const container = () => td.closest<HTMLElement>(".cm-table");
    const pos = () => {
      const el = container();
      return el === null ? -1 : posOf(view, el);
    };
    if (r === 0) {
      td.append(
        handle("cm-table__column-menu", hooks.say("table.columnMenu"), "more", (button) => {
          controllerOf(view)?.columnMenu(pos(), at().col, anchorOf(button));
        }),
        handle("cm-table__insert-column", hooks.say("table.insertColumnHere"), "plus", () => void controllerOf(view)?.run(pos(), { kind: "insert_column", at: at().col + 1 }, { row: 0, col: at().col + 1 }, "edit", "table.announce.columnAdded")),
      );
    }
    if (c === 0) {
      td.append(
        handle("cm-table__row-menu", hooks.say("table.rowMenu"), "more", (button) => {
          controllerOf(view)?.rowMenu(pos(), at().row, anchorOf(button));
        }),
        handle("cm-table__insert-row", hooks.say("table.insertRowHere"), "plus", () => void controllerOf(view)?.run(pos(), { kind: "insert_row", at: at().row + 1 }, { row: at().row + 1, col: 0 }, "edit", "table.announce.rowAdded")),
      );
    }
  }
  private partNodes(cell: TableCellSpec, cleanups: (() => void)[]): HTMLElement[] {
    // Text parts a hidden escape split (`` `a\|b` ``) draw as one styled run, each part its own
    // span in it, so a click still maps through its part.
    const out: HTMLElement[] = [];
    let run: { readonly el: HTMLElement; readonly key: string } | null = null;
    cell.parts.forEach((part, p) => {
      const node = this.partNode(part, cleanups);
      if (node === null) return;
      node.dataset["part"] = String(p);
      if (part.kind !== "text") {
        run = null;
        out.push(node);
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
        out.push(el);
      }
      current.el.append(node);
    });
    return out;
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
  /**
   * A press in the grid: Ctrl/Cmd on a link opens it (R-3.6.19); an embed's own controls keep it;
   * on a cell it edits the cell, the caret at the character pressed (Shift extends the cells
   * selected instead). A read-only grid (no table hooks) puts the main cursor in the cell's text.
   */
  private onMouseDown(view: EditorView, container: HTMLElement, event: MouseEvent): void {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest(".cm-table__handle") !== null) return;
    if (event.target.closest(".cm-table__cell-editor") !== null) return;
    if (event.target.closest(".cm-embed") !== null && event.target.closest(EMBED_CONTROLS) !== null) return;
    const linkEl = event.ctrlKey || event.metaKey ? event.target.closest<HTMLElement>(".cm-link") : null;
    if (linkEl !== null) {
      event.preventDefault();
      const link = linkOf(linkEl);
      if (link !== null) this.hooks.onOpenLink(link);
      return;
    }
    const td = event.target.closest<HTMLElement>("td, th");
    event.preventDefault();
    const start = posOf(view, container);
    const r = Number(td?.dataset["row"]);
    const c = Number(td?.dataset["cell"]);
    const cell = td === null ? undefined : this.spec.rows[r]?.[c];
    const offset = td !== null && cell !== undefined ? clickOffset(td, cell, event.clientX, event.clientY) : 0;
    const controller = controllerOf(view);
    if (controller === null || td === null || cell === undefined) {
      view.dispatch({ selection: { anchor: Math.min(start + offset, view.state.doc.length) } });
      view.focus();
      return;
    }
    if (event.shiftKey) {
      controller.extendTo(start, { row: r, col: c });
      return;
    }
    controller.open(start, { row: r, col: c }, { edit: true, focus: true, caret: start + offset });
  }
  override destroy(dom: HTMLElement): void {
    widgetCleanups.get(dom)?.();
    widgetCleanups.delete(dom);
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/** The widget that last drew each grid, so a closed cell draws from its spec. */
const drawnWidgets = new WeakMap<HTMLElement, TableWidget>();
/** What each cell element shows (its parts and links' states), so it is drawn again only when that changes. */
const drawnCells = new WeakMap<HTMLElement, string>();
/** Each cell element's cleanups (its embeds and formulas). */
const cellCleanups = new WeakMap<HTMLElement, (() => void)[]>();

/** Runs a cell element's cleanups; it is drawn anew next time. */
function dropCell(cell: HTMLElement): void {
  for (const cleanup of cellCleanups.get(cell)?.splice(0) ?? []) cleanup();
  drawnCells.delete(cell);
}

/** Where a grid's table starts in the main text now. */
function posOf(view: EditorView, container: HTMLElement): number {
  try {
    return view.posAtDOM(container);
  } catch {
    return -1;
  }
}

// ---- The controller -----------------------------------------------------------------------------

/** The focused or edited cell. Its positions are in the main text, kept in place through edits. */
interface Active {
  tableFrom: number;
  row: number;
  col: number;
  /** The cell's text while it is edited (the editor's document), in the main text. */
  from: number;
  to: number;
  /** The cell's own editor, while it is edited; null while it is only focused. */
  editor: EditorView | null;
}

/** Where the focus goes once the core's parse of an op's result has come. */
interface Pending {
  pos: number;
  at: CellAt;
  edit: boolean;
  caret: "start" | "end";
}

/** What a cell opens with: editing or focused, focused for the keyboard or not, the caret. */
interface OpenOptions {
  readonly edit: boolean;
  readonly focus: boolean;
  /** The caret: where in the main text (inside the cell), or at the cell's text's start or end. */
  readonly caret?: number | "start" | "end" | { readonly anchor: number; readonly head: number };
}

const hooksFacet = Facet.define<TableHooks, TableHooks | null>({ combine: (values) => values[0] ?? null });
/** Makes a cell's own editor with the live view's decorations of its text (counted from the cell's start). */
const cellPreviewFacet = Facet.define<(specs: readonly DecoSpec[]) => Extension, ((specs: readonly DecoSpec[]) => Extension) | null>({ combine: (values) => values[0] ?? null });

/** The specs inside `[from, to]`, moved to count from `from`: a cell editor's decorations. */
function clipSpecs(specs: readonly DecoSpec[], from: number, to: number): readonly DecoSpec[] {
  const kept: DecoSpec[] = [];
  for (const spec of specs) {
    if (spec.type === "line" || spec.type === "table" || spec.from < from || spec.to > to) continue;
    if (spec.type !== "mark" && spec.type !== "delim" && spec.type !== "link" && spec.type !== "chip" && spec.type !== "hide" && spec.type !== "math") continue;
    if (spec.type === "math" && spec.block) continue;
    kept.push({ ...spec, from: spec.from - from, to: spec.to - from });
  }
  return kept;
}

class TableController {
  readonly view: EditorView;
  active: Active | null = null;
  /** The cells selected besides the focused one (Shift+arrows, Shift+click): their anchor. */
  selectFrom: CellAt | null = null;
  pending: Pending | null = null;
  /** The tables ops wait on the core for, their starts kept in step with the text meanwhile. */
  private readonly waiting = new Set<{ pos: number }>();
  raw = false;
  private published = false;
  constructor(view: EditorView) {
    this.view = view;
  }
  get hooks(): TableHooks | null {
    return this.view.state.facet(hooksFacet);
  }

  /** The active cell, if it is in the table starting at `tableFrom`. */
  activeIn(tableFrom: number): CellAt | null {
    const a = this.active;
    return a !== null && a.tableFrom === tableFrom ? { row: a.row, col: a.col } : null;
  }

  update(update: ViewUpdate): void {
    for (const tr of update.transactions) for (const e of tr.effects) if (e.is(setRaw)) this.raw = e.value;
    const a = this.active;
    if (a !== null && update.docChanged) {
      a.tableFrom = update.changes.mapPos(a.tableFrom, -1);
      a.from = update.changes.mapPos(a.from, -1);
      a.to = Math.max(a.from, update.changes.mapPos(a.to, 1));
      const own = update.transactions.every((tr) => !tr.docChanged || tr.annotation(fromCell) === true);
      // An outside change (an agent, the other pane, undo, a format key): the cell's editor takes it.
      if (!own && a.editor !== null) this.syncEditor(a, a.editor);
    }
    if (this.pending !== null && update.docChanged) this.pending.pos = update.changes.mapPos(this.pending.pos, -1);
    // A table an op waits on the core for: text written above it moves it (assoc 1: a line put in
    // at its start is no part of it).
    if (update.docChanged) for (const t of this.waiting) t.pos = update.changes.mapPos(t.pos, 1);
    const parsed = update.transactions.some((tr) => tr.effects.some((e) => e.is(setSpecs)));
    const mainFocused = update.focusChanged && update.view.hasFocus;
    const selected = update.selectionSet && !update.transactions.some((tr) => tr.annotation(fromCell) === true);
    if (parsed || mainFocused || selected || (this.raw && this.active !== null)) {
      queueMicrotask(() => {
        this.settle(parsed, mainFocused, selected);
      });
    }
  }

  /** After an update: follow a new parse, give up the cell when the main text takes the focus, open the cell a selection lands in. */
  private settle(parsed: boolean, mainFocused: boolean, selected: boolean): void {
    if (!this.view.dom.isConnected) return;
    const state = this.view.state;
    if (this.raw) {
      this.close(false);
      return;
    }
    const asText = state.field(asTextField, false) ?? null;
    if (asText !== null && selected) {
      // "Edit as text" lasts while the cursor is on the table's lines (R-3.6.65).
      const table = tablesOf(state).find((t) => t.from <= asText && asText <= t.to) ?? null;
      const head = state.selection.main.head;
      if (table === null || head < table.from || head > table.to) this.view.dispatch({ effects: setAsText.of(null) });
    }
    if (parsed) this.afterParse();
    // The main text took the focus (a click in it): the cell is given up. CodeMirror reports a focus
    // change with the next update, which may be a cell's own; the focus as it is now decides.
    if (mainFocused && this.active !== null && !this.leaving && this.view.hasFocus && !(this.active.editor?.hasFocus ?? false)) this.close(false);
    if (selected) this.selectionLanded();
  }

  /** Whether the focus is being handed back to the main text on purpose (leaving the table). */
  private leaving = false;

  /** A selection set in the main text (find's match, a jump) inside a drawn table's cell opens that cell. */
  private selectionLanded(): void {
    const state = this.view.state;
    const { anchor, head } = state.selection.main;
    const table = tableAt(state, head);
    if (table === null || head === table.to || head === table.from || !drawn(state, table, this.raw)) return;
    const a = this.active;
    if (a !== null && a.editor !== null && head >= a.from && head <= a.to) return;
    const at = cellAtPos(table, head) ?? { row: rowAtPos(state, table, head), col: 0 };
    const range = cellRange(table, at);
    const inside = range !== null && anchor >= range.from && anchor <= range.to && head >= range.from && head <= range.to;
    // The focus follows where the typing was: the main text, or a cell's editor (an undo from it).
    const focus = this.view.hasFocus || (a?.editor?.hasFocus ?? false);
    this.open(table.from, at, { edit: true, focus, caret: inside ? { anchor, head } : "end" });
  }

  /** The core parsed the text: the pending focus opens, the active cell follows its table. */
  private afterParse(): void {
    const state = this.view.state;
    const p = this.pending;
    if (p !== null) {
      this.pending = null;
      const table = tableAt(state, p.pos);
      if (table !== null) {
        const row = Math.max(0, Math.min(p.at.row, table.rows.length - 1));
        const col = Math.max(0, Math.min(p.at.col, table.alignments.length - 1));
        this.open(table.from, { row, col }, { edit: p.edit, focus: true, caret: p.caret });
        return;
      }
    }
    const a = this.active;
    if (a === null) return;
    const table = tableAt(state, a.tableFrom);
    if (table === null || !drawn(state, table, this.raw)) {
      this.close(false);
      return;
    }
    a.tableFrom = table.from;
    if (a.editor === null) {
      a.row = Math.min(a.row, table.rows.length - 1);
      a.col = Math.min(a.col, table.alignments.length - 1);
      this.refreshGrid();
      this.publish();
      return;
    }
    // The cell whose text the edited range still holds (its padding aside); else the same row and
    // column, its editor taking the cell's text as the core reads it.
    const text = state.doc;
    const holds = (cell: TableCellSpec) => {
      const from = table.from + cell.from;
      const to = table.from + cell.to;
      return from >= a.from && to <= a.to && text.sliceString(a.from, from).trim() === "" && text.sliceString(to, a.to).trim() === "";
    };
    let found: CellAt | null = null;
    for (const [row, cells] of table.rows.entries()) {
      const col = cells.findIndex(holds);
      if (col !== -1) {
        found = { row, col };
        break;
      }
    }
    if (found === null) {
      const row = Math.min(a.row, table.rows.length - 1);
      const col = Math.min(a.col, table.alignments.length - 1);
      const range = cellRange(table, { row, col });
      if (range === null) {
        this.close(false);
        return;
      }
      a.row = row;
      a.col = col;
      a.from = range.from;
      a.to = range.to;
      this.syncEditor(a, a.editor);
    } else {
      a.row = found.row;
      a.col = found.col;
    }
    a.editor.dispatch({ effects: setSpecs.of(clipSpecs(state.field(specsField, false) ?? [], a.from, a.to)) });
    a.editor.contentDOM.setAttribute("aria-label", this.label(table, a));
    this.refreshGrid();
    this.publish();
  }

  private label(table: TableSpec, at: CellAt): string {
    const hooks = this.hooks;
    return hooks === null ? "" : cellLabel(hooks, table, at);
  }

  /** The cell's editor takes the main text's version of the cell, its caret kept or clamped. */
  private syncEditor(a: Active, editor: EditorView): void {
    const next = this.view.state.sliceDoc(a.from, a.to);
    const current = editor.state.doc.toString();
    const main = this.view.state.selection.main;
    const inside = main.from >= a.from && main.to <= a.to;
    if (next === current && !inside) return;
    const clamp = (n: number) => Math.max(0, Math.min(n, next.length));
    const selection = inside ? EditorSelection.single(clamp(main.anchor - a.from), clamp(main.head - a.from)) : EditorSelection.single(clamp(editor.state.selection.main.anchor), clamp(editor.state.selection.main.head));
    editor.dispatch({ changes: next === current ? [] : { from: 0, to: current.length, insert: next }, selection, annotations: fromCell.of(true) });
  }

  /** The grid's container for the table starting at `tableFrom`. */
  private gridOf(tableFrom: number): HTMLElement | null {
    for (const el of this.view.contentDOM.querySelectorAll<HTMLElement>(".cm-table")) if (posOf(this.view, el) === tableFrom) return el;
    return null;
  }

  private cellElement(tableFrom: number, at: CellAt): HTMLElement | null {
    return this.gridOf(tableFrom)?.querySelector<HTMLElement>(`[data-row="${String(at.row)}"][data-cell="${String(at.col)}"]`) ?? null;
  }

  /** Puts the focused cell's marks on the grid: roving tab stop, the current row and column, the selected cells. */
  refreshGrid(): void {
    for (const grid of this.view.contentDOM.querySelectorAll<HTMLElement>(".cm-table--editable")) this.afterDraw(posOf(this.view, grid), grid);
  }

  /** After a grid is drawn or patched: its tab stop, current row and column marks, selection; the edited cell's editor back in its cell. */
  afterDraw(tableFrom: number, container: HTMLElement): void {
    const a = this.active;
    const mine = a !== null && a.tableFrom === tableFrom;
    const cells = [...container.querySelectorAll<HTMLElement>("td, th")];
    const stop = mine ? { row: a.row, col: a.col } : { row: 0, col: 0 };
    const sel = mine ? this.selectedRect() : null;
    for (const cell of cells) {
      const row = Number(cell.dataset["row"]);
      const col = Number(cell.dataset["cell"]);
      cell.tabIndex = row === stop.row && col === stop.col && (!mine || a.editor === null) ? 0 : -1;
      cell.classList.toggle("cm-table__cell--current", mine && row === stop.row && col === stop.col);
      cell.classList.toggle("cm-table__cell--row", mine && row === stop.row);
      cell.classList.toggle("cm-table__cell--column", mine && col === stop.col);
      cell.classList.toggle("cm-table__cell--selected", sel !== null && row >= sel.top && row <= sel.bottom && col >= sel.left && col <= sel.right);
      cell.setAttribute("aria-selected", String(sel !== null && row >= sel.top && row <= sel.bottom && col >= sel.left && col <= sel.right));
    }
    if (mine && a.editor !== null) {
      const td = container.querySelector<HTMLElement>(`[data-row="${String(a.row)}"][data-cell="${String(a.col)}"]`);
      const content = td?.querySelector<HTMLElement>(":scope > .cm-table__content");
      if (content !== null && content !== undefined && !content.contains(a.editor.dom)) {
        // The grid was drawn anew (scrolled back into view, a row added above by an agent): the
        // editor moves to its cell and keeps the focus.
        const focused = a.editor.hasFocus;
        content.replaceChildren(a.editor.dom);
        td?.classList.add("cm-table__cell--editing");
        if (focused) a.editor.focus();
      }
    }
  }

  /** The selected cells' rectangle, or null when only one cell is focused. */
  selectedRect(): { top: number; bottom: number; left: number; right: number } | null {
    const a = this.active;
    const s = this.selectFrom;
    if (a === null || s === null) return null;
    return { top: Math.min(a.row, s.row), bottom: Math.max(a.row, s.row), left: Math.min(a.col, s.col), right: Math.max(a.col, s.col) };
  }

  /** Opens a cell of the table starting at `tableFrom`: focused, or edited with its caret. */
  open(tableFrom: number, at: CellAt, options: OpenOptions): void {
    const state = this.view.state;
    const table = tableAt(state, tableFrom);
    const hooks = this.hooks;
    if (table === null || hooks === null) return;
    const range = cellRange(table, at);
    if (range === null) return;
    const previous = this.active;
    if (previous?.editor !== null && previous !== null) {
      if (options.edit && previous.tableFrom === table.from && previous.row === at.row && previous.col === at.col) {
        this.placeCaret(previous, previous.editor, options);
        if (options.focus) previous.editor.focus();
        return;
      }
      this.closeEditor(previous);
    }
    this.selectFrom = null;
    const active: Active = { tableFrom: table.from, row: at.row, col: at.col, from: range.from, to: range.to, editor: null };
    this.active = active;
    const td = this.cellElement(table.from, at);
    if (!options.edit || td === null) {
      this.refreshGrid();
      if (options.focus) td?.focus();
      this.publish();
      return;
    }
    const editor = this.makeEditor(active, table, at);
    active.editor = editor;
    const content = td.querySelector<HTMLElement>(":scope > .cm-table__content") ?? td;
    dropCell(td);
    content.replaceChildren(editor.dom);
    td.classList.add("cm-table__cell--editing");
    this.placeCaret(active, editor, options);
    this.refreshGrid();
    if (options.focus) editor.focus();
    this.publish();
  }

  private placeCaret(a: Active, editor: EditorView, options: OpenOptions): void {
    const length = editor.state.doc.length;
    const clamp = (n: number) => Math.max(0, Math.min(n, length));
    const caret = options.caret ?? "end";
    const selection =
      caret === "start"
        ? EditorSelection.cursor(0)
        : caret === "end"
          ? EditorSelection.cursor(length)
          : typeof caret === "number"
            ? EditorSelection.cursor(clamp(caret - a.from))
            : EditorSelection.single(clamp(caret.anchor - a.from), clamp(caret.head - a.from));
    editor.dispatch({ selection, annotations: fromCell.of(true) });
    this.mirror(a, editor);
  }

  /** The main editor's selection follows the cell's caret, so the toolbar and the link picker act on the cell's text. */
  private mirror(a: Active, editor: EditorView): void {
    const { anchor, head } = editor.state.selection.main;
    const selection = EditorSelection.single(a.from + anchor, a.from + head);
    const current = this.view.state.selection.main;
    if (current.anchor === selection.main.anchor && current.head === selection.main.head) return;
    this.view.dispatch({ selection, annotations: fromCell.of(true) });
  }

  /** A cell's own editor (§3.2): one line of the cell's text, its keys the table's (§3.5), its changes the main text's. */
  private makeEditor(active: Active, table: TableSpec, at: CellAt): EditorView {
    const main = this.view;
    const preview = main.state.facet(cellPreviewFacet);
    const specs = clipSpecs(main.state.field(specsField, false) ?? [], active.from, active.to);
    const editor = new EditorView({
      root: main.root as Document | ShadowRoot,
      state: EditorState.create({
        doc: main.state.sliceDoc(active.from, active.to),
        extensions: [
          Prec.highest(this.cellKeys()),
          keymap.of(defaultKeymap),
          EditorView.lineWrapping,
          EditorView.editorAttributes.of({ class: "cm-table__cell-editor" }),
          EditorView.contentAttributes.of({ "aria-label": this.label(table, at), "aria-multiline": "false" }),
          EditorView.inputHandler.of((view, from, to, text) => {
            if (!/[|\r\n]/u.test(text)) return false;
            const insert = cellInput(text, view.state.sliceDoc(from - 1, from));
            view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: "input.type" });
            return true;
          }),
          EditorView.domEventHandlers({
            paste: (event, view) => this.onCellPaste(event, view),
          }),
          preview === null ? [] : preview(specs),
        ],
      }),
      // Every change typed here is the same change in the main text, at the cell's place; the
      // caret goes with it. A change the main text sent here (`fromCell`) goes no further.
      dispatchTransactions: (trs, view) => {
        view.update(trs);
        if (this.active !== active) return;
        for (const tr of trs) {
          if (tr.annotation(fromCell) === true) continue;
          if (!tr.docChanged) {
            if (tr.selection !== undefined) this.mirror(active, view);
            continue;
          }
          const offset = active.from;
          const changes: { from: number; to: number; insert: string }[] = [];
          tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
            changes.push({ from: offset + fromA, to: offset + toA, insert: inserted.toString() });
          });
          const sel = tr.state.selection.main;
          const user = tr.annotation(Transaction.userEvent);
          main.dispatch({
            changes,
            selection: EditorSelection.single(offset + sel.anchor, offset + sel.head),
            annotations: [fromCell.of(true), ...(user === undefined ? [] : [Transaction.userEvent.of(user)])],
          });
        }
      },
    });
    return editor;
  }

  /** The keys in an edited cell (R-3.6.65's table; §3.5). */
  private cellKeys(): Extension {
    const go = (dr: number, dc: number, caret: "start" | "end") => () => this.step(dr, dc, caret);
    return keymap.of([
      { key: "Tab", run: () => this.tab(1) },
      { key: "Shift-Tab", run: () => this.tab(-1) },
      { key: "Enter", run: () => this.down() },
      { key: "Shift-Enter", run: go(-1, 0, "end") },
      { key: "Mod-Enter", run: () => this.insertRowBelow() },
      { key: "ArrowLeft", run: (view) => this.edge(view, -1) },
      { key: "ArrowRight", run: (view) => this.edge(view, 1) },
      { key: "ArrowUp", run: (view) => this.vertical(view, -1) },
      { key: "ArrowDown", run: (view) => this.vertical(view, 1) },
      { key: "Escape", run: () => this.stopEditing() },
      { key: "Mod-z", run: () => undo(this.view) },
      { key: "Mod-Shift-z", run: () => redo(this.view) },
      { key: "Mod-y", run: () => redo(this.view) },
      { key: "Mod-b", run: () => this.format("Mod-b") },
      { key: "Mod-i", run: () => this.format("Mod-i") },
      { key: "Mod-k", run: () => this.format("Mod-k") },
      { key: "Alt-Shift-m", run: () => this.menuFromKeys("column") },
      // A shifted letter arrives as its capital where the key's code isn't known.
      { key: "Alt-M", run: () => this.menuFromKeys("column") },
      { key: "Alt-m", run: () => this.menuFromKeys("row") },
    ]);
  }

  private format(key: FormatKey): boolean {
    this.hooks?.format(this.view, key);
    return true;
  }

  /** Arrow left or right at the text's start or end: the cell before or after, row by row. */
  private edge(view: EditorView, dir: -1 | 1): boolean {
    const sel = view.state.selection.main;
    if (!sel.empty) return false;
    if (dir === -1 ? sel.head !== 0 : sel.head !== view.state.doc.length) return false;
    const next = this.neighbour(dir);
    if (next === null) return false;
    this.moveTo(next, true, dir === -1 ? "end" : "start");
    return true;
  }

  /** Arrow up or down: the cell above or below once the caret is on its text's first or last line; past the table's edge, the text around it. */
  private vertical(view: EditorView, dir: -1 | 1): boolean {
    const sel = view.state.selection.main;
    const moved = view.moveVertically(sel, dir === 1);
    if (moved.head !== sel.head && moved.head !== 0 && moved.head !== view.state.doc.length) return false;
    const a = this.active;
    const table = a === null ? null : tableAt(this.view.state, a.tableFrom);
    if (a === null || table === null) return false;
    const row = a.row + dir;
    if (row < 0 || row >= table.rows.length) {
      this.leave(dir === -1 ? "up" : "down");
      return true;
    }
    this.moveTo({ row, col: a.col }, true, "end");
    return true;
  }

  /** The cell `dir` steps on in row order, or null past the table's ends. */
  private neighbour(dir: -1 | 1): CellAt | null {
    const a = this.active;
    const table = a === null ? null : tableAt(this.view.state, a.tableFrom);
    if (a === null || table === null) return null;
    const columns = table.alignments.length;
    const index = a.row * columns + a.col + dir;
    if (index < 0 || index >= table.rows.length * columns) return null;
    return { row: Math.floor(index / columns), col: index % columns };
  }

  /** Tab and Shift+Tab: the next or previous cell; Tab in the last cell adds a row and goes to its first cell. */
  private tab(dir: -1 | 1): boolean {
    const next = this.neighbour(dir);
    if (next !== null) {
      this.moveTo(next, true, "end");
      return true;
    }
    const a = this.active;
    const table = a === null ? null : tableAt(this.view.state, a.tableFrom);
    if (dir === 1 && a !== null && table !== null) void this.run(a.tableFrom, { kind: "insert_row", at: table.rows.length }, { row: table.rows.length, col: 0 }, "edit", "table.announce.rowAdded");
    return true;
  }

  /** Enter: the cell below; on the last row a row is added (§Q4 (a), assumed 2026-12-02, not confirmed). */
  private down(): boolean {
    const a = this.active;
    const table = a === null ? null : tableAt(this.view.state, a.tableFrom);
    if (a === null || table === null) return true;
    if (a.row + 1 < table.rows.length) this.moveTo({ row: a.row + 1, col: a.col }, true, "end");
    else void this.run(a.tableFrom, { kind: "insert_row", at: table.rows.length }, { row: table.rows.length, col: a.col }, "edit", "table.announce.rowAdded");
    return true;
  }

  private step(dr: number, dc: number, caret: "start" | "end"): boolean {
    const a = this.active;
    const table = a === null ? null : tableAt(this.view.state, a.tableFrom);
    if (a === null || table === null) return true;
    const row = a.row + dr;
    const col = a.col + dc;
    if (row >= 0 && row < table.rows.length && col >= 0 && col < table.alignments.length) this.moveTo({ row, col }, true, caret);
    return true;
  }

  /** Mod+Enter: a row below the cell's, its cell in the same column edited. */
  private insertRowBelow(): boolean {
    const a = this.active;
    if (a === null) return true;
    const at = Math.max(1, a.row + 1);
    void this.run(a.tableFrom, { kind: "insert_row", at }, { row: at, col: a.col }, "edit", "table.announce.rowAdded");
    return true;
  }

  /** Goes to another cell of the active table, edited or focused, the focus following. */
  moveTo(at: CellAt, edit: boolean, caret: "start" | "end"): void {
    const a = this.active;
    if (a === null) return;
    this.open(a.tableFrom, at, { edit, focus: true, caret });
  }

  /** Escape while editing: the cell stays focused, navigating (§3.2). */
  private stopEditing(): boolean {
    const a = this.active;
    if (a === null) return true;
    const at = { row: a.row, col: a.col };
    this.closeEditor(a);
    this.active = { ...a, editor: null };
    this.refreshGrid();
    this.cellElement(a.tableFrom, at)?.focus();
    return true;
  }

  /** Leaves the table for the text above or below it (Escape while navigating, an arrow past its edge). */
  leave(direction: "up" | "down"): void {
    const a = this.active;
    const table = a === null ? null : tableAt(this.view.state, a.tableFrom);
    this.close(false);
    if (table === null) return;
    const doc = this.view.state.doc;
    this.leaving = true;
    try {
      if (direction === "down") {
        const last = doc.lineAt(table.to);
        if (last.number < doc.lines) this.view.dispatch({ selection: { anchor: doc.line(last.number + 1).from }, scrollIntoView: true });
        // The table ends the note: a line after it to go to (a cursor at its end would type into its last row).
        else this.view.dispatch({ changes: { from: doc.length, insert: "\n" }, selection: { anchor: doc.length + 1 }, scrollIntoView: true, userEvent: "input" });
      } else {
        const first = doc.lineAt(table.from);
        if (first.number > 1) this.view.dispatch({ selection: { anchor: doc.line(first.number - 1).to }, scrollIntoView: true });
        else this.view.dispatch({ changes: { from: 0, insert: "\n" }, selection: { anchor: 0 }, scrollIntoView: true, userEvent: "input" });
      }
      this.view.focus();
    } finally {
      this.leaving = false;
    }
  }

  /** Stops editing and focusing any cell; `focusMain` puts the focus back in the text. */
  close(focusMain: boolean): void {
    const a = this.active;
    this.pending = null;
    if (a === null) return;
    this.closeEditor(a);
    this.active = null;
    this.selectFrom = null;
    this.refreshGrid();
    this.publish();
    if (focusMain) this.view.focus();
  }

  /** Destroys the cell's editor; its cell shows its text again (drawn from the latest spec). */
  private closeEditor(a: Active): void {
    const editor = a.editor;
    if (editor === null) return;
    a.editor = null;
    const td = editor.dom.closest<HTMLElement>("td, th");
    editor.destroy();
    if (td !== null) {
      td.classList.remove("cm-table__cell--editing");
      dropCell(td);
      td.querySelector(":scope > .cm-table__content")?.replaceChildren();
    }
    const container = td?.closest<HTMLElement>(".cm-table");
    const widget = container === null || container === undefined ? undefined : drawnWidgets.get(container);
    if (container !== null && container !== undefined && widget !== undefined) widget.redraw(container, this.view);
    const content = td?.querySelector<HTMLElement>(":scope > .cm-table__content");
    const shown = td === null ? undefined : widget?.spec.rows[Number(td.dataset["row"])]?.[Number(td.dataset["cell"])];
    const text = this.view.state.sliceDoc(a.from, a.to);
    // Typed since the core's last parse: the cell shows its text as typed until the next one draws it.
    if (content !== null && content !== undefined && (shown === undefined || widget === undefined || this.view.state.sliceDoc(widget.spec.from + shown.from, widget.spec.from + shown.to) !== text)) {
      content.textContent = text.replace(/\\\|/gu, "|");
    }
  }

  // ---- The grid's keys and events while navigating ----

  onGridFocus(tableFrom: number, event: FocusEvent): void {
    if (!(event.target instanceof HTMLElement) || event.target.closest(".cm-table__cell-editor") !== null) return;
    const td = event.target.closest<HTMLElement>("td, th");
    if (td === null || !td.matches("td, th") || event.target !== td) return;
    const at = { row: Number(td.dataset["row"]), col: Number(td.dataset["cell"]) };
    const a = this.active;
    if (a !== null && a.tableFrom === tableFrom && a.row === at.row && a.col === at.col && a.editor === null) return;
    this.open(tableFrom, at, { edit: false, focus: false });
  }

  onGridKey(tableFrom: number, event: KeyboardEvent): void {
    if (!(event.target instanceof HTMLElement) || event.target.closest(".cm-table__cell-editor, .cm-table__handle") !== null) return;
    const a = this.active;
    if (a?.tableFrom !== tableFrom || a.editor !== null) return;
    const table = tableAt(this.view.state, tableFrom);
    if (table === null) return;
    const mod = event.ctrlKey || event.metaKey;
    const rows = table.rows.length;
    const columns = table.alignments.length;
    const goTo = (row: number, col: number) => {
      const at = { row: Math.max(0, Math.min(rows - 1, row)), col: Math.max(0, Math.min(columns - 1, col)) };
      if (event.shiftKey) this.selectFrom ??= { row: a.row, col: a.col };
      else this.selectFrom = null;
      const keep = this.selectFrom;
      this.open(tableFrom, at, { edit: false, focus: true });
      this.selectFrom = keep;
      this.refreshGrid();
    };
    let handled = true;
    switch (event.key) {
      case "ArrowUp":
        goTo(a.row - 1, a.col);
        break;
      case "ArrowDown":
        goTo(a.row + 1, a.col);
        break;
      case "ArrowLeft":
        goTo(a.row, a.col - 1);
        break;
      case "ArrowRight":
        goTo(a.row, a.col + 1);
        break;
      case "Home":
        goTo(mod ? 0 : a.row, 0);
        break;
      case "End":
        goTo(mod ? rows - 1 : a.row, columns - 1);
        break;
      case "Enter":
      case "F2":
        this.open(tableFrom, { row: a.row, col: a.col }, { edit: true, focus: true, caret: "end" });
        break;
      case "Escape":
        this.leave("down");
        break;
      case "Delete":
      case "Backspace":
        void this.clearSelected();
        break;
      default:
        // Undo and redo are the note's, as in an edited cell (§3.8).
        if (mod && event.key.toLowerCase() === "z") {
          if (event.shiftKey) redo(this.view);
          else undo(this.view);
          break;
        }
        if (mod && event.key.toLowerCase() === "y") {
          redo(this.view);
          break;
        }
        if (event.altKey && (event.code === "KeyM" || event.key.toLowerCase() === "m")) this.menuFromKeys(event.shiftKey ? "column" : "row");
        else if (event.key.length === 1 && !mod && !event.altKey) {
          // A typed character starts editing the cell, added at its end (nothing is replaced).
          this.open(tableFrom, { row: a.row, col: a.col }, { edit: true, focus: true, caret: "end" });
          const editor = this.active?.editor;
          if (editor !== null && editor !== undefined) {
            const end = editor.state.doc.length;
            const insert = cellInput(event.key, editor.state.sliceDoc(end - 1, end));
            editor.dispatch({ changes: { from: end, insert }, selection: { anchor: end + insert.length }, userEvent: "input.type" });
          }
        } else handled = false;
    }
    if (handled) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  /** Copying focused or selected cells gives their text as tab-separated text (a spreadsheet pastes it). */
  onGridCopy(tableFrom: number, event: ClipboardEvent): void {
    const a = this.active;
    if (a?.tableFrom !== tableFrom || a.editor !== null || event.clipboardData === null) return;
    const table = tableAt(this.view.state, tableFrom);
    if (table === null) return;
    const rect = this.selectedRect() ?? { top: a.row, bottom: a.row, left: a.col, right: a.col };
    const cells: string[][] = [];
    for (let row = rect.top; row <= rect.bottom; row += 1) {
      const line: string[] = [];
      for (let col = rect.left; col <= rect.right; col += 1) {
        const cell = table.rows[row]?.[col];
        line.push(cell === undefined ? "" : cellText(cell));
      }
      cells.push(line);
    }
    event.clipboardData.setData("text/plain", toTsv(cells));
    event.preventDefault();
  }

  /** Shift+click: the cells from the focused one to this one are selected. */
  extendTo(tableFrom: number, at: CellAt): void {
    const a = this.active;
    if (a?.tableFrom !== tableFrom) {
      this.open(tableFrom, at, { edit: false, focus: true });
      return;
    }
    const anchor = this.selectFrom ?? { row: a.row, col: a.col };
    this.open(tableFrom, at, { edit: false, focus: true });
    this.selectFrom = anchor;
    this.refreshGrid();
  }

  /** Delete on focused or selected cells: they are emptied, in one op. */
  private async clearSelected(): Promise<void> {
    const a = this.active;
    if (a === null) return;
    const rect = this.selectedRect() ?? { top: a.row, bottom: a.row, left: a.col, right: a.col };
    const cells = Array.from({ length: rect.bottom - rect.top + 1 }, () => Array<string>(rect.right - rect.left + 1).fill(""));
    await this.run(a.tableFrom, { kind: "fill", row: rect.top, col: rect.left, cells }, { row: a.row, col: a.col }, "focus", "table.announce.cleared");
  }

  // ---- Paste ----

  /** A paste in an edited cell: cells fill from it (one op); other text goes in as the cell's text. */
  private onCellPaste(event: ClipboardEvent, view: EditorView): boolean {
    const data = event.clipboardData;
    const a = this.active;
    if (data === null || a === null) return false;
    event.preventDefault();
    const cells = clipboardCells(data);
    if (cells !== null && (cells.length > 1 || (cells[0]?.length ?? 0) > 1)) {
      void this.fill(a, cells);
      return true;
    }
    const text = cells?.[0]?.[0] ?? oneLine(data.getData("text/plain"));
    const { from, to } = view.state.selection.main;
    const insert = cellInput(text, view.state.sliceDoc(from - 1, from));
    view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: "input.paste" });
    return true;
  }

  private async fill(a: Active, cells: Cells): Promise<void> {
    const rows = cells.length;
    const columns = cells[0]?.length ?? 0;
    const hooks = this.hooks;
    const done = await this.run(a.tableFrom, { kind: "fill", row: a.row, col: a.col, cells: cells.map((row) => [...row]) }, { row: a.row + rows - 1, col: a.col + columns - 1 }, "keep");
    if (done) hooks?.announce(hooks.say("table.announce.pasted", { rows, columns }));
  }

  // ---- Ops ----

  /**
   * Runs a core table op on the table at `tableFrom` (R-3.1.69): one edit, one undo step of its
   * own (§Q6 (a)), saved as typing is; then `focus` (else the core's caret) is focused or edited
   * once the core has parsed the result, and `say` is announced. The text changed while the core
   * answered: the op is asked again, once, of the table where it is now. A refusal (the core's
   * `invalid`: the op doesn't fit the table as the core reads it), or no table there any more,
   * writes nothing and says so; any other failure is reported too (E9).
   */
  async run(tableFrom: number, op: TableOp, focus: CellAt | null, mode: "edit" | "focus" | "keep", say?: MessageKey): Promise<boolean> {
    const hooks = this.hooks;
    const view = this.view;
    if (hooks === null) return false;
    const wasEditing = this.active?.editor !== null && this.active !== null;
    const waits = { pos: tableFrom };
    this.waiting.add(waits);
    try {
      for (let attempt = 0; attempt < 2; attempt += 1) {
        const table = tableAt(view.state, waits.pos);
        if (table === null) break;
        waits.pos = table.from;
        const doc = view.state.doc;
        const text = doc.toString();
        let edit: TableEdit;
        try {
          edit = await hooks.edit(text, doc.lineAt(table.from).number, op);
        } catch (raw) {
          if (!(raw instanceof CoreError && raw.code === "invalid")) hooks.report(raw);
          break;
        }
        if (!view.dom.isConnected) return false;
        if (view.state.doc !== doc) continue;
        const { from, to } = new OffsetMap(text).range(edit.span);
        const editMode = mode === "keep" ? (wasEditing ? "edit" : "focus") : mode;
        const at = focus ?? edit.caret;
        if (this.active !== null) this.closeEditor(this.active);
        this.active = null;
        this.pending = { pos: table.from, at, edit: editMode === "edit", caret: "end" };
        view.dispatch({ changes: { from, to, insert: edit.insert }, annotations: [isolateHistory.of("full"), Transaction.userEvent.of("input.table")] });
        if (say !== undefined) hooks.announce(hooks.say(say));
        return true;
      }
    } finally {
      this.waiting.delete(waits);
    }
    // Nothing was written: the grid shows the text as it is.
    if (view.dom.isConnected) hooks.announce(hooks.say("table.announce.failed"));
    return false;
  }

  /** A "+" on the grid's right or bottom edge: a column or row at the end, its first new cell edited. */
  async addAtEdge(tableFrom: number, what: "row" | "column"): Promise<void> {
    const table = tableAt(this.view.state, tableFrom);
    if (table === null) return;
    if (what === "row") await this.run(tableFrom, { kind: "insert_row", at: table.rows.length }, { row: table.rows.length, col: 0 }, "edit", "table.announce.rowAdded");
    else await this.run(tableFrom, { kind: "insert_column", at: table.alignments.length }, { row: 0, col: table.alignments.length }, "edit", "table.announce.columnAdded");
  }

  // ---- Menus ----

  private refocus(): void {
    const a = this.active;
    if (a === null) return;
    if (a.editor !== null) a.editor.focus();
    else this.cellElement(a.tableFrom, a)?.focus();
  }

  private menuFromKeys(kind: "row" | "column"): boolean {
    const a = this.active;
    if (a === null) return true;
    const td = this.cellElement(a.tableFrom, a);
    const anchor = td === null ? { left: 0, top: 0, bottom: 0 } : anchorOf(td);
    if (kind === "row") this.rowMenu(a.tableFrom, a.row, anchor);
    else this.columnMenu(a.tableFrom, a.col, anchor);
    return true;
  }

  /** The cell the menus act from: the active one in this table, else the row's or column's first. */
  private from(tableFrom: number, at: CellAt): CellAt {
    const a = this.active;
    return a !== null && a.tableFrom === tableFrom ? { row: a.row, col: a.col } : at;
  }

  /** A menu item that runs an op on the table, the focus going to `focus`, `say` announced. */
  private opItem(hooks: TableHooks, tableFrom: number) {
    return (key: string, label: MessageKey, op: TableOp, focus: CellAt, say: MessageKey, extra: Partial<MenuItem> = {}): MenuItem => ({
      key,
      label: hooks.say(label),
      onSelect: () => void this.run(tableFrom, op, focus, "keep", say),
      ...extra,
    });
  }

  /** A row's actions (§3.3); the header row has "Insert row below" only (§Q3 (a), assumed 2026-12-02, not confirmed). */
  rowItems(tableFrom: number, row: number): MenuItem[] {
    const hooks = this.hooks;
    const table = tableAt(this.view.state, tableFrom);
    if (hooks === null || table === null) return [];
    const col = this.from(tableFrom, { row, col: 0 }).col;
    const item = this.opItem(hooks, tableFrom);
    const rows = table.rows.length;
    if (row === 0) return [item("below", "table.insertRowBelow", { kind: "insert_row", at: 1 }, { row: 1, col }, "table.announce.rowAdded")];
    return [
      item("above", "table.insertRowAbove", { kind: "insert_row", at: row }, { row, col }, "table.announce.rowAdded"),
      item("below", "table.insertRowBelow", { kind: "insert_row", at: row + 1 }, { row: row + 1, col }, "table.announce.rowAdded"),
      ...(row > 1 ? [item("up", "table.moveUp", { kind: "move_row", from: row, to: row - 1 }, { row: row - 1, col }, "table.announce.movedUp", { separator: true })] : []),
      ...(row < rows - 1 ? [item("down", "table.moveDown", { kind: "move_row", from: row, to: row + 1 }, { row: row + 1, col }, "table.announce.movedDown", row > 1 ? {} : { separator: true })] : []),
      item("delete", "table.deleteRow", { kind: "delete_row", row }, { row: Math.min(row, rows - 2), col }, "table.announce.rowDeleted", { separator: true, danger: true }),
    ];
  }

  /** A column's actions (§3.3): insert, move, alignment (a radio group) and delete. */
  columnItems(tableFrom: number, col: number): MenuItem[] {
    const hooks = this.hooks;
    const table = tableAt(this.view.state, tableFrom);
    if (hooks === null || table === null) return [];
    const row = this.from(tableFrom, { row: 0, col }).row;
    const columns = table.alignments.length;
    const item = this.opItem(hooks, tableFrom);
    const current = table.alignments[col] ?? "none";
    const aligns: readonly [Alignment, MessageKey, MessageKey][] = [
      ["left", "table.alignLeft", "table.announce.alignedLeft"],
      ["center", "table.alignCenter", "table.announce.alignedCenter"],
      ["right", "table.alignRight", "table.announce.alignedRight"],
      ["none", "table.alignNone", "table.announce.alignedNone"],
    ];
    return [
      item("left", "table.insertColumnLeft", { kind: "insert_column", at: col }, { row, col }, "table.announce.columnAdded"),
      item("right", "table.insertColumnRight", { kind: "insert_column", at: col + 1 }, { row, col: col + 1 }, "table.announce.columnAdded"),
      ...(col > 0 ? [item("moveLeft", "table.moveLeft", { kind: "move_column", from: col, to: col - 1 }, { row, col: col - 1 }, "table.announce.movedLeft", { separator: true })] : []),
      ...(col < columns - 1 ? [item("moveRight", "table.moveRight", { kind: "move_column", from: col, to: col + 1 }, { row, col: col + 1 }, "table.announce.movedRight", col > 0 ? {} : { separator: true })] : []),
      ...aligns.map(([alignment, label, say], i) =>
        item(`align-${alignment}`, label, { kind: "align", col, alignment }, { row, col }, say, { group: "align", checked: current === alignment, ...(i === 0 ? { separator: true } : {}) }),
      ),
      ...(columns > 1 ? [item("delete", "table.deleteColumn", { kind: "delete_column", col }, { row, col: Math.min(col, columns - 2) }, "table.announce.columnDeleted", { separator: true, danger: true })] : []),
    ];
  }

  /** The table's own actions (§3.3): tidy, edit as text, copy as markdown, delete. */
  tableItems(tableFrom: number): MenuItem[] {
    const hooks = this.hooks;
    const table = tableAt(this.view.state, tableFrom);
    if (hooks === null || table === null) return [];
    return [
      { key: "tidy", label: hooks.say("table.tidy"), onSelect: () => void this.run(tableFrom, { kind: "tidy" }, null, "keep", "table.announce.tidied") },
      { key: "asText", label: hooks.say("table.editAsText"), onSelect: () => { this.editAsText(tableFrom); } },
      {
        key: "copy",
        label: hooks.say("table.copyMarkdown"),
        onSelect: () => {
          // The table as it is when chosen.
          const now = tableAt(this.view.state, tableFrom);
          if (now !== null) hooks.copy(this.view.state.sliceDoc(now.from, now.to));
        },
      },
      { key: "delete", label: hooks.say("table.deleteTable"), danger: true, separator: true, onSelect: () => { this.deleteTable(tableFrom); } },
    ];
  }

  rowMenu(tableFrom: number, row: number, anchor: Anchor): void {
    const hooks = this.hooks;
    if (hooks === null) return;
    hooks.openMenu(anchor, hooks.say("table.rowMenu"), this.rowItems(tableFrom, row), (refocus) => {
      if (refocus) this.refocus();
    });
  }

  columnMenu(tableFrom: number, col: number, anchor: Anchor): void {
    const hooks = this.hooks;
    if (hooks === null) return;
    hooks.openMenu(anchor, hooks.say("table.columnMenu"), this.columnItems(tableFrom, col), (refocus) => {
      if (refocus) this.refocus();
    });
  }

  tableMenu(tableFrom: number, anchor: Anchor): void {
    const hooks = this.hooks;
    if (hooks === null) return;
    hooks.openMenu(anchor, hooks.say("table.tableMenu"), this.tableItems(tableFrom), (refocus) => {
      if (refocus) this.refocus();
    });
  }

  /** "Edit as text" (§3.6): this table shows its source until the cursor leaves its lines. */
  editAsText(tableFrom: number): void {
    const table = tableAt(this.view.state, tableFrom);
    if (table === null) return;
    const range = cellRange(table, this.from(tableFrom, { row: 0, col: 0 }));
    this.close(false);
    this.leaving = true;
    try {
      this.view.dispatch({ effects: setAsText.of(table.from), selection: { anchor: range?.to ?? table.from } });
      this.view.focus();
    } finally {
      this.leaving = false;
    }
  }

  /** "Delete table": its lines go, in one undo step; the cursor where it was. */
  deleteTable(tableFrom: number): void {
    const table = tableAt(this.view.state, tableFrom);
    if (table === null) return;
    const doc = this.view.state.doc;
    const last = doc.lineAt(table.to);
    // Its lines go, and the blank line after it, so the text around it closes up as it was.
    let next = last.number + 1;
    if (next < doc.lines && doc.line(next).text.trim() === "") next += 1;
    const to = next <= doc.lines ? doc.line(next).from : table.to;
    this.close(false);
    this.leaving = true;
    try {
      this.view.dispatch({ changes: { from: table.from, to }, selection: { anchor: table.from }, annotations: [isolateHistory.of("full"), Transaction.userEvent.of("delete.table")] });
      this.view.focus();
    } finally {
      this.leaving = false;
    }
    const hooks = this.hooks;
    hooks?.announce(hooks.say("table.announce.tableDeleted"));
  }

  // ---- The palette ----

  /** The palette's table commands (§3.9): every op, on the active cell's row and column. */
  commands(): readonly Command[] | null {
    const a = this.active;
    const hooks = this.hooks;
    if (a === null || hooks === null) return null;
    const tableFrom = a.tableFrom;
    const command = (id: string, label: MessageKey, run: () => void): Command => ({ id: `table-${id}`, group: "actions", label: hooks.say(label), run });
    const pick = (items: readonly MenuItem[], key: string) => items.find((i) => i.key === key);
    const out: Command[] = [];
    const rowItems = this.rowItems(tableFrom, a.row);
    const columnItems = this.columnItems(tableFrom, a.col);
    const add = (id: string, label: MessageKey, item: MenuItem | undefined) => {
      if (item !== undefined) out.push(command(id, label, item.onSelect));
    };
    add("row-above", "table.command.rowAbove", pick(rowItems, "above"));
    add("row-below", "table.command.rowBelow", pick(rowItems, "below"));
    add("row-up", "table.command.rowUp", pick(rowItems, "up"));
    add("row-down", "table.command.rowDown", pick(rowItems, "down"));
    add("row-delete", "table.command.rowDelete", pick(rowItems, "delete"));
    add("column-left", "table.command.columnLeft", pick(columnItems, "left"));
    add("column-right", "table.command.columnRight", pick(columnItems, "right"));
    add("column-move-left", "table.command.columnMoveLeft", pick(columnItems, "moveLeft"));
    add("column-move-right", "table.command.columnMoveRight", pick(columnItems, "moveRight"));
    add("align-left", "table.command.alignLeft", pick(columnItems, "align-left"));
    add("align-center", "table.command.alignCenter", pick(columnItems, "align-center"));
    add("align-right", "table.command.alignRight", pick(columnItems, "align-right"));
    add("align-none", "table.command.alignNone", pick(columnItems, "align-none"));
    add("column-delete", "table.command.columnDelete", pick(columnItems, "delete"));
    const tableItems = this.tableItems(tableFrom);
    add("tidy", "table.command.tidy", pick(tableItems, "tidy"));
    add("as-text", "table.command.editAsText", pick(tableItems, "asText"));
    return out;
  }

  private publish(): void {
    const hooks = this.hooks;
    if (hooks === null) return;
    const commands = this.commands();
    if (commands === null && !this.published) return;
    this.published = commands !== null;
    hooks.onCommands(this.view, commands);
  }

  destroy(): void {
    const a = this.active;
    this.active = null;
    a?.editor?.destroy();
    if (this.published) this.hooks?.onCommands(this.view, null);
  }
}

const controllerPlugin = ViewPlugin.fromClass(TableController);

/** The table controller of a view, if it edits tables. */
function controllerOf(view: EditorView): TableController | null {
  return view.plugin(controllerPlugin);
}

/** Focuses where the user was typing: the edited cell, if any, else the main text. */
export function focusEditor(view: EditorView): void {
  const a = controllerOf(view)?.active;
  if (a?.editor !== null && a?.editor !== undefined) a.editor.focus();
  else view.focus();
}

/** Whether a cell is being edited or focused in the view. */
export function tableActive(view: EditorView): boolean {
  return (controllerOf(view)?.active ?? null) !== null;
}

/** The drawn tables, atomic for the main cursor: it moves over a grid, never into its hidden source. */
function atomicTables(view: EditorView) {
  const builder = new RangeSetBuilder<Decoration>();
  const raw = controllerOf(view)?.raw ?? false;
  for (const table of tablesOf(view.state)) if (drawn(view.state, table, raw)) builder.add(table.from, table.to, Decoration.mark({}));
  return builder.finish();
}

/** Arrow down on the line above a table, or up on the line below it: the nearest cell of its first or last row, edited (§3.5). */
function enterTable(view: EditorView, dir: -1 | 1): boolean {
  const controller = controllerOf(view);
  if (controller === null || controller.raw) return false;
  const { state } = view;
  const sel = state.selection.main;
  if (!sel.empty) return false;
  const line = state.doc.lineAt(sel.head);
  const nextLine = line.number + dir;
  if (nextLine < 1 || nextLine > state.doc.lines) return false;
  const target = state.doc.line(nextLine);
  const table = tablesOf(state).find((t) => (dir === 1 ? t.from === target.from : t.to === target.to));
  if (table === undefined || !drawn(state, table, controller.raw)) return false;
  const row = dir === 1 ? 0 : table.rows.length - 1;
  // The column under the cursor, as the text cursor would have gone.
  const x = view.coordsAtPos(sel.head)?.left ?? 0;
  let col = 0;
  let left = Number.NEGATIVE_INFINITY;
  const grid = [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-table")].find((el) => posOf(view, el) === table.from);
  grid?.querySelectorAll<HTMLElement>(`[data-row="${String(row)}"]`).forEach((cell) => {
    const at = cell.getBoundingClientRect().left;
    if (at <= x && at > left) {
      left = at;
      col = Number(cell.dataset["cell"]);
    }
  });
  controller.open(table.from, { row, col }, { edit: true, focus: true, caret: "end" });
  return true;
}

/** Whether the selection touches a code, diagram or math block, where text is code as typed and no table can be. */
function inCode(state: EditorState): boolean {
  const { from, to } = state.selection.main;
  return (state.field(specsField, false) ?? []).some((s) => (s.type === "codeblock" || s.type === "diagram" || (s.type === "math" && s.block)) && s.from <= to && from <= s.to);
}

/** The table the selection is in, if any (an edited cell's, an "Edit as text" table's). */
function selectedTable(state: EditorState): TableSpec | null {
  const { from, to } = state.selection.main;
  return tableAt(state, to) ?? tableAt(state, from);
}

/**
 * Pastes cells outside a table (§3.6): at least two rows and two columns make a new table, its
 * first row the header, on lines of its own where the selection was. False when the clipboard
 * holds no such cells, or the cursor is in a code, diagram or math block or in a table shown as
 * text ("Edit as text", review question app-ui-editor@1186e738/tableGrid.ts:906, assumed 2026-12-02, not
 * confirmed): the paste goes in as text, as in Source mode. A failure leaves the text as it was; the core's refusal is announced, any other failure
 * reported (E9).
 */
export function pasteAsTable(view: EditorView, data: Pick<DataTransfer, "getData">): boolean {
  const controller = controllerOf(view);
  const hooks = view.state.facet(hooksFacet);
  if (controller === null || hooks === null || controller.raw || inCode(view.state)) return false;
  const inTable = selectedTable(view.state);
  if (inTable !== null && !drawn(view.state, inTable, false)) return false;
  const cells = clipboardCells(data);
  if (cells === null || !isTableSized(cells)) return false;
  insertCells(view, hooks, cells).then(
    (done) => {
      if (done) hooks.announce(hooks.say("table.announce.pasted", { rows: cells.length, columns: cells[0]?.length ?? 0 }));
    },
    (raw: unknown) => {
      // The core refusing the cells (more than it takes, R-3.6.65) is expected: said, not reported (E9).
      if (raw instanceof CoreError && raw.code === "invalid") {
        if (view.dom.isConnected) hooks.announce(hooks.say("table.announce.failed"));
      } else hooks.report(raw);
    },
  );
  return true;
}

/** The core's table of `cells` (a new table filled by one op), placed on lines of its own; the first cell edited. */
async function insertCells(view: EditorView, hooks: TableHooks, cells: Cells): Promise<boolean> {
  const columns = cells[0]?.length ?? 0;
  const empty = await hooks.newTable(columns, cells.length);
  const edit = await hooks.edit(empty, 1, { kind: "fill", row: 0, col: 0, cells: cells.map((row) => [...row]) });
  const { from, to } = new OffsetMap(empty).range(edit.span);
  const text = empty.slice(0, from) + edit.insert + empty.slice(to);
  return placeNew(view, text, true);
}

/**
 * Puts a new table's text in on lines of its own, one undo step; its first header cell is then
 * edited. In a table (an edited cell's, an "Edit as text" one's) it goes after that table's last
 * line, which stays whole.
 */
function placeNew(view: EditorView, text: string, replaceSelection: boolean): boolean {
  const controller = controllerOf(view);
  if (controller === null || !view.dom.isConnected) return false;
  const { tableFrom, ...transaction } = placeTable(view.state, text, replaceSelection, selectedTable(view.state));
  controller.close(false);
  view.dispatch({ ...transaction, annotations: [isolateHistory.of("full"), Transaction.userEvent.of("input.table")], scrollIntoView: true });
  // Its first header cell is edited once the core has parsed it (`tableFrom` counts in the new text).
  controller.pending = { pos: tableFrom, at: { row: 0, col: 0 }, edit: true, caret: "end" };
  return true;
}

/**
 * "Insert table" from the size picker (R-3.6.66): the core's empty table of `columns` × `rows`
 * (rows counting the header), its first header cell edited; with tab-separated text selected
 * (outside a table), that text as a table instead.
 */
export async function insertTable(view: EditorView, columns: number, rows: number): Promise<boolean> {
  const hooks = view.state.facet(hooksFacet);
  if (hooks === null) return false;
  const sel = view.state.selection.main;
  const selected = view.state.sliceDoc(sel.from, sel.to);
  if (!sel.empty && selected.includes("\t") && selectedTable(view.state) === null) {
    const cells = clipboardCells({ getData: (type) => (type === "text/plain" ? selected : "") });
    if (cells !== null) return insertCells(view, hooks, cells);
  }
  return placeNew(view, await hooks.newTable(columns, rows), false);
}

/**
 * Editing tables in place (R-3.6.65): the grid's controller, "Edit as text", the cursor kept out
 * of a grid's hidden source, and Arrow up and down into a grid. `cellPreview` makes a cell's own
 * editor's decorations (the live view without tables).
 */
export function tableGrid(hooks: TableHooks, cellPreview: (specs: readonly DecoSpec[]) => Extension): Extension {
  return [
    hooksFacet.of(hooks),
    cellPreviewFacet.of(cellPreview),
    asTextField,
    controllerPlugin,
    EditorView.atomicRanges.of(atomicTables),
    Prec.high(
      keymap.of([
        { key: "ArrowDown", run: (view) => enterTable(view, 1) },
        { key: "ArrowUp", run: (view) => enterTable(view, -1) },
      ]),
    ),
  ];
}
