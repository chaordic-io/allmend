// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.167, R-3.6.39 (docs/proposals/task-description-ux.md): a task's description is added on
// request ("Description" under the title of a task being added), read in the opened task and
// edited there with Save and Cancel; the title edited in place is the title alone; files are
// attached where the task is added and in the opened task; the description's first line shows
// under each row, and a paperclip counts the files. The expectations of the always-shown box and
// of the description edited in place changed with decision
// 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o (product owner:
// "the description shouldn't be immediately editable, just shown (together with attachments)").
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { NotePath, Op, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { CoreError } from "../../core/errors";
import { detailOf, keyOf, refOf, task, type FakeCore } from "../../test/fakeCore";
import { openDetails, rowOf, showInbox } from "../../test/render";
import { settle } from "../../test/settle";
import { ERROR_MESSAGES } from "../errors";
import { descriptionLines, descriptionText } from "./description";
import { descriptionRows } from "./DescriptionBox";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: FakeCore): readonly Op[] => core.applied.at(-1)?.ops ?? [];

const CALL = "Call Bob about the plan";

/** The Inbox with one task described as `prose`, its first line given as the core gives it. */
function setup(prose: readonly string[] = ["Ask about the budget", "Second line"]): { core: FakeCore; row: TaskRow } {
  const core = createDemoCore({ conflicts: false });
  const row = task(CALL, { description: prose.length === 0 ? [] : [{ kind: "text", text: "Ask about " }, { kind: "link", text: "the budget" }] });
  core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []), row];
  core.data.details[keyOf(refOf(row))] = detailOf(row, { description: [...prose] });
  return { core, row };
}

describe("R-3.6.167: the description box's text as lines", () => {
  it("drops blank lines and keeps the others as typed", () => {
    expect(descriptionLines("")).toEqual([]);
    expect(descriptionLines("one\n\n  \ntwo  \r\nthree")).toEqual(["one", "two  ", "three"]);
  });

  it("never gives a blank line, and loses no line with something on it", () => {
    fc.assert(
      fc.property(fc.array(fc.oneof(fc.constant(""), fc.constant("  "), fc.string({ maxLength: 12 }).filter((s) => !/[\r\n]/u.test(s)))), (lines) => {
        const got = descriptionLines(lines.join("\n"));
        expect(got.every((l) => l.trim() !== "")).toBe(true);
        expect(got).toEqual(lines.filter((l) => l.trim() !== ""));
      }),
    );
  });

  it("grows from two lines to six", () => {
    expect(descriptionRows("")).toBe(2);
    expect(descriptionRows("a\nb\nc")).toBe(3);
    expect(descriptionRows("a\n".repeat(20))).toBe(6);
  });

  it("shows a link as its text", () => {
    expect(descriptionText([{ kind: "text", text: "See " }, { kind: "link", text: "the plan" }, { kind: "embed", name: "pic.png" }])).toBe("See the planpic.png");
  });
});

describe("R-3.6.167: the first line under each row", () => {
  it("shows it small under the title, links as their text, and opens the details on a click", async () => {
    const { core } = setup();
    const list = await showInbox(core, CALL);
    const line = present(rowOf(list, CALL).querySelector<HTMLElement>(".task__description"));
    expect(line).toHaveTextContent("Ask about the budget");
    expect(line).toHaveAttribute("title", "Ask about the budget");
    await userEvent.click(line);
    expect(await screen.findByRole("complementary", { name: CALL })).toBeInTheDocument();
  });

  it("shows nothing for a task without a description", async () => {
    const { core } = setup([]);
    const list = await showInbox(core, CALL);
    expect(rowOf(list, CALL).querySelector(".task__description")).toBeNull();
  });
});

/** Opens "Add task" and its description box with "Description"; the box has focus. */
async function addWithDescription(core: FakeCore) {
  await showInbox(core, CALL);
  await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
  const title = screen.getByRole("combobox", { name: en["addTask.label"] });
  // Not there until asked for.
  expect(screen.queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: en["detail.description"] }));
  const box = screen.getByRole("combobox", { name: en["detail.description"] });
  expect(box).toHaveFocus();
  // The button that opened it is gone; the keys are said beside Add.
  expect(screen.queryByRole("button", { name: en["detail.description"] })).toBeNull();
  expect(screen.getByText(say("task.addHint", { mod: "Ctrl" }))).toBeInTheDocument();
  return { title, box };
}

describe("R-3.6.167: \"Add task\" takes a description on request", () => {
  it("shows only the title until \"Description\" is pressed, and no keys hint", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    expect(screen.queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    expect(screen.queryByText(say("task.addHint", { mod: "Ctrl" }))).toBeNull();
    expect(screen.getByRole("button", { name: en["detail.description"] })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["attach.menu"] })).toBeInTheDocument();
  });

  it("Enter in the title saves both, blank lines dropped; Tab goes between them", async () => {
    const { core } = setup();
    const { title, box } = await addWithDescription(core);
    // Enter starts a line in the box: nothing is saved.
    await userEvent.type(box, "Window seat{Enter}{Enter}Not on Friday");
    expect(core.captured).toHaveLength(0);
    await userEvent.tab({ shift: true });
    expect(title).toHaveFocus();
    await userEvent.type(title, "Book flights{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ text: "Book flights", description: ["Window seat", "Not on Friday"] });
    // Emptied for the next task: the box goes again until asked for.
    expect(screen.queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
  });

  it("Ctrl+Enter in the box saves; an empty box sends no description", async () => {
    const { core } = setup();
    const { title } = await addWithDescription(core);
    await userEvent.type(title, "Water plants");
    await userEvent.click(screen.getByRole("combobox", { name: en["detail.description"] }));
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).not.toHaveProperty("description");
    // Focus is back in the title for the next task, as after Enter there.
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: en["addTask.label"] })).toHaveFocus();
    });
  });

  /** "Add task" open with only a description typed. */
  async function describedOnly() {
    const { core } = setup();
    const { title, box } = await addWithDescription(core);
    await userEvent.type(box, "Only details");
    return { core, title, box };
  }

  // Product owner, 2026-12-11: "a task/subtask without a title is invalid, so should not be
  // saved. If we filled in a description, but not a title, should highlight the title field".
  it("saves nothing without a title: it marks the title, keeps the description, and saves once a title is typed", async () => {
    const { core, title } = await describedOnly();
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(core.captured).toHaveLength(0);
    expect(title).toHaveAttribute("aria-invalid", "true");
    expect(title).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    expect(title).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    expect(core.captured).toHaveLength(0);
    await userEvent.type(title, "Ring the bank");
    expect(title).not.toHaveAttribute("aria-invalid");
    expect(screen.queryByText(en["addTask.titleMissing"])).toBeNull();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ text: "Ring the bank", description: ["Only details"] });
  });

  it("the mark follows a save attempt: a title typed then deleted, or the description emptied, marks nothing", async () => {
    // Regression (review): the mark came back when a typed title was deleted, with no new save,
    // and stayed, saying the description was kept, after the description was emptied.
    const { core, title, box } = await describedOnly();
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    expect(title).toHaveAttribute("aria-invalid", "true");
    await userEvent.type(title, "R");
    await userEvent.clear(title);
    expect(title).not.toHaveAttribute("aria-invalid");
    expect(screen.queryByText(en["addTask.titleMissing"])).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    expect(title).toHaveAttribute("aria-invalid", "true");
    await userEvent.clear(box);
    expect(title).not.toHaveAttribute("aria-invalid");
    expect(screen.queryByText(en["addTask.titleMissing"])).toBeNull();
    await userEvent.type(box, "again");
    expect(title).not.toHaveAttribute("aria-invalid");
    expect(screen.queryByText(en["addTask.titleMissing"])).toBeNull();
    expect(core.captured).toHaveLength(0);
  });

  it("offers Add only once something is typed", async () => {
    const { core } = setup();
    await addWithDescription(core);
    expect(screen.getByRole("button", { name: en["addTask.save"] })).toBeDisabled();
    await userEvent.type(screen.getByRole("combobox", { name: en["detail.description"] }), "x");
    expect(screen.getByRole("button", { name: en["addTask.save"] })).toBeEnabled();
  });

  it("keeps the list's keys out of the box", async () => {
    const { core } = setup();
    const { title, box } = await addWithDescription(core);
    await userEvent.type(title, "Plan");
    await userEvent.type(box, "x then j k");
    expect(core.applied).toHaveLength(0);
    expect(box).toHaveValue("x then j k");
  });

  it("\"Add subtask\" sends the description with the parent", async () => {
    const { core, row } = setup();
    const list = await showInbox(core, CALL);
    await userEvent.click(within(rowOf(list, CALL)).getByRole("button", { name: say("task.action.more", { title: CALL }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["task.addSubtask"] }));
    await userEvent.type(await screen.findByRole("combobox", { name: say("addSubtask.label", { title: CALL }) }), "Find the number");
    await userEvent.click(screen.getByRole("button", { name: en["detail.description"] }));
    const box = screen.getByRole("combobox", { name: en["detail.description"] });
    expect(box).toHaveFocus();
    await userEvent.type(box, "Old phone book");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ text: "Find the number", parent: refOf(row), description: ["Old phone book"] });
  });
});

const pdf = (name = "plan.pdf") => new File([new Uint8Array([37, 80, 68, 70])], name, { type: "application/pdf" });

// Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list: one Attach menu
// (File…, Note…, New note); what is picked is attached once the task is added, to its
// `Context:` list, never to its description.
describe("R-3.6.39: Attach where a task is added", () => {
  /** Attach's item `item`, from the add row's menu. */
  async function attachItem(item: "attach.file" | "attach.note" | "attach.newNote") {
    await userEvent.click(screen.getByRole("button", { name: en["attach.menu"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en[item] }));
  }

  /** The Inbox's add row opened, a PDF picked in it. */
  async function addRowWithPdf(): Promise<FakeCore> {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.upload(screen.getByTestId("task-attach-input"), [pdf()]);
    return core;
  }

  it("lists the picked files and notes, each removable, and attaches them once the task is added", async () => {
    const { core } = setup();
    const { title, box } = await addWithDescription(core);
    await userEvent.upload(screen.getByTestId("task-attach-input"), [pdf(), pdf("old.pdf")]);
    await attachItem("attach.note");
    const dialog = await screen.findByRole("dialog", { name: en["attach.noteDialog"] });
    await userEvent.click(await within(dialog).findByText("Landing page"));
    await attachItem("attach.newNote");
    const chips = screen.getByRole("list", { name: en["detail.attached"] });
    expect(within(chips).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["plan.pdf", "old.pdf", "Landing page", en["attach.newNote"]]);
    await userEvent.click(screen.getByRole("button", { name: say("task.removeFile", { name: "old.pdf" }) }));
    expect(within(chips).getAllByRole("listitem")).toHaveLength(3);
    await userEvent.type(box, "Read first");
    await userEvent.type(title, "Review the plan{Enter}");
    await waitFor(() => {
      expect(core.taskAttached).toHaveLength(1);
    });
    const added = { vault: core.captured[0]?.vault, path: "Inbox.md", line: 1, id: "t-new" };
    // The description as typed: nothing is linked in it.
    expect(core.captured[0]).toMatchObject({ text: "Review the plan", description: ["Read first"] });
    expect(lastOps(core)).toEqual([
      { kind: "set_context", task: added, add: ["[[Landing page]]"], remove: [] },
      { kind: "new_note_for_task", task: added },
    ]);
    expect(core.taskAttached).toEqual([{ task: added, fileName: "plan.pdf", size: 4 }]);
    // Emptied for the next task.
    expect(screen.queryByRole("list", { name: en["detail.attached"] })).toBeNull();
  });

  it("says why a file was refused, and still adds the task", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.upload(screen.getByTestId("task-attach-input"), [new File(["# x"], "notes.md", { type: "text/markdown" })]);
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Keep going{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(await screen.findByText(say("attach.isNote", { name: "notes.md" }))).toBeInTheDocument();
    expect(core.applied).toHaveLength(0);
  });

  it("shows the error on the row, and attaches nothing, when the capture itself fails", async () => {
    const core = await addRowWithPdf();
    core.failNext("capture", new CoreError("io"));
    const title = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(title, "Review the plan{Enter}");
    expect(await screen.findByText(en[ERROR_MESSAGES.io])).toBeInTheDocument();
    expect(core.taskAttached).toHaveLength(0);
    expect(title).toHaveValue("Review the plan");
    expect(screen.getByRole("list", { name: en["detail.attached"] })).toHaveTextContent("plan.pdf");
  });

  it.each(["linkFor", "applyOps"] as const)("says in a toast which notes weren't attached when %s fails after the task is added, and still attaches the files", async (method) => {
    // Regression (app-ui-tasks#1): a failure after the capture showed on the emptied row as if
    // the task was not added, and the picked files were dropped.
    const core = await addRowWithPdf();
    await attachItem("attach.note");
    const dialog = await screen.findByRole("dialog", { name: en["attach.noteDialog"] });
    await userEvent.click(await within(dialog).findByText("Landing page"));
    await attachItem("attach.newNote");
    core.failNext(method, new CoreError("io"));
    const title = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(title, "Review the plan{Enter}");
    const names = `Landing page and ${en["attach.newNote"]}`;
    expect(await screen.findByText(say("attach.notesFailed", { names, reason: en[ERROR_MESSAGES.io] }))).toBeInTheDocument();
    await waitFor(() => {
      expect(core.taskAttached.map((a) => a.fileName)).toEqual(["plan.pdf"]);
    });
    expect(core.captured).toHaveLength(1);
    expect(screen.queryByText(en[ERROR_MESSAGES.io])).toBeNull();
    expect(title).toHaveValue("");
  });
});

describe("R-3.6.14: the title edited in place is the title alone", () => {
  async function editing() {
    const { core, row } = setup();
    const list = await showInbox(core, CALL);
    await userEvent.click(within(rowOf(list, CALL)).getByRole("button", { name: say("task.editTitleOf", { title: CALL }) }));
    const title = screen.getByRole("combobox", { name: en["task.editTitle"] });
    return { core, row, list, title };
  }

  it("shows no description box, and the description stays under it as text", async () => {
    const { list } = await editing();
    expect(screen.queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    // The row's title is the field now; its description line is still there under it.
    const field = screen.getByRole("combobox", { name: en["task.editTitle"] });
    expect(present(field.closest(".task__body")).querySelector(".task__description")).toHaveTextContent("Ask about the budget");
    expect(list).toContainElement(field);
  });

  it("Enter writes the title alone", async () => {
    const { core, row, title } = await editing();
    await userEvent.clear(title);
    await userEvent.type(title, "Ring Bob{Enter}");
    expect(lastOps(core)).toEqual([{ kind: "set_title", task: refOf(row), title: "Ring Bob" }]);
  });

  it("keeps the edit and marks the title when it is saved empty", async () => {
    const { core, title } = await editing();
    await userEvent.clear(title);
    await userEvent.keyboard("{Enter}");
    expect(core.applied).toHaveLength(0);
    expect(title).toHaveAttribute("aria-invalid", "true");
    expect(title).toHaveAccessibleDescription(en["addTask.titleNeeded"]);
    await userEvent.type(title, "R");
    expect(title).not.toHaveAttribute("aria-invalid");
  });

  it("typing in the Mod+K picker's search leaves the mark on the still-empty title", async () => {
    // Regression (review): the picker's input events reached the edit through its portal and
    // cleared the mark while the title was still empty.
    const { core, title } = await editing();
    await userEvent.clear(title);
    await userEvent.keyboard("{Enter}");
    expect(title).toHaveAttribute("aria-invalid", "true");
    await userEvent.keyboard("{Control>}k{/Control}");
    const dialog = await screen.findByRole("dialog", { name: en["link.picker.title"] });
    await userEvent.type(within(dialog).getAllByRole("combobox")[0] ?? dialog, "x");
    expect(title).toHaveAttribute("aria-invalid", "true");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(title).toHaveFocus();
    });
    expect(title).toHaveValue("");
    expect(title).toHaveAttribute("aria-invalid", "true");
    expect(core.applied).toHaveLength(0);
  });

  it("Escape, or focus leaving, cancels", async () => {
    const { core, title } = await editing();
    await userEvent.type(title, " more");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    const again = await editing();
    fireEvent.blur(again.title, { relatedTarget: document.body });
    await settle();
    expect(screen.queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    expect(core.applied).toHaveLength(0);
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("missing");
  return value;
}

/** Holds the core's addAttachment calls until the returned function is called. */
function holdAttachments(core: FakeCore): () => void {
  const add = core.attachToTask.bind(core);
  const release: (() => void)[] = [];
  const held = new Promise<void>((resolve) => release.push(resolve));
  core.attachToTask = (...args) => held.then(() => add(...args));
  return () => {
    release.forEach((r) => {
      r();
    });
  };
}

describe("R-3.6.167: the opened task's description is read first, edited on request", () => {
  async function opened(prose: readonly string[] = ["Ask about the budget", "Second line"]) {
    const { core, row } = setup(prose);
    const list = await showInbox(core, CALL);
    const panel = await openDetails(list, CALL);
    return { core, row, panel };
  }
  const editButton = (panel: HTMLElement) => within(panel).getByRole("button", { name: en["detail.editDescription"] });

  it("shows the text, not a box; Edit opens the box with it", async () => {
    const { panel } = await opened();
    expect(within(panel).queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    expect(present(panel.querySelector(".detail__description-text"))).toHaveTextContent("Ask about the budget Second line", { normalizeWhitespace: true });
    await userEvent.click(editButton(panel));
    const box = within(panel).getByRole("combobox", { name: en["detail.description"] });
    expect(box).toHaveFocus();
    expect(box).toHaveValue("Ask about the budget\nSecond line");
  });

  it("a click on the text edits it too", async () => {
    const { panel } = await opened();
    await userEvent.click(present(panel.querySelector<HTMLElement>(".detail__description-text")));
    expect(within(panel).getByRole("combobox", { name: en["detail.description"] })).toHaveFocus();
  });

  it("without a description it offers \"Add details\", which opens the box", async () => {
    const { panel } = await opened([]);
    expect(within(panel).queryByRole("button", { name: en["detail.editDescription"] })).toBeNull();
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.descriptionPlaceholder"] }));
    expect(within(panel).getByRole("combobox", { name: en["detail.description"] })).toHaveFocus();
  });

  it("Save writes the lines, a paragraph break as two lines, and closes the box", async () => {
    const { core, row, panel } = await opened(["Ask about the budget"]);
    await userEvent.click(editButton(panel));
    const box = within(panel).getByRole("combobox", { name: en["detail.description"] });
    await userEvent.clear(box);
    await userEvent.type(box, "First{Enter}{Enter}Second");
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.saveDescription"] }));
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "set_description", task: refOf(row), lines: ["First", "Second"] }]);
    });
    await waitFor(() => {
      expect(within(panel).queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    });
  });

  it("Ctrl+Enter saves; unchanged text writes nothing", async () => {
    const { core, row, panel } = await opened();
    await userEvent.click(editButton(panel));
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(core.applied).toHaveLength(0);
    expect(within(panel).queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    await userEvent.click(editButton(panel));
    await userEvent.type(within(panel).getByRole("combobox", { name: en["detail.description"] }), " too");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "set_description", task: refOf(row), lines: ["Ask about the budget", "Second line too"] }]);
    });
  });

  it("Escape and Cancel write nothing", async () => {
    const { core, panel } = await opened();
    await userEvent.click(editButton(panel));
    await userEvent.type(within(panel).getByRole("combobox", { name: en["detail.description"] }), " lost");
    await userEvent.keyboard("{Escape}");
    expect(within(panel).queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    await userEvent.click(editButton(panel));
    await userEvent.type(within(panel).getByRole("combobox", { name: en["detail.description"] }), " lost");
    await userEvent.click(within(panel).getByRole("button", { name: en["capture.cancel"] }));
    expect(core.applied).toHaveLength(0);
  });

  it("focus leaving the section saves what was typed (never lose an edit)", async () => {
    const { core, row, panel } = await opened();
    await userEvent.click(editButton(panel));
    const box = within(panel).getByRole("combobox", { name: en["detail.description"] });
    await userEvent.type(box, " kept");
    fireEvent.blur(box, { relatedTarget: document.body });
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "set_description", task: refOf(row), lines: ["Ask about the budget", "Second line kept"] }]);
    });
  });

  it("keeps the box and its text when the write fails", async () => {
    const { core, panel } = await opened();
    await userEvent.click(editButton(panel));
    const box = within(panel).getByRole("combobox", { name: en["detail.description"] });
    await userEvent.type(box, " kept");
    core.failNext("applyOps", new CoreError("io"));
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.saveDescription"] }));
    await settle();
    expect(within(panel).getByRole("combobox", { name: en["detail.description"] })).toHaveValue("Ask about the budget\nSecond line kept");
  });

  // Decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list: a file goes
  // into the task's `Context:` list through the core, in one call; the text is not written.
  it("Attach, File… attaches the files through the core, writes no text, and shows them as cards", async () => {
    const { core, row, panel } = await opened(["Ask about the budget"]);
    await userEvent.upload(within(panel).getByTestId("task-attach-input"), [pdf()]);
    await waitFor(() => {
      expect(core.taskAttached).toEqual([{ task: refOf(row), fileName: "plan.pdf", size: 4 }]);
    });
    expect(core.applied).toHaveLength(0);
    const cards = await within(panel).findByRole("list", { name: en["detail.attached"] });
    expect(within(cards).getByRole("button", { name: say("attach.open", { name: "plan.pdf" }) })).toBeInTheDocument();
  });

  // Review finding app-ui-tasks#1: in WebKit a pressed button takes no focus, so the box's blur
  // came before Cancel's click with nothing focused next, and saved. A press in the section but
  // on the box keeps focus in the box (R-3.6.167: Cancel discards).
  it("a press on Cancel, the hint or the heading keeps focus in the box, so Cancel writes nothing", async () => {
    const { core, panel } = await opened();
    await userEvent.click(editButton(panel));
    const box = within(panel).getByRole("combobox", { name: en["detail.description"] });
    await userEvent.type(box, " lost");
    const cancel = within(panel).getByRole("button", { name: en["capture.cancel"] });
    expect(fireEvent.mouseDown(cancel)).toBe(false);
    expect(fireEvent.mouseDown(within(panel).getByRole("button", { name: en["detail.saveDescription"] }))).toBe(false);
    expect(fireEvent.mouseDown(present(panel.querySelector(".detail__description-buttons .add-task__hint")))).toBe(false);
    expect(fireEvent.mouseDown(within(panel).getByRole("heading", { name: en["detail.description"] }))).toBe(false);
    // The box itself is pressed as any text field is (the caret, a selection).
    expect(fireEvent.mouseDown(box)).toBe(true);
    fireEvent.click(cancel);
    expect(within(panel).queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    await settle();
    expect(core.applied).toHaveLength(0);
  });

  // Review finding app-ui-tasks#2: while files are attached the text is not edited.
  it("offers no edit while files are attached", async () => {
    const { core, panel } = await opened(["Ask about the budget"]);
    const release = holdAttachments(core);
    await userEvent.upload(within(panel).getByTestId("task-attach-input"), [pdf()]);
    await waitFor(() => {
      expect(editButton(panel)).toBeDisabled();
    });
    await userEvent.click(present(panel.querySelector<HTMLElement>(".detail__description-text")));
    expect(within(panel).queryByRole("combobox", { name: en["detail.description"] })).toBeNull();
    release();
    await waitFor(() => {
      expect(editButton(panel)).toBeEnabled();
    });
  });

  it("\"Add details\" is not offered while files are added", async () => {
    const { core, panel } = await opened([]);
    const release = holdAttachments(core);
    await userEvent.upload(within(panel).getByTestId("task-attach-input"), [pdf()]);
    await waitFor(() => {
      expect(within(panel).getByRole("button", { name: en["detail.descriptionPlaceholder"] })).toBeDisabled();
    });
    release();
    await waitFor(() => {
      expect(within(panel).getByRole("button", { name: en["detail.descriptionPlaceholder"] })).toBeEnabled();
    });
  });

  it("says why a file couldn't be attached", async () => {
    const { core, panel } = await opened(["Ask about the budget"]);
    core.failNext("attachToTask", new CoreError("io"));
    await userEvent.upload(within(panel).getByTestId("task-attach-input"), [pdf()]);
    expect(await screen.findByText(say("attach.failed", { name: "plan.pdf", reason: en[ERROR_MESSAGES.io] }))).toBeInTheDocument();
  });

  it("lists the task's files, then its notes, as cards in its description's section; an image as a picture", async () => {
    const { core, row } = setup(["See the plan"]);
    core.data.files["attachments/site.png"] = new Uint8Array([1]);
    core.data.details[keyOf(refOf(row))] = detailOf(row, {
      description: ["See the plan"],
      attachments: ["attachments/plan.pdf", "attachments/site.png"] as NotePath[],
      notes: [{ path: "Budget 2027.md" as NotePath, title: "Budget 2027" }],
    });
    const list = await showInbox(core, CALL);
    const panel = await openDetails(list, CALL);
    const section = present(panel.querySelector<HTMLElement>(".detail__description"));
    const cards = within(section).getByRole("list", { name: en["detail.attached"] });
    expect(within(cards).getAllByRole("listitem").map((li) => li.querySelector(".attached-card__name")?.textContent)).toEqual(["plan.pdf", "site.png", "Budget 2027"]);
    expect(within(cards).getByRole("link", { name: new RegExp("Budget 2027") })).toHaveAttribute("href", "#/notes/Budget%202027.md");
    await waitFor(() => {
      expect(cards.querySelector("img.attached-card__thumb")).not.toBeNull();
    });
    expect(present(cards.querySelector(".attached-card__thumb--type")).textContent).toBe("PDF");
  });
});

describe("R-3.6.39: a row's paperclip counts its files", () => {
  it("shows the count with words for assistive technology, and nothing without files", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.tasks["inbox"] = [task("With files", { attachments: 2 }), task("Without")];
    const list = await showInbox(core, "With files");
    const chip = present(rowOf(list, "With files").querySelector(".chip--files"));
    expect(chip).toHaveTextContent("2");
    expect(within(chip as HTMLElement).getByText("2 attachments")).toBeInTheDocument();
    expect(rowOf(list, "Without").querySelector(".chip--files")).toBeNull();
  });
});

// Claims match the code: the 0.1.2 release notes name the controls as the app labels them.
describe("R-3.6.167, R-3.6.39: the 0.1.2 release notes name what the app shows", () => {
  it("names Description, Attach and its items, Edit, Save and Cancel as labelled", () => {
    const notes = readFileSync(join(import.meta.dirname, "..", "..", "..", "..", "docs", "release-notes", "0.1.2.md"), "utf8");
    for (const key of ["detail.description", "attach.menu", "attach.file", "attach.note", "attach.newNote", "detail.attached", "attach.button", "detail.editDescription", "detail.saveDescription", "capture.cancel", "update.install", "update.checkNow"] as const) {
      expect(notes, key).toContain(`**${en[key]}**`);
    }
  });
});

describe("R-3.6.39: picked files wait for a title", () => {
  // Found by the review (rejected as unspecified, built on the owner's "a task without a title is
  // invalid … should highlight the title field"): Enter with files only did nothing and said nothing.
  it("Enter with files and no title marks the title and keeps the files", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.upload(screen.getByTestId("task-attach-input"), [pdf()]);
    const title = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.click(title);
    await userEvent.keyboard("{Enter}");
    expect(core.captured).toHaveLength(0);
    expect(title).toHaveAttribute("aria-invalid", "true");
    expect(title).toHaveAccessibleDescription(en["addTask.titleNeeded"]);
    expect(within(screen.getByRole("list", { name: en["detail.attached"] })).getAllByRole("listitem")).toHaveLength(1);
    await userEvent.type(title, "Read it");
    expect(title).not.toHaveAttribute("aria-invalid");
  });
});
