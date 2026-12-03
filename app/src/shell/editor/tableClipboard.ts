// SPDX-License-Identifier: AGPL-3.0-or-later
// Cells on the clipboard (R-3.6.65; docs/proposals/visual-tables.md §3.6): what Excel, Numbers,
// LibreOffice and Google Sheets copy (tab-separated text, a cell with a line break or a quote
// quoted as a spreadsheet quotes it) and a web page's table (`text/html` that is one `<table>`
// and little else, read by the browser's HTML parser, each cell's text). Text only (§Q5 (a),
// assumed 2026-12-02, not confirmed): no formatting or links carry over, and a line break in a
// cell becomes a space, as a pipe table has no multi-line cell. This reads clipboard formats, never markdown (E12): the cells
// go to the core's table ops, which write them.

/** Rows of cells, every row as long as the longest. */
export type Cells = readonly (readonly string[])[];

/** A cell's text as one line: its line breaks spaces, its white space at both ends gone. */
export function oneLine(text: string): string {
  return text.replace(/\r\n|\r|\n/gu, " ").trim();
}

/** Every row padded with empty cells to the longest row's length. */
function rectangular(rows: readonly (readonly string[])[]): Cells {
  const width = Math.max(0, ...rows.map((row) => row.length));
  return rows.map((row) => [...row, ...Array<string>(width - row.length).fill("")]);
}

/**
 * Tab-separated text as a spreadsheet writes it: a tab between cells, a line break (LF or CRLF)
 * between rows, a cell that starts with `"` quoted up to its closing `"` (`""` a quote in it, line
 * breaks and tabs inside kept), a last line break ending the last row rather than starting an
 * empty one. The cells as written, line breaks included.
 */
export function parseTsv(text: string): Cells {
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  const n = text.length;
  // At the start of a cell.
  for (;;) {
    let cell = "";
    if (text[i] === '"') {
      // A quoted cell: up to the quote not doubled; what follows it up to the separator is kept too.
      i += 1;
      while (i < n) {
        if (text[i] === '"') {
          if (text[i + 1] === '"') {
            cell += '"';
            i += 2;
            continue;
          }
          i += 1;
          break;
        }
        cell += text.charAt(i);
        i += 1;
      }
    }
    while (i < n && text[i] !== "\t" && text[i] !== "\n" && text[i] !== "\r") {
      cell += text.charAt(i);
      i += 1;
    }
    row.push(cell);
    if (i >= n) break;
    if (text[i] === "\t") {
      i += 1;
      continue;
    }
    // A line break: CRLF counts once.
    i += text[i] === "\r" && text[i + 1] === "\n" ? 2 : 1;
    rows.push(row);
    row = [];
    if (i >= n) return rectangular(rows);
  }
  rows.push(row);
  return rectangular(rows);
}

/** A cell as tab-separated text writes it: quoted when it holds a tab, a line break or a quote, or starts with one. */
function tsvCell(text: string): string {
  return /[\t\n\r"]/u.test(text) ? `"${text.replace(/"/gu, '""')}"` : text;
}

/** Cells as tab-separated text, for a spreadsheet to paste: a line break between rows, none after the last. */
export function toTsv(cells: Cells): string {
  return cells.map((row) => row.map(tsvCell).join("\t")).join("\n");
}

/** Text no one sees when the HTML is shown: styles, scripts, templates. */
const UNSEEN = "style, script, template, noscript";

/** The text a node shows, its unseen parts left out, all white space gone: what two contents are compared by. */
function shownText(node: Element): string {
  const copy = node.cloneNode(true) as Element;
  copy.querySelectorAll(UNSEEN).forEach((el) => {
    el.remove();
  });
  return copy.textContent.replace(/\s+/gu, "");
}

/**
 * A copied table as cells, each row's `th` and `td` text, line breaks and runs of white space as
 * one space; only when that one table is essentially all the HTML holds (its text, white space
 * aside, is all the text the HTML shows), as a spreadsheet's or a web page's copied table is
 * (review question app-ui-editor@1186e738/tableClipboard.ts:134, assumed 2026-12-02, not
 * confirmed). Null for HTML without a table, with two or more, or with text outside its table (paragraphs from an email or a page laid
 * out with tables): that is text, not cells.
 */
export function htmlTableCells(html: string): Cells | null {
  if (typeof DOMParser === "undefined") return null;
  const doc = new DOMParser().parseFromString(html, "text/html");
  // Tables nested in a cell belong to that cell's text.
  const outer = [...doc.querySelectorAll("table")].filter((t) => (t.parentElement?.closest("table") ?? null) === null);
  const [table] = outer;
  if (outer.length !== 1 || table === undefined || shownText(doc.body) !== shownText(table)) return null;
  const rows = [...table.querySelectorAll("tr")]
    .filter((tr) => tr.closest("table") === table)
    .map((tr) => [...tr.children].filter((c) => c.tagName === "TD" || c.tagName === "TH").map((c) => c.textContent.replace(/\s+/gu, " ").trim()));
  const kept = rows.filter((row) => row.length > 0);
  return kept.length === 0 ? null : rectangular(kept);
}

/**
 * The cells a paste holds, as one-line text: a spreadsheet's or a web page's HTML table when it is
 * all that was copied (else none: HTML with a table among other text is text, even though its
 * `text/plain` holds tabs), else tab-separated text with at least one tab; null for anything else
 * (plain text, which pastes as text).
 */
export function clipboardCells(data: Pick<DataTransfer, "getData">): Cells | null {
  const html = data.getData("text/html");
  if (html.includes("<table") && typeof DOMParser !== "undefined") return htmlTableCells(html)?.map((row) => row.map(oneLine)) ?? null;
  const text = data.getData("text/plain");
  if (!text.includes("\t")) return null;
  return parseTsv(text).map((row) => row.map(oneLine));
}

/** Whether cells are a table's worth outside a table (§3.6): at least two rows and two columns. */
export function isTableSized(cells: Cells): boolean {
  return cells.length >= 2 && (cells[0]?.length ?? 0) >= 2;
}
