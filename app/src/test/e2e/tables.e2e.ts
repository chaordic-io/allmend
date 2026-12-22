// SPDX-License-Identifier: AGPL-3.0-or-later
// Visual tables through the real core (docs/proposals/visual-tables.md §5 "e2e"; R-3.6.65,
// R-3.6.66, R-3.1.69): a table inserted from the size picker, typed through with Tab, rows and
// columns added, moved, aligned and deleted by handle, menu and palette, cells pasted from a
// spreadsheet, each undone, and "Edit as text"; the file on disk checked after each step (a cell
// or row edit rewrites only its row; a column op pads every row, §Q2 (a)). Screenshots in light
// and dark for the visual check.
import { MOD, openNote, openNoteAtEnd, runCommand, shot } from "./app";
import { expect, test } from "./fixtures";

/** The note's text editor, and a table cell's own editor by its label ("Row 1 of 4, Column 1"). */
const text = (title: string) => ({ role: "textbox", name: `Text of ${title}` }) as const;
const cell = (label: string | RegExp) => ({ role: "textbox", name: label }) as const;

/** The table's lines as written in the file. */
const tableLines = (file: string) => file.split("\n").filter((line) => line.startsWith("|"));

/** Pastes as a spreadsheet does (tab-separated text) into the cell being edited, inside the editor's shadow root. */
const pasteCells = (tsv: string) => `
  const transfer = new DataTransfer();
  transfer.setData("text/plain", ${JSON.stringify(tsv)});
  const content = document.querySelector(".note__editor").shadowRoot.querySelector(".cm-table__cell-editor .cm-content");
  content.dispatchEvent(new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true }));
  return true;
`;

/** The drawn grid's row heights in pixels, and the line height of the text in its body cells. */
const ROW_HEIGHTS = `
  const root = document.querySelector(".note__editor").shadowRoot;
  const rows = [...root.querySelectorAll(".cm-table__grid tr")].map((tr) => tr.getBoundingClientRect().height);
  const line = parseFloat(getComputedStyle(root.querySelector(".cm-table__grid td .cm-table__content")).lineHeight);
  return { rows, line };
`;

/** The text the editor shows, inside its shadow root. */
const SOURCE = `return document.querySelector(".note__editor").shadowRoot.querySelector(".cm-content").textContent;`;

/** The texts of the drawn grid's cells, row by row. */
const GRID = `
  const root = document.querySelector(".note__editor").shadowRoot;
  return [...root.querySelectorAll(".cm-table__grid tr")].map((tr) => [...tr.querySelectorAll("th, td")].map((c) => c.querySelector(".cm-table__content").textContent));
`;

test("R-3.6.66, R-3.6.65: insert a 3 × 4 table from the picker and type through it with Tab", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  await app.press("Enter");
  await app.click({ role: "button", name: "Insert table" });
  const picker = { role: "group", name: "Table size" } as const;
  await app.waitFor(picker, 10_000);
  // The grid starts at 3 × 3 and has the focus: one row more makes 3 × 4 (rows count the header).
  await app.press("ArrowDown");
  await app.waitForText("3 × 4", 5_000);
  await shot(app, testInfo, "size picker");
  await app.press("Enter");
  // The first header cell is edited; Tab goes through the cells row by row.
  await app.waitFor(cell("Row 1 of 4, Column 1"), 10_000);
  // Empty rows are a line of text high, not just their padding (owner, 2026-12-03).
  const empty = await app.evaluate<{ rows: number[]; line: number }>(ROW_HEIGHTS);
  expect(empty.rows).toHaveLength(4);
  for (const height of empty.rows) expect(height).toBeGreaterThanOrEqual(empty.line);
  await shot(app, testInfo, "empty table");
  const words = ["Item", "Cost", "Qty", "Tea", "3", "2", "Cake", "5", "1", "Jam", "4", "6"];
  for (const [i, word] of words.entries()) {
    if (i > 0) await app.press("Tab");
    for (const ch of word) await app.press(ch);
  }
  await expect.poll(async () => tableLines(await vault.read("Landing page.md")), { timeout: 10_000 }).toEqual([
    expect.stringMatching(/^\| Item\s*\| Cost\s*\| Qty\s*\|$/u),
    "| --- | --- | --- |",
    expect.stringMatching(/^\| Tea\s*\| 3\s*\| 2\s*\|$/u),
    expect.stringMatching(/^\| Cake\s*\| 5\s*\| 1\s*\|$/u),
    expect.stringMatching(/^\| Jam\s*\| 4\s*\| 6\s*\|$/u),
  ]);
  // A row of text is as high as an empty one was: the minimum is one line, no more.
  const typed = await app.evaluate<{ rows: number[]; line: number }>(ROW_HEIGHTS);
  expect(Math.abs((typed.rows[2] ?? 0) - (empty.rows[2] ?? 0))).toBeLessThanOrEqual(1);
  // Tab in the last cell adds a row; Mod+Z takes it back as one step.
  await app.press("Tab");
  await app.waitFor(cell("Row 5 of 5, Item"), 10_000);
  await expect.poll(async () => tableLines(await vault.read("Landing page.md")).length, { timeout: 10_000 }).toBe(6);
  await app.press(`${MOD}+z`);
  await expect.poll(async () => tableLines(await vault.read("Landing page.md")).length, { timeout: 10_000 }).toBe(5);
  await shot(app, testInfo, "table light");
  await runCommand(app, "dark", "Use dark theme");
  await shot(app, testInfo, "table dark");
  await runCommand(app, "light", "Use light theme");
});

test("R-3.6.65: rows and columns by handle, menu and palette; paste from a spreadsheet; undo; Edit as text", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  const before = "# Prices\n\n| Item | Cost |\n| ---- | ---- |\n| Tea  | 3    |\n| Cake | 5    |\n\nEnd.\n";
  await vault.write("Prices.md", before);
  await openNote(app, "Prices");
  const grid = { role: "grid", name: "Table 1 in Prices" } as const;
  await app.waitFor(grid, 15_000);
  expect(await app.evaluate<string[][]>(GRID)).toEqual([
    ["Item", "Cost"],
    ["Tea", "3"],
    ["Cake", "5"],
  ]);

  // A click edits the cell; typing changes only its row's line.
  await app.click({ role: "gridcell", name: "Row 2 of 3, Item" });
  await app.waitFor(cell("Row 2 of 3, Item"), 10_000);
  await app.press("End");
  await app.press("s");
  // Typing is plain text editing: the cell's padding after the text stays as it was.
  await expect.poll(() => vault.read("Prices.md"), { timeout: 10_000 }).toBe(before.replace("| Tea  |", "| Teas  |"));

  // The "+" on the right edge adds a column: every row padded (§Q2 (a)).
  await app.hover(grid);
  await app.click({ role: "button", name: "Add column" });
  await app.waitFor(cell("Row 1 of 3, Column 3"), 10_000);
  await expect.poll(async () => tableLines(await vault.read("Prices.md")), { timeout: 10_000 }).toEqual(["| Item | Cost |     |", "| ---- | ---- | --- |", "| Teas | 3    |     |", "| Cake | 5    |     |"]);
  await app.press(`${MOD}+z`);
  await expect.poll(async () => tableLines(await vault.read("Prices.md")).length, { timeout: 10_000 }).toBe(4);
  await expect.poll(async () => tableLines(await vault.read("Prices.md"))[0], { timeout: 10_000 }).toBe("| Item | Cost |");

  // The row menu moves a row down (only those two lines change) and deletes it.
  await app.click({ role: "gridcell", name: "Row 2 of 3, Cost" });
  await app.press("Escape");
  await app.press("Alt+m");
  await app.click({ role: "menuitem", name: "Move down" });
  await expect.poll(async () => tableLines(await vault.read("Prices.md")).slice(2), { timeout: 10_000 }).toEqual(["| Cake | 5    |", "| Teas  | 3    |"]);

  // The column menu aligns the column right: its delimiter cell says so.
  await app.press("Alt+Shift+M");
  await app.click({ role: "menuitemradio", name: "Align right" });
  await expect.poll(async () => tableLines(await vault.read("Prices.md"))[1], { timeout: 10_000 }).toBe("| ---- | ---: |");

  // The palette's table commands act on the cell the cursor was in.
  await runCommand(app, "insert table row below", "Insert table row below");
  await expect.poll(async () => tableLines(await vault.read("Prices.md")).length, { timeout: 10_000 }).toBe(5);

  // Cells pasted from a spreadsheet fill from the edited cell, the table growing.
  await app.waitFor({ role: "gridcell", name: /^Row 4 of 4,/u }, 10_000);
  await app.press("Enter");
  await app.waitFor(cell(/^Row 4 of 4,/u), 10_000);
  await app.evaluate(pasteCells("Milk\t2\tfresh\nBread\t4\tbaked\n"));
  await expect.poll(async () => tableLines(await vault.read("Prices.md")).length, { timeout: 10_000 }).toBe(6);
  await expect.poll(async () => tableLines(await vault.read("Prices.md")).some((line) => /\| Bread\s*\| 4\s*\| baked\s*\|$/u.test(line)), { timeout: 10_000 }).toBe(true);
  await shot(app, testInfo, "after paste");
  await app.press(`${MOD}+z`);
  await expect.poll(async () => tableLines(await vault.read("Prices.md")).length, { timeout: 10_000 }).toBe(5);

  // "Edit as text" shows the table's source until the cursor leaves its lines.
  await app.press("Escape");
  await app.click({ role: "button", name: "Table actions" });
  await app.click({ role: "menuitem", name: "Edit as text" });
  await expect.poll(() => app.exists(grid), { timeout: 10_000 }).toBe(false);
  await expect.poll(() => app.evaluate<string>(SOURCE), { timeout: 10_000 }).toContain("| ---- | ---: |");
  await app.press(`${MOD}+End`);
  await app.waitFor(grid, 10_000);
  await app.waitFor(text("Prices"), 5_000);
});

test("R-3.6.65: a row and a column added by handle and by menu can be clicked into from outside the table", async ({ launch }) => {
  // Reported 2026-12-21 (docs/tasks/review-answers-2026-12-21/09): after a 3 × 3 table grew by a row
  // and a column, a click on the new last row or column, the cursor outside the table, opened no cell.
  const { app, vault } = await launch();
  await vault.write("Square.md", "# Square\n\n| A | B | C |\n| - | - | - |\n| a | b | c |\n| d | e | f |\n\nEnd.\n");
  await openNote(app, "Square");
  const grid = { role: "grid", name: "Table 1 in Square" } as const;
  await app.waitFor(grid, 15_000);
  /** Escape stops editing, Escape again leaves the table; the cursor ends in the text after it. */
  const leave = async () => {
    await app.press("Escape");
    await app.press("Escape");
    await app.press(`${MOD}+End`);
  };
  /** A click on the cell, the cursor outside the table, opens its own editor. */
  const clickOpens = async (label: string) => {
    await app.click({ role: "gridcell", name: label });
    await app.waitFor(cell(label), 10_000);
    await leave();
  };
  const size = async () => {
    const lines = tableLines(await vault.read("Square.md"));
    return [lines.length - 1, (lines[0] ?? "||").split("|").length - 2];
  };

  // By the edge handles.
  await app.hover(grid);
  await app.click({ role: "button", name: "Add row" });
  await app.waitFor(cell("Row 4 of 4, A"), 10_000);
  await leave();
  await clickOpens("Row 4 of 4, A");
  await clickOpens("Row 4 of 4, C");
  await app.hover(grid);
  await app.click({ role: "button", name: "Add column" });
  await app.waitFor(cell("Row 1 of 4, Column 4"), 10_000);
  await expect.poll(size, { timeout: 10_000 }).toEqual([4, 4]);
  await leave();
  await clickOpens("Row 4 of 4, A");
  await clickOpens("Row 2 of 4, Column 4");
  await clickOpens("Row 4 of 4, Column 4");

  // By the row and column menus, from the new last cell.
  await app.click({ role: "gridcell", name: "Row 4 of 4, Column 4" });
  await app.press("Escape");
  await app.press("Alt+m");
  await app.click({ role: "menuitem", name: "Insert row below" });
  await expect.poll(size, { timeout: 10_000 }).toEqual([5, 4]);
  await app.waitFor({ role: "gridcell", name: "Row 5 of 5, Column 4" }, 10_000);
  await leave();
  await clickOpens("Row 5 of 5, A");
  await app.click({ role: "gridcell", name: "Row 5 of 5, Column 4" });
  await app.press("Escape");
  await app.press("Alt+Shift+M");
  await app.click({ role: "menuitem", name: "Insert column right" });
  await expect.poll(size, { timeout: 10_000 }).toEqual([5, 5]);
  await app.waitFor({ role: "gridcell", name: "Row 5 of 5, Column 5" }, 10_000);
  await leave();
  await clickOpens("Row 5 of 5, A");
  await clickOpens("Row 2 of 5, Column 5");
  await clickOpens("Row 5 of 5, Column 5");
});
