// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.52: Print and Save as PDF. The menu items, Mod+P and the palette open the system's print
// dialog (window.print, stubbed here) with the print view shown: a note as it reads in the
// normal view, a task list as shown, under a header with its name, vault and the print date.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import userEvent from "@testing-library/user-event";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { CoreError } from "../../core/errors";
import type { LinkState, NotePath, TaskStatus, VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { createFakeCore, noteEmbed, task, type FakeCore, VAULT, vaultSummary } from "../../test/fakeCore";
import { CoreProvider } from "../../core/CoreProvider";
import { NoteBuilder } from "../../test/noteBuilder";
import { coreParse } from "../../test/coreParse";
import { cssRule } from "../../test/css";
import { present, ready, renderApp } from "../../test/render";
import { settle as settleApp } from "../../test/settle";
import { buildSpecs } from "../editor/specs";
import { linkKey } from "../editor/linkChips";
import { NotePrint } from "./PrintViews";
import { printLayout, type PrintItem } from "./layout";
import { PRINTING_ATTRIBUTE, printReady, settle } from "./printing";

const appCss = readFileSync(join(import.meta.dirname, "../../styles.css"), "utf8");
const NOTE_HASH = "#/notes/projects/Website%20relaunch/index.md";

let print: ReturnType<typeof vi.fn<() => void>>;
/** What the print view showed when the dialog opened (a copy: it goes once the dialog closes), and the page's title then. */
let atDialog: { text: string; title: string; view: HTMLElement | null } | null;

beforeEach(() => {
  atDialog = null;
  print = vi.fn(() => {
    const shown = document.querySelector<HTMLElement>('[data-testid="print-view"]');
    // A copy, in the page so it can be queried as the print view was; not the print view itself.
    const copy = shown === null ? null : (shown.cloneNode(true) as HTMLElement);
    copy?.removeAttribute("data-testid");
    copy?.classList.add("printed-copy");
    if (copy !== null) document.body.append(copy);
    atDialog = { text: shown?.textContent ?? "", title: document.title, view: copy };
  });
  vi.spyOn(window, "print").mockImplementation(print);
});
afterEach(() => {
  vi.restoreAllMocks();
  for (const copy of document.querySelectorAll(".printed-copy")) copy.remove();
});

/** The print view as it was when the dialog opened. */
const printView = () => present(atDialog?.view ?? null);

/** Whether a print is being made: the print view is all there is on paper. */
const printing = () => document.documentElement.hasAttribute(PRINTING_ATTRIBUTE);

/**
 * Opens the "…" menu `menu`, which prepares the print (R-3.6.52), waits until it is ready, as a
 * user's move to the item gives it time to, and taps `item`: the dialog opens within the tap.
 */
async function printFrom(menu: string, item: string) {
  await userEvent.click(await screen.findByRole("button", { name: menu }));
  await waitFor(() => {
    expect(printReady()).toBe(true);
  });
  fireEvent.click(screen.getByRole("menuitem", { name: item }));
  // Synchronously, inside the click's handler: Safari asks first for a print opened after an await.
  expect(print).toHaveBeenCalled();
}

/** Prints the open note from its "…" menu. */
async function printNote() {
  await printFrom(en["print.noteMenu"], en["print.print"]);
}

/** Adds `text` at the end of the open note, unsaved, the cursor going to its start. */
function append(text: string) {
  const editor = noteEditor();
  act(() => {
    editor.dispatch({ changes: { from: editor.state.doc.length, insert: text }, selection: { anchor: 0 } });
  });
}

/** The open note's editor (in the note's shadow root). */
const noteEditor = () => present(EditorView.findFromDOM(present(document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-content") ?? null)));

async function openNote(core: FakeCore = createDemoCore()) {
  window.location.hash = NOTE_HASH;
  const view = renderApp({ core });
  // The editor loads lazily (its own chunk), as long as NoteEditor.test.tsx's wait for it allows:
  // under a loaded run's coverage the default second was too short (2026-11-28).
  await screen.findByRole("button", { name: en["print.noteMenu"] }, { timeout: 3000 });
  // The menu shows as soon as the note is ready; what it prints registers in an effect after,
  // and only then does the shell bind Mod+P. Regression: under a loaded run's coverage, Mod+P
  // was sent between the two, went to the browser, and nothing printed.
  await settleApp();
  return view;
}

/** A line's text as printed, with checkboxes and targets. */
function lineText(item: PrintItem): string {
  if (item.kind === "block") return `[${item.block.kind}]`;
  return item.parts
    .map((p) => {
      switch (p.kind) {
        case "text":
          return p.text;
        case "target":
          return ` (${p.target})`;
        case "link":
          return p.text ?? p.link.target;
        case "checkbox":
          return p.checked ? "[x]" : "[ ]";
        case "chip":
          return `<${p.token.key}>`;
        case "bullet":
          return "•";
        case "embed":
          return `<embed ${p.link.target}>`;
        case "math":
          return `<math ${p.tex}>`;
      }
    })
    .join("");
}

describe("R-3.6.52: a note's print layout, from the core's parse", () => {
  const layout = (text: string) => printLayout(text, buildSpecs(coreParse("a.md", text), text));

  it("prints each line as the normal view shows it: markup hidden, tasks as checkboxes, tokens as chips", () => {
    const text = "# Plan\n\nSee [[Landing page|the page]] and **bold**.\n- [ ] Draft @due(2026-12-01) @id(t-1)\n- [x] Done\n- item\n1. first\n> quoted\n\n---\n";
    const items = layout(text);
    expect(items.map(lineText)).toEqual([
      "Plan",
      "",
      // A note link prints as its chip reads, without its target in brackets (§Q12 of decision
      // 2026-11-30-linking-is-made-friendlier-…; R-3.6.52; it printed "the page (Landing page)").
      "See the page and bold.",
      "[ ] Draft <due> ",
      "[x] Done",
      "• item",
      "1. first",
      "quoted",
      "",
      "",
    ]);
    const first = items[0];
    expect(first?.kind === "line" ? first.classes : []).toContain("cm-heading-1");
    const quote = items[7];
    expect(quote?.kind === "line" ? quote.classes : []).toContain("cm-quote");
    const rule = items[9];
    expect(rule?.kind === "line" ? rule.classes : []).toContain("cm-rule");
  });

  it("keeps the styles' classes on their text", () => {
    const items = layout("a **b** `c`\n");
    const line = items[0];
    const parts = line?.kind === "line" ? line.parts : [];
    expect(parts).toEqual(
      expect.arrayContaining([
        { kind: "text", text: "b", classes: ["cm-strong"] },
        { kind: "text", text: "c", classes: ["cm-inline-code"] },
      ]),
    );
  });

  it("draws code, Mermaid and query blocks as blocks in place of their lines", () => {
    const text = "```js\nlet a;\n```\n```mermaid\ngraph TD\n```\n```query\nis:open\n```\nafter\n";
    const items = layout(text);
    expect(items.map(lineText)).toEqual(["[code]", "[diagram]", "[query]", "after"]);
    expect(items[0]).toEqual({ kind: "block", block: { kind: "code", code: "let a;", language: "js" } });
  });

  it("prints a table as a grid block in place of its lines, its cells as the live view shows them (R-3.6.65)", () => {
    const items = layout("| A | **B** |\n|:-:|--:|\n| [[Landing page]] | c \\| d |\nafter\n");
    expect(items.map(lineText)).toEqual(["[table]"]);
    const block = items[0]?.kind === "block" ? items[0].block : null;
    expect(block?.kind === "table" ? block.alignments : null).toEqual(["center", "right"]);
    const cells = block?.kind === "table" ? block.rows.map((row) => row.map((parts) => lineText({ kind: "line", classes: [], parts }))) : [];
    // The lazy line `after` is a row (GFM); a cell's `\|` prints as `|`.
    expect(cells).toEqual([
      ["A", "B"],
      ["Landing page", "c | d"],
      ["after", ""],
    ]);
  });

  it("prints an embed in place of its link", () => {
    expect(layout("![[photo.png]]\n").map(lineText)).toEqual(["<embed photo.png>"]);
  });

  it("prints a link to a closed task, done or cancelled, with a checked box, as its row prints (R-3.6.96)", () => {
    // Regression (review): a cancelled task's link printed with an empty box, as if still open.
    const text = "[[@t-a]] [[@t-b]] [[@t-c]]\n";
    const state = (title: string, status: TaskStatus): LinkState => ({ kind: "task", path: "a.md" as NotePath, line: 1, title, status, status_name: null, blocked: false, held_by: [] });
    const key = (id: string) => linkKey({ kind: "task", syntax: "wiki", target: id });
    const states = new Map([
      [key("t-a"), state("Open one", "open")],
      [key("t-b"), state("Done one", "done")],
      [key("t-c"), state("Dropped one", "cancelled")],
    ]);
    render(
      <IntlProvider locale="en-US" messages={en}>
        <NotePrint vault={"v" as VaultId} path={"a.md" as NotePath} text={text} parsed={coreParse("a.md", text)} linkStates={states} />
      </IntlProvider>,
    );
    const boxes = (title: string) => present(screen.getByText(title, { exact: false }).closest(".print-link")).querySelector(".print-checkbox");
    expect(boxes("Open one")).not.toHaveClass("print-checkbox--checked");
    expect(boxes("Done one")).toHaveClass("print-checkbox--checked");
    expect(boxes("Dropped one")).toHaveClass("print-checkbox--checked");
  });

  it("draws a note's embeds as on screen, framed with their header and no buttons, waited for as images are (R-3.6.106)", async () => {
    const text = "# Host\n\n![[Plan]]\n\nSee ![[Plan]] too.\n";
    const core = createFakeCore();
    core.data.embeds["Plan"] = noteEmbed("Plan.md", "Plan", "Ship it.\n\n![[Host]]\n", { embeds: [{ line: 3, embed: { kind: "cycle", path: "Host.md" as NotePath, title: "Host" } }] });
    const { container } = render(
      <IntlProvider locale="en-US" messages={en}>
        <CoreProvider core={core}>
          <NotePrint vault={"v" as VaultId} path={"Host.md" as NotePath} text={text} parsed={coreParse("Host.md", text)} />
        </CoreProvider>
      </IntlProvider>,
    );
    // Loading, it holds the print back, as an image does (R-3.6.52).
    expect(container.querySelector(".note-embed--loading")).not.toBeNull();
    const frame = await screen.findByRole("group", { name: en["embed.label"].replace("{title}", "Plan") });
    const started = Date.now();
    await settle(container);
    // Not a budget: a guard against settle hanging until its limit, with a wide margin.
    expect(Date.now() - started).toBeLessThan(1000);
    expect(frame).toHaveTextContent("Ship it.");
    // The embed of the note being printed, inside it, prints as its link saying why.
    expect(frame).toHaveTextContent(`Host · ${en["embed.above"]}`);
    expect(within(frame).queryByRole("button")).toBeNull();
    // An embed in a sentence prints as its chip's text.
    expect(container.querySelectorAll(".note-embed")).toHaveLength(1);
  });

  it("waits for images and loading blocks before the dialog opens, up to a limit", async () => {
    const root = document.createElement("div");
    const loading = document.createElement("div");
    loading.className = "cm-diagram--loading";
    root.append(loading);
    const started = Date.now();
    setTimeout(() => {
      loading.className = "cm-diagram";
    }, 120);
    await settle(root);
    expect(Date.now() - started).toBeGreaterThanOrEqual(100);
    root.append(Object.assign(document.createElement("div"), { className: "x--loading" }));
    const capped = Date.now();
    await settle(root, 150);
    // Not a budget: the limit of 150 ms holds, with a wide margin.
    expect(Date.now() - capped).toBeLessThan(1000);
  });
});

describe("R-3.6.52: printing a note", () => {
  it("offers Print and Save as PDF in the note's … menu; both open the print dialog with the note", async () => {
    await openNote();
    for (const item of [en["print.print"], en["print.savePdf"]]) {
      await printFrom(en["print.noteMenu"], item);
      print.mockClear();
    }
    // The print view held the note as rendered, under its header.
    expect(atDialog?.text).toContain("Website relaunch");
    expect(atDialog?.text).toContain("Personal");
    expect(atDialog?.text).toMatch(/Printed /);
    expect(atDialog?.text).not.toContain("# Website");
    expect(atDialog?.text).not.toContain("@id(");
    // The page's title names the PDF a "Save as PDF" writes; it is the app's again afterwards.
    expect(atDialog?.title).toBe("Website relaunch");
    expect(document.title).not.toBe("Website relaunch");
  });

  it("shows the note's tasks as checkboxes, its headings as headings, and is on paper only while printing", async () => {
    await openNote();
    await printNote();
    const view = printView();
    expect(within(view).getByRole("heading", { level: 1, name: "Website relaunch" })).toBeInTheDocument();
    expect(view.querySelectorAll(".cm-heading-2")).toHaveLength(2);
    expect(within(view).getAllByRole("img", { name: en["print.unchecked"] }).length).toBeGreaterThanOrEqual(2);
    expect(within(view).getAllByRole("img", { name: en["print.checked"] }).length).toBeGreaterThanOrEqual(1);
    // No buttons, menus or fields in print.
    expect(within(view).queryAllByRole("button")).toEqual([]);
    act(() => {
      window.dispatchEvent(new Event("afterprint"));
    });
    // The print view stays prepared, hidden, for the next print (R-3.6.52), and off paper.
    expect(printing()).toBe(false);
  });

  it("gives the page back once the dialog closes, also when no afterprint comes", async () => {
    // Regression: only `afterprint` ended the print, so where none came the stale print view
    // stayed and stood in for the page in any later print from the browser's menu. The print view
    // now stays prepared (R-3.6.52), but takes over the page only while a print is made.
    await openNote();
    const title = document.title;
    await printNote();
    expect(atDialog?.view).not.toBeNull();
    await waitFor(() => {
      expect(printing()).toBe(false);
    });
    expect(document.title).toBe(title);
  });

  it("keeps the print view and its title while the macOS print sheet is open, until afterprint", async () => {
    // Regression (review finding, app-ui behaviour, high): in the macOS desktop shell Tauri's
    // window.print resolves as soon as its sheet shows (wry runs the sheet without blocking), and
    // the print view was taken down then, while the sheet still printed from the live page.
    // The live print view, not the copy the stub takes when the dialog opens.
    const live = () => document.querySelector('[data-testid="print-view"]');
    const sheet = vi.fn(() => Promise.resolve() as unknown as undefined);
    print = sheet;
    vi.spyOn(window, "print").mockImplementation(sheet);
    await openNote();
    const title = document.title;
    await printNote();
    // The sheet has shown (the promise resolved); the print stays on the page, with its title.
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
    expect(live()).not.toBeNull();
    expect(printing()).toBe(true);
    expect(document.title).toBe("Website relaunch");
    act(() => {
      window.dispatchEvent(new Event("afterprint"));
    });
    expect(printing()).toBe(false);
    expect(document.title).toBe(title);
  });

  it("prints the text as it is now, unsaved edits included: query tasks, highlighted code, link targets, loaded images", async () => {
    const core = createDemoCore();
    core.data.tasks["is:open\n"] = [task("A task the query block lists")];
    // Nothing is saved while the test runs: what prints is the editor's text.
    const applyOps = core.applyOps.bind(core);
    core.applyOps = (vault, ops) => (ops.some((op) => op.kind === "write_note") ? new Promise(() => undefined) : applyOps(vault, ops));
    // jsdom loads no images: an image counts as loaded, as the browser's would once fetched.
    vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockReturnValue(true);
    await openNote(core);
    append("\n```query\nis:open\n```\n```js\nconst a = 1;\n```\nSee [[Landing page|the page]].\n![chart](https://example.com/chart.png)\n");
    // The user loads the remote image in the editor; the print shows it as loaded.
    const load = await waitFor(() => present(document.querySelector(".note__editor")?.shadowRoot?.querySelector<HTMLButtonElement>(".attachment-card__load") ?? null));
    expect(load).toHaveTextContent("Load image from example.com");
    await userEvent.click(load);
    await printNote();
    const view = printView();
    expect(core.data.notes[PROJECT_PATH]?.text).not.toContain("const a = 1;");
    expect(view.textContent).toContain("A task the query block lists");
    expect(view.querySelector(".tok-keyword")?.textContent).toBe("const");
    // A note link prints as its chip's text (§Q12; R-3.6.52); it used to add its target in brackets.
    expect(view.textContent).toContain("See the page.");
    expect(view.textContent).not.toContain("(Landing page)");
    expect(view.querySelector("img.attachment-image")?.getAttribute("src")).toBe("https://example.com/chart.png");
    expect(within(view).queryAllByRole("button")).toEqual([]);
  });

  it("prints a table as a real table whose header row repeats on each page, its rows whole and its cells wrapping (R-3.6.65)", async () => {
    await openNote();
    append("\n| Name | Cost |\n|---|--:|\n| **Café** | 3 |\n");
    await printNote();
    const table = present(printView().querySelector("table.print-table"));
    expect([...table.querySelectorAll("thead th")].map((th) => th.textContent)).toEqual(["Name", "Cost"]);
    expect([...table.querySelectorAll("thead th")].map((th) => th.getAttribute("scope"))).toEqual(["col", "col"]);
    expect([...table.querySelectorAll("tbody td")].map((td) => td.textContent)).toEqual(["Café", "3"]);
    expect(table.querySelector("tbody td .cm-strong")?.textContent).toBe("Café");
    expect(table.querySelectorAll("tbody td")[1]).toHaveStyle({ textAlign: "right" });
    // jsdom lays nothing out: the rules that carry the print claims are pinned instead.
    expect(cssRule(".print-table thead")).toContain("display: table-header-group;");
    expect(cssRule(".print-table tr")).toContain("break-inside: avoid;");
    const cells = cssRule(".print-table th,\n.print-table td");
    expect(cells).toContain("overflow-wrap: anywhere;");
    // Cells shrink to the page: no screen minimum width under a wide table (print can't scroll).
    expect(cells).toContain("min-width: 0;");
  });

  it("prints a remote image never loaded as its link, without the Load button", async () => {
    await openNote();
    append("\n![chart](https://example.com/chart.png)\n");
    await printNote();
    const view = printView();
    expect(view.textContent).toContain("Image from example.com (not loaded)");
    expect(within(view).queryAllByRole("button")).toEqual([]);
  });

  it("prints why a query block's query fails, or can't be run, and No tasks for an empty one", async () => {
    const core = createDemoCore();
    core.data.badQueries["due:what\n"] = { kind: "unknown_key", start: 0, end: 3 };
    const queryTasks = core.queryTasks.bind(core);
    core.queryTasks = (scope, query, status) => (query.kind === "query" && query.text === "is:broken\n" ? Promise.reject(new CoreError("io")) : queryTasks(scope, query, status));
    await openNote(core);
    append("\n```query\ndue:what\n```\n```query\nis:broken\n```\n```query\nis:nothing\n```\n");
    await printNote();
    const failed = [...printView().querySelectorAll(".print-list__failed")].map((p) => p.textContent);
    expect(failed).toEqual([`This query doesn’t work: ${en["query.unknown_key"]}`, en["error.io"]]);
    expect(printView().textContent).toContain(en["print.noTasks"]);
  });

  it("says why a print can't be made, and gives the page its title back", async () => {
    const core = createDemoCore();
    await openNote(core);
    const title = document.title;
    core.parseNote = () => Promise.reject(new CoreError("internal"));
    await userEvent.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["print.print"] }));
    expect(await screen.findByText(en["error.internal"])).toBeInTheDocument();
    expect(print).not.toHaveBeenCalled();
    expect(document.title).toBe(title);
    expect(document.querySelector('[data-testid="print-view"]')).toBeNull();
    expect(screen.queryByRole("region", { name: en["print.bar"] })).toBeNull();
  });

  it("prints on Mod+P while a note is open, also from its text, the dialog opening within the key press", async () => {
    await openNote();
    const editor = present(document.querySelector<HTMLElement>(".note__editor"));
    // Mod pressed first, as the user's fingers do, prepares the print.
    editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", code: "ControlLeft", ctrlKey: true, bubbles: true, cancelable: true }));
    await waitFor(() => {
      expect(printReady()).toBe(true);
    });
    const pressed = new KeyboardEvent("keydown", { key: "p", code: "KeyP", ctrlKey: true, bubbles: true, cancelable: true });
    editor.dispatchEvent(pressed);
    expect(print).toHaveBeenCalledTimes(1);
    expect(pressed.defaultPrevented).toBe(true);
  });
});

/** The print bar, once shown. */
const printBar = () => screen.findByRole("region", { name: en["print.bar"] });

/** Opens the note's "…" menu without the pointer passing over it (nothing prepares the print). */
function openNoteMenuBlind() {
  fireEvent.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
}

describe("R-3.6.52: a print that is not ready yet, and the home-screen app", () => {
  it("shows Ready to print once the print has loaded, and its Print opens the dialog within the tap", async () => {
    await openNote();
    openNoteMenuBlind();
    fireEvent.click(screen.getByRole("menuitem", { name: en["print.print"] }));
    // Not prepared: no dialog yet (one opened after the wait would not count as the user's).
    expect(print).not.toHaveBeenCalled();
    const bar = await printBar();
    const go = await within(bar).findByRole("button", { name: en["print.go"] });
    expect(within(bar).getByRole("status")).toHaveTextContent(en["print.ready"]);
    expect(go).toHaveFocus();
    fireEvent.click(go);
    expect(print).toHaveBeenCalledTimes(1);
    expect(atDialog?.text).toContain("Website relaunch");
    expect(atDialog?.title).toBe("Website relaunch");
    await waitFor(() => {
      expect(screen.queryByRole("region", { name: en["print.bar"] })).toBeNull();
    });
  });

  /** Opens a note, then asks to print it while it can't finish loading (a parse that never answers). */
  const printWhileLoading = async () => {
    const core = createDemoCore();
    await openNote(core);
    core.parseNote = () => new Promise(() => undefined);
    openNoteMenuBlind();
    fireEvent.click(screen.getByRole("menuitem", { name: en["print.print"] }));
  };

  it("says it is getting the print ready while it loads, and Cancel closes the bar without printing", async () => {
    await printWhileLoading();
    const bar = await printBar();
    expect(within(bar).getByRole("status")).toHaveTextContent(en["print.preparing"]);
    expect(within(bar).queryByRole("button", { name: en["print.go"] })).toBeNull();
    fireEvent.click(within(bar).getByRole("button", { name: en["print.cancel"] }));
    expect(screen.queryByRole("region", { name: en["print.bar"] })).toBeNull();
    expect(print).not.toHaveBeenCalled();
  });

  it("prints an edit made after the print was prepared: the bar asks again, never the old text", async () => {
    // Regression guard: a prepared print is used only while the note's text is the one it was made from.
    await openNote();
    await printNote();
    print.mockClear();
    append("\nA line added after the print was prepared.\n");
    openNoteMenuBlind();
    fireEvent.click(screen.getByRole("menuitem", { name: en["print.print"] }));
    expect(print).not.toHaveBeenCalled();
    const bar = await printBar();
    fireEvent.click(await within(bar).findByRole("button", { name: en["print.go"] }));
    expect(print).toHaveBeenCalledTimes(1);
    expect(atDialog?.text).toContain("A line added after the print was prepared.");
  });

  it("prints a query block as the vault is now, not as it was when the print was prepared (review app-ui#1)", async () => {
    const core = createDemoCore();
    core.data.tasks["is:open\n"] = [task("Listed when prepared")];
    await openNote(core);
    append("\n```query\nis:open\n```\n");
    // Prepared, then the vault changes elsewhere (another pane, a sync): the query lists another task.
    await printNote();
    expect(atDialog?.text).toContain("Listed when prepared");
    print.mockClear();
    core.data.tasks["is:open\n"] = [task("Listed after the change")];
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Inbox.md" as NotePath] });
    });
    await settleApp();
    openNoteMenuBlind();
    fireEvent.click(screen.getByRole("menuitem", { name: en["print.print"] }));
    const bar = await printBar();
    fireEvent.click(await within(bar).findByRole("button", { name: en["print.go"] }));
    expect(print).toHaveBeenCalledTimes(1);
    expect(atDialog?.text).toContain("Listed after the change");
    expect(atDialog?.text).not.toContain("Listed when prepared");
  });

  it("closes the bar when what was asked for leaves the screen with nothing printable shown", async () => {
    await printWhileLoading();
    await printBar();
    act(() => {
      window.location.hash = "#/settings";
    });
    await waitFor(() => {
      expect(screen.queryByRole("region", { name: en["print.bar"] })).toBeNull();
    });
    expect(print).not.toHaveBeenCalled();
  });

  it("closes the bar on Escape", async () => {
    await openNote();
    openNoteMenuBlind();
    fireEvent.click(screen.getByRole("menuitem", { name: en["print.savePdf"] }));
    const bar = await printBar();
    fireEvent.keyDown(await within(bar).findByRole("button", { name: en["print.go"] }), { key: "Escape" });
    expect(screen.queryByRole("region", { name: en["print.bar"] })).toBeNull();
    expect(print).not.toHaveBeenCalled();
  });

  it("in the iOS home-screen app says it can't print and offers the same page in Safari, never calling print", async () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15");
    Object.defineProperty(navigator, "maxTouchPoints", { configurable: true, value: 5 });
    Object.defineProperty(navigator, "standalone", { configurable: true, value: true });
    try {
      await openNote();
      for (const item of [en["print.print"], en["print.savePdf"]]) {
        await userEvent.click(screen.getByRole("button", { name: en["print.noteMenu"] }));
        await userEvent.click(screen.getByRole("menuitem", { name: item }));
        const bar = await printBar();
        expect(within(bar).getByRole("status")).toHaveTextContent(en["print.homeScreen"]);
        const safari = within(bar).getByRole("link", { name: en["print.openInSafari"] });
        expect(safari).toHaveAttribute("href", window.location.href);
        expect(safari).toHaveAttribute("target", "_blank");
        expect(safari).toHaveAttribute("rel", "noopener");
        expect(safari).toHaveFocus();
        await userEvent.click(within(bar).getByRole("button", { name: en["print.close"] }));
        expect(screen.queryByRole("region", { name: en["print.bar"] })).toBeNull();
      }
      expect(print).not.toHaveBeenCalled();
    } finally {
      Reflect.deleteProperty(navigator, "maxTouchPoints");
      Reflect.deleteProperty(navigator, "standalone");
    }
  });
});

/** "Save as PDF…" from the list's … menu, the dialog opening within the tap. */
async function printFromMenu(): Promise<void> {
  await printFrom(en["print.listMenu"], en["print.savePdf"]);
}

describe("R-3.6.52: printing a task list", () => {
  it("prints the list as shown from its … menu: groups, checkbox, title, due, priority, project", async () => {
    window.location.hash = "#/today";
    renderApp({ core: createDemoCore() });
    await ready();
    await printFromMenu();
    const view = printView();
    expect(within(view).getByRole("heading", { level: 1, name: en["nav.today"] })).toBeInTheDocument();
    // The status shown is in the header.
    expect(view.querySelector(".print-header__meta")?.textContent).toContain(en["tasks.status.open"]);
    expect([...view.querySelectorAll(".print-tasks__heading")].map((h) => h.textContent)).toEqual(["Website relaunch", en["tasks.group.noProject"]]);
    const first = present(view.querySelector(".print-task"));
    expect(first.textContent).toContain("Pick a CMS");
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    expect(first.textContent).toContain("Priority: High");
    expect(first.textContent).toContain("Website relaunch");
    expect(view.querySelectorAll(".print-task")).toHaveLength(4);
  });

  it("R-3.6.58, R-3.6.57: a printed cancelled task says so, and an open task its status", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore();
    core.data.tasks["today"] = [task("Old plan", { status: "cancelled" }), task("Chase the quote", { status_name: "Waiting" })];
    renderApp({ core });
    await ready();
    await userEvent.click(within(await screen.findByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    await printFromMenu();
    const [cancelled, waiting] = [...printView().querySelectorAll(".print-task")];
    expect(present(cancelled)).toHaveClass("print-task--done");
    expect(present(cancelled?.querySelector(".print-task__meta")).textContent).toMatch(new RegExp(`^${en["status.cancelled"]} · `));
    expect(present(waiting?.querySelector(".print-task__meta")).textContent).toMatch(/^Waiting · /);
  });

  it("R-3.6.67: prints a list nested, every parent unfolded, with its progress and a subtask's parent", async () => {
    window.location.hash = "#/inbox";
    const core = createDemoCore({ conflicts: false, subtasks: true });
    const away = { line: 1, id: null, title: "Plan the trip", status: "open" as const };
    core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []), task("Pack the tent", { path: "Trip.md" as NotePath, line: 2, depth: 1, parent: away })];
    renderApp({ core });
    await ready();
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    // Folded on screen; printed unfolded.
    await userEvent.click(within(list).getByRole("button", { name: en["task.collapse"].replace("{title}", "Plan the team offsite") }));
    expect(within(list).queryByText("Draft the agenda")).toBeNull();
    await printFromMenu();
    const items = [...printView().querySelectorAll<HTMLElement>(".print-tasks > li")];
    const at = (title: string) => items.findIndex((li) => li.querySelector(".print-task__title")?.textContent === title);
    const parent = at("Plan the team offsite");
    // The subtasks follow their parent in tree order, no heading between them, indented by level;
    // the ticked "Book the venue" among them, as To do keeps it under its open parent (R-3.2.41,
    // docs/decisions/2026-12-01-a-closed-task-takes-its-subtasks-with-it-and-a-ticked-subtas.md).
    const subtree = items.slice(parent, parent + 5);
    expect(subtree.map((li) => li.querySelector(".print-task__title")?.textContent)).toEqual(["Plan the team offsite", "Book the venue", "Draft the agenda", "Collect topics from the team", "Send the invites"]);
    expect(subtree.map((li) => [li.classList.contains("print-task--sub"), li.style.getPropertyValue("--task-level")])).toEqual([
      [false, ""],
      [true, "1"],
      [true, "1"],
      [true, "2"],
      [true, "1"],
    ]);
    expect(present(subtree[0]?.querySelector(".print-task__meta")).textContent).toContain("1 of 3 subtasks done");
    // A subtask whose parent is not in the list names it, and is not indented.
    const tent = present(items[at("Pack the tent")]);
    expect(tent).not.toHaveClass("print-task--sub");
    expect(present(tent.querySelector(".print-task__meta")).textContent).toContain(en["task.inParent"].replace("{title}", "Plan the trip"));
  });

  const TEAM: VaultSummary = vaultSummary("v-team", "Team");

  async function printList(hash: string, core: FakeCore) {
    window.location.hash = hash;
    renderApp({ core });
    await ready();
    await userEvent.click(await screen.findByRole("button", { name: en["print.listMenu"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["print.print"] }));
    await waitFor(() => {
      expect(print).toHaveBeenCalled();
    });
    return printView();
  }

  const meta = (view: HTMLElement) => view.querySelector(".print-header__meta")?.textContent ?? "";

  it("prints a project's tasks under the project's vault", async () => {
    const view = await printList("#/projects/website?vault=v-personal", createDemoCore({ conflicts: false }));
    expect(meta(view)).toMatch(new RegExp(`^Personal · ${en["tasks.status.open"]} · Printed `));
    expect(view.textContent).toContain("Pick a CMS");
  });

  it("prints a saved view under its vault, and leaves out the status a query fixes", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.notes["views/Writing.md"] = { ...new NoteBuilder("views/Writing.md", "Writing").heading(1, "Writing").query("is:done").build(), hash: "h" };
    core.data.tasks["is:done\n"] = [task("Finished draft", { status: "done", done: "2026-11-20" as never })];
    core.data.statusFixed.push("is:done\n");
    const view = await printList("#/views/views/Writing.md?vault=v-personal", core);
    expect(within(view).getByRole("heading", { level: 1, name: "Writing" })).toBeInTheDocument();
    // `is:done` fixes the status: no status choice in the header.
    expect(meta(view)).toMatch(/^Personal · Printed /);
    expect(view.textContent).toContain("Finished draft");
  });

  it("names the open vaults for an All vaults list, and the vault its query failed in", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.vaults.push(TEAM);
    core.data.failedIn["today"] = [{ vault: TEAM.id, error: { kind: "unknown_key", start: 0, end: 3 } }];
    const view = await printList("#/today", core);
    expect(meta(view)).toMatch(/^Personal and Team · /);
    // Regression: the print left the failure out, so it looked like the whole list of both vaults.
    expect(view.querySelector(".print-list__failed")?.textContent).toBe(`In Team, this query doesn’t work: ${en["query.unknown_key"]}`);
    expect(view.querySelectorAll(".print-task").length).toBeGreaterThan(0);
  });

  it("names the Assigned to choice next to the status when it narrows the list (review answer Q4)", async () => {
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md (Q4): a list
    // narrowed to some of its tasks said only "To do", so the paper read as the whole list.
    window.location.hash = "#/today";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    await userEvent.selectOptions(await screen.findByRole("combobox", { name: en["tasks.assign.label"] }), "sam");
    await waitFor(() => {
      expect(screen.queryByText("Water the plants")).toBeNull();
    });
    await printFromMenu();
    const view = printView();
    expect(meta(view)).toMatch(new RegExp(`^Personal · ${en["tasks.status.open"]} · Assigned to sam · Printed `));
    expect(view.textContent).toContain("Call Bob about the invoice");
    expect(view.textContent).not.toContain("Water the plants");
  });

  it("says Unassigned on paper for a list narrowed to tasks nobody has", async () => {
    window.location.hash = "#/today";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    await userEvent.selectOptions(await screen.findByRole("combobox", { name: en["tasks.assign.label"] }), en["tasks.assign.none"]);
    await waitFor(() => {
      expect(screen.queryByText("Call Bob about the invoice")).toBeNull();
    });
    await printFromMenu();
    expect(meta(printView())).toMatch(new RegExp(`^Personal · ${en["tasks.status.open"]} · ${en["tasks.assign.toNone"]} · Printed `));
  });

  it("offers Print in the palette while a list is shown, and runs it", async () => {
    window.location.hash = "#/inbox";
    renderApp({ core: createDemoCore() });
    await ready();
    await screen.findByRole("button", { name: en["print.listMenu"] });
    await userEvent.keyboard("{Control>}k{/Control}");
    await waitFor(() => {
      expect(printReady()).toBe(true);
    });
    fireEvent.mouseDown(screen.getByRole("option", { name: new RegExp(`^${en["print.print"]}`) }));
    expect(print).toHaveBeenCalled();
    expect(atDialog?.text).toContain("Buy a birthday present for Mia");
  });

  it("leaves Mod+P to the browser where nothing can be printed (Settings)", async () => {
    window.location.hash = "#/settings";
    renderApp({ core: createDemoCore() });
    await ready();
    const pressed = new KeyboardEvent("keydown", { key: "p", code: "KeyP", ctrlKey: true, bubbles: true, cancelable: true });
    window.dispatchEvent(pressed);
    expect(pressed.defaultPrevented).toBe(false);
    expect(print).not.toHaveBeenCalled();
    await userEvent.keyboard("{Control>}k{/Control}");
    expect(screen.queryByRole("option", { name: new RegExp(`^${en["print.print"]}`) })).toBeNull();
  });
});

describe("R-3.6.52: the print layout's styles", () => {
  it("shows only the print view on paper, hides the app's chrome, and numbers the pages", () => {
    const print = appCss.slice(appCss.indexOf("@media print"));
    // Only while a print is made (the attribute ./printing.ts sets): the prepared view stays off
    // paper in a print from the browser's own menu.
    expect(print).toContain(`:root[${PRINTING_ATTRIBUTE}] body > :not(.print-root)`);
    expect(print).toContain(`:root[${PRINTING_ATTRIBUTE}] .print-root {\n    display: block;`);
    expect(print).toContain(".print-bar");
    for (const hidden of [".sidebar", ".topbar", ".format-toolbar", ".task__actions", ".tasks__bar"]) expect(print).toContain(hidden);
    expect(print).toMatch(/@bottom-center \{\s*content: var\(--print-page-label, "Page"\) " " counter\(page\)/);
    // Never on screen.
    expect(appCss).toMatch(/\.print-root \{\s*display: none;/);
  });
});
