// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.70 (docs/proposals/agent-collaboration.md step 3, R-3.10.30): claims in the app. A held
// row's "Taken by …" chip and a stale claim's "Stale" chip beside the status chip; "Take this" and
// "Release claim" in the row's "…" menu and the detail panel; a refused claim in words; and the
// "moved underneath" notice, with Undo, after a write over a claim the row did not show.
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Hold, NotePath, Op, TaskId, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { cssRule } from "../../test/css";
import { detailOf, keyOf, okResult, refOf, task } from "../../test/fakeCore";
import { present, rowOf, showInbox } from "../../test/render";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: { applied: { ops: readonly Op[] }[] }) => core.applied.at(-1)?.ops ?? [];
const hold = (by: readonly string[], stale = false): Hold => ({ by, instance: by.length === 0 ? null : "one", since: "2026-11-29T08:00:00Z", stale });

const PLAN = "Plan.md" as NotePath;
const inPlan = (title: string, id: string, extra: Partial<TaskRow> = {}) => task(title, { path: PLAN, id: id as TaskId, note_title: "Plan", ...extra });

/** The Inbox with free, held, stale, blocked and waiting tasks, and their details. */
function setup() {
  const core = createDemoCore({ conflicts: false });
  const free = inPlan("Write the docs", "t-docs");
  const agent = inPlan("Fix the login bug", "t-bug", { status_name: "In progress", assignees: ["agent:claude"], hold: hold(["agent:claude"]) });
  const stale = inPlan("Update the changelog", "t-log", { status_name: "In progress", assignees: ["sam"], hold: hold(["sam"], true) });
  const nobody = inPlan("Tidy the backlog", "t-tidy", { status_name: "In progress", hold: hold([]) });
  const nobodyStale = inPlan("Sort the photos", "t-photos", { status_name: "In progress", hold: hold([], true) });
  const blocked = inPlan("Launch the site", "t-launch", { blocked: true, blocked_by: [{ id: "t-docs", task: { id: free.id, path: PLAN, line: free.line, title: free.title, status: "open", open: true } }] });
  const waiting = inPlan("Hear back from Bob", "t-bob", { status_name: "Waiting" });
  const rows = [free, agent, stale, nobody, nobodyStale, blocked, waiting];
  core.data.tasks["inbox"] = rows;
  for (const r of rows) core.data.details[keyOf(refOf(r))] = detailOf(r);
  return { core, free, agent, stale, nobody, nobodyStale, blocked, waiting };
}

async function openInbox() {
  const fixture = setup();
  return { ...fixture, list: await showInbox(fixture.core, "Write the docs") };
}

const chipOf = (row: HTMLElement) => row.querySelector<HTMLElement>(".chip--held");

async function openMore(title: string) {
  await userEvent.click(screen.getByRole("button", { name: say("task.action.more", { title }) }));
  return screen.getByRole("menu", { name: say("task.action.more", { title }) });
}

describe("R-3.6.70: the hold chip", () => {
  it("names the holder beside the status chip, an agent marked as one in its tooltip and what screen readers hear", async () => {
    const { list } = await openInbox();
    const row = rowOf(list, "Fix the login bug");
    const chip = present(chipOf(row));
    expect(chip).not.toHaveClass("chip--stale");
    expect(within(chip).getByText("Taken by claude")).toHaveAttribute("aria-hidden", "true");
    expect(chip).toHaveAttribute("title", "Taken by claude (agent)");
    expect(within(chip).getByText("Taken by claude (agent)")).toHaveClass("visually-hidden");
    // Beside the status chip, never in its place.
    expect(within(row).getByText("In progress")).toBeInTheDocument();
  });

  it("a stale claim shows the stale chip, its tooltip saying who holds it and that nothing has changed for a while", async () => {
    const { list } = await openInbox();
    const chip = present(chipOf(rowOf(list, "Update the changelog")));
    expect(chip).toHaveClass("chip--stale");
    expect(within(chip).getByText("Stale")).toHaveAttribute("aria-hidden", "true");
    expect(chip).toHaveAttribute("title", "Taken by sam, no change for a while");
    expect(within(chip).getByText("Taken by sam, no change for a while")).toHaveClass("visually-hidden");
  });

  it("a claim naming nobody shows no chip while fresh, the stale chip alone once stale", async () => {
    const { list } = await openInbox();
    expect(chipOf(rowOf(list, "Tidy the backlog"))).toBeNull();
    const chip = present(chipOf(rowOf(list, "Sort the photos")));
    expect(chip).toHaveClass("chip--stale");
    expect(chip).toHaveAttribute("title", en["task.heldStaleSomeone"]);
    // A task nobody holds has no chip.
    expect(chipOf(rowOf(list, "Write the docs"))).toBeNull();
  });
});

describe("R-3.6.70: Take this and Release claim in the row's … menu", () => {
  it("Take this on an open task nobody holds sends the claim (no force); the task then offers Release claim", async () => {
    const { core, free } = await openInbox();
    const menu = await openMore("Write the docs");
    expect(within(menu).queryByRole("menuitem", { name: en["task.releaseClaim"] })).toBeNull();
    await userEvent.click(within(menu).getByRole("menuitem", { name: en["task.take"] }));
    expect(lastOps(core)).toEqual([{ kind: "claim_task", task: refOf(free) }]);
    // The fake core claims it for the person, who has no handle: In progress, no chip.
    const list = screen.getByRole("tree", { name: en["nav.inbox"] });
    await waitFor(() => {
      expect(within(rowOf(list, "Write the docs")).getByText("In progress")).toBeInTheDocument();
    });
    expect(chipOf(rowOf(list, "Write the docs"))).toBeNull();
    const again = await openMore("Write the docs");
    expect(within(again).queryByRole("menuitem", { name: en["task.take"] })).toBeNull();
    expect(within(again).getByRole("menuitem", { name: en["task.releaseClaim"] })).toBeInTheDocument();
  });

  it("Release claim on a task someone else holds, stale or not, sends the release and the chip goes", async () => {
    const { core, list, agent, stale } = await openInbox();
    for (const [row, title] of [[agent, "Fix the login bug"], [stale, "Update the changelog"]] as const) {
      const menu = await openMore(title);
      expect(within(menu).queryByRole("menuitem", { name: en["task.take"] })).toBeNull();
      await userEvent.click(within(menu).getByRole("menuitem", { name: en["task.releaseClaim"] }));
      expect(lastOps(core)).toEqual([{ kind: "release_claim", task: refOf(row) }]);
      await waitFor(() => {
        expect(chipOf(rowOf(list, title))).toBeNull();
      });
    }
    // A release says nothing of whom it freed the task from: it is what the person asked for.
    expect(screen.queryByText(/took this task/u)).toBeNull();
  });

  it("a refused claim says why, in the app's words: blocked, another status", async () => {
    const { core } = await openInbox();
    await userEvent.click(within(await openMore("Launch the site")).getByRole("menuitem", { name: en["task.take"] }));
    expect(await screen.findByText(en["error.claimBlocked"])).toBeInTheDocument();
    await userEvent.click(within(await openMore("Hear back from Bob")).getByRole("menuitem", { name: en["task.take"] }));
    expect(await screen.findByText("This task is marked “Waiting”, so it can’t be taken.")).toBeInTheDocument();
    expect(lastOps(core)).toEqual([{ kind: "claim_task", task: refOf(core.data.tasks["inbox"]?.find((r) => r.title === "Hear back from Bob") ?? task("")) }]);
  });

  it("someone who took the task since the list was shown: the refusal names them", async () => {
    const { core, list } = await openInbox();
    // The list still shows it free; the core now has it held by sam.
    core.data.details[keyOf(refOf(present(core.data.tasks["inbox"]?.[0])))] = detailOf({ ...present(core.data.tasks["inbox"]?.[0]), hold: hold(["sam"]) });
    core.data.tasks["inbox"] = (core.data.tasks["inbox"] ?? []).map((r) => (r.title === "Write the docs" ? { ...r, hold: hold(["sam"]) } : r));
    await userEvent.click(within(await openMore("Write the docs")).getByRole("menuitem", { name: en["task.take"] }));
    expect(await screen.findByText("sam has already taken this task.")).toBeInTheDocument();
    expect(rowOf(list, "Write the docs")).toBeInTheDocument();
  });
});

describe("R-3.6.70: Take this and Release claim in the detail panel", () => {
  async function openDetails(title: string) {
    await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title }) }));
    return screen.findByRole("complementary", { name: title });
  }

  it("Take this for a task nobody holds, Release claim for a held one", async () => {
    const { core, free, agent } = await openInbox();
    let panel = await openDetails("Write the docs");
    expect(within(panel).queryByRole("button", { name: en["task.releaseClaim"] })).toBeNull();
    await userEvent.click(await within(panel).findByRole("button", { name: en["task.take"] }));
    expect(lastOps(core)).toEqual([{ kind: "claim_task", task: refOf(free) }]);
    expect(await within(panel).findByRole("button", { name: en["task.releaseClaim"] })).toBeInTheDocument();
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.close"] }));
    panel = await openDetails("Fix the login bug");
    expect(within(panel).queryByRole("button", { name: en["task.take"] })).toBeNull();
    await userEvent.click(await within(panel).findByRole("button", { name: en["task.releaseClaim"] }));
    expect(lastOps(core)).toEqual([{ kind: "release_claim", task: refOf(agent) }]);
    expect(await within(panel).findByRole("button", { name: en["task.take"] })).toBeInTheDocument();
  });
});

describe("R-3.6.70: who holds the task in the detail panel", () => {
  async function openDetails(title: string) {
    await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title }) }));
    return screen.findByRole("complementary", { name: title });
  }
  const sinceIn = (panel: HTMLElement) => within(panel).queryByText(/^Since /);

  it("shows the row's chip and since when, stale too; nothing for a fresh claim naming nobody or a free task", async () => {
    await openInbox();
    let panel = await openDetails("Fix the login bug");
    let chip = await waitFor(() => present(chipOf(panel)));
    expect(chip).not.toHaveClass("chip--stale");
    expect(chip).toHaveAttribute("title", "Taken by claude (agent)");
    expect(present(sinceIn(panel)).textContent).toMatch(/2026/);
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.close"] }));
    panel = await openDetails("Update the changelog");
    chip = await waitFor(() => present(chipOf(panel)));
    expect(chip).toHaveClass("chip--stale");
    expect(chip).toHaveAttribute("title", "Taken by sam, no change for a while");
    expect(sinceIn(panel)).not.toBeNull();
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.close"] }));
    panel = await openDetails("Tidy the backlog");
    await within(panel).findByRole("button", { name: en["task.releaseClaim"] });
    expect(chipOf(panel)).toBeNull();
    expect(sinceIn(panel)).toBeNull();
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.close"] }));
    panel = await openDetails("Write the docs");
    await within(panel).findByRole("button", { name: en["task.take"] });
    expect(chipOf(panel)).toBeNull();
    expect(sinceIn(panel)).toBeNull();
  });
});

describe("R-3.6.70: the moved-underneath notice", () => {
  it("a write over a claim the row did not show says who took the task, and Undo takes the write back", async () => {
    const { core } = await openInbox();
    core.result = () => okResult({ held_before: hold(["sam"]) });
    await userEvent.click(within(await openMore("Write the docs")).getByRole("menuitem", { name: en["task.delete"] }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "delete_task" });
    // The notice, not "Task deleted.": one toast at a time, both with the same Undo.
    expect(await screen.findByText("sam took this task a moment ago.")).toBeInTheDocument();
    expect(screen.queryByText(en["task.deleted"])).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    expect(core.undone).toEqual(["c-applied"]);
  });

  it("an agent by its name; a claim naming nobody as someone", async () => {
    const { core } = await openInbox();
    core.result = () => okResult({ held_before: hold(["agent:claude"]) });
    await userEvent.click(screen.getByRole("button", { name: say("task.action.priority", { title: "Write the docs" }) }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "High" }));
    expect(await screen.findByText("claude took this task a moment ago.")).toBeInTheDocument();
    core.result = () => okResult({ held_before: hold([]) });
    await userEvent.click(screen.getByRole("button", { name: say("task.action.priority", { title: "Write the docs" }) }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Low" }));
    expect(await screen.findByText(en["task.heldMovedSomeone"])).toBeInTheDocument();
  });

  it("no notice when the row showed that holder already, nor for a claim op", async () => {
    const { core } = await openInbox();
    /** Waits until the write has been applied and the list asked again (after any notice). */
    const settled = async (before: number) => {
      await waitFor(() => {
        expect(core.queried.length).toBeGreaterThan(before);
      });
      expect(screen.queryByText(/took this task/u)).toBeNull();
    };
    // The core's own answer (the fake reports the hold it had): the row showed claude.
    let before = core.queried.length;
    await userEvent.click(screen.getByRole("button", { name: say("task.action.priority", { title: "Fix the login bug" }) }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "High" }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "set_priority" });
    await settled(before);
    core.result = () => okResult({ held_before: hold(["sam"]) });
    before = core.queried.length;
    await userEvent.click(within(await openMore("Fix the login bug")).getByRole("menuitem", { name: en["task.releaseClaim"] }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "release_claim" });
    await settled(before);
    before = core.queried.length;
    await userEvent.click(within(await openMore("Write the docs")).getByRole("menuitem", { name: en["task.take"] }));
    expect(lastOps(core)[0]).toMatchObject({ kind: "claim_task" });
    await settled(before);
    // Deleting a task whose holder the row showed: the usual toast.
    core.result = () => okResult({ held_before: hold(["sam"], true) });
    await userEvent.click(within(await openMore("Update the changelog")).getByRole("menuitem", { name: en["task.delete"] }));
    expect(await screen.findByText(en["task.deleted"])).toBeInTheDocument();
    expect(screen.queryByText(/took this task/u)).toBeNull();
  });

  it("the toast's Undo keeps its width, so a notice that wraps at phone width never breaks the word", () => {
    // Seen at 390 px (2026-11-29): "Und" and "o" on two lines beside the notice's text.
    const undo = cssRule(".toast__undo");
    expect(undo).toContain("flex: none;");
    expect(undo).toContain("white-space: nowrap;");
  });
});
