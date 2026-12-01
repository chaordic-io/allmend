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
    act(() => {
      editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: "Just text.\n" } });
    });
    await waitFor(() => {
      expect(within(sideOutline()).getByText(en["outline.empty"])).toBeInTheDocument();
    });
    expect(headingButtons(sideOutline())).toEqual([]);
  });

  it("opens from the note bar's Outline button as a popover: focus goes in, Escape closes it and returns focus", async () => {
    const { editor } = await openNote();
    const button = screen.getByRole("button", { name: en["outline.title"] });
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
