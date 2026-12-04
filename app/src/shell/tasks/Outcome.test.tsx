// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.71: the decision handoff's Outcome (docs/proposals/agent-collaboration.md "Summary" 5,
// step 4). Completing a task an open task waits on asks for an optional Outcome, pre-filled with
// the ticked options, with `[[` suggestions; Skip completes without one, Cancel completes nothing.
// The blocked task's details show what its blockers answered (R-3.10.31).
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { Op, TaskId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, withHandoff } from "../../test/demoData";
import { detailOf, keyOf, refOf, task } from "../../test/fakeCore";
import { present, rowOf, showInbox } from "../../test/render";
import { linkContext } from "../linkContext";
import { outcomePrefill } from "./Outcome";
import { insertLink } from "../links/useLinkSuggest";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: { applied: { ops: readonly Op[] }[] }) => core.applied.at(-1)?.ops ?? [];

async function openHandoff() {
  const core = createDemoCore({ conflicts: false });
  withHandoff(core);
  const list = await showInbox(core, "Which CMS should we use?");
  return { core, list };
}

async function tick(list: HTMLElement, title: string) {
  await userEvent.click(within(rowOf(list, title)).getByRole("checkbox", { name: say("task.complete", { title }) }));
}

describe("R-3.6.71: completing a task others wait on", () => {
  it("asks for an Outcome, pre-filled with the ticked options, and writes it with the completion", async () => {
    const { core, list } = await openHandoff();
    await tick(list, "Which CMS should we use?");
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    expect(dialog).toHaveTextContent("A task is waiting on “Which CMS should we use?”.");
    const field = within(dialog).getByRole("combobox", { name: en["outcome.label"] });
    expect(field).toHaveValue("Sanity");
    expect(field).toHaveFocus();
    await userEvent.type(field, ", the agency knows it");
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.complete"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const question = present(core.data.tasks["inbox"]?.find((r) => r.title === "Which CMS should we use?"));
    expect(lastOps(core)).toEqual([{ kind: "complete", task: refOf(question), outcome: "Sanity, the agency knows it" }]);
    // The completion toast with Undo, as for any completion (R-3.6.15).
    expect(await screen.findByText(en["task.completed"])).toBeInTheDocument();
  });

  it("counts only the waiters the index calls open, not those closed with their tree (R-3.2.41)", async () => {
    const core = createDemoCore({ conflicts: false });
    withHandoff(core);
    const question = present(core.data.tasks["inbox"]?.find((r) => r.title === "Which CMS should we use?"));
    const detail = present(core.data.details[keyOf(refOf(question))]);
    // "Write the brief" is an open subtask of a done parent: its own checkbox is open, but the
    // index counts it closed with its tree, so it waits on nothing.
    const closedWithTree = { id: "t-brief" as TaskId, path: question.path, line: 90, title: "Write the brief", status: "open" as const, open: false };
    core.data.details[keyOf(refOf(question))] = { ...detail, blocks: [...detail.blocks, closedWithTree] };
    const list = await showInbox(core, "Which CMS should we use?");
    await tick(list, "Which CMS should we use?");
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    expect(dialog).toHaveTextContent("A task is waiting on “Which CMS should we use?”.");
  });

  it("offers notes for a [[ and completes the link", async () => {
    const { core, list } = await openHandoff();
    await tick(list, "Which CMS should we use?");
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    const field = within(dialog).getByRole("combobox", { name: en["outcome.label"] });
    await userEvent.clear(field);
    await userEvent.type(field, "Sanity, see [[[[CMS");
    const options = await within(dialog).findByRole("listbox", { name: en["outcome.suggestions"] });
    expect(field).toHaveAttribute("aria-expanded", "true");
    const titles = within(options)
      .getAllByRole("option")
      .map((o) => o.querySelector(".outcome__option-title")?.textContent);
    expect(titles).toContain("CMS comparison");
    // The arrow keys move through them; Enter takes the one chosen.
    const at = titles.indexOf("CMS comparison");
    for (let i = 0; i < at; i += 1) await userEvent.keyboard("{ArrowDown}");
    expect(within(options).getAllByRole("option")[at]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{Enter}");
    expect(field).toHaveValue("Sanity, see [[CMS comparison]]");
    // The suggestions closed; Enter now completes.
    expect(field).toHaveAttribute("aria-expanded", "false");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(lastOps(core)[0]).toMatchObject({ kind: "complete", outcome: "Sanity, see [[CMS comparison]]" });
    });
  });

  it("Escape closes the suggestions first, then cancels: nothing is completed", async () => {
    const { core, list } = await openHandoff();
    const before = core.applied.length;
    await tick(list, "Which CMS should we use?");
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    await userEvent.type(within(dialog).getByRole("combobox"), " [[[[CMS");
    await within(dialog).findAllByRole("option");
    await userEvent.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(within(dialog).getByRole("combobox")).toHaveAttribute("aria-expanded", "false");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(core.applied.length).toBe(before);
  });

  it("Skip completes without an Outcome; Cancel completes nothing (assumed 2026-11-29, not confirmed)", async () => {
    const { core, list } = await openHandoff();
    const question = present(core.data.tasks["inbox"]?.find((r) => r.title === "Which CMS should we use?"));
    await tick(list, question.title);
    let dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    const before = core.applied.length;
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.cancel"] }));
    expect(core.applied.length).toBe(before);
    await tick(list, question.title);
    dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.skip"] }));
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "complete", task: refOf(question) }]);
    });
  });

  it("asks nothing for a task nobody waits on", async () => {
    const { core, list } = await openHandoff();
    await tick(list, "Contentful");
    await waitFor(() => {
      expect(lastOps(core)[0]?.kind).toBe("complete");
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("sends a blank Outcome as none, and line breaks as spaces (R-3.1.71: one line)", async () => {
    const { core, list } = await openHandoff();
    await tick(list, "Which CMS should we use?");
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    const field = within(dialog).getByRole("combobox");
    await userEvent.clear(field);
    await userEvent.type(field, "   ");
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.complete"] }));
    await waitFor(() => {
      expect(lastOps(core)[0]).toEqual({ kind: "complete", task: expect.anything() as unknown });
    });
  });

  it("sends line breaks, tabs and runs of spaces in an Outcome as one line (R-3.1.71)", async () => {
    // A fresh list: the one above shows its ticked task done at once (R-3.6.154, assumed
    // 2026-12-04, not confirmed), so ticking it again there would reopen it.
    const { core, list } = await openHandoff();
    // A pasted or programmatic value with a line break, a tab and a run of spaces: one line.
    await tick(list, "Which CMS should we use?");
    const again = await screen.findByRole("dialog", { name: en["outcome.title"] });
    fireEvent.change(within(again).getByRole("combobox"), { target: { value: "Sanity\n  agency\tknows " } });
    await userEvent.click(within(again).getByRole("button", { name: en["outcome.complete"] }));
    await waitFor(() => {
      expect(lastOps(core)[0]).toMatchObject({ kind: "complete", outcome: "Sanity agency knows" });
    });
  });

  it("completes without asking when the details cannot be read (the Outcome is optional)", async () => {
    const { core, list } = await openHandoff();
    const question = present(core.data.tasks["inbox"]?.find((r) => r.title === "Which CMS should we use?"));
    core.failNext("getTask", new CoreError("io"));
    await tick(list, question.title);
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "complete", task: refOf(question) }]);
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a second ask cancels the first: a double click on the checkbox completes once", async () => {
    const { core, list } = await openHandoff();
    const question = present(core.data.tasks["inbox"]?.find((r) => r.title === "Which CMS should we use?"));
    const before = core.applied.length;
    const box = within(rowOf(list, question.title)).getByRole("checkbox", { name: say("task.complete", { title: question.title }) });
    fireEvent.click(box);
    fireEvent.click(box);
    const dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.complete"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(core.applied.length).toBe(before + 1);
    });
    expect(core.applied.flatMap((a) => a.ops).filter((op) => op.kind === "complete")).toHaveLength(1);
  });
});

describe("R-3.6.71: the pre-filled text", () => {
  it("is the task's Outcome when it has one, else its done direct subtasks", () => {
    const sub = (title: string, status: "open" | "done" | "cancelled") => task(title, { status });
    expect(outcomePrefill({ outcome: null, subtasks: [sub("A", "done"), sub("B", "open"), sub("C", "done"), sub("D", "cancelled")], options: [] })).toBe("A; C");
    expect(outcomePrefill({ outcome: "Earlier answer", subtasks: [sub("A", "done")], options: [] })).toBe("Earlier answer");
    expect(outcomePrefill({ outcome: " ", subtasks: [], options: [] })).toBe("");
  });

  it("completes a [[ link in place, keeping the text after the caret", () => {
    expect(insertLink("See [[CM", 8, "CMS comparison")).toEqual({ text: "See [[CMS comparison]]", caret: 22 });
    expect(insertLink("See [[CM]] then", 8, "CMS comparison")).toEqual({ text: "See [[CMS comparison]] then", caret: 22 });
    expect(insertLink("No link", 7, "X")).toBeNull();
  });

  it("a completed link reads back as a finished link (fast-check)", () => {
    fc.assert(
      fc.property(fc.string({ maxLength: 20 }).filter((s) => !s.includes("[[")), fc.stringMatching(/^[A-Za-z ]{0,10}$/), fc.stringMatching(/^[A-Za-z][A-Za-z ]{0,15}$/), (before, typed, insert) => {
        const text = `${before}[[${typed}`;
        const done = present(insertLink(text, text.length, insert));
        expect(done.text).toBe(`${before}[[${insert}]]`);
        expect(linkContext(done.text.slice(0, done.caret))).toBeNull();
      }),
    );
  });
});

describe("R-3.6.71: the blocked task's details show the answer", () => {
  it("lists the blocker's Outcome, ticked options and linked notes under it", async () => {
    const { list } = await openHandoff();
    await userEvent.click(within(rowOf(list, "Set up the CMS")).getByRole("button", { name: say("task.openDetails", { title: "Set up the CMS" }) }));
    const panel = await screen.findByRole("complementary", { name: "Set up the CMS" });
    const blockers = within(panel).getByRole("list", { name: en["detail.blockedBy"] });
    expect(blockers).toHaveTextContent("Outcome: Sanity: the agency knows it; notes in [[CMS comparison]]");
    expect(blockers).toHaveTextContent("Chosen: Sanity");
    const note = within(blockers).getByRole("link", { name: "CMS comparison" });
    expect(note.getAttribute("href")).toMatch(/CMS(%20| )comparison\.md/);
  });

  it("shows nothing for a blocker without an answer", async () => {
    const core = createDemoCore({ conflicts: false });
    const ship = task("Ship it", { id: null });
    const post = task("Post it", { blocked: true, blocked_by: [{ id: "t-ship", task: { id: null, path: ship.path, line: ship.line, title: ship.title, status: "open", open: true } }] });
    core.data.tasks["inbox"] = [post, ship];
    core.data.details[keyOf(refOf(post))] = detailOf(post, { answers: [{ id: "t-ship", outcome: null, ticked: [], notes: [] }] });
    const list = await showInbox(core, "Post it");
    await userEvent.click(within(rowOf(list, "Post it")).getByRole("button", { name: say("task.openDetails", { title: "Post it" }) }));
    const panel = await screen.findByRole("complementary", { name: "Post it" });
    expect(panel.querySelector(".blocker__answer")).toBeNull();
  });
});
