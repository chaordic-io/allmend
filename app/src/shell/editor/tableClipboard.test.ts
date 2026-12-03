// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.65 (paste): cells on the clipboard, from a spreadsheet's tab-separated text or a web
// page's HTML table, read as text only (§Q5 (a), assumed 2026-12-02, not confirmed).
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { clipboardCells, htmlTableCells, isTableSized, oneLine, parseTsv, toTsv } from "./tableClipboard";

const data = (types: Record<string, string>) => ({ getData: (type: string) => types[type] ?? "" });

describe("R-3.6.65: tab-separated text", () => {
  it("reads cells by tabs and rows by line breaks, a last line break ending the last row", () => {
    expect(parseTsv("a\tb\nc\td\n")).toEqual([
      ["a", "b"],
      ["c", "d"],
    ]);
    expect(parseTsv("a\tb\r\nc\td")).toEqual([
      ["a", "b"],
      ["c", "d"],
    ]);
    // Rows of different lengths are padded with empty cells.
    expect(parseTsv("a\tb\tc\nd")).toEqual([
      ["a", "b", "c"],
      ["d", "", ""],
    ]);
    expect(parseTsv("")).toEqual([[""]]);
  });

  it("reads a quoted cell as a spreadsheet writes it: a line break, a tab and a doubled quote in it", () => {
    expect(parseTsv('"a\nb"\t"say ""hi"""\n"x\ty"\tz')).toEqual([
      ["a\nb", 'say "hi"'],
      ["x\ty", "z"],
    ]);
  });

  it("writes cells back as a spreadsheet reads them (property: they read back the same)", () => {
    const cell = fc.string({ unit: fc.constantFrom("a", "b", " ", "\t", "\n", '"', "|", "é", "😀") });
    const table = fc.integer({ min: 1, max: 4 }).chain((width) => fc.array(fc.array(cell, { minLength: width, maxLength: width }), { minLength: 1, maxLength: 4 }));
    fc.assert(
      fc.property(table, (cells) => {
        // One empty cell alone on the last row is an empty line: a spreadsheet writes it so too.
        fc.pre(!(cells.length > 1 && cells.at(-1)?.length === 1 && cells.at(-1)?.[0] === ""));
        expect(parseTsv(toTsv(cells))).toEqual(cells);
      }),
    );
  });
});

describe("R-3.6.65: an HTML table", () => {
  it("reads each row's header and data cells as text, white space as one space", () => {
    const html = "<meta charset='utf-8'><table><thead><tr><th>Name</th><th><b>Cost</b></th></tr></thead><tbody><tr><td>Tea\n<br>pot</td><td><a href='x'>3</a></td></tr></tbody></table>";
    expect(htmlTableCells(html)).toEqual([
      ["Name", "Cost"],
      ["Tea pot", "3"],
    ]);
  });

  it("keeps a nested table's text in its cell, and finds nothing without a table", () => {
    expect(htmlTableCells("<table><tr><td>a<table><tr><td>in</td></tr></table></td><td>b</td></tr></table>")).toEqual([["ain", "b"]]);
    expect(htmlTableCells("<p>no table</p>")).toBeNull();
    expect(htmlTableCells("<table></table>")).toBeNull();
  });

  // Review question app-ui-editor@1186e738/tableClipboard.ts:134 (assumed 2026-12-02, not confirmed):
  // only a table that is all that was copied is cells.
  it("reads the table a spreadsheet copies, its meta, style, comments and white space around it", () => {
    const excel =
      "<html xmlns:o='urn:schemas-microsoft-com:office:office'><head><meta charset='utf-8'><style>td { mso-number-format: General; }</style></head>" +
      "<body link='#0563C1'>\n<!--StartFragment-->\n<table border=0><col width=64><tr><td>a</td><td>b</td></tr>\n<tr><td>c</td><td>d</td></tr></table>\n<!--EndFragment-->\n</body></html>";
    const sheets = "<meta charset='utf-8'><google-sheets-html-origin><style type='text/css'><!--td {border: 1px solid #cccccc;}--></style><table><tbody><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></tbody></table></google-sheets-html-origin>";
    const numbers = "<!DOCTYPE html><html><head><meta http-equiv='Content-Type' content='text/html; charset=UTF-8'><title></title><style>p { margin: 0 }</style></head><body>\n<div>\n  <table><tr><td><p>a</p></td><td><p>b</p></td></tr><tr><td><p>c</p></td><td><p>d</p></td></tr></table>\n</div>\n</body></html>";
    for (const html of [excel, sheets, numbers]) {
      expect(htmlTableCells(html)).toEqual([
        ["a", "b"],
        ["c", "d"],
      ]);
    }
  });

  it("is no cells for text with a table among it: an email's paragraphs laid out in a table, or two tables", () => {
    const email = "<div><p>Hi Anna,</p><table><tr><td>Thanks for the notes.</td><td><img src='logo.png'></td></tr><tr><td>See you Monday.</td><td></td></tr></table><p>Best, Ben</p></div>";
    expect(htmlTableCells(email)).toBeNull();
    expect(htmlTableCells("<table><tr><td>a</td></tr></table><table><tr><td>b</td></tr></table>")).toBeNull();
  });

  it("property: a table is cells alone, and not with any text of its own beside it", () => {
    const word = fc.stringMatching(/^[a-z]{1,6}$/u);
    const grid = fc.array(fc.array(word, { minLength: 2, maxLength: 2 }), { minLength: 1, maxLength: 3 });
    fc.assert(
      fc.property(grid, word, fc.constantFrom(" \n", "", "<br>"), (cells, beside, space) => {
        const table = `<table>${cells.map((row) => `<tr>${row.map((c) => `<td>${c}</td>`).join("")}</tr>`).join("")}</table>`;
        expect(htmlTableCells(`${space}${table}${space}`)).toEqual(cells);
        expect(htmlTableCells(`<p>${beside}</p>${table}`)).toBeNull();
        expect(htmlTableCells(`${table}<div>${beside}</div>`)).toBeNull();
      }),
    );
  });
});

describe("R-3.6.65: what a paste holds", () => {
  it("prefers the HTML table, else tab-separated text, line breaks in a cell made spaces", () => {
    expect(clipboardCells(data({ "text/html": "<table><tr><td>h</td><td>i</td></tr></table>", "text/plain": "x\ty" }))).toEqual([["h", "i"]]);
    expect(clipboardCells(data({ "text/plain": '"a\nb"\tc\n' }))).toEqual([["a b", "c"]]);
    expect(clipboardCells(data({ "text/html": "<p>x</p>", "text/plain": "a\tb" }))).toEqual([["a", "b"]]);
  });

  it("is text, not cells, for HTML with a table among other text, though its plain text has tabs", () => {
    const email = "<p>Hi Anna,</p><table><tr><td>Thanks for the notes.</td><td>Ben</td></tr><tr><td>Monday</td><td>10:00</td></tr></table><p>Best</p>";
    expect(clipboardCells(data({ "text/html": email, "text/plain": "Hi Anna,\nThanks for the notes.\tBen\nMonday\t10:00\nBest" }))).toBeNull();
  });

  it("is no cells for plain text", () => {
    expect(clipboardCells(data({ "text/plain": "just text\nmore" }))).toBeNull();
  });

  it("makes a table outside one from two rows and two columns at least", () => {
    expect(isTableSized([["a", "b"], ["c", "d"]])).toBe(true);
    expect(isTableSized([["a", "b"]])).toBe(false);
    expect(isTableSized([["a"], ["b"]])).toBe(false);
  });

  it("makes a cell's text one line", () => {
    expect(oneLine(" a\r\nb\rc\n ")).toBe("a b c");
  });
});
