// SPDX-License-Identifier: AGPL-3.0-or-later
// A title edit is saved with `edit_title` (it was `set_title`): its new `#Name` is read as capture
// reads it (docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md, R-3.7.15).
// docs/proposals/projects-tasks-notes-ux.md (accepted 2026-11-27): "Add task" rows with each
// list's defaults, the `#` picker, the status toggle, drag to reschedule in Upcoming, row actions
// and the editable detail panel.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createIntl } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { Op, TaskId, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { keyOf, okResult, refOf, task, type FakeCore } from "../../test/fakeCore";
import { dragData, expectNoMove } from "../../test/drag";
import { present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { restoreZoneAfterEach } from "../../test/zone";
import { formatNumericDate } from "../../i18n/dateFormat";
import { ERROR_MESSAGES } from "../errors";
import { formatDayHeading, formatDue } from "../format";
import { addDays, localDate } from "./dates";

const today = () => localDate(new Date());
/** A date as the app's date field shows it in en-US, following the language (R-3.6.7). */
const shown = (date: string) => (date === "" ? "" : formatNumericDate("en-US", "language", date));
/** Types a date into the app's own date field and leaves it, which saves it (R-3.6.17, docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md). */
const typeDate = (field: HTMLElement, date: string) => {
  fireEvent.change(field, { target: { value: shown(date) } });
  fireEvent.blur(field);
};
const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const rowLine = (core: FakeCore, title: string) => core.data.tasks["upcoming"]?.find((r) => r.title === title)?.line;
const lastOps = (core: FakeCore): readonly Op[] => core.applied.at(-1)?.ops ?? [];
/** The question a new `#Errands` asks (R-3.7.15). */
const ERRANDS = "Create project “Errands”?";

async function open(hash: string, prepare: (core: FakeCore) => void = () => undefined) {
  window.location.hash = hash;
  const core = createDemoCore({ conflicts: false });
  prepare(core);
  const view = renderApp({ core });
  // The list's bar (its Add task row and toggle) shows once the list has loaded, empty or not.
  await waitFor(() => {
    expect(document.querySelector(".tasks__bar")).not.toBeNull();
  });
  return { ...view, core };
}

/** A drag's data as a browser keeps it: what `setData` sets is listed in `types`. */

describe("06 \"Add task\": a capture row in every list, with the list's defaults", () => {
  it("adds to Today with today's date, and stays open for the next task", async () => {
    const { core } = await open("#/today");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const field = screen.getByRole("combobox", { name: en["addTask.label"] });
    expect(field).toHaveFocus();
    expect(screen.getByText(/^New tasks here: due /)).toBeInTheDocument();
    await userEvent.type(field, "Buy milk{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    // With the date order the setting gives (null: follow the language; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    expect(core.captured[0]).toEqual({ vault: "v-personal", text: "Buy milk", ignored: [], locale: "en-US", date_order: null, defaults: { due: today() } });
    // The row stays open and empty for the next task.
    expect(screen.getByRole("combobox", { name: en["addTask.label"] })).toHaveValue("");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("combobox", { name: en["addTask.label"] })).toBeNull();
    expect(screen.getByRole("button", { name: en["addTask.open"] })).toBeInTheDocument();
  });

  it("R-3.6.18: keeps a highlighted phrase as text when it is clicked in the row", async () => {
    const { core } = await open("#/inbox");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const field = screen.getByRole<HTMLInputElement>("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "Call Bob tomorrow 3pm");
    // jsdom lays nothing out: the mark is put at x 100–200, as a browser would draw it.
    const mark = await waitFor(() => present([...document.querySelectorAll(".capture__mark")].find((m) => m.textContent === "tomorrow 3pm")));
    mark.getClientRects = () => [new DOMRect(100, 0, 100, 30)] as unknown as DOMRectList;
    fireEvent.mouseDown(field, { clientX: 150, clientY: 10, button: 0 });
    fireEvent.mouseUp(field, { clientX: 150, clientY: 10, button: 0 });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured[0]?.ignored).toEqual([{ start: 9, end: 21 }]);
    });
  });

  it("adds to the Inbox with no defaults", async () => {
    const { core } = await open("#/inbox");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Call the bank{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    // With the date order the setting gives (null: follow the language; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    expect(core.captured[0]).toEqual({ vault: "v-personal", text: "Call the bank", ignored: [], locale: "en-US", date_order: null });
  });

  it("adds to a day in Upcoming with that day, and offers no row under Overdue", async () => {
    const { core } = await open("#/upcoming");
    expect(screen.queryByRole("button", { name: say("addTask.openIn", { group: en["tasks.group.overdue"] }) })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: say("addTask.openIn", { group: en["tasks.group.tomorrow"] }) }));
    const field = screen.getByRole("combobox", { name: say("addTask.openIn", { group: en["tasks.group.tomorrow"] }) });
    await userEvent.type(field, "Pack{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.defaults).toEqual({ due: addDays(today(), 1) });
  });

  it("adds under a project heading with that project, and under No project without one", async () => {
    const { core } = await open("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("addTask.openIn", { group: "Website relaunch" }) }));
    await userEvent.type(screen.getByRole("combobox", { name: say("addTask.openIn", { group: "Website relaunch" }) }), "Write the brief{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.defaults).toEqual({ due: today(), project: "website" });
    await userEvent.keyboard("{Escape}");
    await userEvent.click(screen.getByRole("button", { name: say("addTask.openIn", { group: en["tasks.group.noProject"] }) }));
    await userEvent.type(screen.getByRole("combobox", { name: say("addTask.openIn", { group: en["tasks.group.noProject"] }) }), "Stretch{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(2);
    });
    expect(core.captured[1]?.defaults).toEqual({ due: today() });
  });

  it("adds on a project page with that project", async () => {
    const { core } = await open("#/projects/website");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    expect(screen.getByText("New tasks here: project Website relaunch")).toBeInTheDocument();
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Buy domain{Enter}");
    await waitFor(() => {
      expect(core.captured[0]?.defaults).toEqual({ project: "website" });
    });
  });

  it("R-3.7.15: picks a project after #, existing names first", async () => {
    await open("#/inbox");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const field = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "Plant tulips #Gar");
    const options = await screen.findByRole("listbox", { name: en["capture.pickProject"] });
    await userEvent.click(within(options).getByRole("button", { name: "Garden" }));
    expect(field).toHaveValue("Plant tulips #Garden ");
    // An existing project's chip says Project.
    expect(await screen.findByRole("button", { name: "Keep “#Garden” as text (Project)" })).toBeInTheDocument();
  });

  it("§Q7: shows a New project chip for an unknown #Name, and says when saving made it", async () => {
    const { core } = await open("#/inbox");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Buy stamps #Errands");
    const chip = await screen.findByRole("button", { name: "Keep “#Errands” as text (New project)" });
    expect(chip).toHaveTextContent("New project: Errands");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    // R-3.7.15: "Create project “Errands”?" is asked first, its folder the vault's top level
    // (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md;
    // the name field and Don't add a project: docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md).
    const dialog = screen.getByRole("dialog", { name: ERRANDS });
    expect(core.captured).toHaveLength(0);
    // The list's keys never act on what is chosen here; Escape goes back to the row unsaved.
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("combobox", { name: en["addTask.label"] })).toHaveValue("Buy stamps #Errands");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    await userEvent.click(within(screen.getByRole("dialog", { name: ERRANDS })).getByRole("button", { name: en["project.createYes"] }));
    expect(await screen.findByText("Project “Errands” created.")).toBeInTheDocument();
    expect(core.captured).toHaveLength(1);
    expect(core.captured[0]?.project_folder).toBeUndefined();
    expect(core.captured[0]?.unknown_project).toBe("create");
    expect(dialog).not.toBeInTheDocument();
  });

  /** Adds "Buy stamps #Errands" in the Add task row at `route` and answers Don't add a project: the core, once it has the capture. */
  const addErrandsAnsweringNo = async (route: string) => {
    const { core } = await open(route);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Buy stamps #Errands");
    await screen.findByRole("button", { name: "Keep “#Errands” as text (New project)" });
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    await userEvent.click(within(screen.getByRole("dialog", { name: ERRANDS })).getByRole("button", { name: en["project.createNo"] }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    return core;
  };

  it("R-3.7.15: Don't add a project in a project's own list keeps the task in that list's project", async () => {
    // Product owner, 2026-12-26: No only means "don't make Newname"; the core files a dropped
    // capture with the list's project (R-3.10.8).
    const core = await addErrandsAnsweringNo("#/projects/website");
    expect(core.captured[0]).toMatchObject({ unknown_project: "drop", defaults: { project: "website" } });
    expect(core.data.projects.some((p) => p.title === "Errands")).toBe(false);
    expect(screen.queryByText("Project “Errands” created.")).toBeNull();
  });

  it("R-3.7.15: Don't add a project in the Inbox's row saves the task without a project", async () => {
    const core = await addErrandsAnsweringNo("#/inbox");
    expect(core.captured[0]?.unknown_project).toBe("drop");
    expect(core.captured[0]?.defaults ?? null).toBeNull();
    expect(core.data.projects.some((p) => p.title === "Errands")).toBe(false);
  });

  /** An Inbox "Add task" row with "Buy stamps #Errands" saved: its new project's folder
   * question, the Work folder listed. */
  const askFolder = async () => {
    const { core } = await open("#/inbox");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const field = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "Buy stamps #Errands");
    await screen.findByRole("button", { name: "Keep “#Errands” as text (New project)" });
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    const dialog = screen.getByRole("dialog", { name: ERRANDS });
    const folder = within(dialog).getByRole("combobox", { name: en["project.createFolder"] });
    await within(folder).findByRole("option", { name: "Work" });
    return { core, field, dialog, folder };
  };

  it("R-3.7.15: makes the new project in the folder picked, reached with the keyboard", async () => {
    const { core, dialog, folder } = await askFolder();
    // Tab from Create project reaches the name, then the folder (the dialog's Tab trap counts a `<select>`).
    await userEvent.tab();
    await userEvent.tab();
    expect(folder).toHaveFocus();
    await userEvent.selectOptions(folder, "Work");
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.createYes"] }));
    expect(await screen.findByText("Project “Errands” created.")).toBeInTheDocument();
    expect(core.captured).toHaveLength(1);
    expect(core.captured[0]?.project_folder).toBe("Work");
  });

  it("R-3.7.15: a save refused after the folder is picked closes the question and keeps the text", async () => {
    const { core, field, dialog, folder } = await askFolder();
    await userEvent.selectOptions(folder, "Work");
    core.failNext("capture", new CoreError("invalid"));
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.createYes"] }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en[ERROR_MESSAGES.invalid]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(field).toHaveValue("Buy stamps #Errands");
    expect(core.captured).toHaveLength(0);
  });

  it("R-3.6.18: names the project the save made even when the preview never answered", async () => {
    const { core } = await open("#/inbox");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    core.capturePreview = () => new Promise(() => undefined);
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Buy stamps #Errands");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    expect(await screen.findByText("Project “Errands” created.")).toBeInTheDocument();
  });
});

describe("R-3.6.45: the status toggle", () => {
  it("lists done and cancelled tasks with Done, by completion day, with no Add task row", async () => {
    const { core } = await open("#/upcoming");
    expect(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.open"] })).toBeChecked();
    expect(screen.queryByText("Send the newsletter")).toBeNull();
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] }));
    expect(await screen.findByText("Send the newsletter")).toBeInTheDocument();
    expect(core.queried.at(-1)).toEqual({ query: { kind: "builtin", view: "upcoming" }, status: "done" });
    expect(screen.queryByText("Dentist")).toBeNull();
    const headings = [...document.querySelectorAll(".task-group__title")].map((el) => el.textContent);
    expect(headings).toEqual([en["tasks.group.today"], en["tasks.group.yesterday"]]);
    const cancelled = present(screen.getByText("Order business cards").closest("[role=treeitem]"));
    // When each was closed, on the device's clock (R-3.1.46): a stamped time with it.
    expect(within(cancelled as HTMLElement).getByText("Canceled yesterday")).toBeInTheDocument();
    const done = present(screen.getByText("Send the newsletter").closest("[role=treeitem]"));
    expect(within(done as HTMLElement).getByText("Done today 5:52 PM")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["addTask.open"] })).toBeNull();
    // Done rows are never dragged (R-3.6.46 applies to To do only).
    for (const row of screen.getAllByRole("treeitem")) expectNoMove(row);
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    expect(await screen.findByText("Dentist")).toBeInTheDocument();
    expect(screen.getByText("Send the newsletter")).toBeInTheDocument();
  });

  it("moves with the arrow keys and remembers each list's choice on the device", async () => {
    const first = await open("#/today");
    const toDo = within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.open"] });
    toDo.focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] })).toBeChecked();
    expect(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] })).toHaveFocus();
    first.unmount();
    await open("#/today");
    expect(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] })).toBeChecked();
    window.location.hash = "#/inbox";
    await waitFor(() => {
      expect(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.open"] })).toBeChecked();
    });
  });

  it("shows no toggle when the list's query names a status of its own", async () => {
    await open("#/projects/website", (core) => {
      core.data.statusFixed = ["project:website"];
    });
    expect(screen.queryByRole("radiogroup", { name: en["tasks.status.label"] })).toBeNull();
    expect(screen.getByRole("button", { name: en["addTask.open"] })).toBeInTheDocument();
  });

  it("offers drag-to-reorder in To do only (R-3.6.16)", async () => {
    await open("#/projects/website");
    expect(screen.getAllByRole("treeitem")[0]).toHaveAttribute("draggable", "true");
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    await waitFor(() => {
      expectNoMove(present(screen.getAllByRole("treeitem")[0]));
    });
  });
});

describe("R-3.6.46: drag to reschedule in Upcoming", () => {
  const rowNamed = (title: string) => present(screen.getByText(title).closest<HTMLElement>("[role=treeitem]"));
  const headingNamed = (text: string) => present([...document.querySelectorAll(".task-group")].find((el) => el.querySelector(".task-group__title")?.textContent === text)) as HTMLElement;

  it("sets the day of the section it is dropped on, with one Undo", async () => {
    const { core } = await open("#/upcoming");
    const later = addDays(today(), 9);
    const dentist = rowNamed("Dentist");
    expect(dentist).toHaveAttribute("draggable", "true");
    const data = dragData();
    fireEvent.dragStart(dentist, { dataTransfer: data });
    // A later day's row is a target: the drop sets its day, never reorders.
    const target = rowNamed("Quarterly taxes");
    expect(target).toHaveClass("task-drop-day");
    await act(async () => {
      fireEvent.drop(target, { dataTransfer: data });
      await Promise.resolve();
    });
    expect(lastOps(core)).toEqual([{ kind: "set_due", task: expect.objectContaining({ line: rowLine(core, "Dentist") }) as unknown, due: later }]);
    await userEvent.click(await screen.findByRole("button", { name: en["toast.undo"] }));
    expect(core.undone).toEqual(["c-applied"]);
  });

  it("drops on a heading too; Overdue and the task's own day are no targets", async () => {
    const { core } = await open("#/upcoming");
    const data = dragData();
    fireEvent.dragStart(rowNamed("Quarterly taxes"), { dataTransfer: data });
    const overdue = headingNamed(en["tasks.group.overdue"]);
    expect(overdue).not.toHaveClass("task-drop-day");
    // dragOver returns true when the drop was not accepted (no preventDefault).
    expect(fireEvent.dragOver(overdue, { dataTransfer: data })).toBe(true);
    expect(rowNamed("Quarterly taxes")).not.toHaveClass("task-drop-day");
    const tomorrow = headingNamed(en["tasks.group.tomorrow"]);
    expect(fireEvent.dragOver(tomorrow, { dataTransfer: data })).toBe(false);
    await act(async () => {
      fireEvent.drop(tomorrow, { dataTransfer: data });
      await Promise.resolve();
    });
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: addDays(today(), 1) });
  });

  it("clears the date on No due date", async () => {
    const { core } = await open("#/upcoming", (c) => {
      c.data.tasks["upcoming"]?.push(task("Someday: learn Rust", { group: "due" }));
    });
    const data = dragData();
    fireEvent.dragStart(rowNamed("Dentist"), { dataTransfer: data });
    await act(async () => {
      fireEvent.drop(headingNamed(en["tasks.group.noDate"]), { dataTransfer: data });
      await Promise.resolve();
    });
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: null });
    expect(await screen.findByText(en["task.dueCleared"])).toBeInTheDocument();
  });

  // Product owner, 2026-12-18: days without tasks show in Upcoming, so tasks can be moved to them
  // or added to them (decision 2026-12-18-upcoming-shows-every-day-from-today-days-without-tasks-too).
  it("takes a drop on a day without tasks, and adds to it with its own row", async () => {
    const { core } = await open("#/upcoming");
    const empty = headingNamed(en["tasks.group.today"]);
    expect(empty).toHaveClass("task-group--empty");
    const data = dragData();
    fireEvent.dragStart(rowNamed("Dentist"), { dataTransfer: data });
    expect(empty).toHaveClass("task-drop-day");
    await act(async () => {
      fireEvent.drop(empty, { dataTransfer: data });
      await Promise.resolve();
    });
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: today() });
    const name = say("addTask.openIn", { group: en["tasks.group.today"] });
    await userEvent.click(within(headingNamed(en["tasks.group.today"])).getByRole("button", { name }));
    await userEvent.type(screen.getByRole("combobox", { name }), "Pack{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.defaults).toEqual({ due: today() });
  });

  it("brings a week more each time its end comes into view; Done and Today show no empty days", async () => {
    const observers: { callback: IntersectionObserverCallback; target: Element | null; options: IntersectionObserverInit | undefined }[] = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        readonly entry: { callback: IntersectionObserverCallback; target: Element | null; options: IntersectionObserverInit | undefined };
        constructor(callback: IntersectionObserverCallback, options?: IntersectionObserverInit) {
          this.entry = { callback, target: null, options };
          observers.push(this.entry);
        }
        observe(target: Element) {
          this.entry.target = target;
        }
        disconnect() {
          return undefined;
        }
      },
    );
    try {
      await open("#/upcoming");
      const days = () => document.querySelectorAll(".task-group:not(.task-group--overdue)").length;
      const before = days();
      const end = () => present(observers.filter((o) => o.target?.classList.contains("task-days-more") === true && o.target.isConnected).at(-1));
      // Out of view: nothing comes.
      act(() => {
        end().callback([{ isIntersecting: false } as IntersectionObserverEntry], {} as IntersectionObserver);
      });
      expect(days()).toBe(before);
      // The list scrolls inside .main: the observer watches that container, a screen beyond its
      // edge, not the viewport (which would only see the end once it is on screen).
      const main = present(document.querySelector<HTMLElement>(".main"));
      main.style.overflowY = "auto";
      act(() => {
        end().callback([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver);
      });
      expect(days()).toBe(before + 7);
      expect(end().options).toEqual({ root: main, rootMargin: "100% 0px" });
      // The days run on without a gap: the last heading is the day after the one before it.
      const titles = [...document.querySelectorAll(".task-group--day .task-group__title")].map((el) => el.textContent);
      const intl = createIntl({ locale: "en-US", messages: {} });
      expect(titles.at(-1)).toBe(formatDayHeading(intl, addDays(today(), before + 7 - 1)));
      await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] }));
      await waitFor(() => {
        expect(document.querySelector(".task-group--empty")).toBeNull();
      });
      expect(document.querySelector(".task-days-more")).toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
    await open("#/today");
    expect(document.querySelector(".task-group--empty")).toBeNull();
  });

  it("is not offered in Today (sorted and grouped by project)", async () => {
    await open("#/today");
    for (const row of screen.getAllByRole("treeitem")) expectNoMove(row);
  });
});

describe("06 \"Task views\": row actions and editing the title in place", () => {
  it("edits the title on a click, sets the priority and opens the date picker from the row", async () => {
    const { core } = await open("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("task.editTitleOf", { title: "Water the plants" }) }));
    // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
    const field = screen.getByRole("combobox", { name: en["task.editTitle"] });
    await userEvent.clear(field);
    await userEvent.type(field, "Water the ferns{Enter}");
    expect(lastOps(core)[0]).toMatchObject({ kind: "edit_title", title: "Water the ferns" });
    await userEvent.click(screen.getByRole("button", { name: say("task.action.priority", { title: "Water the plants" }) }));
    const menu = screen.getByRole("menu", { name: say("task.action.priority", { title: "Water the plants" }) });
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    // R-3.6.59: High, Medium, Low and None, the current one checked.
    expect(within(menu).getAllByRole("menuitemradio").map((item) => item.textContent)).toEqual(["High", "Medium", "Low", "None"]);
    expect(within(menu).getByRole("menuitemradio", { name: "Low" })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: "Medium" }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "medium" });
    await userEvent.click(screen.getByRole("button", { name: say("task.action.date", { title: "Water the plants" }) }));
    expect(screen.getByRole("dialog", { name: en["task.dueTitle"] })).toBeInTheDocument();
  });

  it("R-3.6.100: copies a task's link from the … menu, its id given first when it has none", async () => {
    const user = userEvent.setup();
    const { core } = await open("#/today");
    const row = present(Object.values(core.data.tasks).flat().find((r) => r.title === "Water the plants"));
    core.result = () => ({ ...okResult(), task: { vault: row.vault, path: row.path, line: row.line, id: "t-9z9z" as TaskId } });
    await user.click(screen.getByRole("button", { name: say("task.action.more", { title: "Water the plants" }) }));
    await user.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: en["link.copy"] }));
    expect(await screen.findByText(en["link.copied"])).toBeInTheDocument();
    const id = row.id ?? "t-9z9z";
    expect(await navigator.clipboard.readText()).toBe(`[[@${id}]]`);
    // Given an id first only when it had none (ensure_id, R-3.6.100).
    expect(core.applied.flatMap((a) => a.ops).some((op) => op.kind === "ensure_id")).toBe(row.id === null);
  });

  it("deletes a task from the … menu, undoable from the toast", async () => {
    const { core } = await open("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: "Water the plants" }) }));
    const menu = screen.getByRole("menu");
    // Take this (R-3.6.70: an open task nobody holds), Give this to an agent (an open task,
    // R-3.6.85 adds it to the menu), Open note, Promote to note, Delete.
    // "Copy link" (R-3.6.100) is one more item before Delete, which stays last, and "Add subtask"
    // (R-3.6.158, an open task) one more, first. "Link a note…" and "New note for this task"
    // (R-3.6.159, R-3.6.160, every task) two more, after Give, and "Comment…" (R-3.6.164, every
    // task) one more after them; "Attach file…" (R-3.6.39, every task; decision
    // 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list) one more, before them.
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}");
    expect(within(menu).getByRole("menuitem", { name: en["task.delete"] })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(lastOps(core)[0]).toMatchObject({ kind: "delete_task" });
    expect(await screen.findByText(en["task.deleted"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    expect(core.undone).toEqual(["c-applied"]);
  });

  it("undoes every change a write made, newest first", async () => {
    const { core } = await open("#/today");
    core.result = () => okResult({ change: "c-2", changes: ["c-1", "c-2"] });
    await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: "Water the plants" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["task.delete"] }));
    await userEvent.click(await screen.findByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-2", "c-1"]);
    });
  });

  it("closes a menu on a click elsewhere, and keeps it for a click inside", async () => {
    await open("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: "Water the plants" }) }));
    fireEvent.mouseDown(screen.getByRole("menuitem", { name: en["task.delete"] }));
    expect(screen.getByRole("menu")).toBeInTheDocument();
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("closes a menu with Escape, and its keys never reach the list", async () => {
    const { core } = await open("#/today");
    const button = screen.getByRole("button", { name: say("task.action.more", { title: "Water the plants" }) });
    await userEvent.click(button);
    await userEvent.keyboard("x");
    expect(core.applied).toHaveLength(0);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(button).toHaveFocus();
  });
});

describe("06 \"Editable detail panel\": each field saves as it changes", () => {
  async function panelFor(title: string, prepare: (core: FakeCore, row: TaskRow) => void = () => undefined) {
    const view = await open("#/today", (core) => {
      const row = present(core.data.tasks["today"]?.find((r) => r.title === title));
      prepare(core, row);
    });
    await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title }) }));
    const panel = await screen.findByRole("complementary", { name: title });
    const update = () => {
      const op = lastOps(view.core)[0];
      return op?.kind === "update_task" ? op.changes : null;
    };
    // The repeat control sends the rule's parts; the core writes the `@every` text (R-3.10.21).
    const repeat = () => {
      const op = lastOps(view.core)[0];
      return op?.kind === "set_repeat" ? { repeat: op.repeat, from_completion: op.from_completion } : null;
    };
    return { ...view, panel, update, repeat };
  }

  /** Clicks the panel's title to edit it; the field. */
  async function editTitle(panel: HTMLElement, title: string) {
    await userEvent.click(within(panel).getByRole("button", { name: title }));
    // The title field is a combobox: it suggests links (R-3.6.98, friendlier-linking §Q13).
    return within(panel).getByRole("combobox", { name: en["task.editTitle"] });
  }

  it("saves the dates, time and priority", async () => {
    const { core, panel, update } = await panelFor("Pick a CMS #web");
    const next = addDays(today(), 2);
    typeDate(within(panel).getByLabelText(en["task.due"]), next);
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: next });
    const time = within(panel).getByLabelText(en["detail.time"]);
    fireEvent.change(time, { target: { value: "09:30" } });
    fireEvent.blur(time);
    // The core sets the time, keeping the date and an offset (R-3.6.17,
    // docs/decisions/2026-11-27-the-detail-panel-sets-a-due-time-through-set-due-time-which-.md).
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due_time", time: "09:30" });
    typeDate(within(panel).getByLabelText(en["detail.start"]), today());
    expect(update()).toEqual([{ kind: "set", key: "start", value: today() }]);
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md: three named levels.
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.priority"]), "low");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "low" });
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.priority"]), "");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: null });
  });

  it("edits the title in place and moves the task to a project", async () => {
    const { core, panel } = await panelFor("Water the plants");
    const field = await editTitle(panel, "Water the plants");
    await userEvent.clear(field);
    await userEvent.type(field, "Water all plants{Enter}");
    expect(lastOps(core)[0]).toMatchObject({ kind: "edit_title", title: "Water all plants" });
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.changeProject", { project: en["detail.none"] }) }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Garden" }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_project", project: "garden" });
  });

  it("R-3.7.15: a new #Name in the panel's title asks Create project first; the picker has No project", async () => {
    const { core, panel } = await panelFor("Pick a CMS #web");
    const field = await editTitle(panel, "Pick a CMS #web");
    await userEvent.clear(field);
    await userEvent.type(field, "Pick a CMS #web #Errands{Enter}");
    const asked = await screen.findByRole("dialog", { name: ERRANDS });
    expect(core.applied).toHaveLength(0);
    await userEvent.click(within(asked).getByRole("button", { name: en["project.createYes"] }));
    await waitFor(() => {
      expect(lastOps(core)[0]).toMatchObject({ kind: "edit_title", title: "Pick a CMS #web #Errands", unknown_project: "create" });
    });
    // The task has a project: the picker offers No project, which takes it out (proposal §3).
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.changeProject", { project: "Website relaunch" }) }));
    await userEvent.click(within(screen.getByRole("dialog", { name: en["task.triageTitle"] })).getByRole("button", { name: en["task.noProject"] }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "clear_project" });
  });

  it("R-3.7.15: the panel's No project for a subtask in its parent's project says why it is refused", async () => {
    const { core, panel } = await panelFor("Pick a CMS #web");
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.changeProject", { project: "Website relaunch" }) }));
    core.failNext("applyOps", new CoreError("invalid", "a subtask belongs to its parent task's project", "task", { kind: "parentsProject" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: en["task.triageTitle"] })).getByRole("button", { name: en["task.noProject"] }));
    expect(await screen.findByText(en["error.parentsProject"])).toBeInTheDocument();
  });

  it("R-3.7.15: Cancel in the panel title's project question saves nothing", async () => {
    const { core, panel } = await panelFor("Water the plants");
    const field = await editTitle(panel, "Water the plants");
    await userEvent.type(field, " #Errands{Enter}");
    await userEvent.click(within(await screen.findByRole("dialog", { name: ERRANDS })).getByRole("button", { name: en["capture.cancel"] }));
    expect(screen.queryByRole("dialog", { name: ERRANDS })).toBeNull();
    expect(core.applied).toHaveLength(0);
    // Back to the text, unsaved (R-3.6.18): the field stays, with what was typed.
    const kept = within(panel).getByRole("combobox", { name: en["task.editTitle"] });
    expect(kept).toHaveValue("Water the plants #Errands");
    await userEvent.type(kept, "{Escape}");
    expect(within(panel).queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    expect(core.applied).toHaveLength(0);
    // No project is offered only to a task that has one.
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.changeProject", { project: en["detail.none"] }) }));
    expect(within(screen.getByRole("dialog", { name: en["task.triageTitle"] })).queryByRole("button", { name: en["task.noProject"] })).toBeNull();
  });

  it("R-3.7.15: a panel title whose project can't be read saves nothing, says why and keeps the text", async () => {
    const { core, panel } = await panelFor("Water the plants");
    const field = await editTitle(panel, "Water the plants");
    core.failNext("titleProject", new CoreError("io", "the index can't be read"));
    await userEvent.type(field, " #Errands{Enter}");
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: ERRANDS })).toBeNull();
    expect(within(panel).getByRole("combobox", { name: en["task.editTitle"] })).toHaveValue("Water the plants #Errands");
    expect(core.applied).toHaveLength(0);
  });

  it("Mod+K while the title is edited opens the picker without saving the half-edited title; Escape goes back to the edit", async () => {
    // Here leaving the field saves (unlike a row's, where it cancels): the picker taking focus must not.
    const { core, panel } = await panelFor("Water the plants");
    const field = await editTitle(panel, "Water the plants");
    await userEvent.type(field, " now");
    await userEvent.keyboard("{Control>}k{/Control}");
    await screen.findByRole("dialog", { name: en["link.picker.title"] });
    expect(core.applied.flatMap((a) => a.ops).some((op) => op.kind === "edit_title")).toBe(false);
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(field).toHaveFocus();
    });
    expect(field).toHaveValue("Water the plants now");
    expect(core.applied.flatMap((a) => a.ops).some((op) => op.kind === "edit_title")).toBe(false);
    await userEvent.keyboard("{Enter}");
    expect(lastOps(core)[0]).toMatchObject({ kind: "edit_title", title: "Water the plants now" });
  });

  it.each([null, "t-have" as TaskId])("R-3.6.100: copies the task's link from the panel, its id given first only when it has none (id %s)", async (id) => {
    const user = userEvent.setup();
    const { core, panel } = await panelFor("Water the plants", (c, row) => {
      const listed = present(c.data.tasks["today"]);
      c.data.tasks["today"] = listed.map((r) => (r === row ? { ...r, id } : r));
      const key = keyOf(refOf(row));
      c.data.details[key] = { ...present(c.data.details[key]), task: { ...row, id } };
      c.result = () => ({ ...okResult(), task: { ...refOf(row), id: "t-9z9z" as TaskId } });
    });
    await user.click(within(panel).getByRole("button", { name: en["link.copy"] }));
    // The copy runs on after the click: giving the id bumps the vault revision and the shell reloads.
    // Let that land inside act, or React warns about an update outside it.
    await settle();
    expect(await screen.findByText(en["link.copied"])).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe(`[[@${id ?? "t-9z9z"}]]`);
    expect(core.applied.flatMap((a) => a.ops).some((op) => op.kind === "ensure_id")).toBe(id === null);
  });

  it("adds and removes assignees and reminders", async () => {
    const { panel, update } = await panelFor("Call Bob about the invoice", (core, row) => {
      const key = keyOf(refOf(row));
      core.data.details[key] = { ...present(core.data.details[key]), reminders: ["2026-12-01T09:00" as never, "2026-12-02T10:00" as never] };
    });
    await userEvent.type(within(panel).getByLabelText(en["detail.assignees"]), "mia{Enter}");
    expect(update()).toEqual([{ kind: "add", key: "assign", value: "mia" }]);
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.removeAssignee", { name: "@sam" }) }));
    expect(update()).toEqual([{ kind: "remove", key: "assign" }]);
    const removeFirst = within(panel).getAllByRole("button", { name: /^Remove the reminder on / })[0];
    await userEvent.click(present(removeFirst));
    expect(update()).toEqual([
      { kind: "remove", key: "remind" },
      { kind: "add", key: "remind", value: "2026-12-02T10:00" },
    ]);
    // A date in the app's own date field and a time beside it (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    typeDate(within(panel).getByLabelText(en["detail.reminders"]), "2026-12-05");
    fireEvent.change(within(panel).getByLabelText(en["detail.reminderTime"]), { target: { value: "08:15" } });
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.addReminder"] }));
    expect(update()).toEqual([{ kind: "add", key: "remind", value: "2026-12-05T08:15" }]);
  });

  it("adds no reminder while its date field holds text that isn't a date", async () => {
    // Regression: Add stayed on and added the last date read, next to the hint that the text
    // isn't a date (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    const { core, panel } = await panelFor("Call Bob about the invoice");
    const field = within(panel).getByLabelText(en["detail.reminders"]);
    fireEvent.change(within(panel).getByLabelText(en["detail.reminderTime"]), { target: { value: "08:15" } });
    typeDate(field, "2026-12-05");
    const add = within(panel).getByRole("button", { name: en["detail.addReminder"] });
    expect(add).toBeEnabled();
    fireEvent.change(field, { target: { value: "12/45/2026" } });
    fireEvent.blur(field);
    expect(within(panel).getByRole("alert")).toBeInTheDocument();
    expect(add).toBeDisabled();
    const before = core.applied.length;
    await userEvent.click(add);
    expect(core.applied).toHaveLength(before);
    // A date again, and Add is on.
    typeDate(field, "2026-12-06");
    expect(add).toBeEnabled();
  });

  describe("R-3.1.62: a reminder in UTC shows on the device's clock", () => {
    restoreZoneAfterEach();

    it("shows a Z reminder at its local time and a floating one as written", async () => {
      process.env["TZ"] = "Asia/Kolkata";
      const { panel } = await panelFor("Call Bob about the invoice", (core, row) => {
        const key = keyOf(refOf(row));
        core.data.details[key] = { ...present(core.data.details[key]), reminders: ["2026-12-01T12:00Z" as never, "2026-12-02T10:00" as never] };
      });
      const intl = createIntl({ locale: "en-US", messages: en });
      for (const shown of [formatDue(intl, "2026-12-01", "17:30"), formatDue(intl, "2026-12-02", "10:00")]) {
        expect(within(panel).getByText(shown)).toBeTruthy();
        expect(within(panel).getByRole("button", { name: say("detail.removeReminder", { when: shown }) })).toBeTruthy();
      }
    });
  });

  it("sets and clears the repeat rule", async () => {
    const { panel, repeat } = await panelFor("Water the plants");
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.repeat"]), "interval");
    expect(repeat()).toEqual({ repeat: { kind: "interval", n: 2, unit: "week" }, from_completion: false });
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.repeat"]), "none");
    expect(repeat()).toEqual({ repeat: null, from_completion: false });
  });

  it("edits a weekly rule's days and counts from completion", async () => {
    const { panel, repeat } = await panelFor("Weekly review");
    expect(within(panel).getByLabelText(en["detail.repeat"])).toHaveValue("weekdays");
    expect(within(panel).getByText("every Friday")).toBeInTheDocument();
    const friday = within(panel).getByRole("button", { name: "Friday" });
    expect(friday).toHaveAttribute("aria-pressed", "true");
    // The last day can't be taken away.
    expect(friday).toBeDisabled();
    await userEvent.click(within(panel).getByRole("button", { name: "Monday" }));
    expect(repeat()).toEqual({ repeat: { kind: "weekdays", days: ["fri", "mon"] }, from_completion: false });
    await userEvent.click(within(panel).getByRole("checkbox", { name: en["detail.repeat.fromCompletion"] }));
    expect(repeat()).toEqual({ repeat: { kind: "weekdays", days: ["fri"] }, from_completion: true });
  });

  it("sets monthly and yearly rules from the task's due date, and edits their day", async () => {
    const { core, panel, repeat } = await panelFor("Pick a CMS #web");
    const d = new Date(`${today()}T00:00:00Z`);
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.repeat"]), "month_on");
    expect(repeat()).toEqual({ repeat: { kind: "month_on", every: 1, day: d.getUTCDate() }, from_completion: false });
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.repeat"]), "year_on");
    expect(repeat()).toEqual({ repeat: { kind: "year_on", month: d.getUTCMonth() + 1, day: d.getUTCDate() }, from_completion: false });
    await userEvent.selectOptions(within(panel).getByLabelText(en["detail.repeat"]), "day");
    expect(repeat()).toEqual({ repeat: { kind: "day" }, from_completion: false });
    expect(core.applied.length).toBeGreaterThan(2);
  });

  it("edits a monthly rule's day, a yearly rule's date and an interval's count and unit", async () => {
    const recurrence = (repeat: NonNullable<TaskRow["recurrence"]>["repeat"]) => ({ rule: "", repeat, from_completion: false, next: null });
    const withRule = (repeat: NonNullable<TaskRow["recurrence"]>["repeat"]) => (core: FakeCore, row: TaskRow) => {
      const key = keyOf(refOf(row));
      const rows = core.data.tasks["today"] ?? [];
      core.data.tasks["today"] = rows.map((r) => (r === row ? { ...r, recurring: true, recurrence: recurrence(repeat) } : r));
      const detail = present(core.data.details[key]);
      core.data.details[key] = { ...detail, task: { ...detail.task, recurring: true, recurrence: recurrence(repeat) } };
    };
    const monthly = await panelFor("Water the plants", withRule({ kind: "month_on", every: 1, day: 5 }));
    const day = within(monthly.panel).getByLabelText(en["detail.repeat.monthDay"]);
    fireEvent.change(day, { target: { value: "12" } });
    fireEvent.blur(day);
    expect(monthly.repeat()).toEqual({ repeat: { kind: "month_on", every: 1, day: 12 }, from_completion: false });
    monthly.unmount();
    // docs/proposals/recurrence-phrases.md: every N months, on the last day or an ordinal weekday.
    const quarterly = await panelFor("Water the plants", withRule({ kind: "month_on", every: 1, day: 5 }));
    expect(within(quarterly.panel).getByLabelText(en["detail.repeat"])).toHaveValue("month_on");
    const months = within(quarterly.panel).getByLabelText(en["detail.repeat.monthEvery"]);
    fireEvent.change(months, { target: { value: "3" } });
    fireEvent.blur(months);
    expect(quarterly.repeat()).toEqual({ repeat: { kind: "month_on", every: 3, day: 5 }, from_completion: false });
    quarterly.unmount();
    const last = await panelFor("Water the plants", withRule({ kind: "month_on", every: 3, day: 5 }));
    await userEvent.selectOptions(within(last.panel).getByLabelText(en["detail.repeat.monthPosition"]), "last");
    expect(last.repeat()).toEqual({ repeat: { kind: "month_last", every: 3 }, from_completion: false });
    last.unmount();
    const weekday = await panelFor("Water the plants", withRule({ kind: "month_last", every: 3 }));
    expect(within(weekday.panel).getByLabelText(en["detail.repeat"])).toHaveValue("month_on");
    expect(within(weekday.panel).getByText("every 3 months on the last day")).toBeInTheDocument();
    await userEvent.selectOptions(within(weekday.panel).getByLabelText(en["detail.repeat.monthPosition"]), "weekday");
    const picked = weekday.repeat() as { repeat: { kind: string; every: number } };
    expect(picked.repeat.kind).toBe("month_weekday");
    expect(picked.repeat.every).toBe(3);
    weekday.unmount();
    const nth = await panelFor("Water the plants", withRule({ kind: "month_weekday", every: 1, nth: "first", day: "mon" }));
    expect(within(nth.panel).getByText("every month on the first Monday")).toBeInTheDocument();
    await userEvent.selectOptions(within(nth.panel).getByLabelText(en["detail.repeat.nth"]), "last");
    expect(nth.repeat()).toEqual({ repeat: { kind: "month_weekday", every: 1, nth: "last", day: "mon" }, from_completion: false });
    nth.unmount();
    const fri = await panelFor("Water the plants", withRule({ kind: "month_weekday", every: 1, nth: "last", day: "mon" }));
    await userEvent.selectOptions(within(fri.panel).getByLabelText(en["detail.repeat.weekdayLabel"]), "fri");
    expect(fri.repeat()).toEqual({ repeat: { kind: "month_weekday", every: 1, nth: "last", day: "fri" }, from_completion: false });
    fri.unmount();
    const yearly = await panelFor("Water the plants", withRule({ kind: "year_on", month: 3, day: 1 }));
    typeDate(within(yearly.panel).getByLabelText(en["detail.repeat.yearDate"]), "2024-12-24");
    expect(yearly.repeat()).toEqual({ repeat: { kind: "year_on", month: 12, day: 24 }, from_completion: false });
    yearly.unmount();
    const every = await panelFor("Water the plants", withRule({ kind: "interval", n: 2, unit: "week" }));
    const count = within(every.panel).getByLabelText(en["detail.repeat.count"]);
    fireEvent.change(count, { target: { value: "3" } });
    fireEvent.blur(count);
    expect(every.repeat()).toEqual({ repeat: { kind: "interval", n: 3, unit: "week" }, from_completion: false });
    await userEvent.selectOptions(within(every.panel).getByLabelText(en["detail.repeat.unitLabel"]), "month");
    // The count shown (3) is the one saved: each field saves as it changes (R-3.6.17); the old
    // expectation (n: 2) pinned the lost count.
    expect(every.repeat()).toEqual({ repeat: { kind: "interval", n: 3, unit: "month" }, from_completion: false });
  });

  // Was "once, not for every digit of its year" with the browser's date input, which reports each
  // year typed so far as a date; the app's own field reads what was typed when it is left (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
  it("saves a typed date once, when the field is left, and an emptied field as no date", async () => {
    const { core, panel } = await panelFor("Pick a CMS #web");
    const before = core.applied.length;
    const due = within(panel).getByLabelText(en["task.due"]);
    await act(async () => {
      for (const value of ["11/28/2", "11/28/20", "11/28/202", "11/28/2027"]) fireEvent.change(due, { target: { value } });
      await Promise.resolve();
    });
    expect(core.applied.length).toBe(before);
    await act(async () => {
      fireEvent.blur(due);
      await Promise.resolve();
    });
    expect(core.applied.length).toBe(before + 1);
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: "2027-11-28" });
    await act(async () => {
      fireEvent.change(due, { target: { value: "" } });
      await Promise.resolve();
    });
    expect(core.applied.length).toBe(before + 1);
    await act(async () => {
      fireEvent.blur(due);
      await Promise.resolve();
    });
    expect(core.applied.length).toBe(before + 2);
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: null });
  });

  it("says how to write a date when the typed text isn't one, and saves nothing", async () => {
    const { core, panel } = await panelFor("Pick a CMS #web");
    const before = core.applied.length;
    const due = within(panel).getByLabelText(en["task.due"]);
    fireEvent.change(due, { target: { value: "13/45/2026" } });
    fireEvent.blur(due);
    expect(due).toHaveAttribute("aria-invalid", "true");
    expect(within(panel).getByRole("alert")).toHaveTextContent(shown(today()));
    expect(core.applied.length).toBe(before);
  });

  it("saves a date picked again after the due date was changed back elsewhere (undo, an agent)", async () => {
    const { core, panel } = await panelFor("Pick a CMS #web");
    const row = present(core.data.tasks["today"]?.find((r) => r.title === "Pick a CMS #web"));
    const key = keyOf(refOf(row));
    const due = within(panel).getByLabelText(en["task.due"]);
    const original: string = row.due ?? "";
    const next = addDays(today(), 3);
    // Picks a date (or empties the field and leaves it), letting the save settle.
    const pick = async (value: string) => {
      typeDate(due, value);
      await act(async () => {
        await Promise.resolve();
      });
    };
    // The core's copy of the task changes, and the panel reloads it. The field may already show
    // the value (the text just typed), so waiting for it isn't enough: the reload is awaited, or
    // its render could land during the next pick and put the reloaded date back into the field
    // (a flake under load). The core answers late here, as under load, so that race always shows.
    const answer = core.getTask.bind(core);
    const loads = vi.spyOn(core, "getTask").mockImplementation(async (ref) => {
      await new Promise((resolve) => setTimeout(resolve, 20));
      return answer(ref);
    });
    const reload = async (value: string) => {
      const detail = present(core.data.details[key]);
      core.data.details[key] = { ...detail, task: { ...detail.task, due: value === "" ? null : (value as typeof next) } };
      const before = loads.mock.results.length;
      act(() => {
        core.emit({ kind: "vaultChanged", vault: row.vault, paths: [row.path] });
      });
      // A change that comes within 100 ms of the last is taken in at the end of that window
      // (R-3.6.154): waited for, so the load awaited below is this change's, not an earlier one.
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 120));
      });
      await waitFor(() => {
        expect(loads.mock.results.length).toBeGreaterThan(before);
      });
      await act(async () => {
        await loads.mock.results.at(-1)?.value;
      });
      expect(due).toHaveValue(shown(value));
    };
    await pick(next);
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: next });
    await reload(next);
    await reload(original);
    const before = core.applied.length;
    await pick(next);
    expect(core.applied.length).toBe(before + 1);
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: next });
    // Emptying works the same way: clear, the date comes back, clear again.
    await reload(next);
    await pick("");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: null });
    await reload("");
    await reload(next);
    await pick("");
    expect(core.applied.length).toBe(before + 3);
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", due: null });
  });

  it("clears a time back to the date alone", async () => {
    const { core, panel } = await panelFor("Weekly review");
    const time = within(panel).getByLabelText(en["detail.time"]);
    expect(time).toHaveValue("16:00");
    fireEvent.change(time, { target: { value: "" } });
    await act(async () => {
      fireEvent.blur(time);
      await Promise.resolve();
    });
    // R-3.6.17, docs/decisions/2026-11-27-the-detail-panel-sets-a-due-time-through-set-due-time-which-.md
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due_time", time: null });
  });

  it("saves the description when the field is left, and only when it changed", async () => {
    // Opened with "Edit", and saved when left (decision 2026-12-12-a-task-s-description-is-added-
    // on-request-and-edited-in-the-o: read first, edited on request, never lost).
    const { core, panel } = await panelFor("Pick a CMS #web");
    const edit = () => {
      fireEvent.click(within(panel).getByRole("button", { name: en["detail.editDescription"] }));
      return within(panel).getByRole("combobox", { name: en["detail.description"] });
    };
    let field = edit();
    expect(field).toHaveValue("Compare three options; agents may add notes here.");
    const before = core.applied.length;
    await act(async () => {
      fireEvent.blur(field, { relatedTarget: document.body });
      await Promise.resolve();
    });
    expect(core.applied).toHaveLength(before);
    field = edit();
    fireEvent.change(field, { target: { value: "Compare three options.\nAsk the agency.\n\n" } });
    await act(async () => {
      fireEvent.blur(field, { relatedTarget: document.body });
      await Promise.resolve();
    });
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_description", lines: ["Compare three options.", "Ask the agency."] });
  });
});

describe("R-3.6.13: the recurring chip", () => {
  it("words the rule and names the next date in its tooltip", async () => {
    await open("#/today");
    const row = present(screen.getByText("Weekly review").closest<HTMLElement>("[role=treeitem]"));
    const chip = present(row.querySelector(".chip--repeat"));
    expect(chip).toHaveTextContent("every Friday");
    expect(chip.getAttribute("title")).toMatch(/^Repeats every Friday\. Next: \w{3}, /);
  });

  it("keeps the plain mark for a rule the core couldn't read", async () => {
    await open("#/inbox", (core) => {
      core.data.tasks["inbox"] = [task("Odd rule", { recurring: true })];
    });
    const chip = present(document.querySelector(".chip--repeat"));
    expect(chip).toHaveAttribute("title", en["task.recurring"]);
  });
});
