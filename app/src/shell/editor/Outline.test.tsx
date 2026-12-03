// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorSelection } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { openedEditor } from "../../test/editor";
import { present, renderApp } from "../../test/render";

const NOTE_HASH = "#/notes/projects/Website%20relaunch/index.md";

async function openNote() {
  window.location.hash = NOTE_HASH;
  const core = createDemoCore();
  renderApp({ core });
  const opened = await openedEditor();
  return { core, ...opened };
}

/** The side panel's outline: the one `nav` named "Outline" outside the popover. */
const sideOutline = () => present(document.querySelector<HTMLElement>(".note__side nav.outline"));
const headingButtons = (nav: HTMLElement) => within(nav).queryAllByRole("button");
const names = (nav: HTMLElement) => headingButtons(nav).map((b) => b.textContent);
const cursorLine = (editor: EditorView) => editor.state.doc.lineAt(editor.state.selection.main.head).number;

/** The toolbar's open Outline popover. */
const toolbarPopover = () => present(document.getElementById(present(toolbarOutline().getAttribute("aria-controls"))));

/** Opens the toolbar's popover with "Go to heading…" from the note's text; returns it. */
async function goToHeadingFrom(editor: EditorView): Promise<HTMLElement> {
  act(() => {
    editor.focus();
  });
  await goToHeading();
  await waitFor(() => {
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "true");
  });
  return toolbarPopover();
}

/** Waits for the popover's first heading to take the focus. */
async function firstHeadingFocused(popover: HTMLElement): Promise<void> {
  await waitFor(() => {
    expect(within(popover).getByRole("button", { name: "Website relaunch" })).toHaveFocus();
  });
}

/** Escape closes the toolbar's popover and gives the focus back to the text. */
async function escapeToText(editor: EditorView): Promise<void> {
  await userEvent.keyboard("{Escape}");
  expect(toolbarOutline()).toHaveAttribute("aria-expanded", "false");
  expect(editor.hasFocus).toBe(true);
}

/** Runs "Go to heading…" from the one field. */
async function goToHeading(): Promise<void> {
  await userEvent.click(present(screen.getAllByRole("button", { name: en["palette.title"] })[0]));
  await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), `>${en["outline.goTo"].replace("…", "")}`);
  fireEvent.mouseDown(await screen.findByRole("option", { name: en["outline.goTo"] }));
}

/** Replaces the note's text with one line and no headings; the side panel then says so. */
async function clearHeadings(editor: EditorView): Promise<void> {
  act(() => {
    editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: "Just text.\n" } });
  });
  await waitFor(() => {
    expect(within(sideOutline()).getByText(en["outline.empty"])).toBeInTheDocument();
  });
}

describe("R-3.6.101: the note's outline", () => {
  it("lists the headings in the side panel, nested by level, the one in view marked; a click jumps to one", async () => {
    const { editor } = await openNote();
    const nav = screen.getByRole("navigation", { name: en["outline.title"] });
    expect(nav).toBe(sideOutline());
    expect(names(nav)).toEqual(["Website relaunch", "Tasks", "Open this week"]);
    // Levels by nesting, so screen readers announce them: the H2s are in the H1's list item.
    const [h1, tasks, week] = headingButtons(nav);
    expect(present(h1).closest("li")?.contains(present(tasks))).toBe(true);
    expect(present(tasks).closest("li")?.contains(present(week))).toBe(false);
    // The view's top is the note's first line, in the first heading.
    expect(h1).toHaveAttribute("aria-current", "location");
    expect(week).not.toHaveAttribute("aria-current");
    await userEvent.click(present(week));
    const line = editor.state.doc.toString().split("\n").indexOf("## Open this week") + 1;
    expect(cursorLine(editor)).toBe(line);
    expect(editor.hasFocus).toBe(true);
    expect(week).toHaveAttribute("aria-current", "location");
    // The side panel still says what links here, as its own landmark.
    expect(screen.getByRole("complementary", { name: en["detail.backlinks"] })).toBeInTheDocument();
  });

  it("is one tab stop: the arrows, Home and End move, Enter jumps", async () => {
    const { editor } = await openNote();
    const nav = sideOutline();
    const buttons = headingButtons(nav);
    expect(buttons.map((b) => b.tabIndex)).toEqual([0, -1, -1]);
    act(() => {
      present(buttons[0]).focus();
    });
    await userEvent.keyboard("{ArrowDown}");
    expect(buttons[1]).toHaveFocus();
    expect(buttons.map((b) => b.tabIndex)).toEqual([-1, 0, -1]);
    await userEvent.keyboard("{End}");
    expect(buttons[2]).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(buttons[2]).toHaveFocus();
    await userEvent.keyboard("{Home}");
    expect(buttons[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}{Enter}");
    expect(cursorLine(editor)).toBe(editor.state.doc.toString().split("\n").indexOf("## Tasks") + 1);
  });

  it("follows the text as headings are typed, and says when there are none", async () => {
    const { editor } = await openNote();
    act(() => {
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: "\n## Launch day\n" }, selection: EditorSelection.cursor(0) });
    });
    await waitFor(() => {
      expect(names(sideOutline())).toEqual(["Website relaunch", "Tasks", "Open this week", "Launch day"]);
    });
    await clearHeadings(editor);
    expect(headingButtons(sideOutline())).toEqual([]);
  });

  it("in source mode opens from the note bar's Outline button as a popover: focus goes in, Escape closes it and returns focus", async () => {
    const { editor } = await openNote();
    // The normal view has the formatting toolbar's Outline instead: one button, no second one in the bar.
    expect(screen.getAllByRole("button", { name: en["outline.title"] })).toHaveLength(1);
    await userEvent.click(screen.getByRole("button", { name: en["editor.raw"] }));
    expect(screen.queryByRole("toolbar", { name: en["format.toolbar"] })).toBeNull();
    const button = screen.getByRole("button", { name: en["outline.title"] });
    expect(button.closest(".note__bar")).not.toBeNull();
    expect(button).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    const popover = present(document.getElementById(present(button.getAttribute("aria-controls"))));
    const nav = within(popover).getByRole("navigation", { name: en["outline.title"] });
    expect(names(nav)).toEqual(["Website relaunch", "Tasks", "Open this week"]);
    // Focus is on the current heading.
    expect(within(nav).getByRole("button", { name: "Website relaunch" })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(document.getElementById(popover.id)).toBeNull();
    expect(button).toHaveFocus();
    expect(button).toHaveAttribute("aria-expanded", "false");
    // A heading picked in it jumps and closes it.
    await userEvent.click(button);
    await userEvent.click(within(present(document.querySelector<HTMLElement>(".note__outline-popover"))).getByRole("button", { name: "Tasks" }));
    expect(document.querySelector(".note__outline-popover")).toBeNull();
    expect(cursorLine(editor)).toBe(editor.state.doc.toString().split("\n").indexOf("## Tasks") + 1);
    // A press elsewhere closes it.
    await userEvent.click(button);
    expect(document.querySelector(".note__outline-popover")).not.toBeNull();
    fireEvent.mouseDown(document.body);
    expect(document.querySelector(".note__outline-popover")).toBeNull();
  });
});

/** The formatting toolbar and its Outline button, at the toolbar's end (R-3.6.50, R-3.6.101). */
const toolbar = () => screen.getByRole("toolbar", { name: en["format.toolbar"] });
const toolbarOutline = () => within(toolbar()).getByRole("button", { name: en["outline.title"] });

describe("R-3.6.101: the outline in the formatting toolbar", () => {
  it("is the toolbar's last button; it opens the headings, the current one marked and focused; a pick jumps and closes", async () => {
    const { editor } = await openNote();
    const buttons = within(toolbar()).getAllByRole("button");
    expect(buttons.at(-1)).toBe(toolbarOutline());
    const button = toolbarOutline();
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(button).not.toHaveAttribute("aria-controls");
    await userEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    const popover = present(document.getElementById(present(button.getAttribute("aria-controls"))));
    expect(toolbar().contains(popover)).toBe(true);
    const nav = within(popover).getByRole("navigation", { name: en["outline.title"] });
    expect(names(nav)).toEqual(["Website relaunch", "Tasks", "Open this week"]);
    const first = within(nav).getByRole("button", { name: "Website relaunch" });
    expect(first).toHaveAttribute("aria-current", "location");
    expect(first).toHaveFocus();
    // The arrows move in the list, not along the toolbar.
    await userEvent.keyboard("{ArrowDown}");
    expect(within(nav).getByRole("button", { name: "Tasks" })).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}{Enter}");
    expect(document.getElementById(popover.id)).toBeNull();
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(cursorLine(editor)).toBe(editor.state.doc.toString().split("\n").indexOf("## Open this week") + 1);
    expect(editor.hasFocus).toBe(true);
  });

  it("is reached with the toolbar's arrows and End; Escape closes it and returns focus; a press elsewhere closes it", async () => {
    await openNote();
    const buttons = within(toolbar()).getAllByRole("button");
    act(() => {
      present(buttons[0]).focus();
    });
    await userEvent.keyboard("{End}");
    expect(toolbarOutline()).toHaveFocus();
    expect(toolbarOutline().tabIndex).toBe(0);
    // Down opens it, as the heading menu opens.
    await userEvent.keyboard("{ArrowDown}");
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "true");
    await userEvent.keyboard("{Escape}");
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "false");
    expect(toolbarOutline()).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(present(buttons.at(-2))).toHaveFocus();
    await userEvent.click(toolbarOutline());
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "true");
    fireEvent.pointerDown(document.body);
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "false");
  });

  it("says when the note has no headings, and Escape closes it from the button", async () => {
    const { editor } = await openNote();
    await clearHeadings(editor);
    await userEvent.click(toolbarOutline());
    const popover = present(document.getElementById(present(toolbarOutline().getAttribute("aria-controls"))));
    expect(within(popover).getByText(en["outline.empty"])).toBeInTheDocument();
    act(() => {
      toolbarOutline().focus();
    });
    await userEvent.keyboard("{Escape}");
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "false");
  });

  it("with no headings, Escape closes it after a click opened it, the focus going back to the button", async () => {
    const { editor } = await openNote();
    await clearHeadings(editor);
    act(() => {
      editor.focus();
    });
    // A click keeps the focus in the text (the toolbar keeps the selection); the popover takes it.
    await userEvent.click(toolbarOutline());
    expect(toolbarPopover()).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "false");
    expect(toolbarOutline()).toHaveFocus();
  });

  it("with no headings, Escape closes it after Go to heading… opened it, the focus going back to the text", async () => {
    const { editor } = await openNote();
    await clearHeadings(editor);
    const popover = await goToHeadingFrom(editor);
    await waitFor(() => {
      expect(popover).toHaveFocus();
    });
    await escapeToText(editor);
  });

  it("closes when Tab takes the focus out of it", async () => {
    await openNote();
    await userEvent.click(toolbarOutline());
    await firstHeadingFocused(toolbarPopover());
    await userEvent.tab();
    expect(toolbarOutline()).toHaveAttribute("aria-expanded", "false");
  });

  it("opens from the one field's Go to heading…; Escape returns to the text", async () => {
    const { editor } = await openNote();
    const popover = await goToHeadingFrom(editor);
    await firstHeadingFocused(popover);
    await escapeToText(editor);
  });

  it("in source mode, Go to heading… opens the note bar's popover; Escape returns to the text", async () => {
    const { editor } = await openNote();
    await userEvent.click(screen.getByRole("button", { name: en["editor.raw"] }));
    await goToHeading();
    const popover = await waitFor(() => present(document.querySelector<HTMLElement>(".note__outline-popover")));
    await waitFor(() => {
      expect(within(popover).getByRole("button", { name: "Website relaunch" })).toHaveFocus();
    });
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector(".note__outline-popover")).toBeNull();
    expect(editor.hasFocus).toBe(true);
  });
});
