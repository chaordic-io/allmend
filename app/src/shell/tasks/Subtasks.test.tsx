// SPDX-License-Identifier: AGPL-3.0-or-later
// People and agents in task lists (docs/proposals/agent-collaboration.md step 1): nested subtasks
// (R-3.6.67), the "Assigned to" choice (R-3.6.68) and agents marked as agents (R-3.2.33).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { NotePath, Op, PlainDate, TaskRow, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { task } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { LONG_LIST } from "./TaskList";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: { applied: { ops: readonly Op[] }[] }) => core.applied.at(-1)?.ops ?? [];

async function openInbox(core = createDemoCore({ conflicts: false, subtasks: true })) {
  window.location.hash = "#/inbox";
  const view = renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findByText("Plan the team offsite");
  return { ...view, core, list };
}

/** The Inbox showing these rows, once its first row is in. */
async function openWith(core: ReturnType<typeof createDemoCore>, rows: TaskRow[]) {
  core.data.tasks["inbox"] = rows;
  window.location.hash = "#/inbox";
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findByText("Step 0");
  return list;
}

const rowOf = (list: HTMLElement, title: string) => present(within(list).getByText(title).closest<HTMLElement>("[role=treeitem]"));
const titles = (list: HTMLElement) => within(list).getAllByRole("treeitem").map((r) => r.querySelector(".task__title-text")?.textContent);

describe("R-3.6.67: nested subtasks in a task list", () => {
  it("shows subtasks under their parent as a tree, the parent with its progress", async () => {
    const { list } = await openInbox();
    // To do keeps the ticked "Book the venue" under its open parent (R-3.2.41; it left the list
    // before docs/decisions/2026-12-01-a-closed-task-takes-its-subtasks-with-it-and-a-ticked-subtas.md).
    expect(titles(list)).toEqual(["Buy a birthday present for Mia", "Read Landing page draft", "Renew passport", "Plan the team offsite", "Book the venue", "Draft the agenda", "Collect topics from the team", "Send the invites"]);
    const parent = rowOf(list, "Plan the team offsite");
    expect(parent).toHaveAttribute("aria-level", "1");
    expect(parent).toHaveAttribute("aria-expanded", "true");
    expect(parent).toHaveAttribute("aria-posinset", "4");
    expect(parent).toHaveAttribute("aria-setsize", "4");
    const agenda = rowOf(list, "Draft the agenda");
    expect(agenda).toHaveAttribute("aria-level", "2");
    expect(agenda).toHaveAttribute("aria-posinset", "2");
    expect(agenda).toHaveAttribute("aria-setsize", "3");
    expect(agenda).toHaveClass("task-row--sub");
    expect(rowOf(list, "Collect topics from the team")).toHaveAttribute("aria-level", "3");
    expect(rowOf(list, "Send the invites")).not.toHaveAttribute("aria-expanded");
    // "1/3" on screen, said in words; the guide line and indent are the row's level.
    const chip = present(parent.querySelector<HTMLElement>(".chip--progress"));
    expect(chip).toHaveTextContent("1/3");
    expect(within(chip).getByText("1 of 3 subtasks done")).toHaveClass("visually-hidden");
    expect(agenda.style.getPropertyValue("--task-level")).toBe("1");
    // A subtask under its parent needs no breadcrumb.
    expect(within(list).queryByText(say("task.inParent", { title: "Plan the team offsite" }))).toBeNull();
  });

  it("folds and unfolds a parent with its chevron, remembered for the list on this device", async () => {
    const { core, list, unmount } = await openInbox();
    await userEvent.click(within(list).getByRole("button", { name: say("task.collapse", { title: "Plan the team offsite" }) }));
    expect(within(list).queryByText("Draft the agenda")).toBeNull();
    expect(rowOf(list, "Plan the team offsite")).toHaveAttribute("aria-expanded", "false");
    unmount();
    // The same vault opened again: the parent is remembered by its @id.
    const again = await openInbox(core);
    expect(within(again.list).queryByText("Draft the agenda")).toBeNull();
    await userEvent.click(within(again.list).getByRole("button", { name: say("task.expand", { title: "Plan the team offsite" }) }));
    expect(within(again.list).getByText("Draft the agenda")).toBeInTheDocument();
  });

  it("works the tree with Left and Right, and the list's keys on a subtask", async () => {
    const { core, list } = await openInbox();
    const selected = () => within(list).getAllByRole("treeitem").find((o) => o.getAttribute("aria-selected") === "true")?.querySelector(".task__title-text")?.textContent;
    fireEvent.mouseDown(present(rowOf(list, "Plan the team offsite").querySelector(".task")));
    list.focus();
    expect(selected()).toBe("Plan the team offsite");
    await userEvent.keyboard("{ArrowLeft}");
    expect(within(list).queryByText("Draft the agenda")).toBeNull();
    // Right unfolds it, the selection staying on it; Right again goes to its first subtask.
    await userEvent.keyboard("{ArrowRight}");
    expect(within(list).getByText("Draft the agenda")).toBeInTheDocument();
    expect(selected()).toBe("Plan the team offsite");
    // Its first subtask is the ticked one To do keeps under it (R-3.2.41).
    await userEvent.keyboard("{ArrowRight}");
    expect(selected()).toBe("Book the venue");
    await userEvent.keyboard("{ArrowDown}");
    expect(selected()).toBe("Draft the agenda");
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(selected()).toBe("Collect topics from the team");
    await userEvent.keyboard("{ArrowLeft}");
    expect(selected()).toBe("Draft the agenda");
    // A list key on a subtask acts on it (R-3.6.14).
    await userEvent.keyboard("x");
    expect(lastOps(core)).toEqual([{ kind: "complete", task: expect.objectContaining({ line: 12 }) as unknown }]);
    await userEvent.keyboard("{ArrowLeft}{ArrowLeft}");
    expect(selected()).toBe("Plan the team offsite");
    await userEvent.keyboard("{ArrowDown}");
    expect(selected()).toBe("Book the venue");
  });

  it("leaves the subtasks as they are when the parent is ticked, and completes them all from its menu in one change", async () => {
    const { core, list } = await openInbox();
    await userEvent.click(within(list).getByRole("checkbox", { name: say("task.complete", { title: "Plan the team offsite" }) }));
    expect(lastOps(core)).toEqual([{ kind: "complete", task: expect.objectContaining({ line: 10 }) as unknown }]);
    // A row without open subtasks offers no "Complete all subtasks".
    await userEvent.click(within(list).getByRole("button", { name: say("task.action.more", { title: "Send the invites" }) }));
    expect(screen.queryByRole("menuitem", { name: en["task.completeSubtasks"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(within(list).getByRole("button", { name: say("task.action.more", { title: "Plan the team offsite" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["task.completeSubtasks"] }));
    expect(lastOps(core)).toEqual([{ kind: "complete_subtasks", task: expect.objectContaining({ line: 10 }) as unknown }]);
    expect(await screen.findByText(en["task.subtasksCompleted"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    expect(core.undone).toEqual(["c-applied"]);
  });

  it("never offers a parent's own subtree as a drop target", async () => {
    const { list } = await openInbox();
    const data = { effectAllowed: "", types: [] as string[], setData(type: string) { data.types.push(type); } };
    const parent = rowOf(list, "Plan the team offsite");
    fireEvent.dragStart(parent, { dataTransfer: data });
    await waitFor(() => {
      expect(rowOf(list, "Buy a birthday present for Mia")).toHaveClass("task-drop");
    });
    expect(rowOf(list, "Draft the agenda")).not.toHaveClass("task-drop");
    expect(rowOf(list, "Collect topics from the team")).not.toHaveClass("task-drop");
    fireEvent.dragEnd(parent);
  });

  it("starts a long list with its parents folded", async () => {
    const core = createDemoCore({ conflicts: false });
    const inbox = (n: number): TaskRow[] => Array.from({ length: n }, (_, i) => task(`Step ${String(i)}`, { path: "Long.md" as NotePath, line: i + 2 }));
    const steps = inbox(LONG_LIST + 1);
    const top = present(steps[0]);
    const list = await openWith(core, [{ ...top, progress: { done: 0, total: 1 } }, { ...present(steps[1]), depth: 1, parent: { line: top.line, id: top.id, title: top.title, status: "open" } }, ...steps.slice(2)]);
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "false");
    expect(within(list).queryByText("Step 1")).toBeNull();
    // The list *starts* folded: a task leaving it, so it is no longer long, unfolds nothing.
    core.data.tasks["inbox"] = present(core.data.tasks["inbox"]).slice(0, LONG_LIST);
    act(() => {
      core.emit({ kind: "vaultChanged", vault: top.vault, paths: [top.path] });
    });
    await waitFor(() => {
      expect(within(list).queryByText(`Step ${String(LONG_LIST)}`)).toBeNull();
    });
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "false");
    expect(within(list).queryByText("Step 1")).toBeNull();
  });

  it("decides again whether the list is long when its status or Assigned to choice changes", async () => {
    const core = createDemoCore({ conflicts: false });
    const step = (i: number, extra: Partial<TaskRow> = {}): TaskRow => task(`Step ${String(i)}`, { path: "Long.md" as NotePath, line: i + 2, ...extra });
    const top = step(0, { assignees: ["sam"], progress: { done: 0, total: 1 } });
    const sub = step(1, { assignees: ["sam"], depth: 1, parent: { line: top.line, id: top.id, title: top.title, status: "open" } });
    // 150 open rows in "To do", more than LONG_LIST in "All".
    const open = Array.from({ length: 148 }, (_, i) => step(i + 2));
    const done = Array.from({ length: LONG_LIST }, (_, i) => step(i + 150, { status: "done", done: "2026-11-01" as PlainDate }));
    const list = await openWith(core, [top, sub, ...open, ...done]);
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "true");
    // "All" shows more than LONG_LIST rows: the list starts again, folded.
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    await waitFor(() => {
      expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "false");
    });
    expect(within(list).queryByText("Step 1")).toBeNull();
    // Narrowed to sam, two rows: no longer long, so unfolded.
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["tasks.assign.label"] }), "sam");
    await waitFor(() => {
      expect(within(list).getByText("Step 1")).toBeInTheDocument();
    });
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "true");
  });

  it("decides whether a list is long from its own rows when moving to it from another list", async () => {
    // Moving between lists that the same view shows (a project's key in two vaults): the first
    // render after the move still has the previous list's rows. Both lists remember the same
    // status and "Assigned to" choices, so only the list and its scope tell the requests apart.
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: [], history_days: 30 }];
    core.data.projects = [...core.data.projects, { vault: team, key: "website", title: "Website relaunch", path: PROJECT_PATH, open_tasks: 2, status: "active", folder: "projects/Website relaunch", index: PROJECT_PATH }];
    const long = Array.from({ length: LONG_LIST + 1 }, (_, i) => task(`Step ${String(i)}`, { path: "Long.md" as NotePath, line: i + 2 }));
    const top = task("Water the garden", { vault: team, path: "Short.md" as NotePath, line: 2, progress: { done: 0, total: 1 } });
    const sub = task("Fill the can", { vault: team, path: "Short.md" as NotePath, line: 3, depth: 1, parent: { line: top.line, id: top.id, title: top.title, status: "open" } });
    core.data.tasks["project:website"] = [...long, top, sub];
    window.location.hash = "#/projects/website?vault=v-personal";
    renderApp({ core });
    await within(await screen.findByRole("tree", { name: "Website relaunch" })).findByText("Step 0");
    act(() => {
      window.location.hash = "#/projects/website?vault=v-team";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    const list = screen.getByRole("tree", { name: "Website relaunch" });
    await within(list).findByText("Water the garden");
    expect(within(list).queryByText("Step 0")).toBeNull();
    expect(rowOf(list, "Water the garden")).toHaveAttribute("aria-expanded", "true");
    expect(within(list).getByText("Fill the can")).toBeInTheDocument();
  });

  it("R-3.2.41: keeps a ticked subtask under its open parent in To do, and a ticked parent takes its subtree with it", async () => {
    const core = createDemoCore({ conflicts: false });
    const at = (i: number, extra: Partial<TaskRow> = {}): TaskRow => task(`Step ${String(i)}`, { path: "Tree.md" as NotePath, line: i + 2, ...extra });
    const related = (r: TaskRow) => ({ line: r.line, id: r.id, title: r.title, status: r.status });
    const top = at(0, { progress: { done: 1, total: 2 } });
    const ticked = at(1, { depth: 1, parent: related(top), status: "done", done: "2026-11-20" as PlainDate });
    const open = at(2, { depth: 1, parent: related(top) });
    const list = await openWith(core, [top, ticked, open]);
    const sub = rowOf(list, "Step 1");
    expect(sub).toHaveAttribute("aria-level", "2");
    expect(within(sub).getByRole("checkbox", { name: say("task.reopen", { title: "Step 1" }) })).toBeInTheDocument();
    expect(within(list).queryByText(say("task.inParent", { title: "Step 0" }))).toBeNull();
    // The parent ticked: To do lists none of its tree, and nothing is lifted to the top.
    const closed = { ...top, status: "done" as const, done: "2026-11-25" as PlainDate };
    // An open row closed with its parent carries the completion it counts with, as the core's
    // row does (R-3.2.41, R-3.10.28); a closed one keeps its own.
    const under = (r: TaskRow) => ({ ...r, parent: related(closed), done: r.status === "open" ? closed.done : r.done });
    core.data.tasks["inbox"] = [closed, under(ticked), under(open), at(9)];
    act(() => {
      core.emit({ kind: "vaultChanged", vault: top.vault, paths: [top.path] });
    });
    await within(list).findByText("Step 9");
    expect(titles(list)).toEqual(["Step 9"]);
    expect(within(list).queryByText(say("task.inParent", { title: "Step 0" }))).toBeNull();
    // Done shows the closed tree whole, under its parent.
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] }));
    await within(list).findByText("Step 0");
    expect(rowOf(list, "Step 2")).toHaveAttribute("aria-level", "2");
    expect(rowOf(list, "Step 1")).toHaveAttribute("aria-level", "2");
  });

  it("R-3.2.41: a ticked subtask keeps its own subtree under it in To do, and Done leaves the open tree out", async () => {
    // The whole tree of an open top-level task stays in To do (R-3.2.41, assumed 2026-12-01, not
    // confirmed): "Step 2", closed with the ticked "Step 1", shows under it there, not in Done.
    const core = createDemoCore({ conflicts: false });
    const at = (i: number, extra: Partial<TaskRow> = {}): TaskRow => task(`Step ${String(i)}`, { path: "Tree.md" as NotePath, line: i + 2, ...extra });
    const related = (r: TaskRow) => ({ line: r.line, id: r.id, title: r.title, status: r.status });
    const top = at(0, { progress: { done: 1, total: 1 } });
    const mid = at(1, { depth: 1, parent: related(top), status: "done", done: "2026-11-20" as PlainDate, progress: { done: 0, total: 1 } });
    const under = at(2, { depth: 2, parent: related(mid), done: mid.done });
    const list = await openWith(core, [top, mid, under, at(8, { status: "done", done: "2026-11-21" as PlainDate }), at(9)]);
    expect(titles(list)).toEqual(["Step 0", "Step 1", "Step 2", "Step 9"]);
    expect(rowOf(list, "Step 2")).toHaveAttribute("aria-level", "3");
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] }));
    await within(list).findByText("Step 8");
    expect(titles(list)).toEqual(["Step 8"]);
  });

  it("R-3.2.41: a Done list grouped by completion day keeps a closed tree together under its parent", async () => {
    const core = createDemoCore({ conflicts: false });
    const at = (i: number, extra: Partial<TaskRow> = {}): TaskRow => task(`Step ${String(i)}`, { path: "Tree.md" as NotePath, line: i + 2, group: "due", ...extra });
    const closed = at(0, { status: "done", done: "2026-11-25" as PlainDate, due: "2026-11-27" as PlainDate, progress: { done: 0, total: 1 } });
    // Open under the closed parent: its own checkbox, its parent's completion (R-3.10.28), its own due day.
    const open = at(2, { depth: 1, parent: { line: closed.line, id: closed.id, title: closed.title, status: "done" }, due: "2026-11-30" as PlainDate, done: closed.done });
    const other = at(9, { status: "done", done: "2026-11-23" as PlainDate, due: "2026-11-24" as PlainDate });
    core.data.tasks["upcoming"] = [closed, open, other, at(5, { due: "2026-11-26" as PlainDate })];
    window.location.hash = "#/upcoming";
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.upcoming"] });
    await within(list).findByText("Step 5");
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] }));
    await within(list).findByText("Step 0");
    // Each completion day heads its own group; the open subtask is in its parent's, nested under it.
    const shown = [...list.querySelectorAll(".task-group__title, .task__title-text")].map((el) => (el.classList.contains("task-group__title") ? "heading" : el.textContent));
    expect(shown).toEqual(["heading", "Step 0", "Step 2", "heading", "Step 9"]);
    expect(rowOf(list, "Step 2")).toHaveAttribute("aria-level", "2");
    expect(within(list).queryByText(say("task.inParent", { title: "Step 0" }))).toBeNull();
  });

  it("keeps the selection on its row when a row above it leaves the list", async () => {
    const { core, list } = await openInbox();
    const selected = () => within(list).getAllByRole("treeitem").find((o) => o.getAttribute("aria-selected") === "true")?.querySelector(".task__title-text")?.textContent;
    fireEvent.mouseDown(present(rowOf(list, "Draft the agenda").querySelector(".task")));
    list.focus();
    expect(selected()).toBe("Draft the agenda");
    const inbox = core.data.tasks["inbox"] ?? [];
    const first = present(inbox[0]);
    core.data.tasks["inbox"] = inbox.slice(1);
    act(() => {
      core.emit({ kind: "vaultChanged", vault: first.vault, paths: [first.path] });
    });
    await waitFor(() => {
      expect(within(list).queryByText(first.title)).toBeNull();
    });
    expect(selected()).toBe("Draft the agenda");
    await userEvent.keyboard("x");
    expect(lastOps(core)).toEqual([{ kind: "complete", task: expect.objectContaining({ line: 12 }) as unknown }]);
  });
});

describe("R-3.6.68: the Assigned to choice", () => {
  const select = () => screen.getByRole("combobox", { name: en["tasks.assign.label"] });

  it("offers everyone assigned in the vault, agents marked, and narrows the list in the core", async () => {
    const { core, list } = await openInbox();
    expect(within(select()).getAllByRole("option").map((o) => o.textContent)).toEqual([en["tasks.assign.anyone"], en["tasks.assign.none"], say("tasks.assign.agent", { name: "claude" }), "mia", "sam"]);
    // No handle on this device: no "Me" (assumed 2026-11-29, not confirmed).
    expect(within(select()).queryByRole("option", { name: en["tasks.assign.me"] })).toBeNull();
    await userEvent.selectOptions(select(), say("tasks.assign.agent", { name: "claude" }));
    await waitFor(() => {
      expect(core.queried.at(-1)).toEqual({ query: { kind: "builtin", view: "inbox" }, status: "open", assign: { handle: "agent:claude" } });
    });
    // The subtask whose parent is not in the list names it; its own subtask stays under it.
    await waitFor(() => {
      expect(titles(list)).toEqual(["Draft the agenda", "Collect topics from the team"]);
    });
    expect(within(rowOf(list, "Draft the agenda")).getByText(say("task.inParent", { title: "Plan the team offsite" }))).toBeInTheDocument();
    expect(rowOf(list, "Collect topics from the team")).toHaveAttribute("aria-level", "2");
    // An agent's avatar says it is an agent.
    expect(within(rowOf(list, "Draft the agenda")).getByRole("img", { name: say("task.assignedToAgent", { name: "claude" }) })).toHaveClass("avatar--agent");
    await userEvent.selectOptions(select(), en["tasks.assign.none"]);
    await waitFor(() => {
      expect(core.queried.at(-1)?.assign).toBe("none");
    });
    expect(within(list).queryByText("Draft the agenda")).toBeNull();
  });

  it("is remembered per list on this device", async () => {
    const { core } = await openInbox();
    await userEvent.selectOptions(select(), "sam");
    await waitFor(() => {
      expect(core.queried.at(-1)?.assign).toEqual({ handle: "sam" });
    });
    await act(async () => {
      window.location.hash = "#/today";
      await Promise.resolve();
    });
    await screen.findByRole("tree", { name: en["nav.today"] });
    expect(select()).toHaveValue("");
    expect(core.queried.at(-1)).toEqual({ query: { kind: "builtin", view: "today" }, status: "open" });
    await act(async () => {
      window.location.hash = "#/inbox";
      await Promise.resolve();
    });
    await screen.findByRole("tree", { name: en["nav.inbox"] });
    expect(select()).toHaveValue("@sam");
  });

  it("is not offered while nobody in the vault is assigned", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.assignees = [];
    window.location.hash = "#/inbox";
    renderApp({ core });
    await screen.findByRole("tree", { name: en["nav.inbox"] });
    expect(screen.queryByRole("combobox", { name: en["tasks.assign.label"] })).toBeNull();
  });
});
