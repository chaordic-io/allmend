// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.167 (docs/proposals/task-description-field.md): a "Description" box where tasks are added
// and edited in place, the description's first line under each row, and R-3.6.17's box dropping
// blank lines (a description is its non-blank lines, R-3.1.20).
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { Op, TaskRow } from "../../core/types";
import { I18nProvider } from "../../i18n/I18nProvider";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { detailOf, keyOf, refOf, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { appStateOf, openDetails, rowOf, showInbox } from "../../test/render";
import { settle } from "../../test/settle";
import { AppStateProvider } from "../AppState";
import { ToastProvider } from "../Toast";
import { descriptionLines, descriptionText } from "./description";
import { descriptionRows } from "./DescriptionBox";
import { InlineTaskEdit } from "./InlineTaskEdit";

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

describe("R-3.6.167: \"Add task\" takes a description", () => {
  it("Tab goes from the title to the box; Enter in the title saves both, blank lines dropped", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const title = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(title, "Book flights");
    await userEvent.tab();
    const box = screen.getByRole("combobox", { name: en["detail.description"] });
    expect(box).toHaveFocus();
    // Enter starts a line in the box: nothing is saved.
    await userEvent.type(box, "Window seat{Enter}{Enter}Not on Friday");
    expect(core.captured).toHaveLength(0);
    await userEvent.click(title);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ text: "Book flights", description: ["Window seat", "Not on Friday"] });
    // Emptied for the next task, the box too.
    expect(screen.getByRole("combobox", { name: en["detail.description"] })).toHaveValue("");
  });

  it("Ctrl+Enter in the box saves; an empty box sends no description", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Water plants");
    await userEvent.click(screen.getByRole("combobox", { name: en["detail.description"] }));
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).not.toHaveProperty("description");
    // Focus is back in the title for the next task, as after Enter there (the box is drawn anew).
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: en["addTask.label"] })).toHaveFocus();
    });
  });

  /** "Add task" open with only a description typed. */
  async function describedOnly() {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    const title = screen.getByRole("combobox", { name: en["addTask.label"] });
    const box = screen.getByRole("combobox", { name: en["detail.description"] });
    await userEvent.type(box, "Only details");
    return { core, title, box };
  }

  // Product owner, 2026-12-11: "a task/subtask without a title is invalid, so should not be
  // saved. If we filled in a description, but not a title, should highlight the title field".
  it("saves nothing without a title: it marks the title, keeps the description, and saves once a title is typed", async () => {
    const { core, title } = await describedOnly();
    // Add is offered: pressing it, or Ctrl+Enter in the box, says what is missing.
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(core.captured).toHaveLength(0);
    expect(title).toHaveAttribute("aria-invalid", "true");
    expect(title).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    expect(title).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    expect(core.captured).toHaveLength(0);
    // A title typed: the mark goes, and Enter saves both.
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
    // Marked again by the next attempt, then the description emptied.
    await userEvent.click(screen.getByRole("button", { name: en["addTask.save"] }));
    expect(title).toHaveAttribute("aria-invalid", "true");
    await userEvent.clear(box);
    expect(title).not.toHaveAttribute("aria-invalid");
    expect(screen.queryByText(en["addTask.titleMissing"])).toBeNull();
    // Typing a description again is no new save attempt: the mark stays away.
    await userEvent.type(box, "again");
    expect(title).not.toHaveAttribute("aria-invalid");
    expect(screen.queryByText(en["addTask.titleMissing"])).toBeNull();
    expect(core.captured).toHaveLength(0);
  });

  it("offers Add only once something is typed", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    expect(screen.getByRole("button", { name: en["addTask.save"] })).toBeDisabled();
    await userEvent.type(screen.getByRole("combobox", { name: en["detail.description"] }), "x");
    expect(screen.getByRole("button", { name: en["addTask.save"] })).toBeEnabled();
  });

  it("keeps the list's keys out of the box", async () => {
    const { core } = setup();
    await showInbox(core, CALL);
    await userEvent.click(screen.getByRole("button", { name: en["addTask.open"] }));
    await userEvent.type(screen.getByRole("combobox", { name: en["addTask.label"] }), "Plan");
    await userEvent.type(screen.getByRole("combobox", { name: en["detail.description"] }), "x then j k");
    expect(core.applied).toHaveLength(0);
    expect(screen.getByRole("combobox", { name: en["detail.description"] })).toHaveValue("x then j k");
  });

  it("\"Add subtask\" sends the description with the parent", async () => {
    const { core, row } = setup();
    const list = await showInbox(core, CALL);
    await userEvent.click(within(rowOf(list, CALL)).getByRole("button", { name: say("task.action.more", { title: CALL }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["task.addSubtask"] }));
    await userEvent.type(await screen.findByRole("combobox", { name: say("addSubtask.label", { title: CALL }) }), "Find the number");
    await userEvent.tab();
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

describe("R-3.6.167: the title edited in place with its description", () => {
  async function editing() {
    const { core, row } = setup();
    const list = await showInbox(core, CALL);
    await userEvent.click(within(rowOf(list, CALL)).getByRole("button", { name: say("task.editTitleOf", { title: CALL }) }));
    const box = await screen.findByRole("combobox", { name: en["detail.description"] });
    await waitFor(() => {
      expect(box).toHaveValue("Ask about the budget\nSecond line");
    });
    return { core, row, list, box, title: screen.getByRole("combobox", { name: en["task.editTitle"] }) };
  }

  it("opens with the task's prose; Enter writes the description, then the title", async () => {
    const { core, row, box, title } = await editing();
    await userEvent.type(box, "{Enter}Third");
    // Focus moving from the box to the title keeps the edit.
    await userEvent.click(title);
    await userEvent.clear(title);
    await userEvent.type(title, "Call Bob{Enter}");
    expect(lastOps(core)).toEqual([
      { kind: "set_description", task: refOf(row), lines: ["Ask about the budget", "Second line", "Third"] },
      { kind: "set_title", task: refOf(row), title: "Call Bob" },
    ]);
  });

  it("keeps the edit and marks the title when it is saved empty", async () => {
    const { core, title } = await editing();
    await userEvent.clear(title);
    await userEvent.keyboard("{Enter}");
    expect(core.applied).toHaveLength(0);
    expect(title).toHaveAttribute("aria-invalid", "true");
    // It has a description: it is kept, and the message says so.
    expect(title).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    await userEvent.type(title, "R");
    expect(title).not.toHaveAttribute("aria-invalid");
  });

  it("Ctrl+Enter in the box with the title emptied saves nothing, marks the title and moves focus to it", async () => {
    const { core, box, title } = await editing();
    await userEvent.clear(title);
    await userEvent.tab();
    expect(box).toHaveFocus();
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(core.applied).toHaveLength(0);
    expect(title).toHaveAttribute("aria-invalid", "true");
    expect(title).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    expect(title).toHaveFocus();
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
    expect(screen.getByText(en["addTask.titleMissing"])).toBeInTheDocument();
    expect(core.applied).toHaveLength(0);
  });

  it("says only that a title is needed when there is no description to keep", async () => {
    const { core, box, title } = await editing();
    await userEvent.clear(box);
    await userEvent.clear(title);
    await userEvent.keyboard("{Enter}");
    expect(core.applied).toHaveLength(0);
    expect(title).toHaveAccessibleDescription(en["addTask.titleNeeded"]);
  });

  it("a later refused save updates the message when the description changed", async () => {
    // Regression (review): the message was chosen at render from the description's ref, so a
    // second refused save after the description was emptied or filled kept the old message.
    const { core, box, title } = await editing();
    await userEvent.clear(title);
    await userEvent.keyboard("{Enter}");
    expect(title).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    await userEvent.clear(box);
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(title).toHaveAccessibleDescription(en["addTask.titleNeeded"]);
    await userEvent.type(box, "Back again");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(title).toHaveAccessibleDescription(en["addTask.titleMissing"]);
    expect(core.applied).toHaveLength(0);
  });

  it("writes only the title when the description is unchanged", async () => {
    const { core, row, title } = await editing();
    await userEvent.clear(title);
    await userEvent.type(title, "Ring Bob{Enter}");
    expect(lastOps(core)).toEqual([{ kind: "set_title", task: refOf(row), title: "Ring Bob" }]);
  });

  it("Ctrl+Enter in the box writes only the description when the title is unchanged", async () => {
    const { core, row, box } = await editing();
    await userEvent.clear(box);
    await userEvent.type(box, "New only");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    expect(lastOps(core)).toEqual([{ kind: "set_description", task: refOf(row), lines: ["New only"] }]);
  });

  it("Escape in the box cancels both", async () => {
    const { core, box } = await editing();
    await userEvent.type(box, " more");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    expect(core.applied).toHaveLength(0);
  });

  it("Tab and Shift+Tab move between the title and the box and keep the edit", async () => {
    const { core, box, title } = await editing();
    await userEvent.click(title);
    await userEvent.tab();
    expect(box).toHaveFocus();
    await userEvent.tab({ shift: true });
    expect(title).toHaveFocus();
    expect(screen.getByRole("combobox", { name: en["task.editTitle"] })).toBeInTheDocument();
    expect(core.applied).toHaveLength(0);
  });

  it("keeps the prose it opened with when the task's row moves during the edit", async () => {
    const { core, row } = setup();
    const saved: { title: string; description: readonly string[] | null }[] = [];
    const edit = (r: TaskRow) => (
      <CoreProvider core={core}>
        <I18nProvider languages={["en-US"]}>
          <AppStateProvider value={appStateOf(VAULT)}>
            <ToastProvider>
              <InlineTaskEdit row={r} onSave={(title, description) => saved.push({ title, description })} onCancel={() => undefined} />
            </ToastProvider>
          </AppStateProvider>
        </I18nProvider>
      </CoreProvider>
    );
    const view = render(edit(row));
    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: en["detail.description"] })).toHaveValue("Ask about the budget\nSecond line");
    });
    // Someone adds a line above the task and changes its description elsewhere; the row moves.
    const moved = { ...row, line: row.line + 1 };
    core.data.details[keyOf(refOf(moved))] = detailOf(moved, { description: ["Changed elsewhere"] });
    view.rerender(edit(moved));
    await settle();
    const after = screen.getByRole("combobox", { name: en["detail.description"] });
    expect(after).toHaveValue("Ask about the budget\nSecond line");
    expect(after).toBeEnabled();
    expect(screen.queryByRole("alert")).toBeNull();
    const title = screen.getByRole("combobox", { name: en["task.editTitle"] });
    await userEvent.clear(title);
    await userEvent.type(title, "Ring Bob{Enter}");
    // Only the title: the prose it opened with is not written over the other change.
    expect(saved).toEqual([{ title: "Ring Bob", description: null }]);
  });

  it("says why when the prose can't be read, and Tab to the box keeps the title's edit", async () => {
    const { core } = setup();
    const list = await showInbox(core, CALL);
    core.failNext("getTask", new CoreError("notFound"));
    await userEvent.click(within(rowOf(list, CALL)).getByRole("button", { name: say("task.editTitleOf", { title: CALL }) }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.notFound"]);
    const title = screen.getByRole("combobox", { name: en["task.editTitle"] });
    await userEvent.clear(title);
    await userEvent.type(title, "Ring Bob");
    await userEvent.tab();
    const box = screen.getByRole("combobox", { name: en["detail.description"] });
    expect(box).toHaveFocus();
    expect(box).toHaveAttribute("readonly");
    await userEvent.keyboard("{Control>}{Enter}{/Control}");
    // The title is saved; nothing is written for the prose it never read.
    expect(lastOps(core).map((op) => op.kind)).toEqual(["set_title"]);
  });

  it("focus leaving both cancels", async () => {
    const { core, box } = await editing();
    await userEvent.type(box, " more");
    fireEvent.blur(box, { relatedTarget: document.body });
    await settle();
    expect(screen.queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    expect(core.applied).toHaveLength(0);
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("missing");
  return value;
}

describe("R-3.6.17: the detail panel's description drops blank lines", () => {
  it("sends a paragraph break as two lines, not a blank line the core would refuse", async () => {
    const { core, row } = setup(["Ask about the budget"]);
    const list = await showInbox(core, CALL);
    const panel = await openDetails(list, CALL);
    const box = within(panel).getByLabelText(en["detail.description"]);
    await userEvent.clear(box);
    await userEvent.type(box, "First{Enter}{Enter}Second");
    fireEvent.blur(box);
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "set_description", task: refOf(row), lines: ["First", "Second"] }]);
    });
  });
});
