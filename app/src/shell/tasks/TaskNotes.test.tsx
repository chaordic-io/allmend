// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's notes (docs/proposals/task-comments-and-notes.md step 3; product owner, 2026-12-06:
// "when adding a task, and/or in the context menu: an easy way to attach/create notes that the
// task links to"): "Link a note…" (R-3.6.159) and "New note for this task" (R-3.6.160) in a task's
// "…" and right-click menu and its detail panel, the Context list's notes as links, and `[[` in
// the "Add task" field (R-3.6.161).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { ApplyResult, NotePath, Op, SearchHit, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, withContextPack } from "../../test/demoData";
import { deferred } from "../../test/deferred";
import { okResult, refOf, type FakeCore } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const TITLE = "Pick a CMS #web";
const NEW_NOTE = "projects/Website relaunch/Pick a CMS.md" as NotePath;

function demo(): FakeCore {
  const core = createDemoCore({ conflicts: false });
  withContextPack(core);
  // As the core answers `new_note_for_task`: the note it made.
  core.result = (ops) => okResult({ created: ops.some((op) => op.kind === "new_note_for_task") ? NEW_NOTE : null });
  return core;
}

async function openToday(core = demo()) {
  window.location.hash = "#/today";
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.today"] });
  await within(list).findByText("Pick a CMS");
  return { core, list, row: present(core.data.tasks["today"]?.[0]) };
}

/** The ops written, all calls together. */
const written = (core: FakeCore): Op[] => core.applied.flatMap((a) => a.ops);

/** The one write was `new_note_for_task` for `row`, and the note it made is open (R-3.6.160). */
async function madeAndOpened(core: FakeCore, row: TaskRow) {
  await waitFor(() => {
    expect(window.location.hash).toBe("#/notes/projects/Website%20relaunch/Pick%20a%20CMS.md");
  });
  expect(written(core)).toEqual([{ kind: "new_note_for_task", task: refOf(row) }]);
}

/** Opens "Link a note…" from the first task's "…" menu: the dialog and its search field. */
async function openDialog() {
  const opened = await openToday();
  await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: TITLE }) }));
  await userEvent.click(screen.getByRole("menuitem", { name: en["taskNotes.link"] }));
  const dialog = await screen.findByRole("dialog", { name: say("taskNotes.linkTitle", { title: TITLE }) });
  const field = within(dialog).getByRole("combobox", { name: en["taskNotes.search"] });
  return { ...opened, dialog, field };
}

/** The link was refused: said, nothing written, the dialog open with the focus in its field. */
async function refusedKeepingFocus(core: FakeCore, dialog: HTMLElement, field: HTMLElement) {
  expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
  expect(written(core)).toEqual([]);
  expect(dialog).toBeInTheDocument();
  await waitFor(() => {
    expect(field).toHaveFocus();
  });
}

describe("R-3.6.159: Link a note… in a task's menu", () => {
  it("picks a note by its title and adds it to the task's Context list as the core writes the link", async () => {
    const { core, row, dialog, field } = await openDialog();
    expect(field).toHaveFocus();
    // With nothing typed, the vault's first notes.
    const list = within(dialog).getByRole("listbox", { name: en["taskNotes.suggestions"] });
    expect(await within(list).findByText("Landing page")).toBeInTheDocument();
    // The core finds notes by their title and text (the project's note mentions the landing page); Enter picks the first.
    await userEvent.type(field, "landing");
    await waitFor(() => {
      expect(within(list).getAllByRole("option").map((o) => o.querySelector(".outcome__option-title")?.textContent)).toEqual(["Landing page", "Website relaunch"]);
    });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(written(core)).toEqual([{ kind: "set_context", task: refOf(row), add: ["[[Landing page]]"], remove: [] }]);
    expect(await screen.findByText(say("taskNotes.linked", { note: "Landing page" }))).toBeInTheDocument();
  });

  it("is in the right-click menu too, and says so when nothing matches; Escape closes it writing nothing", async () => {
    const { core, list } = await openToday();
    fireEvent.contextMenu(within(list).getByText("Pick a CMS"), { clientX: 200, clientY: 120 });
    await userEvent.click(await screen.findByRole("menuitem", { name: en["taskNotes.link"] }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByRole("combobox"), "zebra");
    expect(await within(dialog).findByText(en["taskNotes.none"])).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(written(core)).toEqual([]);
  });
});

describe("R-3.6.159: a link that fails", () => {
  it("a refused write: says so, writes nothing, and keeps the dialog open with the focus in its field", async () => {
    const { core, dialog, field } = await openDialog();
    await within(dialog).findByText("Landing page");
    // The write is held, then refused: while it runs the field keeps the focus (a browser takes
    // it from a disabled field, and a focus() in the same tick as the re-enable does nothing).
    const held = deferred<ApplyResult>();
    const write = vi.spyOn(core, "applyOps").mockImplementationOnce(() => held.promise);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(write).toHaveBeenCalledTimes(1);
    });
    expect(field).not.toBeDisabled();
    expect(field).toHaveAttribute("aria-disabled", "true");
    expect(field).toHaveFocus();
    held.reject(new CoreError("io"));
    await refusedKeepingFocus(core, dialog, field);
    expect(field).not.toHaveAttribute("aria-disabled", "true");
    // Another try links it.
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(written(core).map((op) => op.kind)).toEqual(["set_context"]);
  });

  it("a link the core can't write: says so, writes nothing, and keeps the focus in the field", async () => {
    const { core, dialog, field } = await openDialog();
    core.failNext("linkFor", new CoreError("io"));
    await userEvent.click(await within(dialog).findByText("Landing page"));
    await refusedKeepingFocus(core, dialog, field);
  });
});

describe("R-3.6.160: New note for this task in a task's menu", () => {
  it("says so when the note can't be made, and stays where it was", async () => {
    const { core } = await openToday();
    core.failNext("applyOps", new CoreError("io"));
    await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: TITLE }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["taskNotes.new"] }));
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(written(core)).toEqual([]);
    expect(window.location.hash).toBe("#/today");
  });


  it("makes the note through the core and opens it", async () => {
    const { core, row } = await openToday();
    await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title: TITLE }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["taskNotes.new"] }));
    await madeAndOpened(core, row);
  });
});

describe("R-3.6.159, R-3.6.160: the detail panel's Context", () => {
  async function openPanel() {
    const opened = await openToday();
    await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title: TITLE }) }));
    const panel = await screen.findByRole("complementary", { name: TITLE });
    const section = await within(panel).findByRole("region", { name: en["give.context"] });
    return { ...opened, section };
  }

  it("shows each linked note as a link that opens it, and the task's text as written", async () => {
    const { section } = await openPanel();
    expect(await within(section).findByRole("link", { name: "Budget 2027" })).toHaveAttribute("href", "#/notes/Budget%202027.md");
    // A bullet without a link is text, not a link.
    expect(within(section).getByText("Keep the hosting we have; the agency prefers a headless CMS.").closest("a")).toBeNull();
  });

  it("links a note from the panel's Link a note…", async () => {
    const { core, row, section } = await openPanel();
    await userEvent.click(within(section).getByRole("button", { name: en["taskNotes.link"] }));
    const dialog = await screen.findByRole("dialog", { name: say("taskNotes.linkTitle", { title: TITLE }) });
    await userEvent.click(await within(dialog).findByText("Landing page"));
    await waitFor(() => {
      expect(written(core)).toEqual([{ kind: "set_context", task: refOf(row), add: ["[[Landing page]]"], remove: [] }]);
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  });

  it("makes and opens a new note from the panel", async () => {
    const { core, row, section } = await openPanel();
    await userEvent.click(within(section).getByRole("button", { name: en["taskNotes.new"] }));
    await madeAndOpened(core, row);
  });
});

describe("R-3.6.161: [[ in the Add task field", () => {
  it("offers notes and headings; arrows and Enter complete the link, kept in the title as typed", async () => {
    const { core } = await openToday();
    await userEvent.click(present(screen.getAllByRole("button", { name: en["addTask.open"] })[0]));
    const field = await screen.findByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "Read [[[[website");
    const list = await screen.findByRole("listbox", { name: en["capture.pickLink"] });
    await waitFor(() => {
      expect(within(list).getAllByRole("button").map((b) => b.textContent)).toEqual(["Website relaunch", "Website relaunch › Tasks"]);
    });
    expect(field).toHaveAttribute("aria-activedescendant", within(list).getAllByRole("option")[0]?.id);
    await userEvent.keyboard("{ArrowDown}");
    expect(within(list).getAllByRole("option")[1]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowUp}{Enter}");
    expect(field).toHaveValue("Read [[Website relaunch]]");
    // Enter picked; it saved nothing.
    expect(core.captured).toEqual([]);
    await userEvent.keyboard(" today{Enter}");
    await waitFor(() => {
      expect(core.captured.map((c) => c.text)).toEqual(["Read [[Website relaunch]] today"]);
    });
  });

  it("Escape closes the suggestions, not the row; a click picks", async () => {
    await openToday();
    await userEvent.click(present(screen.getAllByRole("button", { name: en["addTask.open"] })[0]));
    const field = await screen.findByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "See [[[[land");
    const list = await screen.findByRole("listbox", { name: en["capture.pickLink"] });
    await within(list).findByRole("button", { name: "Landing page" });
    await userEvent.keyboard("{Escape}");
    expect(list).not.toBeVisible();
    expect(field).toBeInTheDocument();
    await userEvent.type(field, "i");
    await userEvent.click(await within(list).findByRole("button", { name: "Landing page" }));
    expect(field).toHaveValue("See [[Landing page]]");
  });

  it("never offers the last query's notes while the new one loads: Enter then completes nothing", async () => {
    const { core } = await openToday();
    await userEvent.click(present(screen.getAllByRole("button", { name: en["addTask.open"] })[0]));
    const field = await screen.findByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "See [[[[Land");
    const list = await screen.findByRole("listbox", { name: en["capture.pickLink"] });
    await within(list).findByRole("button", { name: "Landing page" });
    // The core has not answered for `Landx` yet.
    const held = deferred<SearchHit[]>();
    const asked = vi.spyOn(core, "suggest").mockImplementationOnce(() => held.promise);
    await userEvent.type(field, "x");
    await waitFor(() => {
      expect(asked).toHaveBeenCalledTimes(1);
    });
    expect(list).not.toBeVisible();
    expect(field).not.toHaveAttribute("aria-activedescendant");
    await userEvent.keyboard("{Enter}");
    expect(field).not.toHaveValue("See [[Landing page]]");
    await waitFor(() => {
      expect(core.captured.map((c) => c.text)).toEqual(["See [[Landx"]);
    });
    await act(async () => {
      held.resolve([]);
      await Promise.resolve();
    });
  });

  it("never offers another picker's list under Notes to link while the notes load", async () => {
    const { core } = await openToday();
    await userEvent.click(present(screen.getAllByRole("button", { name: en["addTask.open"] })[0]));
    const field = await screen.findByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(field, "Ask @sa");
    const people = await screen.findByRole("listbox", { name: en["capture.pickAssignee"] });
    await within(people).findByRole("button", { name: /sam/u });
    const held = deferred<SearchHit[]>();
    const asked = vi.spyOn(core, "suggest").mockImplementationOnce(() => held.promise);
    await userEvent.type(field, " [[[[");
    await waitFor(() => {
      expect(asked).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.queryByRole("button", { name: /sam/u })).toBeNull();
    await act(async () => {
      held.resolve([]);
      await Promise.resolve();
    });
  });

  it("opens no >, @ or # picker inside a [[ (a [[Note #Heading offers headings), and offers no notes for a [[@", async () => {
    await openToday();
    await userEvent.click(present(screen.getAllByRole("button", { name: en["addTask.open"] })[0]));
    const field = await screen.findByRole("combobox", { name: en["addTask.label"] });
    for (const typed of ["Read [[[[Proj #", "Read [[[[Proj @", "Read [[[[Proj >", "Read [[[[@"]) {
      await userEvent.clear(field);
      await userEvent.type(field, typed);
      // Give a picker the time to load, were one opened.
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
      });
      for (const name of [en["capture.pickAssignee"], en["capture.pickProject"], en["capture.pickTarget"]]) {
        expect(screen.queryByRole("listbox", { name })).toBeNull();
      }
    }
    // `[[@` is a task link, which capture does not offer (R-3.6.161): no notes either.
    expect(screen.queryByRole("listbox", { name: en["capture.pickLink"] })).toBeNull();
  });
});
