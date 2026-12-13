// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.57 (the status menu), R-3.6.58 (cancelled tasks) and R-3.6.59 (priority) in the task lists,
// the detail panel, quick capture and the "Add task" rows
// (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md;
// docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md, which
// took To do and Done out of the menus, made the checked choice clear itself, started capture's
// button at none and headed open tasks without a status "No status").
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import type { Op, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { NoteBuilder } from "../../test/noteBuilder";
import { task, type FakeCore } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { localDate } from "./dates";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: FakeCore): readonly Op[] => core.applied.at(-1)?.ops ?? [];
const items = (menu: HTMLElement) => within(menu).getAllByRole("menuitemradio").map((item) => item.textContent);
const checked = (menu: HTMLElement) => within(menu).getAllByRole("menuitemradio").filter((item) => item.getAttribute("aria-checked") === "true").map((item) => item.textContent);

async function openList(hash: string, prepare: (core: FakeCore) => void = () => undefined, name: string = en["nav.today"]) {
  window.location.hash = hash;
  const core = createDemoCore({ conflicts: false });
  prepare(core);
  const view = renderApp({ core });
  const list = await screen.findByRole("tree", { name });
  return { ...view, core, list };
}

const rowOf = (list: HTMLElement, title: string) => present(within(list).getAllByRole("treeitem").find((o) => o.textContent.includes(title)));

/** Upcoming with "All", once its cancelled task (Order business cards) is listed. */
async function openUpcomingAll() {
  const view = await openList("#/upcoming", () => undefined, en["nav.upcoming"]);
  await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
  await waitFor(() => {
    expect(within(view.list).getAllByRole("treeitem").some((o) => o.textContent.includes("Order business cards"))).toBe(true);
  });
  return view;
}

afterEach(() => {
  window.localStorage.clear();
});

describe("R-3.6.57: the status menu", () => {
  it("R-3.6.57, R-3.6.14: s opens the selected task's menu: the vault's statuses and Cancelled, never To do or Done, the current one checked", async () => {
    const { core, list } = await openList("#/today");
    list.focus();
    await userEvent.keyboard("j");
    await userEvent.keyboard("s");
    const menu = screen.getByRole("menu", { name: say("status.menu", { title: "Call Bob about the invoice" }) });
    expect(items(menu)).toEqual(["In progress", "Blocked", "Waiting", en["status.cancelled"]]);
    expect(checked(menu)).toEqual(["Waiting"]);
    // It takes the focus; the arrow keys move in it and never reach the list.
    expect(within(menu).getAllByRole("menuitemradio")[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}{Enter}");
    expect(lastOps(core)).toEqual([{ kind: "set_status", task: expect.objectContaining({ line: core.data.tasks["today"]?.[1]?.line }) as unknown, status: "Blocked" }]);
    expect(screen.queryByRole("menu")).toBeNull();
    // The list's keys go on from the same row.
    await userEvent.keyboard("t");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", task: { line: core.data.tasks["today"]?.[1]?.line } });
  });

  it("R-3.6.57: Escape closes the menu and changes nothing", async () => {
    const { core, list } = await openList("#/today");
    list.focus();
    await userEvent.keyboard("j");
    await userEvent.keyboard("s");
    expect(screen.getByRole("menu")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(core.applied).toEqual([]);
    // Regression: the focus stayed on the row's status button, so the list's keys stopped
    // working; they go on from the same row (R-3.6.57, R-3.6.14).
    expect(list).toHaveFocus();
    await userEvent.keyboard("t");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_due", task: { line: core.data.tasks["today"]?.[1]?.line } });
  });

  it("R-3.6.57, R-3.6.47: the row's status action opens it; choosing the checked status again clears it, with no toast", async () => {
    const { core } = await openList("#/today");
    const action = screen.getByRole("button", { name: say("status.menu", { title: "Call Bob about the invoice" }) });
    expect(action).toHaveAttribute("title", en["status.menuShort"]);
    await userEvent.click(action);
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Waiting" }));
    expect(lastOps(core)).toEqual([{ kind: "set_status", task: expect.objectContaining({ line: core.data.tasks["today"]?.[1]?.line }) as unknown, status: null }]);
    expect(screen.queryByRole("button", { name: en["toast.undo"] })).toBeNull();
  });

  it("R-3.6.57: a task without a status has nothing checked, and a status sets it", async () => {
    const { core } = await openList("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("status.menu", { title: "Water the plants" }) }));
    const menu = screen.getByRole("menu");
    expect(within(menu).queryAllByRole("menuitemradio", { checked: true })).toEqual([]);
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: "In progress" }));
    expect(lastOps(core)).toEqual([{ kind: "set_status", task: expect.objectContaining({ line: core.data.tasks["today"]?.[3]?.line }) as unknown, status: "In progress" }]);
  });

  it("R-3.6.57, R-3.6.15: Cancelled cancels with an Undo toast", async () => {
    const { core } = await openList("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("status.menu", { title: "Water the plants" }) }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: en["status.cancelled"] }));
    expect(lastOps(core)).toEqual([{ kind: "cancel", task: expect.objectContaining({ line: core.data.tasks["today"]?.[3]?.line }) as unknown }]);
    expect(await screen.findByText(en["task.cancelledToast"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-applied"]);
    });
  });

  it("R-3.6.57, R-3.1.66: a cancelled task's menu checks Cancelled, and choosing it again reopens the task; a done task has nothing checked", async () => {
    const { core } = await openUpcomingAll();
    await userEvent.click(screen.getByRole("button", { name: say("status.menu", { title: "Send the newsletter" }) }));
    expect(items(screen.getByRole("menu"))).toEqual(["In progress", "Blocked", "Waiting", en["status.cancelled"]]);
    expect(within(screen.getByRole("menu")).queryAllByRole("menuitemradio", { checked: true })).toEqual([]);
    await userEvent.keyboard("{Escape}");
    await userEvent.click(screen.getByRole("button", { name: say("status.menu", { title: "Order business cards" }) }));
    expect(checked(screen.getByRole("menu"))).toEqual([en["status.cancelled"]]);
    await userEvent.click(screen.getByRole("menuitemradio", { name: en["status.cancelled"] }));
    const cards = present(core.data.tasks["upcoming"]?.find((r) => r.title === "Order business cards"));
    expect(lastOps(core)).toEqual([{ kind: "set_status", task: expect.objectContaining({ line: cards.line }) as unknown, status: null }]);
    expect(screen.queryByText(en["task.cancelledToast"])).toBeNull();
  });

  it("R-3.6.57: lists the task's vault's own statuses, and a status the vault doesn't define checked, as written", async () => {
    const { list } = await openList("#/today", (core) => {
      core.data.vaults = core.data.vaults.map((v) => ({ ...v, statuses: ["Doing", "Review"] }));
      const rows = core.data.tasks["today"] ?? [];
      core.data.tasks["today"] = rows.map((r, i) => (i === 1 ? { ...r, status_name: "On hold" } : r));
    });
    await userEvent.click(within(rowOf(list, "Call Bob")).getByRole("button", { name: say("status.menu", { title: "Call Bob about the invoice" }) }));
    const menu = screen.getByRole("menu");
    expect(items(menu)).toEqual(["Doing", "Review", "On hold", en["status.cancelled"]]);
    expect(checked(menu)).toEqual(["On hold"]);
  });

  it("R-3.6.13, R-3.6.57: an open task with a status shows it as a chip, named for screen readers", async () => {
    const { list } = await openList("#/today");
    const chip = present(rowOf(list, "Call Bob").querySelector<HTMLElement>(".chip--status"));
    expect(chip).toHaveTextContent("Waiting");
    expect(within(chip).getByText(say("task.status", { status: "Waiting" }))).toHaveClass("visually-hidden");
    expect(rowOf(list, "Pick a CMS").querySelector(".chip--status")).toBeNull();
  });

  it("R-3.6.17, R-3.6.57: the detail panel's status is the same menu", async () => {
    const { core } = await openList("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title: "Call Bob about the invoice" }) }));
    const panel = await screen.findByRole("complementary", { name: "Call Bob about the invoice" });
    const button = within(panel).getByRole("button", { name: say("detail.changeStatus", { status: "Waiting" }) });
    expect(button).toHaveTextContent("Waiting");
    await userEvent.click(button);
    const menu = within(panel).getByRole("menu");
    expect(items(menu)).toEqual(["In progress", "Blocked", "Waiting", en["status.cancelled"]]);
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: "In progress" }));
    expect(lastOps(core)).toEqual([{ kind: "set_status", task: expect.objectContaining({ line: core.data.tasks["today"]?.[1]?.line }) as unknown, status: "In progress" }]);
  });

  it("R-3.6.17, R-3.6.57: the detail panel of a task without a status reads No status", async () => {
    await openList("#/today");
    await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title: "Water the plants" }) }));
    const panel = await screen.findByRole("complementary", { name: "Water the plants" });
    expect(within(panel).getByRole("button", { name: en["detail.changeStatusNone"] })).toHaveTextContent(en["status.none"]);
  });

  it("R-3.6.57: quick capture's status button offers the vault's statuses only, starts at none, and its choice goes with the task", async () => {
    const { core } = await openList("#/today");
    await userEvent.keyboard("q");
    await userEvent.type(screen.getByRole("combobox", { name: en["capture.label"] }), "Call the bank");
    const button = screen.getByRole("button", { name: en["capture.statusNone"] });
    expect(button).toHaveTextContent(en["status.menuShort"]);
    await userEvent.click(button);
    const menu = screen.getByRole("menu");
    expect(items(menu)).toEqual(["In progress", "Blocked", "Waiting"]);
    expect(within(menu).queryAllByRole("menuitemradio", { checked: true })).toEqual([]);
    await userEvent.click(within(menu).getByRole("menuitemradio", { name: "Blocked" }));
    expect(screen.getByRole("button", { name: say("capture.status", { status: "Blocked" }) })).toHaveTextContent("Blocked");
    await userEvent.click(screen.getByRole("button", { name: en["capture.submit"] }));
    await waitFor(() => {
      expect(core.captured[0]).toMatchObject({ text: "Call the bank", defaults: { status: "Blocked" } });
    });
  });

  it("R-3.6.57: choosing capture's chosen status again clears it", async () => {
    const { core } = await openList("#/today");
    await userEvent.keyboard("q");
    await userEvent.type(screen.getByRole("combobox", { name: en["capture.label"] }), "Call the bank");
    await userEvent.click(screen.getByRole("button", { name: en["capture.statusNone"] }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Blocked" }));
    await userEvent.click(screen.getByRole("button", { name: say("capture.status", { status: "Blocked" }) }));
    expect(checked(screen.getByRole("menu"))).toEqual(["Blocked"]);
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Blocked" }));
    expect(screen.getByRole("button", { name: en["capture.statusNone"] })).toHaveTextContent(en["status.menuShort"]);
    await userEvent.click(screen.getByRole("button", { name: en["capture.submit"] }));
    await waitFor(() => {
      expect(core.captured[0]?.text).toBe("Call the bank");
    });
    expect(core.captured[0]?.defaults?.status).toBeUndefined();
  });

  it("R-3.6.57: a vault with no statuses shows no status button in quick capture or an Add task row", async () => {
    // Review question app-ui-tasks#1: an empty menu opened and Escape couldn't close it.
    await openList("#/today", (core) => {
      core.data.vaults = core.data.vaults.map((v) => ({ ...v, statuses: [] }));
    });
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    expect(screen.getByRole("combobox", { name: en["addTask.label"] })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["capture.statusNone"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.keyboard("q");
    expect(screen.getByRole("combobox", { name: en["capture.label"] })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["capture.statusNone"] })).toBeNull();
  });

  it("R-3.6.57: an Add task row has no status button; a status typed in the text goes with the task", async () => {
    // Product owner 2026-12-13: "same input for update or add"; the row's status menu sets a
    // status (decision 2026-12-13-the-task-boxes-have-no-status-button-the-row-s-menu-sets-it).
    const { core } = await openList("#/today");
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const field = screen.getByRole("combobox", { name: en["addTask.label"] });
    const form = present(field.closest("form"));
    expect(within(form).queryByRole("button", { name: en["capture.statusNone"] })).toBeNull();
    expect(form.querySelector(".capture__status")).toBeNull();
    await userEvent.type(field, "Pay rent @status(Waiting){Enter}");
    await waitFor(() => {
      expect(core.captured[0]).toMatchObject({ text: "Pay rent @status(Waiting)", defaults: { due: localDate(new Date()) } });
    });
    expect(core.captured[0]?.defaults?.status).toBeUndefined();
  });

});

describe("R-3.6.57: a list grouped by status", () => {
  const QUERY = "#board\ngroup: status\n";
  const prepare = (core: FakeCore) => {
    const view = new NoteBuilder("views/Board.md", "Board").heading(1, "Board").query("#board\ngroup: status").build();
    core.data.notes["views/Board.md"] = { ...view, hash: "h" };
    const rows: TaskRow[] = [
      task("Plan the week", { group: "status" }),
      task("Write the report", { group: "status", status_name: "In progress" }),
      task("Wait for the quote", { group: "status", status_name: "Waiting" }),
      task("Send the invoice", { group: "status", status: "done", done: localDate(new Date()) }),
      task("Book the venue", { group: "status", status: "cancelled", cancelled: localDate(new Date()) }),
    ];
    core.data.tasks[QUERY] = rows;
    core.data.defaults[QUERY] = { tag: "board" };
  };

  it("R-3.6.57: heads No status, each status, Done and Cancelled, with a + that adds a task with that status (none under Done and Cancelled)", async () => {
    const { core, list } = await openList("#/views/views/Board.md", prepare, "Board");
    // The list shows every status with "All".
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    await waitFor(() => {
      expect(list.querySelectorAll(".task-group")).toHaveLength(5);
    });
    const groups = [...list.querySelectorAll(".task-group")];
    expect(groups.map((g) => g.querySelector(".task-group__title")?.textContent)).toEqual([en["tasks.group.noStatus"], "In progress", "Waiting", en["tasks.group.done"], en["tasks.group.cancelled"]]);
    expect(groups.map((g) => g.querySelector(".task-group__add") !== null)).toEqual([true, true, true, false, false]);
    await userEvent.click(within(present(groups[2] as HTMLElement)).getByRole("button", { name: say("addTask.openIn", { group: "Waiting" }) }));
    // The heading's status goes with the task, and the note under the field names it (the box has
    // no status button: decision 2026-12-13-the-task-boxes-have-no-status-button-the-row-s-menu-sets-it).
    expect(screen.queryByRole("button", { name: say("capture.status", { status: "Waiting" }) })).toBeNull();
    expect(screen.getByText(say("addTask.gets", { fields: `${say("addTask.tag", { tag: "board" })} and ${say("addTask.status", { status: "Waiting" })}` }))).toBeInTheDocument();
    await userEvent.type(screen.getByRole("combobox", { name: say("addTask.openIn", { group: "Waiting" }) }), "Chase the quote{Enter}");
    await waitFor(() => {
      expect(core.captured[0]?.defaults).toEqual({ tag: "board", status: "Waiting" });
    });
  });

  it("R-3.6.57: the No status group's + adds a task without a status", async () => {
    const { core, list } = await openList("#/views/views/Board.md", prepare, "Board");
    const first = present(await waitFor(() => present(list.querySelector<HTMLElement>(".task-group"))));
    expect(first.querySelector(".task-group__title")).toHaveTextContent(en["tasks.group.noStatus"]);
    await userEvent.click(within(first).getByRole("button", { name: say("addTask.openIn", { group: en["tasks.group.noStatus"] }) }));
    // No status to name: the note gives the list's tag alone.
    expect(screen.getByText(say("addTask.gets", { fields: say("addTask.tag", { tag: "board" }) }))).toBeInTheDocument();
    await userEvent.type(screen.getByRole("combobox", { name: say("addTask.openIn", { group: en["tasks.group.noStatus"] }) }), "Plan the month{Enter}");
    await waitFor(() => {
      expect(core.captured[0]?.defaults).toEqual({ tag: "board" });
    });
  });
});

describe("R-3.6.58: a cancelled task", () => {
  it("R-3.6.58: is greyed and struck through with a Cancelled chip, and screen readers hear Cancelled with its title", async () => {
    const { list } = await openUpcomingAll();
    const row = present(rowOf(list, "Order business cards").querySelector<HTMLElement>(".task"));
    expect(row).toHaveClass("task--cancelled");
    expect(row).toHaveClass("task--done");
    expect(within(row).getByText(en["task.cancelledPrefix"])).toHaveClass("visually-hidden");
    expect(present(row.querySelector(".chip--cancelled")).textContent).toMatch(/^Canceled/);
    // A done task is not cancelled.
    expect(present(rowOf(list, "Send the newsletter").querySelector(".task"))).not.toHaveClass("task--cancelled");
  });
});

describe("R-3.6.59: priority", () => {
  it("R-3.6.59: rings each level in its own colour, names it for screen readers, and none has no ring", async () => {
    const { list } = await openList("#/today");
    const check = (title: string) => within(rowOf(list, title)).getByRole("checkbox");
    expect(check("Pick a CMS")).toHaveClass("task__check--high");
    expect(check("Call Bob")).toHaveClass("task__check--medium");
    expect(check("Water the plants")).toHaveClass("task__check--low");
    expect(check("Weekly review").className).toBe("task__check");
    expect(within(rowOf(list, "Call Bob")).getByText("Priority: Medium")).toHaveClass("visually-hidden");
  });

  it("R-3.6.59, R-3.6.14: 1 sets High and 1 again clears it; 2 and 3 set Medium and Low", async () => {
    const { core, list } = await openList("#/today");
    list.focus();
    await userEvent.keyboard("jjj");
    await userEvent.keyboard("1");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "high" });
    await userEvent.keyboard("2");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "medium" });
    // The row shows each write at once (R-3.6.154, assumed 2026-12-04, not confirmed), so it is
    // Medium now, not the Low the fake core still answers with: 3 sets Low, and 3 again clears it.
    await userEvent.keyboard("3");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: "low" });
    await userEvent.keyboard("3");
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: null });
    await userEvent.keyboard("kkk");
    await userEvent.keyboard("1");
    // Pick a CMS is High: 1 clears it.
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority", priority: null });
  });

  it("R-3.6.59: a list's default priority is named by its level", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore({ conflicts: false });
    core.data.defaults["today"] = { priority: "high" };
    renderApp({ core });
    await screen.findByRole("tree", { name: en["nav.today"] });
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    expect(screen.getByText(en["addTask.gets"].replace("{fields}", "high priority"))).toBeInTheDocument();
  });

  it("R-3.6.14: the key hint for screen readers names 1, 2 and 3 and s", async () => {
    await openList("#/today");
    const hint = present(document.querySelector(".tasks p.visually-hidden"));
    expect(hint.textContent).toContain("1, 2 and 3 set high, medium and low priority");
    expect(hint.textContent).toContain("s opens the status menu");
  });
});
