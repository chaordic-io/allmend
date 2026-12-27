// SPDX-License-Identifier: AGPL-3.0-or-later
// A title edit is saved with `edit_title` (it was `set_title`): its new `#Name` is read as capture
// reads it (docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md, R-3.7.15).
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, Op, PlainDate, ProjectSummary, VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { cssMedia, cssRule } from "../../test/css";
import { createDemoCore } from "../../test/demoData";
import { okResult, task, vaultSummary } from "../../test/fakeCore";
import { resizeWindow, scrolledIntoView } from "../../test/setup";
import { renderedDuring } from "../../test/reactCommits";
import { passTime, settle } from "../../test/settle";
import { dragData, expectNoMove } from "../../test/drag";
import { LINK_DRAG } from "../links/copyLink";
import { createFakePlatform, present, renderApp, rowOf } from "../../test/render";
import { TOAST_MS } from "../Toast";
import { addDays, localDate } from "./dates";
import { createIntl } from "react-intl";
import { formatDayHeading } from "../format";
import type { PdfDocument } from "../attachments/pdf";
import { REST_MS } from "./rest";

// pdf.js needs a worker and a canvas, which jsdom lacks (its own tests: attachments/pdf.test.ts).
vi.mock("../attachments/pdf", () => ({
  openPdf: (): Promise<PdfDocument> => Promise.resolve({ pages: 1, render: () => Promise.resolve(), destroy: () => undefined }),
}));

async function openToday() {
  const core = createDemoCore({ conflicts: false });
  const view = renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.today"] });
  return { ...view, core, list };
}

/** Today, its first task selected, with `p`'s project picker open. */
async function todayPicker() {
  const { core, list } = await openToday();
  list.focus();
  await userEvent.keyboard("p");
  return { core, dialog: screen.getByRole("dialog", { name: en["task.triageTitle"] }) };
}

/** Today at a phone's width, where the press hold applies (R-3.6.154): the list, its rows, and each row's `.task`. */
async function openNarrowToday() {
  resizeWindow(390);
  const { list } = await openToday();
  const rows = () => within(list).getAllByRole("treeitem");
  const taskOf = (i: number) => present(rows()[i]?.querySelector(".task"));
  return { list, rows, taskOf };
}

/**
 * The row's "Details" action: a click on the title edits it in place now, so the panel opens from
 * the action or the meta line (docs/proposals/projects-tasks-notes-ux.md §3 "Row hover and focus
 * actions", accepted 2026-11-27).
 */
const details = (title: string) => en["task.openDetails"].replace("{title}", title);
/** A group heading's own text, without its "Add task" button. */
const headingOf = (el: Element) => el.querySelector(".task-group__title")?.textContent;

/** A catalogue text with its placeholders filled. */
const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);

const lastOps = (core: { applied: { ops: readonly Op[] }[] }) => core.applied.at(-1)?.ops ?? [];

/** A drag's data as a browser keeps it: what `setData` sets is listed in `types`. */

describe("R-3.6.30: grouped lists", () => {
  it("head Upcoming's overdue tasks as overdue, above the days to come", async () => {
    window.location.hash = "#/upcoming";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    const list = await screen.findByRole("tree", { name: en["nav.upcoming"] });
    const items = within(list).getAllByRole("presentation", { hidden: false });
    const headings = items.filter((el) => el.classList.contains("task-group")).map(headingOf);
    expect(headings[0]).toBe(en["tasks.group.overdue"]);
    // Every day from today is headed, days without tasks too (product owner, 2026-12-18; decision
    // 2026-12-18-upcoming-shows-every-day-from-today-days-without-tasks-too; before it only days with tasks were): Today
    // and Tomorrow by name, later days by weekday and date through Intl, one after another.
    expect(headings[1]).toBe(en["tasks.group.today"]);
    expect(headings[2]).toBe(en["tasks.group.tomorrow"]);
    const intl = createIntl({ locale: "en-US", messages: {} });
    const now = localDate(new Date());
    headings.slice(3).forEach((text, i) => {
      expect(text).toBe(formatDayHeading(intl, addDays(now, i + 2)));
    });
    const groups = items.filter((el) => el.classList.contains("task-group"));
    // Today has no task in the demo: its heading is an empty day's; the day in three days has one.
    expect(groups[1]).toHaveClass("task-group--empty");
    expect(groups[4]).not.toHaveClass("task-group--empty");
    const overdue = present(items.find((el) => el.classList.contains("task-group") && headingOf(el) === en["tasks.group.overdue"]));
    expect(overdue).toHaveClass("task-group--overdue");
    // The overdue task comes first and is still an option the keys act on.
    expect(within(list).getAllByRole("treeitem")[0]).toHaveTextContent("Renew the domain");
  });

  it("head Today's tasks by project title, then the ones with no project", async () => {
    const { list } = await openToday();
    const groups = [...list.querySelectorAll(".task-group")];
    expect(groups.map(headingOf)).toEqual(["Website relaunch", en["tasks.group.noProject"]]);
    expect(groups[0]).toHaveClass("task-group--project");
    expect(groups[1]).toHaveClass("task-group--noProject");
    // Headings are not options: the four tasks stay the listbox's only options.
    expect(within(list).getAllByRole("treeitem")).toHaveLength(4);
    expect(groups.every((el) => el.getAttribute("role") === "presentation")).toBe(true);
  });

  it("show no headings in a list that is not grouped", async () => {
    // The project page lists its tasks with no `group:` line (TaskQuery::Project).
    window.location.hash = "#/projects/website?vault=v-personal";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByText("Pick a CMS")).toBeInTheDocument();
    expect(document.querySelectorAll(".task-group")).toHaveLength(0);
  });
});

describe("R-3.6.13: task rows", () => {
  it("show the checkbox with priority colour, title with marks, due chip, place and assignee", async () => {
    const { list } = await openToday();
    const rows = within(list).getAllByRole("treeitem");
    expect(rows).toHaveLength(4);
    const first = present(rows[0]);
    expect(within(first).getByRole("checkbox", { name: "Complete “Pick a CMS #web”" })).toHaveClass("task__check--high");
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    expect(within(first).getByText("Priority: High")).toHaveClass("visually-hidden");
    expect(within(first).getByText("#web")).toHaveClass("mark-tag");
    expect(within(first).getByText("Website relaunch")).toBeInTheDocument();
    expect(first.querySelector(".chip--today")).not.toBeNull();
    const second = present(rows[1]);
    expect(second.querySelector(".chip--overdue")).not.toBeNull();
    expect(within(second).getByRole("img", { name: "Assigned to sam" })).toHaveTextContent("SA");
    expect(within(second).getByText("from Inbox")).toBeInTheDocument();
    const third = present(rows[2]);
    // The repeat mark is a chip with the rule in words, the next date in its tooltip (proposal §3 "Recurring tasks").
    const repeat = present(third.querySelector(".chip--repeat"));
    expect(repeat).toHaveTextContent("every Friday");
    expect(repeat.getAttribute("title")).toMatch(/^Repeats every Friday\. Next: /);
    expect(third.querySelector(".chip--due")?.textContent).toMatch(/4:00/);
  });

  it("R-3.6.47: keep their actions in the accessibility tree, named and ordered as on wide screens; focus moves into them", async () => {
    const { list } = await openToday();
    const row = present(within(list).getAllByRole("treeitem")[0]);
    const title = "Pick a CMS #web";
    const actions = within(present(row.querySelector<HTMLElement>(".task__actions"))).getAllByRole("button");
    expect(actions.map((button) => button.getAttribute("aria-label"))).toEqual([
      say("task.action.date", { title }),
      say("status.menu", { title }),
      say("task.action.priority", { title }),
      say("task.action.project", { title }),
      say("task.openDetails", { title }),
      say("task.action.more", { title }),
    ]);
    // The list stays one stop for Tab (R-3.6.14: its keys reach every action); focus moves into
    // an action, as a click or a menu's return does, and the action's keys work from there.
    for (const button of actions) expect(button).toHaveAttribute("tabindex", "-1");
    const priority = present(actions[2]);
    act(() => {
      priority.focus();
    });
    expect(priority).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(screen.getByRole("menu", { name: say("task.action.priority", { title }) })).toBeInTheDocument();
  });

  it("R-3.6.47: on narrow screens, hidden actions take no width; shown, a line of their own or over the row's end", () => {
    // jsdom lays nothing out: the rules are pinned (the layout is measured with Playwright at 390 px).
    const narrow = cssMedia("(max-width: 767px)", ".task__actions");
    expect(cssRule(".task", narrow)).toContain("flex-wrap: wrap;");
    // Hidden (no hover, focus or selection), the actions are out of the flow: the title gets the row.
    expect(cssRule(".task__actions", narrow)).toContain("position: absolute;");
    expect(cssRule(".task__actions")).toContain("visibility: hidden;");
    // Selected or focused, they take a line of their own below the meta line.
    const shown = cssRule(".task--selected .task__actions,\n.task:focus-within .task__actions", narrow);
    expect(shown).toContain("position: static;");
    expect(shown).toContain("flex-basis: 100%;");
    // Hovered alone, they stay over the row's end, on a fade of the row's background.
    expect(cssRule(".task:hover:not(.task--selected, :focus-within) .task__actions", narrow)).toContain("background: linear-gradient(to left, var(--bg)");
    // Touch screens show them always (R-3.6.47), each row's on a line of its own.
    const touch = cssRule(".task__actions", cssMedia("(max-width: 767px) and (hover: none)", ".task__actions"));
    expect(touch).toContain("position: static;");
    expect(touch).toContain("flex-basis: 100%;");
  });

  // Regression (2026-11-29): below 768 px a click on the row below the selected one, or on a row
  // after a dialog had closed, was lost: selection and focus moved on mousedown, the old row's line
  // of actions went (or the pressed row's appeared) and the rows shifted under the pointer before
  // mouseup. Now each row keeps its layout while the pointer is down (./pressHold.ts).
  it("R-3.6.47: while the pointer is down, each row keeps the layout it had; it changes only after the click", async () => {
    const { list, rows, taskOf } = await openNarrowToday();
    const titleOf = (i: number) => present(rows()[i]?.querySelector(".task__title-text"));
    act(() => {
      list.focus();
    });
    expect(taskOf(0)).toHaveClass("task--selected");
    // Down on the next row's title: it is selected, but row 0 keeps its line and row 1 its place.
    fireEvent.mouseDown(titleOf(1));
    expect(taskOf(1)).toHaveClass("task--selected");
    expect(taskOf(0)).not.toHaveClass("task--selected");
    expect(taskOf(0)).toHaveClass("task--hold-line");
    expect(taskOf(1)).toHaveClass("task--hold-off");
    expect(taskOf(2)).toHaveClass("task--hold-off");
    // Up and the click: the layout still holds when the click arrives, and the click edits row 1.
    fireEvent.mouseUp(titleOf(1));
    expect(taskOf(0)).toHaveClass("task--hold-line");
    fireEvent.click(titleOf(1));
    // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
    expect(await within(list).findByRole("combobox", { name: en["task.editTitle"] })).toBeInTheDocument();
    // Then the rows follow selection and focus.
    await waitFor(() => {
      expect(list.querySelector(".task--hold-line, .task--hold-off")).toBeNull();
    });
  });

  it("R-3.6.47: after a dialog returns focus to a row's button, that row keeps its line while the pointer is down on another", async () => {
    const { list, rows, taskOf } = await openNarrowToday();
    const row1 = present(rows()[1]);
    const title = present(row1.querySelector(".task__title-text")).textContent;
    await userEvent.click(within(row1).getByRole("button", { name: say("task.action.date", { title }) }));
    await userEvent.keyboard("{Escape}");
    // The dialog closed; focus is back in row 1 (its line shown by focus as well as selection).
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(row1.contains(document.activeElement)).toBe(true);
    // Down on row 2: row 1 holds its line, row 2 its place, until the click has landed.
    fireEvent.mouseDown(present(rows()[2]?.querySelector(".task__title-text")));
    // The mousedown's default action moves focus from the row's button to the list (fireEvent
    // does not, so the test does). Regression: that button's blur ended the hold before mouseup.
    act(() => {
      list.focus();
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(taskOf(1)).toHaveClass("task--hold-line");
    expect(taskOf(2)).toHaveClass("task--hold-off");
    fireEvent.mouseUp(present(rows()[2]));
    fireEvent.click(present(rows()[2]?.querySelector(".task__title-text")));
    // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
    expect(await within(list).findByRole("combobox", { name: en["task.editTitle"] })).toBeInTheDocument();
    await waitFor(() => {
      expect(list.querySelector(".task--hold-line, .task--hold-off")).toBeNull();
    });
  });

  it("R-3.6.47: the held layout is the narrow one, and only where a pointer hovers (touch screens show every line always)", () => {
    const held = cssMedia("(max-width: 767px) and (hover: hover)", ".task-list .task.task--hold-line .task__actions");
    const line = cssRule(".task-list .task.task--hold-line .task__actions", held);
    expect(line).toContain("position: static;");
    expect(line).toContain("flex-basis: 100%;");
    expect(line).toContain("visibility: visible;");
    expect(cssRule(".task-list .task.task--hold-off .task__actions", held)).toContain("position: absolute;");
  });

  it("show a link in the title by its target, without brackets", async () => {
    window.location.hash = "#/inbox";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    // In the list: the sidebar's notes tree has a "Landing page" too (R-3.6.41).
    // R-3.6.96 (decision 2026-11-30-linking-is-made-friendlier-…): the link is a chip as in the
    // editor, its text in the chip's text part.
    const text = await within(await screen.findByRole("main")).findByText("Landing page");
    expect(text).toHaveClass("cm-link-chip__text");
    expect(text.closest(".mark-link")).toHaveClass("cm-link-chip");
  });
});

describe("R-3.6.14: keyboard", () => {
  it("moves with j and k, and acts on the selected row", async () => {
    const { core, list } = await openToday();
    list.focus();
    const today = localDate(new Date());
    const selected = () => within(list).getAllByRole("treeitem").findIndex((o) => o.getAttribute("aria-selected") === "true");
    expect(selected()).toBe(0);
    await userEvent.keyboard("jj");
    expect(selected()).toBe(2);
    await userEvent.keyboard("k");
    expect(selected()).toBe(1);
    await userEvent.keyboard("{ArrowDown}{ArrowUp}");
    expect(selected()).toBe(1);
    await userEvent.keyboard("t");
    expect(lastOps(core)).toEqual([{ kind: "set_due", task: expect.objectContaining({ line: core.data.tasks["today"]?.[1]?.line }) as unknown, due: today }]);
    await userEvent.keyboard("m");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: addDays(today, 1) });
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    // R-3.6.59: 3 sets Low; 2 on a task of Medium priority clears it. The row shows each write at
    // once (R-3.6.154, assumed 2026-12-04, not confirmed): Low after 3, so 2 sets Medium, and 2
    // again clears it (the fake core keeps answering with the row as it was).
    await userEvent.keyboard("3");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "low" });
    await userEvent.keyboard("2");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "medium" });
    await userEvent.keyboard("2");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: null });
    await userEvent.keyboard("kkkk");
    expect(selected()).toBe(0);
    await userEvent.keyboard("jjjjjj");
    expect(selected()).toBe(3);
  });

  it("x completes, with an Undo toast", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("x");
    expect(lastOps(core)[0]).toMatchObject({ kind: "complete" });
    expect(await screen.findByText(en["task.completed"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    expect(core.undone).toEqual(["c-applied"]);
  });

  it("e edits the title in place; Enter saves and Escape cancels", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("e");
    // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
    const field = screen.getByRole("combobox", { name: en["task.editTitle"] });
    expect(field).toHaveFocus();
    // Typing in the field never triggers list keys or app shortcuts.
    await userEvent.clear(field);
    await userEvent.type(field, "Pick a CMS today{Enter}");
    expect(lastOps(core)[0]).toMatchObject({ kind: "edit_title", title: "Pick a CMS today" });
    list.focus();
    await userEvent.keyboard("e");
    await userEvent.keyboard("{Escape}");
    // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
    expect(screen.queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    expect(core.applied).toHaveLength(1);
  });

  it("R-3.7.15: a title whose project can't be read saves nothing, says why and keeps the box", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("e");
    const field = screen.getByRole("combobox", { name: en["task.editTitle"] });
    core.failNext("titleProject", new CoreError("io", "the index can't be read"));
    await userEvent.type(field, " #Errands{Enter}");
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Create project “Errands”?" })).toBeNull();
    expect(screen.getByRole("combobox", { name: en["task.editTitle"] })).toHaveValue("Pick a CMS #web #Errands");
    expect(core.applied).toHaveLength(0);
  });

  it("R-3.7.15: a new #Name typed into the title asks Create project first; Yes, No and Cancel", async () => {
    // Owner, 2026-12-26 ("I tried both. Neither had effect."): a title edit reads its new `#Name`
    // as capture does (docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md).
    const { core, list } = await openToday();
    const edit = async (title: string) => {
      list.focus();
      await userEvent.keyboard("e");
      const field = screen.getByRole("combobox", { name: en["task.editTitle"] });
      await userEvent.clear(field);
      await userEvent.type(field, `${title}{Enter}`);
      return field;
    };
    const field = await edit("Pick a CMS #web #Errands");
    const asked = await screen.findByRole("dialog", { name: "Create project “Errands”?" });
    expect(core.titlesPreviewed.at(-1)?.title).toBe("Pick a CMS #web #Errands");
    expect(core.applied).toHaveLength(0);
    // Cancel saves nothing and keeps the edit open with what was typed.
    await userEvent.click(within(asked).getByRole("button", { name: en["capture.cancel"] }));
    expect(core.applied).toHaveLength(0);
    expect(field).toHaveValue("Pick a CMS #web #Errands");
    await userEvent.type(field, "{Enter}");
    await userEvent.click(within(await screen.findByRole("dialog", { name: "Create project “Errands”?" })).getByRole("button", { name: en["project.createYes"] }));
    await waitFor(() => {
      expect(lastOps(core)[0]).toEqual({ kind: "edit_title", task: expect.anything() as unknown, title: "Pick a CMS #web #Errands", unknown_project: "create" });
    });
    // No: saved without the project.
    await edit("Pick a CMS #web #Chores");
    await userEvent.click(within(await screen.findByRole("dialog", { name: "Create project “Chores”?" })).getByRole("button", { name: en["project.createNo"] }));
    await waitFor(() => {
      expect(lastOps(core)[0]).toMatchObject({ kind: "edit_title", title: "Pick a CMS #web #Chores", unknown_project: "drop" });
    });
    // An existing project, or a tag the task has, asks nothing.
    await edit("Pick a CMS #web #Garden");
    await waitFor(() => {
      expect(lastOps(core)[0]).toEqual({ kind: "edit_title", task: expect.anything() as unknown, title: "Pick a CMS #web #Garden" });
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("d picks a due date or clears it", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("d");
    const dialog = screen.getByRole("dialog", { name: en["task.dueTitle"] });
    fireEvent.change(within(dialog).getByLabelText(en["task.due"]), { target: { value: "2026-12-24" } });
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueSave"] }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: "2026-12-24" });
    list.focus();
    await userEvent.keyboard("d");
    await userEvent.click(screen.getByRole("button", { name: en["task.dueClear"] }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: null });
  });

  describe("the d dialog's date field and grid (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md)", () => {
    const dueDialog = () => screen.getByRole("dialog", { name: en["task.dueTitle"] });
    const dayLabel = (date: string) =>
      new Intl.DateTimeFormat("en-US", { timeZone: "UTC", weekday: "long", day: "numeric", month: "long", year: "numeric" }).format(
        new Date(`${date}T00:00:00Z`),
      );

    it("closes on Escape from the date field, writing nothing, and keeps Shift+Tab inside", async () => {
      // Regression: the field kept Escape and Tab from the dialog, so it stayed open and the
      // focus left it (R-3.6.14).
      const { core, list } = await openToday();
      list.focus();
      await userEvent.keyboard("d");
      const field = within(dueDialog()).getByLabelText(en["task.due"]);
      expect(field).toHaveFocus();
      await userEvent.tab({ shift: true });
      expect(within(dueDialog()).getByRole("button", { name: en["task.dueSave"] })).toHaveFocus();
      field.focus();
      await userEvent.keyboard("{Escape}");
      expect(screen.queryByRole("dialog", { name: en["task.dueTitle"] })).toBeNull();
      expect(core.applied).toHaveLength(0);
    });

    it("saves a day picked in the grid at once, and a typed date on Enter, once", async () => {
      const { core, list } = await openToday();
      list.focus();
      await userEvent.keyboard("d");
      const today = localDate(new Date());
      const day = `${today.slice(0, 8)}${today.endsWith("-15") ? "16" : "15"}`;
      await userEvent.click(within(dueDialog()).getByRole("gridcell", { name: dayLabel(day) }));
      expect(screen.queryByRole("dialog", { name: en["task.dueTitle"] })).toBeNull();
      expect(core.applied).toHaveLength(1);
      expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: day });
      list.focus();
      await userEvent.keyboard("d");
      const field = within(dueDialog()).getByLabelText(en["task.due"]);
      fireEvent.change(field, { target: { value: "12/24/2026" } });
      fireEvent.keyDown(field, { key: "Enter" });
      await act(() => Promise.resolve());
      expect(screen.queryByRole("dialog", { name: en["task.dueTitle"] })).toBeNull();
      expect(core.applied).toHaveLength(2);
      expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: "2026-12-24" });
    });

    it("saves nothing while the field holds text that isn't a date", async () => {
      // Regression: Save closed the dialog, or wrote the last date read, beside the hint.
      const { core, list } = await openToday();
      list.focus();
      await userEvent.keyboard("d");
      const field = within(dueDialog()).getByLabelText(en["task.due"]);
      fireEvent.change(field, { target: { value: "12/24/2026" } });
      fireEvent.blur(field);
      for (const text of ["31/11/2026", "soon"]) {
        field.focus();
        fireEvent.change(field, { target: { value: text } });
        await userEvent.click(within(dueDialog()).getByRole("button", { name: en["task.dueSave"] }));
        expect(within(dueDialog()).getByRole("alert")).toBeInTheDocument();
      }
      expect(core.applied).toHaveLength(0);
    });

    it("starts the grid's weeks on the task's vault's week_start (R-3.3.4)", async () => {
      const core = createDemoCore({ conflicts: false });
      core.data.vaults = core.data.vaults.map((v) => ({ ...v, week_start: "sunday" }));
      renderApp({ core });
      const list = await screen.findByRole("tree", { name: en["nav.today"] });
      list.focus();
      await userEvent.keyboard("d");
      expect(within(dueDialog()).getAllByRole("columnheader")[0]).toHaveAttribute("abbr", "Sunday");
    });
  });

  it("Save with the date unchanged writes nothing, also for a task with a time or no date", async () => {
    // R-3.6.14 (docs/decisions/2026-11-27-rescheduling-a-task-keeps-its-due-time.md)
    const { core, list } = await openToday();
    list.focus();
    const saveUnchanged = async () => {
      await userEvent.keyboard("d");
      const dialog = screen.getByRole("dialog", { name: en["task.dueTitle"] });
      await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueSave"] }));
      expect(screen.queryByRole("dialog", { name: en["task.dueTitle"] })).toBeNull();
      list.focus();
    };
    // "Pick a CMS" (due today), then "Weekly review" (due today at 16:00).
    await saveUnchanged();
    await userEvent.keyboard("jj");
    await saveUnchanged();
    expect(core.applied).toHaveLength(0);
    window.location.hash = "#/inbox";
    const inbox = await screen.findByRole("tree", { name: en["nav.inbox"] });
    inbox.focus();
    await userEvent.keyboard("d");
    const dialog = screen.getByRole("dialog", { name: en["task.dueTitle"] });
    expect(within(dialog).getByLabelText(en["task.due"])).toHaveValue("");
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.dueSave"] }));
    expect(screen.queryByRole("dialog", { name: en["task.dueTitle"] })).toBeNull();
    expect(core.applied).toHaveLength(0);
  });

  it("a key move past either end scrolls nothing, then or later", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("k");
    await userEvent.keyboard("jjj");
    scrolledIntoView.length = 0;
    // On the last row: `j` moves nothing.
    await userEvent.keyboard("j");
    // A sync shifts every line, so the selected row's key changes without a key press.
    const today = core.data.tasks["today"] ?? [];
    core.data.tasks["today"] = today.map((r) => ({ ...r, line: r.line + 1 }));
    act(() => {
      core.emit({ kind: "vaultChanged", vault: present(today[0]).vault, paths: [present(today[0]).path] });
    });
    await waitFor(() => {
      expect(list.getAttribute("aria-activedescendant")).toContain(String(present(today.at(-1)).line + 1));
    });
    expect(scrolledIntoView).toEqual([]);
  });

  it("p triages into a project (06 'Triage')", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("p");
    const dialog = screen.getByRole("dialog", { name: en["task.triageTitle"] });
    await userEvent.type(within(dialog).getByRole("textbox"), "gard");
    expect(within(dialog).queryByRole("button", { name: "Website relaunch" })).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: "Garden" }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_project", project: "garden" });
    list.focus();
    await userEvent.keyboard("p");
    await userEvent.type(screen.getByRole("textbox", { name: en["task.triageFilter"] }), "zzz");
    expect(screen.getByText(en["task.triageEmpty"])).toBeInTheDocument();
  });

  it("p offers No project, which takes the task out of its project (proposal open-vaults-and-unknown-projects §3)", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("p");
    const dialog = screen.getByRole("dialog", { name: en["task.triageTitle"] });
    // The selected task is in Website relaunch: No project comes first, and goes once text is typed.
    const options = within(dialog).getAllByRole("button");
    expect(options[0]).toHaveTextContent(en["task.noProject"]);
    await userEvent.type(within(dialog).getByRole("textbox"), "g");
    expect(within(dialog).queryByRole("button", { name: en["task.noProject"] })).toBeNull();
    await userEvent.clear(within(dialog).getByRole("textbox"));
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.noProject"] }));
    expect(lastOps(core)).toEqual([{ kind: "clear_project", task: expect.objectContaining({ path: "projects/Website relaunch/index.md" }) as unknown }]);
    expect(screen.queryByRole("dialog", { name: en["task.triageTitle"] })).toBeNull();
  });

  it("p's No project for a subtask in its parent's project says why it is refused (R-3.7.15)", async () => {
    const { core, dialog } = await todayPicker();
    core.failNext("applyOps", new CoreError("invalid", "a subtask belongs to its parent task's project", "task", { kind: "parentsProject" }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["task.noProject"] }));
    expect(await screen.findByText(en["error.parentsProject"])).toBeInTheDocument();
  });

  it("p offers Create “text” for a name no project has: a top-level project, then the task is set to it", async () => {
    const { core, list } = await openToday();
    list.focus();
    await userEvent.keyboard("p");
    const dialog = screen.getByRole("dialog", { name: en["task.triageTitle"] });
    const field = within(dialog).getByRole("textbox");
    // A name a project has, in any letter case, offers no Create.
    await userEvent.type(field, "garden");
    expect(within(dialog).queryByRole("button", { name: "Create “garden”" })).toBeNull();
    await userEvent.clear(field);
    await userEvent.type(field, "Errands");
    await userEvent.click(await within(dialog).findByRole("button", { name: "Create “Errands”" }));
    await waitFor(() => {
      expect(lastOps(core)[0]).toMatchObject({ kind: "set_project", project: "errands" });
    });
    expect(core.applied.some((a) => a.ops.some((op) => op.kind === "create_project" && op.name === "Errands" && op.folder === ""))).toBe(true);
  });

  /** Today's p picker over the demo vault, its Website project changed by `change`. */
  const websitePicker = async (change: Partial<ProjectSummary>) => {
    const core = createDemoCore({ conflicts: false });
    core.data.projects = core.data.projects.map((p) => (p.key === "website" ? { ...p, ...change } : p));
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    list.focus();
    await userEvent.keyboard("p");
    const dialog = screen.getByRole("dialog", { name: en["task.triageTitle"] });
    return { core, dialog, field: within(dialog).getByRole("textbox") };
  };

  it("p offers no Create for text naming a project by its key or folder name (R-3.7.15)", async () => {
    // A folder named otherwise than the title: its name names the project too.
    const { core, dialog, field } = await websitePicker({ folder: "projects/Relaunch" });
    for (const typed of ["website", "WEBSITE", "relaunch", "Rélaunch"]) {
      await userEvent.clear(field);
      await userEvent.type(field, typed);
      expect(within(dialog).queryByRole("button", { name: `Create “${typed}”` })).toBeNull();
    }
    expect(core.applied).toHaveLength(0);
  });

  it("p lists the project its text names by a key or folder name not in its title (R-3.7.15)", async () => {
    const { core, dialog, field } = await websitePicker({ key: "acme", folder: "projects/Portal" });
    const title = core.data.projects.find((p) => p.key === "acme")?.title ?? "";
    for (const typed of ["acme", "Portal"]) {
      await userEvent.clear(field);
      await userEvent.type(field, typed);
      expect(within(dialog).getByRole("button", { name: title })).toBeInTheDocument();
      expect(within(dialog).queryByRole("button", { name: `Create “${typed}”` })).toBeNull();
    }
  });

  it("p's Create that fails says why and offers Create again, with no project set", async () => {
    const { core, dialog } = await todayPicker();
    await userEvent.type(within(dialog).getByRole("textbox"), "Errands");
    core.failNext("applyOps", new CoreError("invalid", "read-only", undefined, { kind: "readOnly", path: "Errands/index.md" }));
    await userEvent.click(within(dialog).getByRole("button", { name: "Create “Errands”" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["error.readOnly"].replace("{path}", "Errands/index.md"));
    expect(within(dialog).getByRole("button", { name: "Create “Errands”" })).toBeEnabled();
    expect(core.applied.flatMap((a) => a.ops).some((op) => op.kind === "set_project")).toBe(false);
  });

  it("o opens the source note at the task's line", async () => {
    const { list } = await openToday();
    list.focus();
    await userEvent.keyboard("o");
    // The demo project's tasks are in its folder's index.md (R-3.1.36,
    // docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
    expect(window.location.hash).toBe("#/notes/projects/Website%20relaunch/index.md?line=5");
  });

  it("Enter opens the detail panel", async () => {
    const { list } = await openToday();
    list.focus();
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByRole("heading", { level: 2, name: "Pick a CMS #web" })).toBeInTheDocument();
  });
});

describe("R-3.6.15: completing", () => {
  it("a recurring task says when it comes next", async () => {
    const { core } = await openToday();
    const recurring = screen.getByRole("checkbox", { name: "Complete “Weekly review”" });
    await userEvent.click(recurring);
    expect(await screen.findByText(/^Task completed\. Next: /)).toBeInTheDocument();
    expect(lastOps(core)[0]).toMatchObject({ kind: "complete" });
  });

  it("reopens a done task, without a toast", async () => {
    const core = createDemoCore({ conflicts: false });
    const today = core.data.tasks["today"] ?? [];
    core.data.tasks["today"] = today.map((r, i) => (i === 0 ? { ...r, status: "done" } : r));
    renderApp({ core });
    // A done task shows with "All" (or "Done"), not in "To do" (R-3.6.45).
    await userEvent.click(within(await screen.findByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    await userEvent.click(await screen.findByRole("checkbox", { name: "Reopen “Pick a CMS #web”" }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "reopen" });
    expect(screen.queryByRole("button", { name: en["toast.undo"] })).toBeNull();
  });

  it("says why when the core refuses, and the toast goes away by itself", async () => {
    const { core } = await openToday();
    await settle();
    vi.useFakeTimers();
    try {
      core.failNext("applyOps", new CoreError("conflict"));
      fireEvent.click(screen.getByRole("checkbox", { name: "Complete “Water the plants”" }));
      await passTime(0);
      expect(screen.getByText(en["error.conflict"])).toBeInTheDocument();
      await passTime(TOAST_MS - 10);
      expect(screen.getByText(en["error.conflict"])).toBeInTheDocument();
      await passTime(20);
      expect(screen.queryByText(en["error.conflict"])).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("an undo the core refuses is reported", async () => {
    const { core } = await openToday();
    await userEvent.click(screen.getByRole("checkbox", { name: "Complete “Water the plants”" }));
    core.failNext("undo", new CoreError("conflict"));
    await userEvent.click(await screen.findByRole("button", { name: en["toast.undo"] }));
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
  });

  it("offers no undo when the core recorded no change", async () => {
    const { core } = await openToday();
    core.result = () => okResult({ change: null });
    await userEvent.click(screen.getByRole("checkbox", { name: "Complete “Water the plants”" }));
    expect(await screen.findByText(en["task.completed"])).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["toast.undo"] })).toBeNull();
  });
});

describe("R-3.6.16: drag to reorder", () => {
  // Only lists in file order offer the drag (docs/decisions/2026-11-27-drag-to-reorder-only-in-task-lists-that-show-file-order.md):
  // these tests drag on the project page, which lists its tasks with no `sort:` or `group:` line.
  async function openProject(core = createDemoCore({ conflicts: false })) {
    window.location.hash = "#/projects/website?vault=v-personal";
    renderApp({ core });
    await screen.findByText("Pick a CMS");
    const list = screen.getAllByRole("tree").find((l) => within(l).queryByText("Pick a CMS") !== null);
    return { core, list: present(list) };
  }

  it("moves the dragged task before the one it is dropped on, in that task's note", async () => {
    const { core, list } = await openProject();
    const rows = within(list).getAllByRole("treeitem");
    const first = present(rows[0]);
    const last = present(rows.at(-1));
    const listed = core.data.tasks["project:website"] ?? [];
    const data = dragData();
    expect(first).toHaveAttribute("draggable", "true");
    fireEvent.dragStart(last, { dataTransfer: data });
    fireEvent.dragOver(first, { dataTransfer: data });
    await act(async () => {
      fireEvent.drop(first, { dataTransfer: data });
      await Promise.resolve();
    });
    fireEvent.dragEnd(last);
    const ops = lastOps(core);
    const target = present(listed[0]);
    expect(ops[0]).toMatchObject({ kind: "move", task: { line: listed.at(-1)?.line }, before: { line: target.line, path: target.path }, note: target.path });
    // Dropping on itself does nothing.
    fireEvent.dragStart(first, { dataTransfer: data });
    fireEvent.drop(first, { dataTransfer: data });
    expect(core.applied).toHaveLength(1);
  });

  it("offers no drop on a task of another vault (a task moves only within its vault)", async () => {
    const core = createDemoCore({ conflicts: false });
    const mine = core.data.tasks["project:website"] ?? [];
    const first = present(mine[0]);
    core.data.tasks["project:website"] = [...mine, { ...first, vault: "v-team" as VaultId, title: "Team task", line: 40, id: null }];
    window.location.hash = "#/projects/website";
    renderApp({ core });
    const team = (await screen.findByText("Team task")).closest<HTMLElement>("[role=treeitem]");
    const list = present(team?.closest<HTMLElement>("[role=tree]") ?? undefined);
    const rows = within(list).getAllByRole("treeitem");
    const own = present(rows[1]);
    const data = dragData();
    fireEvent.dragStart(own, { dataTransfer: data });
    expect(team).not.toHaveClass("task-drop");
    // A drop the browser was not offered is still refused.
    await act(async () => {
      fireEvent.drop(present(team ?? undefined), { dataTransfer: data });
      await Promise.resolve();
    });
    expect(core.applied).toHaveLength(0);
    // A row of the same vault is still a target.
    expect(present(rows[0])).toHaveClass("task-drop");
  });

  it("never moves a task on a drop that is not the list's own drag", async () => {
    // A file or a text selection dragged in from outside, while the list still remembers a drag
    // whose end it never heard (R-3.6.16).
    const { core, list } = await openProject();
    const rows = within(list).getAllByRole("treeitem");
    fireEvent.dragStart(present(rows.at(-1)), { dataTransfer: dragData() });
    const outside = dragData(["Files"]);
    const over = fireEvent.dragOver(present(rows[0]), { dataTransfer: outside });
    expect(over).toBe(true);
    await act(async () => {
      fireEvent.drop(present(rows[0]), { dataTransfer: outside });
      await Promise.resolve();
    });
    expect(core.applied).toHaveLength(0);
    // The remembered drag is dropped with it: no row is offered as a target any more.
    expect(present(rows[0])).not.toHaveClass("task-drop");
  });

  it("keeps the dragged row rendered while a scroll takes it out of a long list's window", async () => {
    const core = createDemoCore({ conflicts: false });
    const first = present(core.data.tasks["project:website"]?.[0]);
    core.data.tasks["project:website"] = Array.from({ length: 1000 }, (_, i) => ({ ...first, title: `Step ${String(i)}`, title_marks: [], line: i + 3, id: null }));
    window.location.hash = "#/projects/website?vault=v-personal";
    renderApp({ core });
    const list = present((await screen.findByText("Step 0")).closest<HTMLElement>("[role=tree]") ?? undefined);
    const source = present(within(list).getByText("Step 1").closest<HTMLElement>("[role=treeitem]") ?? undefined);
    const data = dragData();
    fireEvent.dragStart(source, { dataTransfer: data });
    vi.spyOn(list, "getBoundingClientRect").mockReturnValue(DOMRect.fromRect({ x: 0, y: -(500 * 58), width: 600, height: 60_000 }));
    act(() => {
      fireEvent.scroll(window);
    });
    expect(within(list).queryByText("Step 3")).toBeNull();
    expect(source).toBeInTheDocument();
    // So its end reaches the list, and a later outside drop finds no drag to apply.
    fireEvent.dragEnd(source);
    const target = present(within(list).getByText("Step 500").closest<HTMLElement>("[role=treeitem]") ?? undefined);
    expect(target).not.toHaveClass("task-drop");
    await act(async () => {
      fireEvent.drop(target, { dataTransfer: data });
      await Promise.resolve();
    });
    expect(core.applied).toHaveLength(0);
  });

  it("a row of a list that moves it (or reschedules it, in Upcoming) carries its link too: dropped on a note's text it links (R-3.6.100)", async () => {
    const { list } = await openProject();
    const expectLinkAndMove = (row: HTMLElement) => {
      const data = dragData();
      fireEvent.dragStart(row, { dataTransfer: data });
      expect(data.effectAllowed).toBe("linkMove");
      expect(data.types).toEqual(expect.arrayContaining([LINK_DRAG, "application/x-vault-task"]));
      fireEvent.dragEnd(row);
    };
    expectLinkAndMove(present(within(list).getAllByRole("treeitem")[0]));
    // The project page's loads land inside act before it is unmounted, and Upcoming's below
    // before the test ends: one that landed in the gap before the shared afterEach's settle logged
    // an act warning (failed the full gate on 2026-12-03, once in about 26 runs; not reproduced
    // in 40 runs of this file under load, so this follows setup.ts's settle pattern).
    await settle();
    cleanup();
    window.location.hash = "#/upcoming";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    const upcoming = await screen.findByRole("tree", { name: en["nav.upcoming"] });
    expectLinkAndMove(present(within(upcoming).getAllByRole("treeitem")[0]));
    await settle();
  });

  it("is not offered in a sorted or grouped list, where a drop would change nothing the user sees", async () => {
    // Regression: in Upcoming (sort: due, p; group: due) a drop moved the line in the file, and the
    // list put the task back in date order.
    const { core, list } = await openToday();
    const rows = within(list).getAllByRole("treeitem");
    const [first, , third] = rows as [HTMLElement, HTMLElement, HTMLElement];
    for (const row of rows) expectNoMove(row);
    const data = dragData();
    fireEvent.dragStart(third, { dataTransfer: data });
    expect(first).not.toHaveClass("task-drop");
    await act(async () => {
      fireEvent.drop(first, { dataTransfer: data });
      await Promise.resolve();
    });
    expect(core.applied).toHaveLength(0);
  });

  it("is not offered in a list the core sorted, even when it is not grouped", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.sorts["project:website"] = ["title"];
    const { list } = await openProject(core);
    for (const row of within(list).getAllByRole("treeitem")) expectNoMove(row);
  });
});

describe("R-3.6.17: the task detail panel", () => {
  // Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list: the list is
  // "Attached", files and notes as cards.
  it("R-3.6.39: lists the task's attachments; a PDF opens in the viewer", async () => {
    const { core } = await openToday();
    const key = Object.keys(core.data.details).find((k) => core.data.details[k]?.task.title === "Pick a CMS #web");
    const detail = core.data.details[present(key)];
    core.data.details[present(key)] = { ...present(detail), attachments: ["attachments/cms comparison.pdf", "attachments/shortlist.csv"] as NotePath[] };
    core.data.files["attachments/cms comparison.pdf"] = new Uint8Array([0x25]);
    await userEvent.click(screen.getByRole("button", { name: details("Pick a CMS #web") }));
    const panel = await screen.findByRole("complementary", { name: "Pick a CMS #web" });
    expect(within(panel).getByRole("heading", { name: en["detail.attached"] })).toBeInTheDocument();
    expect(within(panel).getByRole("button", { name: "Open shortlist.csv" })).toBeInTheDocument();
    await userEvent.click(within(panel).getByRole("button", { name: "Open cms comparison.pdf" }));
    expect(await screen.findByRole("dialog", { name: "cms comparison.pdf" })).toBeInTheDocument();
  });

  it("R-3.6.39: shows no attachments section for a task without any", async () => {
    await openToday();
    await userEvent.click(screen.getByRole("button", { name: details("Pick a CMS #web") }));
    const panel = await screen.findByRole("complementary", { name: "Pick a CMS #web" });
    expect(within(panel).queryByRole("heading", { name: en["detail.attached"] })).toBeNull();
  });

  it("shows fields, description, subtasks, backlinks and history, and closes", async () => {
    const { core } = await openToday();
    await userEvent.click(screen.getByRole("button", { name: details("Pick a CMS #web") }));
    const panel = await screen.findByRole("complementary", { name: "Pick a CMS #web" });
    // The fields are controls now, each saving as it changes (proposal §3 "Editable detail panel", §Q9).
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    expect(within(panel).getByLabelText(en["detail.priority"])).toHaveValue("high");
    expect(within(panel).getByRole("button", { name: en["detail.changeProject"].replace("{project}", "Website relaunch") })).toHaveTextContent("Website relaunch");
    expect(within(panel).getByRole("link", { name: "Website relaunch, line 5" })).toHaveAttribute("href", "#/notes/projects/Website%20relaunch/index.md?line=5");
    expect(within(panel).getByText("Compare three options; agents may add notes here.")).toBeInTheDocument();
    expect(within(panel).getByText("Ask Sam which CMS the agency knows")).toBeInTheDocument();
    expect(within(panel).getByText(en["detail.noBacklinks"])).toBeInTheDocument();
    expect(within(panel).getByText("Edited Inbox.md")).toBeInTheDocument();
    await userEvent.click(within(panel).getByRole("checkbox", { name: "Complete “Ask Sam which CMS the agency knows”" }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "complete" });
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.close"] }));
    expect(screen.queryByRole("complementary", { name: "Pick a CMS #web" })).toBeNull();
  });

  it("promotes the task to a note and opens it", async () => {
    const { core } = await openToday();
    await userEvent.click(screen.getByRole("button", { name: details("Pick a CMS #web") }));
    await userEvent.click(await screen.findByRole("button", { name: en["detail.promote"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/projects/Website%20relaunch/index.md");
    });
    expect(lastOps(core)[0]).toMatchObject({ kind: "promote_to_note" });
  });

  it("shows other fields as none, assignees and backlinks when present, and errors in words", async () => {
    const { core, row, key, detail } = secondTodayRow();
    core.data.details[key] = {
      ...detail,
      history: [],
      backlinks: [{ vault: row.vault, path: row.path, title: "Daily", line: 2, excerpt: "about Bob", task: null }],
    };
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: details("Call Bob about the invoice") }));
    const panel = await screen.findByRole("complementary", { name: "Call Bob about the invoice" });
    expect(within(panel).getByRole("button", { name: en["detail.changeProject"].replace("{project}", en["detail.none"]) })).toHaveTextContent(en["detail.none"]);
    expect(within(panel).getByRole("button", { name: en["detail.removeAssignee"].replace("{name}", "@sam") })).toBeInTheDocument();
    expect(within(panel).getByRole("link", { name: "Daily" })).toBeInTheDocument();
    expect(within(panel).getByText(en["detail.noHistory"])).toBeInTheDocument();
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.close"] }));
    // A task the core can't find, however often it is asked: the pointer on the button asks ahead
    // too (R-3.6.154), and the panel's own ask must fail as well to be said in words.
    vi.spyOn(core, "getTask").mockRejectedValue(new CoreError("notFound"));
    await userEvent.click(screen.getByRole("button", { name: details("Water the plants") }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.notFound"]);
  });
});

/** A demo core, its second Today row, and that row's detail and key in the demo data. */
/** {@link secondTodayRow} without an `@id`: a panel follows it by its note and title (R-3.6.17). */
function secondTodayRowWithoutId() {
  const second = secondTodayRow();
  const row = { ...second.row, id: null };
  second.core.data.tasks["today"] = (second.core.data.tasks["today"] ?? []).map((r) => (r === second.row ? row : r));
  second.core.data.details[second.key] = { ...second.detail, task: row };
  return { ...second, row };
}

function secondTodayRow() {
  const core = createDemoCore({ conflicts: false });
  const row = core.data.tasks["today"]?.[1];
  if (row === undefined) throw new Error("demo row");
  const key = `${row.path}:${String(row.line)}`;
  const detail = core.data.details[key];
  if (detail === undefined) throw new Error("demo detail");
  return { core, row, key, detail };
}

describe("R-3.6.17: a panel open while lines shift", () => {
  it("follows its task to its new line, and never shows another task at the old one", async () => {
    const { core, row, key, detail } = secondTodayRow();
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: details(row.title) }));
    expect(await screen.findByRole("complementary", { name: row.title })).toBeInTheDocument();
    // A recurring task above completes: its next instance takes the old line, and this task moves
    // one line down; the list has not reloaded yet.
    const other = { ...row, id: null, title: "Weekly sync", line: row.line };
    core.data.details[key] = { ...detail, task: other };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: row.vault, paths: [row.path] });
    });
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.notFound"]);
    expect(screen.queryByRole("heading", { name: "Weekly sync" })).toBeNull();
    // The list reloads with the task one line down: the panel follows it there.
    const moved = { ...row, line: row.line + 1 };
    core.data.details[`${row.path}:${String(moved.line)}`] = { ...detail, task: moved };
    const today = core.data.tasks["today"] ?? [];
    core.data.tasks["today"] = today.map((r) => (r === row ? moved : r));
    act(() => {
      core.emit({ kind: "vaultChanged", vault: row.vault, paths: [row.path] });
    });
    expect(await screen.findByRole("complementary", { name: row.title })).toBeInTheDocument();
  });
});

/** Opens the task's panel, then renames the task from the list (e, type, Enter). */
async function renameFromItsPanel(core: ReturnType<typeof createDemoCore>, title: string, renamed: string) {
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.today"] });
  await userEvent.click(await screen.findByRole("button", { name: details(title) }));
  expect(await screen.findByRole("complementary", { name: title })).toBeInTheDocument();
  list.focus();
  await userEvent.keyboard("e");
  // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
  const field = screen.getByRole("combobox", { name: en["task.editTitle"] });
  await userEvent.clear(field);
  await userEvent.type(field, `${renamed}{Enter}`);
}

describe("R-3.6.17: a panel open while its task is renamed", () => {
  it("follows a task without an @id to its new title", async () => {
    const { core, row: demo, key, detail } = secondTodayRow();
    const row = { ...demo, id: null };
    core.data.tasks["today"] = (core.data.tasks["today"] ?? []).map((r) => (r === demo ? row : r));
    core.data.details[key] = { ...detail, task: row };
    // The core renames the task in its note: the list and the panel read the new title.
    const applyOps = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      const result = await applyOps(vault, ops);
      const op = ops[0];
      if (op?.kind === "edit_title") {
        const renamed = { ...row, title: op.title.trim() };
        core.data.tasks["today"] = (core.data.tasks["today"] ?? []).map((r) => (r === row ? renamed : r));
        core.data.details[key] = { ...detail, task: renamed };
      }
      return result;
    };
    await renameFromItsPanel(core, row.title, "Renamed task");
    expect(await screen.findByRole("complementary", { name: "Renamed task" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("R-3.6.17: a panel open while its title names a project", () => {
  it("follows the task into the project's note, by the title as written without its #Name (R-3.7.15)", async () => {
    const { core, row, detail } = secondTodayRowWithoutId();
    // As the core: `#Garden` names an existing project, so it is taken out of the title and the
    // task is moved into the project's note (triage, R-3.1.48); the result says where it is now.
    const moved = { ...row, path: "projects/Garden/index.md" as NotePath, line: 4, title: "Renamed task", project: { key: "garden", title: "Garden" } };
    const movedRef = { vault: moved.vault, path: moved.path, line: moved.line, id: null };
    const applyOps = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      const result = await applyOps(vault, ops);
      const op = ops[0];
      if (op?.kind !== "edit_title") return result;
      core.data.tasks["today"] = (core.data.tasks["today"] ?? []).map((r) => (r === row ? moved : r));
      core.data.details[`${moved.path}:${String(moved.line)}`] = { ...detail, task: moved };
      return { ...result, task: movedRef };
    };
    await renameFromItsPanel(core, row.title, "Renamed task #Garden");
    expect(await screen.findByRole("complementary", { name: "Renamed task" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("R-3.6.17: a panel opened while another task's rename is pending", () => {
  it("keeps its own title when the rename finishes", async () => {
    const { core, row: demo, key, detail } = secondTodayRow();
    const third = core.data.tasks["today"]?.[2];
    if (third === undefined) throw new Error("demo row");
    const thirdKey = `${third.path}:${String(third.line)}`;
    const thirdDetail = core.data.details[thirdKey];
    if (thirdDetail === undefined) throw new Error("demo detail");
    // Neither task has an @id: each panel follows its task by path and title.
    const row = { ...demo, id: null };
    const other = { ...third, id: null };
    core.data.tasks["today"] = (core.data.tasks["today"] ?? []).map((r) => (r === demo ? row : r === third ? other : r));
    core.data.details[key] = { ...detail, task: row };
    core.data.details[thirdKey] = { ...thirdDetail, task: other };
    // The rename's write is slow: it finishes only when the test lets it.
    let finish: () => void = () => undefined;
    const written = new Promise<void>((resolve) => {
      finish = resolve;
    });
    const applyOps = core.applyOps.bind(core);
    core.applyOps = async (vault, ops) => {
      const op = ops[0];
      if (op?.kind === "edit_title") await written;
      return applyOps(vault, ops);
    };
    await renameFromItsPanel(core, row.title, "Renamed task");
    // Before the write finishes, the other task's panel is opened.
    await userEvent.click(await screen.findByRole("button", { name: details(other.title) }));
    expect(await screen.findByRole("complementary", { name: other.title })).toBeInTheDocument();
    await act(async () => {
      finish();
      await written;
    });
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops[0]?.kind).toBe("edit_title");
    });
    expect(screen.getByRole("complementary", { name: other.title })).toBeInTheDocument();
    expect(screen.queryByRole("complementary", { name: "Renamed task" })).toBeNull();
  });
});

describe("06-ux All vaults: a task of the second open vault", () => {
  it("opens its source note in that vault, not in the first one", async () => {
    const core = createDemoCore({ conflicts: false });
    const [first] = core.data.vaults;
    const team: VaultSummary = vaultSummary("v-team", "Team", { location: { kind: "browser" } });
    core.data.vaults.push(team);
    const today = core.data.tasks["today"] ?? [];
    core.data.tasks["today"] = today.map((row, i) => (i === 0 ? { ...row, vault: team.id } : row));
    const readNote = vi.spyOn(core, "readNote");
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    list.focus();
    await userEvent.keyboard("o");
    expect(window.location.hash).toBe("#/notes/projects/Website%20relaunch/index.md?line=5&vault=v-team");
    await waitFor(() => {
      expect(readNote).toHaveBeenCalledWith("v-team", "projects/Website relaunch/index.md");
    });
    expect(readNote).not.toHaveBeenCalledWith(first?.id, "projects/Website relaunch/index.md");
  });

  it("offers only that vault's projects when it is moved to a project", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.vaults.push(vaultSummary("v-team", "Team", { location: { kind: "browser" } }));
    core.data.projects.push({ vault: "v-team" as VaultId, key: "hiring", title: "Hiring", path: "projects/Hiring/index.md" as NotePath, open_tasks: 0, status: "active", folder: "projects/Hiring", index: "projects/Hiring/index.md" as NotePath });
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    list.focus();
    await userEvent.keyboard("p");
    expect(await screen.findByRole("button", { name: "Website relaunch" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Hiring" })).not.toBeInTheDocument();
  });
});

describe("R-3.6.14: a long list renders only the rows in view", () => {
  // 1,000 tasks over 50 days, grouped by due date: 50 headings (R-3.6.30).
  function longCore() {
    const core = createDemoCore({ conflicts: false });
    const first = present(core.data.tasks["today"]?.[0]);
    const start = localDate(new Date());
    core.data.tasks["today"] = Array.from({ length: 1000 }, (_, i) => ({
      ...first,
      title: `Task ${String(i)}`,
      title_marks: [],
      line: i + 3,
      id: null,
      project: null,
      due: addDays(start, 2 + Math.floor(i / 20)),
      group: "due" as const,
    }));
    return core;
  }

  it("keeps the DOM small, says how long the list is, and heads the groups in view", async () => {
    renderApp({ core: longCore() });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    const options = within(list).getAllByRole("treeitem");
    expect(options.length).toBeLessThan(100);
    expect(options[0]).toHaveAttribute("aria-setsize", "1000");
    expect(options[0]).toHaveAttribute("aria-posinset", "1");
    expect(list.querySelectorAll(".task-group").length).toBeGreaterThan(0);
    // The rest of the list is a spacer as tall as its rows would be.
    const spacer = present(list.querySelector<HTMLElement>(".task-spacer:last-child"));
    expect(parseFloat(spacer.style.height)).toBeGreaterThan(50_000);
  });

  it("moves the keys over the whole list, keeping the selected row in the DOM and in view", async () => {
    const core = longCore();
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    // Showing the list scrolls nothing (a query block deep in a note leaves the page where it is).
    expect(scrolledIntoView).toEqual([]);
    list.focus();
    for (let i = 0; i < 400; i += 1) fireEvent.keyDown(list, { key: "j" });
    const id = present(list.getAttribute("aria-activedescendant"));
    const selected = present(document.getElementById(id));
    expect(selected).toHaveAttribute("aria-selected", "true");
    expect(selected).toHaveAttribute("aria-posinset", "401");
    expect(selected).toHaveTextContent("Task 400");
    expect(scrolledIntoView.at(-1)).toBe(selected);
    // The keys act on it like on any row.
    fireEvent.keyDown(list, { key: "x" });
    await waitFor(() => {
      expect(lastOps(core)[0]).toMatchObject({ task: { line: 403 } });
    });
    // 400 key presses walk far past the rows the list draws, one re-render each: about 2 s alone, and
    // CPU-bound, so it gets its own limit instead of the 5 s default (it timed out at 5.9 s under a
    // gate's load, 2026-11-29).
  }, 30_000);

  it("renders the rows a scroll brings into view, with their group's heading", async () => {
    renderApp({ core: longCore() });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    // The list's rows, not only the list: under a busy machine the scroll below could come before
    // the tasks had loaded, and draw nothing new (a flaky failure, 2026-11-30).
    await within(list).findByText("Task 0");
    expect(within(list).queryByText("Task 500")).toBeNull();
    // jsdom has no layout: the list says it has scrolled 500 estimated rows (and 25 headings) up.
    vi.spyOn(list, "getBoundingClientRect").mockReturnValue(DOMRect.fromRect({ x: 0, y: -(500 * 58 + 25 * 36), width: 600, height: 60_000 }));
    act(() => {
      fireEvent.scroll(window);
    });
    expect(within(list).getByText("Task 500")).toBeInTheDocument();
    expect(within(list).queryByText("Task 5")).toBeNull();
    const intl = createIntl({ locale: "en-US", messages: {} });
    expect(within(list).getByText(formatDayHeading(intl, addDays(localDate(new Date()), 27))).closest("li")).toHaveClass("task-group");
  });
});

describe("R-3.6.154: memoised rows and a new day", () => {
  // Regression: a row worked out today itself, so a memoised row kept yesterday's due chip and
  // "Done today" under headings that had moved on to the new day.
  it("the next list render after midnight shows each row's due chip and closed day for the new day", async () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date(2026, 10, 27, 23, 50));
      const day = "2026-11-27" as PlainDate;
      const core = createDemoCore({ conflicts: false });
      // The key below moves the selection between the first two rows: the others' props stay the same.
      core.data.tasks["today"] = [
        task("First", { line: 1, due: day }),
        task("Second", { line: 2, due: day }),
        task("Due on the day", { line: 3, due: day }),
        task("Ticked on the day", { line: 4, status: "done", done: day, done_time: "10:00" }),
      ];
      renderApp({ core });
      await passTime();
      fireEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
      await passTime();
      const list = screen.getByRole("tree", { name: en["nav.today"] });
      expect(within(list).getByText("Ticked on the day")).toBeInTheDocument();
      const dueChip = () => present(rowOf(list, "Due on the day").querySelector(".chip--due"));
      expect(dueChip()).toHaveClass("chip--today");
      expect(within(rowOf(list, "Ticked on the day")).getByText(/^Done today/)).toBeInTheDocument();
      vi.setSystemTime(new Date(2026, 10, 28, 0, 10));
      act(() => {
        list.focus();
      });
      fireEvent.keyDown(list, { key: "ArrowDown" });
      await passTime();
      expect(rowOf(list, "Second")).toHaveAttribute("aria-selected", "true");
      expect(dueChip()).toHaveClass("chip--overdue");
      expect(within(rowOf(list, "Ticked on the day")).getByText(/^Done yesterday/)).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("R-3.6.154: a change of selection renders the rows it moves between, not the list", () => {
  it("by a key: the old and the new selected row render again, no other row", async () => {
    const { list } = await openToday();
    await settle();
    act(() => {
      list.focus();
    });
    await settle();
    expect(within(list).getAllByRole("treeitem").length).toBeGreaterThan(3);
    const rendered = await renderedDuring(async () => {
      fireEvent.keyDown(list, { key: "ArrowDown" });
      await settle();
    });
    expect(rendered.get("TaskListRow")).toBe(2);
    expect(rendered.get("TaskRowView")).toBe(2);
  });

  it("by a click at a desktop's width: the same two rows, the press holding no layout", async () => {
    const { list } = await openToday();
    await settle();
    const rows = within(list).getAllByRole("treeitem");
    const rendered = await renderedDuring(async () => {
      fireEvent.mouseDown(present(rows[2]?.querySelector(".task")));
      fireEvent.mouseUp(present(rows[2]?.querySelector(".task")));
      await settle();
    });
    expect(rows[2]).toHaveAttribute("aria-selected", "true");
    expect(rendered.get("TaskListRow")).toBe(2);
    expect(list.querySelector(".task--hold-line, .task--hold-off")).toBeNull();
  });
});

describe("R-3.6.154: a write reloads the list, and only the rows it changed render again", () => {
  it("a write whose reload changed no row renders no row again", async () => {
    const { list, core } = await openToday();
    await settle();
    const rows = within(list).getAllByRole("treeitem");
    expect(rows.length).toBeGreaterThan(3);
    const asked = vi.spyOn(core, "queryTasks");
    const check = present(rows[1]?.querySelector<HTMLElement>(".task__check"));
    const rendered = await renderedDuring(async () => {
      fireEvent.click(check);
      await settle();
    });
    // The write went out and the list loaded again (the fake core answers with the same rows):
    // before, every row rendered again; now only the ticked row does, which shows its write at
    // once (R-3.6.154, assumed 2026-12-04, not confirmed); the others keep their objects.
    expect(core.applied).toHaveLength(1);
    expect(asked).toHaveBeenCalled();
    expect(rendered.get("TaskListRow") ?? 0).toBe(1);
  });
});

describe("R-3.6.154: a write the list shows at once (assumed 2026-12-04, not confirmed)", () => {
  it("shows a tick before the core answers, and keeps it after", async () => {
    const { list, core } = await openToday();
    await settle();
    let answer: (() => void) | null = null;
    const applyOps = core.applyOps.bind(core);
    core.applyOps = (vault, ops) =>
      new Promise((resolve, reject) => {
        answer = () => {
          applyOps(vault, ops).then(resolve, reject);
        };
      });
    const row = present(within(list).getAllByRole("treeitem")[1]);
    fireEvent.click(present(row.querySelector<HTMLElement>(".task__check")));
    // Before the core has been asked, even.
    expect(present(row.querySelector(".task"))).toHaveClass("task--done");
    // The write is out, not answered: still shown.
    await waitFor(() => {
      expect(answer).not.toBeNull();
    });
    expect(present(row.querySelector(".task"))).toHaveClass("task--done");
    await act(async () => {
      answer?.();
      await Promise.resolve();
    });
    await settle();
    expect(present(within(list).getAllByRole("treeitem")[1]?.querySelector(".task"))).toHaveClass("task--done");
    expect(core.applied).toHaveLength(1);
  });

  it("takes a failed tick back and says why; the file was never changed", async () => {
    const { list, core } = await openToday();
    await settle();
    const row = present(within(list).getAllByRole("treeitem")[1]);
    core.failNext("applyOps", new CoreError("io"));
    fireEvent.click(present(row.querySelector<HTMLElement>(".task__check")));
    expect(present(row.querySelector(".task"))).toHaveClass("task--done");
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    await settle();
    expect(present(within(list).getAllByRole("treeitem")[1]?.querySelector(".task"))).not.toHaveClass("task--done");
    expect(core.applied).toHaveLength(0);
  });
});

describe("R-3.6.154: in the web build the row shows the change before the core works on it", () => {
  it("asks the core (on the page's thread there) only after the frame that shows the tick", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore({ conflicts: false });
    const asked: number[] = [];
    const applyOps = core.applyOps.bind(core);
    core.applyOps = (vault, ops) => {
      asked.push(performance.now());
      return applyOps(vault, ops);
    };
    renderApp({ core, platform: createFakePlatform("web") });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    await settle();
    const row = present(within(list).getAllByRole("treeitem")[1]);
    fireEvent.click(present(row.querySelector<HTMLElement>(".task__check")));
    expect(present(row.querySelector(".task"))).toHaveClass("task--done");
    expect(asked).toHaveLength(0);
    await waitFor(() => {
      expect(asked).toHaveLength(1);
    });
    await settle();
  });
});

describe("R-3.6.154: a task's details asked for ahead", () => {
  it("asks for them when the pointer rests on the details action, and the panel opened then asks nothing more", async () => {
    const { list, core } = await openToday();
    await settle();
    const asked = vi.spyOn(core, "getTask");
    const row = present(within(list).getAllByRole("treeitem")[1]);
    const title = present(row.querySelector(".task__title-text")).textContent;
    const button = within(row).getByRole("button", { name: details(title) });
    fireEvent.pointerEnter(button);
    // Asked once the pointer rests there (REST_MS), not as it comes.
    expect(asked).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(asked).toHaveBeenCalledTimes(1);
    });
    await settle();
    await userEvent.click(button);
    await screen.findByRole("complementary", { name: title });
    await settle();
    expect(asked).toHaveBeenCalledTimes(1);
  });

  it("asks nothing of a row the pointer only crosses", async () => {
    const { list, core } = await openToday();
    await settle();
    const asked = vi.spyOn(core, "getTask");
    for (const row of within(list).getAllByRole("treeitem")) {
      const meta = row.querySelector<HTMLElement>(".task__meta");
      if (meta === null) continue;
      fireEvent.pointerEnter(meta);
      fireEvent.pointerLeave(meta);
    }
    await new Promise((resolve) => setTimeout(resolve, REST_MS * 2));
    expect(asked).not.toHaveBeenCalled();
  });
});

// Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list (app-ui-tasks#3):
// the row menu's "Attach file…" picks files for that row and attaches them through the core.
describe("R-3.6.39: Attach file… in a row's menu", () => {
  const file = (name: string, type = "application/pdf") => new File([new Uint8Array([37, 80, 68, 70])], name, { type });
  async function attachFromMenu(title: string, files: readonly File[]) {
    await userEvent.click(await screen.findByRole("button", { name: say("task.action.more", { title }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["attach.button"] }));
    await userEvent.upload(screen.getByTestId("row-attach-input"), [...files]);
  }
  const refOfRow = (row: { vault: VaultId; path: NotePath; line: number; id: string | null }) => ({ vault: row.vault, path: row.path, line: row.line, id: row.id });

  it("attaches the picked files to that row's task, and the next pick to the next row's", async () => {
    const { core } = await openToday();
    const first = present(core.data.tasks["today"]?.[0]);
    const second = present(core.data.tasks["today"]?.[1]);
    await attachFromMenu(first.title, [file("plan.pdf")]);
    await waitFor(() => {
      expect(core.taskAttached).toEqual([{ task: refOfRow(first), fileName: "plan.pdf", size: 4 }]);
    });
    await attachFromMenu(second.title, [file("brief.pdf")]);
    await waitFor(() => {
      expect(core.taskAttached.map((a) => [a.task, a.fileName])).toEqual([
        [refOfRow(first), "plan.pdf"],
        [refOfRow(second), "brief.pdf"],
      ]);
    });
  });

  it("says why a file was refused", async () => {
    const { core } = await openToday();
    const first = present(core.data.tasks["today"]?.[0]);
    await attachFromMenu(first.title, [file("notes.md", "text/markdown")]);
    expect(await screen.findByText(say("attach.isNote", { name: "notes.md" }))).toBeInTheDocument();
    expect(core.taskAttached.map((a) => a.fileName)).toEqual(["notes.md"]);
  });
});
