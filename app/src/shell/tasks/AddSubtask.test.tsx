// SPDX-License-Identifier: AGPL-3.0-or-later
// "Add subtask" (R-3.6.158; product owner, 2026-12-04: "it would be good to have an "add sub-task"
// selection in the context menu for tasks"): a task's "…" and right-click menus offer it on a task
// that counts as open; it opens an inline capture field under the task's subtree, indented as its
// subtasks; Enter saves the task as the task's last subtask and keeps the field open and empty;
// Escape, or Enter on an empty field, closes it and gives the task's row the focus back.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { CapturePreview, NotePath, PlainDate, Span, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { emptyPreview, task } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { subtaskDefaults } from "./AddSubtaskRow";
import { LONG_LIST } from "./TaskList";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const rowOf = (list: HTMLElement, title: string) => present(within(list).getByText(title).closest<HTMLElement>("[role=treeitem]"));

async function openInbox(core = createDemoCore({ conflicts: false, subtasks: true })) {
  window.location.hash = "#/inbox";
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findByText("Plan the team offsite");
  return { core, list };
}

/** Chooses "Add subtask" in the row's "…" menu; the field it opens. */
async function addSubtaskTo(list: HTMLElement, title: string): Promise<HTMLElement> {
  await userEvent.click(within(rowOf(list, title)).getByRole("button", { name: say("task.action.more", { title }) }));
  await userEvent.click(screen.getByRole("menuitem", { name: en["task.addSubtask"] }));
  return await screen.findByRole("combobox", { name: say("addSubtask.label", { title }) });
}

/** With "Book a bus" typed in "Renew passport"'s field, the task completed in the All filter; the field kept. */
async function typedThenCompleted() {
  const { core, list } = await openInbox();
  await userEvent.click(screen.getByRole("radio", { name: en["tasks.status.all"] }));
  const field = await addSubtaskTo(list, "Renew passport");
  await userEvent.type(field, "Book a bus");
  await completePassport(list);
  return { core, list, field };
}

/** Ticks "Renew passport"'s checkbox, its subtask field holding text; the note says it closed. */
async function completePassport(list: HTMLElement) {
  await userEvent.click(within(list).getByRole("checkbox", { name: say("task.complete", { title: "Renew passport" }) }));
  expect(await screen.findByText(say("addSubtask.closed", { title: "Renew passport" }))).toBeInTheDocument();
}

/** "Renew passport"'s field opened with only "Bring the old one" typed in its description box. */
async function describedOnly(list: HTMLElement) {
  const field = await addSubtaskTo(list, "Renew passport");
  // The box once asked for (decision 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o).
  await userEvent.click(screen.getByRole("button", { name: en["detail.description"] }));
  const box = screen.getByRole("combobox", { name: en["detail.description"] });
  await userEvent.type(box, "Bring the old one");
  return { field, box };
}

/** "Book a bus" typed in "Renew passport"'s field in the default Open filter; `leave` reloads the inbox without the task. */
async function typedInOpen() {
  const { core, list } = await openInbox();
  const inbox = core.data.tasks["inbox"] ?? [];
  const passport = present(inbox.find((t) => t.title === "Renew passport"));
  const field = await addSubtaskTo(list, "Renew passport");
  await userEvent.type(field, "Book a bus");
  const leave = () => passportLeaves(core, list, inbox.filter((t) => t !== passport));
  return { core, list, field, leave };
}

/** Reloads the inbox as `rows`, which leave "Renew passport" out; resolves once the list no longer shows it. */
async function passportLeaves(core: ReturnType<typeof createDemoCore>, list: HTMLElement, rows: TaskRow[]) {
  const passport = present(core.data.tasks["inbox"]?.find((t) => t.title === "Renew passport"));
  core.data.tasks["inbox"] = rows;
  act(() => {
    core.emit({ kind: "vaultChanged", vault: passport.vault, paths: [passport.path] });
  });
  await waitFor(() => {
    expect(within(list).queryByText("Renew passport")).toBeNull();
  });
}

describe("R-3.6.158: Add subtask", () => {
  it("opens a field under the task's subtree, indented as its subtasks, that saves each as its last subtask", async () => {
    const { core, list } = await openInbox();
    const field = await addSubtaskTo(list, "Plan the team offsite");
    expect(field).toHaveFocus();
    // After the parent's last shown subtask (and that one's own subtasks), one level in.
    const item = present(field.closest("li"));
    expect(item).toHaveAttribute("role", "presentation");
    expect(item).toHaveClass("task-row--sub");
    expect(item.style.getPropertyValue("--task-level")).toBe("1");
    expect(item.previousElementSibling).toBe(rowOf(list, "Send the invites"));
    await userEvent.type(field, "Book a bus{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    const parent = present(Object.values(core.data.tasks).flat().find((r) => r.title === "Plan the team offsite"));
    expect(core.captured[0]).toMatchObject({ text: "Book a bus", parent: { vault: parent.vault, path: parent.path, line: parent.line, id: parent.id } });
    // Kept open and empty for the next one.
    await waitFor(() => {
      expect(field).toHaveValue("");
    });
    expect(field).toHaveFocus();
    await userEvent.type(field, "Order lunch{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(2);
    });
    expect(core.captured[1]).toMatchObject({ text: "Order lunch", parent: { line: parent.line } });
  });

  /** A typed `@project(acme)`: no project has that key. */
  const ACME = { name: "acme", key: null, exists: false, token: true };
  /** Types `text` into the subtask field, waits for its preview, then saves it with Enter. */
  const saveTyped = async (core: { readonly previews: readonly { readonly text: string }[] }, field: HTMLElement, text: string) => {
    await userEvent.type(field, text);
    await waitFor(() => {
      expect(core.previews.at(-1)?.text).toBe(text);
    });
    await userEvent.keyboard("{Enter}");
  };

  it("R-3.7.15: a typed @project(key) naming no project asks Create project first; a #Name never does", async () => {
    // docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md: every route asks.
    const { core, list } = await openInbox();
    core.preview = (text, ignored) => ({
      ...emptyPreview(text, ignored),
      project: text.includes("@project(acme)") ? ACME : text.includes("#Errands") ? { name: "Errands", key: null, exists: false } : null,
    });
    const field = await addSubtaskTo(list, "Renew passport");
    await saveTyped(core, field, "Book a bus #Errands");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.captured[0]?.unknown_project).toBeUndefined();
    await saveTyped(core, field, "Call Acme @project(acme)");
    const asked = await screen.findByRole("dialog", { name: "Create project “acme”?" });
    expect(core.captured).toHaveLength(1);
    await userEvent.click(within(asked).getByRole("button", { name: en["project.createNo"] }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(2);
    });
    expect(core.captured[1]).toMatchObject({ unknown_project: "drop", parent: expect.objectContaining({ path: expect.any(String) as unknown }) as unknown });
  });

  it("R-3.7.15: Create project in a subtask's question makes it, with the parent", async () => {
    const { core, list } = await openInbox();
    core.preview = (text, ignored) => ({ ...emptyPreview(text, ignored), project: text.includes("@project(acme)") ? ACME : null });
    await saveTyped(core, await addSubtaskTo(list, "Renew passport"), "Call Acme @project(acme)");
    const asked = await screen.findByRole("dialog", { name: "Create project “acme”?" });
    expect(core.captured).toHaveLength(0);
    await userEvent.click(within(asked).getByRole("button", { name: en["project.createYes"] }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ text: "Call Acme @project(acme)", unknown_project: "create", parent: expect.objectContaining({ path: expect.any(String) as unknown }) as unknown });
  });

  it("closes on Escape, and on Enter with nothing typed, giving the task's row the focus back", async () => {
    const { core, list } = await openInbox();
    let field = await addSubtaskTo(list, "Renew passport");
    await userEvent.keyboard("{Escape}");
    expect(field).not.toBeInTheDocument();
    expect(list).toHaveFocus();
    expect(rowOf(list, "Renew passport")).toHaveAttribute("aria-selected", "true");
    // The list's keys work from there: `j` moves to the next row.
    await userEvent.keyboard("j");
    expect(rowOf(list, "Plan the team offsite")).toHaveAttribute("aria-selected", "true");
    field = await addSubtaskTo(list, "Renew passport");
    expect(rowOf(list, "Renew passport")).toHaveAttribute("aria-selected", "true");
    await userEvent.type(field, "  {Enter}");
    expect(field).not.toBeInTheDocument();
    expect(list).toHaveFocus();
    expect(core.captured).toHaveLength(0);
    // The Cancel button closes it too.
    await addSubtaskTo(list, "Renew passport");
    await userEvent.click(screen.getByRole("button", { name: en["capture.cancel"] }));
    expect(screen.queryByRole("combobox", { name: say("addSubtask.label", { title: "Renew passport" }) })).toBeNull();
  });

  // R-3.6.167 (product owner, 2026-12-11, review question app-ui-tasks#3): a subtask needs a
  // title; with only a description typed, Enter keeps the field and marks the title.
  it("keeps the field when only its description holds text, and marks the empty title on Enter", async () => {
    const { core, list } = await openInbox();
    const { field, box } = await describedOnly(list);
    await userEvent.click(field);
    await userEvent.keyboard("{Enter}");
    expect(field).toBeInTheDocument();
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    expect(box).toHaveValue("Bring the old one");
    expect(core.captured).toHaveLength(0);
  });

  // Review finding app-ui-tasks#1: description-only text must reach `onTyped` too, so closing the
  // task keeps the field with its note rather than dropping what was written (R-3.6.158).
  it("keeps the field and its description when only the description holds text and the task closes", async () => {
    const { core, list } = await openInbox();
    await userEvent.click(screen.getByRole("radio", { name: en["tasks.status.all"] }));
    const { field, box } = await describedOnly(list);
    await completePassport(list);
    expect(field).toBeInTheDocument();
    expect(field).toHaveValue("");
    expect(box).toBeInTheDocument();
    expect(box).toHaveValue("Bring the old one");
    expect(core.captured).toHaveLength(0);
  });

  // Review finding app-ui-tasks#5: picked files count as typed text does (R-3.6.39, R-3.6.158);
  // what is picked is listed as "Attached" (decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list):
  // Enter on the empty title keeps the field, and the task closing keeps it with its note.
  it("keeps the field when only a file is picked, on Enter in the empty title", async () => {
    const { core, list } = await openInbox();
    const field = await addSubtaskTo(list, "Renew passport");
    await userEvent.upload(screen.getByTestId("task-attach-input"), [new File(["%PDF"], "form.pdf", { type: "application/pdf" })]);
    await userEvent.click(field);
    await userEvent.keyboard("{Enter}");
    expect(field).toBeInTheDocument();
    expect(screen.getByRole("list", { name: en["detail.attached"] })).toHaveTextContent("form.pdf");
    expect(core.captured).toHaveLength(0);
  });

  it("keeps the field and its picked file when only a file is picked and the task closes", async () => {
    const { core, list } = await openInbox();
    await userEvent.click(screen.getByRole("radio", { name: en["tasks.status.all"] }));
    const field = await addSubtaskTo(list, "Renew passport");
    await userEvent.upload(screen.getByTestId("task-attach-input"), [new File(["%PDF"], "form.pdf", { type: "application/pdf" })]);
    await completePassport(list);
    expect(field).toBeInTheDocument();
    expect(screen.getByRole("list", { name: en["detail.attached"] })).toHaveTextContent("form.pdf");
    expect(core.captured).toHaveLength(0);
  });

  it("is offered by right-click too, and the list's keys never act on what is typed", async () => {
    const { core, list } = await openInbox();
    fireEvent.contextMenu(within(list).getByText("Renew passport"), { clientX: 200, clientY: 120 });
    await userEvent.click(screen.getByRole("menuitem", { name: en["task.addSubtask"] }));
    const field = await screen.findByRole("combobox", { name: say("addSubtask.label", { title: "Renew passport" }) });
    // `x` would complete the selected task, `j` move: here they are text.
    await userEvent.type(field, "xj");
    expect(field).toHaveValue("xj");
    expect(core.applied).toHaveLength(0);
  });

  it("is offered only on a task that counts as open (R-3.2.41)", async () => {
    const core = createDemoCore({ conflicts: false });
    const parent = task("Step 0", { path: "Plan.md" as NotePath, line: 2, status: "done", done: "2026-12-01" as PlainDate, progress: { done: 0, total: 1 } });
    // Open itself, but closed with its done parent: it carries the parent's completion.
    const closedWith = task("Step 1", { path: "Plan.md" as NotePath, line: 3, depth: 1, done: "2026-12-01" as PlainDate, parent: { line: 2, id: parent.id, title: "Step 0", status: "done" } });
    const cancelled = task("Step 2", { path: "Plan.md" as NotePath, line: 4, status: "cancelled", cancelled: "2026-12-01" as PlainDate });
    const open = task("Step 3", { path: "Plan.md" as NotePath, line: 5 });
    core.data.tasks["inbox"] = [parent, closedWith, cancelled, open];
    window.location.hash = "#/inbox";
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    await within(list).findByText("Step 3");
    // Shown as they are in "All".
    await userEvent.click(screen.getByRole("radio", { name: en["tasks.status.all"] }));
    await within(list).findByText("Step 0");
    const items = async (row: TaskRow) => {
      await userEvent.click(within(rowOf(list, row.title)).getByRole("button", { name: say("task.action.more", { title: row.title }) }));
      const names = within(screen.getByRole("menu")).getAllByRole("menuitem").map((i) => i.textContent);
      await userEvent.keyboard("{Escape}");
      return names;
    };
    expect(await items(parent)).not.toContain(en["task.addSubtask"]);
    expect(await items(closedWith)).not.toContain(en["task.addSubtask"]);
    expect(await items(cancelled)).not.toContain(en["task.addSubtask"]);
    expect(await items(open)).toContain(en["task.addSubtask"]);
  });

  it("keeps `>Name` and `#Name` as text and offers no picker for them; dates and the rest are read as always", async () => {
    const core = createDemoCore({ conflicts: false, subtasks: true });
    // A preview with a date, a `>` target and a `#` project, as the core reads "Brief agency tomorrow >Web #Site".
    const chip = (text: string, phrase: string, field: CapturePreview["chips"][number]["field"]) => {
      const at = text.indexOf(phrase);
      if (at < 0) return [];
      const start = new TextEncoder().encode(text.slice(0, at)).length;
      return [{ span: { start, end: start + new TextEncoder().encode(phrase).length }, field }];
    };
    core.preview = (text: string, ignored: readonly Span[]) => {
      const chips = [...chip(text, "tomorrow", "due"), ...chip(text, ">Web", "target"), ...chip(text, "#Site", "project")].filter((c) => !ignored.some((s) => s.start === c.span.start && s.end === c.span.end));
      const has = (f: string) => chips.some((c) => c.field === f);
      return { ...emptyPreview(text, ignored), due: has("due") ? "2026-12-05" : null, target: has("target") ? "Web" : null, project: has("project") ? { name: "Site", key: null, exists: false } : null, chips };
    };
    const { list } = await openInbox(core);
    const field = await addSubtaskTo(list, "Renew passport");
    await userEvent.type(field, "Brief agency tomorrow >W");
    // No `>` picker here.
    expect(screen.queryByRole("listbox", { name: en["capture.pickTarget"] })?.hidden ?? true).toBe(true);
    await userEvent.type(field, "eb #Site");
    // The core is asked again with the target and project kept as text; the date stays a chip.
    await waitFor(() => {
      const last = present(core.previews.at(-1));
      expect(last.text).toBe("Brief agency tomorrow >Web #Site");
      expect(last.ignored).toHaveLength(2);
    });
    const marks = () => [...present(field.closest(".capture__main")).querySelectorAll("mark")].map((m) => m.textContent);
    await waitFor(() => {
      expect(marks()).toEqual(["tomorrow"]);
    });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.ignored).toHaveLength(2);
    // No "New project" question: nothing is made.
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.data.projects.some((p) => p.title === "Site")).toBe(false);
  });

  it("gives a subtask the list's defaults but its project (R-3.6.44)", () => {
    expect(subtaskDefaults(undefined)).toBeNull();
    expect(subtaskDefaults(null)).toBeNull();
    expect(subtaskDefaults({ project: "web" })).toBeNull();
    expect(subtaskDefaults({ project: "web", due: "2026-12-04" as PlainDate, priority: "high" })).toEqual({ due: "2026-12-04", priority: "high" });
  });

  it("sends a list's defaults, the project left out, and says what they give", async () => {
    const core = createDemoCore({ conflicts: false });
    window.location.hash = "#/today";
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.today"] });
    await within(list).findByText("Water the plants");
    const field = await addSubtaskTo(list, "Water the plants");
    expect(present(field.closest("form"))).toHaveTextContent(/New tasks here: due/);
    await userEvent.type(field, "Pack{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.defaults?.due).toBeDefined();
    expect(core.captured[0]?.defaults?.project).toBeUndefined();
  });

  it("keeps the list's keys off its buttons: Enter on Cancel closes it, `x` on Add completes nothing", async () => {
    const { core, list } = await openInbox();
    const field = await addSubtaskTo(list, "Renew passport");
    await userEvent.type(field, "Book");
    const add = screen.getByRole("button", { name: en["addTask.save"] });
    add.focus();
    // `x` would complete the selected parent, `1` set its priority.
    await userEvent.keyboard("x1");
    expect(core.applied).toHaveLength(0);
    screen.getByRole("button", { name: en["capture.cancel"] }).focus();
    await userEvent.keyboard("{Enter}");
    expect(field).not.toBeInTheDocument();
    // Enter would open the parent's detail.
    expect(document.querySelector("aside.detail")).toBeNull();
    expect(list).toHaveFocus();
    expect(rowOf(list, "Renew passport")).toHaveAttribute("aria-selected", "true");
    expect(core.captured).toHaveLength(0);
  });

  it("lets keys on its buttons reach the window: F6 moves to the next region (R-3.6.107)", async () => {
    const { list } = await openInbox();
    await addSubtaskTo(list, "Renew passport");
    const cancel = screen.getByRole("button", { name: en["capture.cancel"] });
    cancel.focus();
    await userEvent.keyboard("{F6}");
    expect(present(document.getElementById("sidebar")).contains(document.activeElement)).toBe(true);
  });

  it("shows the first subtask of a task in a long list, where parents start folded", async () => {
    const core = createDemoCore({ conflicts: false });
    const steps = Array.from({ length: LONG_LIST + 1 }, (_, i) => task(`Step ${String(i)}`, { path: "Long.md" as NotePath, line: i + 2 }));
    core.data.tasks["inbox"] = steps;
    const top = present(steps[0]);
    const capture = core.capture.bind(core);
    core.capture = async (request) => {
      const saved = await capture(request);
      // The core writes it under its parent, which then has a subtask.
      const sub = task(request.text, { path: top.path, line: top.line + 1, depth: 1, parent: { line: top.line, id: top.id, title: top.title, status: "open" } });
      core.data.tasks["inbox"] = [{ ...top, progress: { done: 0, total: 1 } }, sub, ...steps.slice(1).map((s) => ({ ...s, line: s.line + 1 }))];
      return saved;
    };
    window.location.hash = "#/inbox";
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    await within(list).findByText("Step 0");
    const field = await addSubtaskTo(list, "Step 0");
    await userEvent.type(field, "Book a bus{Enter}");
    expect(await within(list).findByText("Book a bus")).toBeInTheDocument();
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "true");
    expect(present(field.closest("li")).previousElementSibling).toBe(rowOf(list, "Book a bus"));
  });

  it("closes when its task is completed while it is open: a subtask there would be closed at once", async () => {
    const { core, list } = await openInbox();
    await userEvent.click(screen.getByRole("radio", { name: en["tasks.status.all"] }));
    const field = await addSubtaskTo(list, "Renew passport");
    await userEvent.click(within(list).getByRole("checkbox", { name: say("task.complete", { title: "Renew passport" }) }));
    await waitFor(() => {
      expect(field).not.toBeInTheDocument();
    });
    expect(within(list).getByText("Renew passport")).toBeInTheDocument();
    expect(core.captured).toHaveLength(0);
  });

  it("never throws typed text away: completed meanwhile, the task keeps the field, which says why it adds nothing", async () => {
    // Review question delta2#1 (2026-12-04): closing the field dropped the text without a word.
    const { core, field } = await typedThenCompleted();
    expect(field).toBeInTheDocument();
    expect(field).toHaveValue("Book a bus");
    const form = present(field.closest("form"));
    expect(within(form).getByRole("button", { name: en["addTask.save"] })).toBeDisabled();
    field.focus();
    await userEvent.keyboard("{Enter}");
    expect(core.captured).toHaveLength(0);
    expect(field).toHaveValue("Book a bus");
    // Only the user lets it go.
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(field).not.toBeInTheDocument();
    });
  });

  it("keeps the field kept for its text after its task closed when the text is cleared, until Escape gives the list the focus back", async () => {
    // Review finding app-ui-tasks#1: clearing the text closed the field and dropped the focus to the page.
    const { core, list, field } = await typedThenCompleted();
    await userEvent.clear(field);
    expect(field).toBeInTheDocument();
    expect(field).toHaveValue("");
    expect(field).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(field).not.toBeInTheDocument();
    });
    expect(list).toHaveFocus();
    expect(core.captured).toHaveLength(0);
  });

  it("keeps the field and its text when the task leaves the list meanwhile, at the list's top", async () => {
    const { core, field, leave } = await typedInOpen();
    // Completed on another device, or only rescheduled out of the view: the list can't tell which,
    // so the note says what it knows, never that the task closed (review question app-ui-tasks#2).
    await leave();
    expect(field).toBeInTheDocument();
    expect(field).toHaveValue("Book a bus");
    expect(screen.getByText(say("addSubtask.gone", { title: "Renew passport" }))).toBeInTheDocument();
    expect(screen.queryByText(say("addSubtask.closed", { title: "Renew passport" }))).toBeNull();
    expect(present(field.closest("li")).previousElementSibling).toBeNull();
    expect(core.captured).toHaveLength(0);
  });

  it("keeps saying the task closed once it leaves the Open filter after being completed here", async () => {
    const { core, list, field, leave } = await typedInOpen();
    await completePassport(list);
    // The Open filter's core answer leaves the completed task out: this list saw it completed, so
    // the note still says it closed (R-3.6.158: "closed now" is for a task seen completed).
    await leave();
    expect(field).toHaveValue("Book a bus");
    expect(screen.getByText(say("addSubtask.closed", { title: "Renew passport" }))).toBeInTheDocument();
    expect(screen.queryByText(say("addSubtask.gone", { title: "Renew passport" }))).toBeNull();
    expect(core.captured).toHaveLength(0);
  });

  it("no longer says the task closed once it is reopened by Undo and then leaves the list", async () => {
    // Review finding delta1#1: the "seen closed" mark outlived the reopening, so a task rescheduled
    // out of the view afterwards was said to be closed (review question app-ui-tasks#2).
    const { core, list, field } = await typedThenCompleted();
    await userEvent.click(await screen.findByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(screen.queryByText(say("addSubtask.closed", { title: "Renew passport" }))).toBeNull();
    });
    await passportLeaves(core, list, (core.data.tasks["inbox"] ?? []).filter((t) => t.title !== "Renew passport"));
    expect(field).toHaveValue("Book a bus");
    expect(screen.getByText(say("addSubtask.gone", { title: "Renew passport" }))).toBeInTheDocument();
    expect(screen.queryByText(say("addSubtask.closed", { title: "Renew passport" }))).toBeNull();
    expect(core.captured).toHaveLength(0);
  });

  it("stays closed when its task leaves the Open filter and comes back: completed and reopened elsewhere, or Undo", async () => {
    const { core, list } = await openInbox();
    const inbox = core.data.tasks["inbox"] ?? [];
    const passport = present(inbox.find((t) => t.title === "Renew passport"));
    const reload = (rows: TaskRow[]) => {
      core.data.tasks["inbox"] = rows;
      act(() => {
        core.emit({ kind: "vaultChanged", vault: passport.vault, paths: [passport.path] });
      });
    };
    const field = await addSubtaskTo(list, "Renew passport");
    // Completed on another device: the task leaves the list without being shown as completed.
    reload(inbox.filter((t) => t !== passport));
    await waitFor(() => {
      expect(field).not.toBeInTheDocument();
    });
    reload(inbox);
    expect(await within(list).findByText("Renew passport")).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: say("addSubtask.label", { title: "Renew passport" }) })).toBeNull();
    // Completed here, the Open filter's core answer leaving it out, then Undo.
    const undo = core.undo.bind(core);
    core.undo = async (vault, change) => {
      const result = await undo(vault, change);
      reload(inbox);
      return result;
    };
    await addSubtaskTo(list, "Renew passport");
    await userEvent.click(within(list).getByRole("checkbox", { name: say("task.complete", { title: "Renew passport" }) }));
    reload(inbox.filter((t) => t !== passport));
    await userEvent.click(await screen.findByRole("button", { name: en["toast.undo"] }));
    expect(await within(list).findByText("Renew passport")).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: say("addSubtask.label", { title: "Renew passport" }) })).toBeNull();
  });

  it("stays under its task when a line is added above it in its note, and closes rather than move to another task", async () => {
    const core = createDemoCore({ conflicts: false });
    const rows = [task("Step 0", { path: "Plan.md" as NotePath, line: 2 }), task("Step 1", { path: "Plan.md" as NotePath, line: 3, id: null })];
    core.data.tasks["inbox"] = rows;
    window.location.hash = "#/inbox";
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    await within(list).findByText("Step 0");
    const shift = (above: string) => {
      core.data.tasks["inbox"] = [task(above, { path: "Plan.md" as NotePath, line: 2, id: null }), ...present(core.data.tasks["inbox"]).map((r) => ({ ...r, line: r.line + 1 }))];
      act(() => {
        core.emit({ kind: "vaultChanged", vault: present(rows[0]).vault, paths: ["Plan.md" as NotePath] });
      });
    };
    // With an `@id`: the field follows it.
    let field = await addSubtaskTo(list, "Step 0");
    await userEvent.type(field, "Book");
    shift("Added by an agent");
    await within(list).findByText("Added by an agent");
    expect(present(field.closest("li")).previousElementSibling).toBe(rowOf(list, "Step 0"));
    expect(field).toHaveValue("Book");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.parent).toMatchObject({ line: 3, id: present(rows[0]).id });
    await userEvent.keyboard("{Escape}");
    // Without one: another task on its line closes the field.
    field = await addSubtaskTo(list, "Step 1");
    shift("Another one");
    await within(list).findByText("Another one");
    await waitFor(() => {
      expect(field).not.toBeInTheDocument();
    });
  });

  it("says why a subtask could not be saved, keeping what was typed", async () => {
    const { core, list } = await openInbox();
    const field = await addSubtaskTo(list, "Renew passport");
    // The task went meanwhile (R-3.10.8: `notFound`).
    core.failNext("capture", new CoreError("notFound"));
    await userEvent.type(field, "Book a bus{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.notFound"]);
    expect(field).toHaveValue("Book a bus");
    expect(field).toHaveFocus();
  });
});
