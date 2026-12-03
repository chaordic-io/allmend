// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.120, R-3.6.121: a procedure's run in the app (docs/proposals/procedures.md steps 4 and
// 5): its tasks' panel says how far along it is, what it waits on, when the procedure changed
// since it started and when a decision ticked in a plain editor left its branch pending
// ("Continue the run"); completing a decision asks which option was chosen, and the op carries it,
// so the core adds that branch in the same change (R-3.1.79, R-3.10.44).
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { DecisionOption, NotePath, Op, RunState, TaskId, TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { detailOf, keyOf, okResult, refOf, task, VAULT } from "../../test/fakeCore";
import { openDetails, rowOf, showInbox } from "../../test/render";
import { settle } from "../../test/settle";
import { initialOption } from "./Outcome";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: { applied: { ops: readonly Op[] }[] }) => core.applied.at(-1)?.ops ?? [];

// A note of its own: the demo Inbox's rows take lines from a running count, and a run row on the
// same note and line would share its key (now that To do shows the run's ticked step, R-3.2.41).
const INBOX = { path: "Acme.md" as NotePath, note_title: "Acme" };
const related = (r: TaskRow) => ({ line: r.line, id: r.id, title: r.title, status: r.status });

/** The Inbox holding a run of "Client onboarding": its task, a done step, the decision and the step after it. */
function setup(run: Partial<RunState> = {}) {
  const core = createDemoCore({ conflicts: false });
  const root = task("Client onboarding: Acme", { ...INBOX, line: 20, id: "t-run1" as TaskId, progress: { done: 1, total: 3 } });
  const parent = related(root);
  const folder = task("Create the shared folder for Acme", { ...INBOX, line: 24, id: "t-run2" as TaskId, depth: 1, parent, status: "done" });
  const decision = task("Decide: which plan is Acme on?", { ...INBOX, line: 25, id: "t-run3" as TaskId, depth: 1, parent, progress: { done: 0, total: 2 } });
  const kickoff = task("Kick-off call with Acme", { ...INBOX, line: 28, id: "t-run6" as TaskId, depth: 1, parent, blocked: true });
  const options: DecisionOption[] = [
    { number: 1, line: 26, label: "Standard", section: "Standard setup", ticked: false },
    { number: 2, line: 27, label: "Enterprise", section: "Enterprise setup", ticked: false },
  ];
  const state: RunState = {
    task: related(root),
    named: "procedures/Client onboarding.md",
    procedure: { vault: VAULT.id, path: "procedures/Client onboarding.md" as NotePath, title: "Client onboarding" },
    progress: { done: 1, total: 3 },
    waiting: related(decision),
    pending: [],
    changed: false,
    ...run,
  };
  const rows = [root, folder, decision, kickoff];
  core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []), ...rows];
  for (const r of rows) core.data.details[keyOf(refOf(r))] = detailOf(r, { run: state });
  core.data.details[keyOf(refOf(decision))] = detailOf(decision, { run: state, options, subtasks: [] });
  return { core, root, decision, kickoff, state };
}


describe("R-3.6.120: a run on its tasks' panel", () => {
  it("names the procedure, how far along the run is and the decision it waits on", async () => {
    const { core } = setup();
    const list = await showInbox(core, "Client onboarding: Acme");
    const panel = await openDetails(list, "Kick-off call with Acme");
    const run = within(panel).getByRole("region", { name: en["run.heading"] });
    expect(within(run).getByRole("link", { name: "Client onboarding" })).toHaveAttribute("href", "#/notes/procedures/Client%20onboarding.md");
    expect(run).toHaveTextContent("1 of 3 steps done");
    expect(within(run).getByRole("button", { name: "Client onboarding: Acme" })).toBeInTheDocument();
    // The decision it waits on opens in the panel.
    await userEvent.click(within(run).getByRole("button", { name: "Decide: which plan is Acme on?" }));
    expect(await screen.findByRole("complementary", { name: "Decide: which plan is Acme on?" })).toBeInTheDocument();
    expect(within(run).queryByText(en["run.changed"])).toBeNull();
    await settle();
  });

  it("says when the procedure changed since the run started (§Q1 (a), R-3.1.81), and when it is gone", async () => {
    const { core } = setup({ changed: true });
    const list = await showInbox(core, "Client onboarding: Acme");
    const panel = await openDetails(list, "Client onboarding: Acme");
    const run = within(panel).getByRole("region", { name: en["run.heading"] });
    expect(within(run).getByText(en["run.changed"])).toBeInTheDocument();
    // The run's own panel does not offer itself.
    expect(within(run).queryByRole("button", { name: "Client onboarding: Acme" })).toBeNull();
    await settle();
  });

  it("says when the procedure is no procedure of the vault any more", async () => {
    const { core } = setup({ procedure: null });
    const list = await showInbox(core, "Client onboarding: Acme");
    const panel = await openDetails(list, "Kick-off call with Acme");
    expect(within(panel).getByText(say("run.missing", { name: "procedures/Client onboarding.md" }))).toBeInTheDocument();
    await settle();
  });

  it("offers Continue the run when a decision ticked in a plain editor left its branch pending (R-3.1.79)", async () => {
    const { core, decision, root } = setup({ pending: [{ line: 25, id: "t-run3" as TaskId, title: "Decide: which plan is Acme on?", status: "done" }], waiting: null });
    const list = await showInbox(core, "Client onboarding: Acme");
    const panel = await openDetails(list, "Client onboarding: Acme");
    const notice = within(panel).getByRole("status");
    expect(notice).toHaveTextContent("A decision was ticked in the file, but the steps it leads to aren’t in the run yet.");
    core.result = () => okResult({ change: "c-continue" });
    await userEvent.click(within(notice).getByRole("button", { name: en["run.continue"] }));
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "continue_run", task: refOf(root) }]);
    });
    expect(await screen.findByText(en["run.continued"])).toBeInTheDocument();
    expect(decision.id).toBe("t-run3");
    await settle();
  });

  it("is not shown for a task in no run", async () => {
    const { core } = setup();
    const plain = task("Water the plants", { ...INBOX, line: 50 });
    core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []), plain];
    core.data.details[keyOf(refOf(plain))] = detailOf(plain);
    const list = await showInbox(core, "Water the plants");
    const panel = await openDetails(list, "Water the plants");
    expect(within(panel).queryByRole("region", { name: en["run.heading"] })).toBeNull();
    await settle();
  });
});

/**
 * The fake core adds the chosen option's branch in the same change (R-3.1.79): it answers the
 * list with the branch's step once the decision went with option 2.
 */
function branchOnOption2(core: ReturnType<typeof setup>["core"], decision: TaskRow) {
  core.result = (ops) => {
    const op = ops[0];
    if (op?.kind === "complete" && op.option === "2") {
      const branch = task("Ask security for the review", { ...INBOX, line: 29, id: "t-run7" as TaskId, depth: 1, parent: related(decision) });
      core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []).map((r) => (r.id === decision.id ? { ...r, status: "done" as const } : r)), branch];
    }
    return okResult({ change: "c-decide" });
  };
}

/** Ticks the decision's checkbox in `list` and gives the decision dialog it opens. */
async function openDecision(list: HTMLElement) {
  await userEvent.click(within(rowOf(list, "Decide: which plan is Acme on?")).getByRole("checkbox", { name: say("task.complete", { title: "Decide: which plan is Acme on?" }) }));
  return screen.findByRole("dialog", { name: en["outcome.title"] });
}

/** The op went with option 2 and no Outcome, and the branch's step is in the list. */
async function expectBranch(core: ReturnType<typeof setup>["core"], decision: TaskRow, list: HTMLElement) {
  await waitFor(() => {
    expect(lastOps(core)).toEqual([{ kind: "complete", task: refOf(decision), option: "2" }]);
  });
  expect(await within(list).findByText("Ask security for the review")).toBeInTheDocument();
  await settle();
}

describe("R-3.6.121: the decision dialog picks the option", () => {
  it("starts with the one ticked option, else none", () => {
    const o = (number: number, ticked: boolean): DecisionOption => ({ number, line: number, label: String(number), section: null, ticked });
    expect(initialOption([o(1, false), o(2, true)])).toBe(2);
    expect(initialOption([o(1, true), o(2, true)])).toBeNull();
    expect(initialOption([o(1, false)])).toBeNull();
  });

  it("asks which option was chosen, insists on one, and completes with it; the branch arrives", async () => {
    const { core, decision } = setup();
    const list = await showInbox(core, "Decide: which plan is Acme on?");
    branchOnOption2(core, decision);
    const dialog = await openDecision(list);
    expect(dialog).toHaveTextContent(say("outcome.decisionIntro", { title: "Decide: which plan is Acme on?" }));
    const group = within(dialog).getByRole("group", { name: en["outcome.options"] });
    const radios = within(group).getAllByRole("radio");
    expect(radios.map((r) => r.closest("label")?.textContent)).toEqual([`Standard ${say("outcome.optionSection", { section: "Standard setup" })}`, `Enterprise ${say("outcome.optionSection", { section: "Enterprise setup" })}`]);
    // No option chosen: Complete says so, moves to the options and completes nothing.
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.complete"] }));
    const alert = within(dialog).getByRole("alert");
    expect(alert).toHaveTextContent(en["outcome.chooseOption"]);
    expect(group).toHaveAttribute("aria-invalid", "true");
    expect(radios[0]).toHaveFocus();
    expect(core.applied.flatMap((a) => a.ops).filter((op) => op.kind === "complete")).toEqual([]);
    // The arrow keys choose, as radio buttons do; Skip completes with it and no Outcome.
    await userEvent.keyboard("{ArrowDown}");
    expect(radios[1]).toBeChecked();
    expect(within(dialog).queryByRole("alert")).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.skip"] }));
    await expectBranch(core, decision, list);
  });

  it("with another option ticked in the file, completes with the one chosen; the branch arrives (R-3.1.79)", async () => {
    // Review question app-ui-tasks#1: "Standard" was ticked in the file. The dialog starts with
    // it, the person chooses "Enterprise", and the op carries that option alone: the core ticks
    // it and cancels "Standard" in the same change, so exactly one is ticked and the branch goes in.
    const { core, decision, state } = setup();
    const options: DecisionOption[] = [
      { number: 1, line: 26, label: "Standard", section: "Standard setup", ticked: true },
      { number: 2, line: 27, label: "Enterprise", section: "Enterprise setup", ticked: false },
    ];
    core.data.details[keyOf(refOf(decision))] = detailOf(decision, { run: state, options, subtasks: [] });
    const list = await showInbox(core, "Decide: which plan is Acme on?");
    branchOnOption2(core, decision);
    const dialog = await openDecision(list);
    expect(within(dialog).getByRole("radio", { name: /^Standard/u })).toBeChecked();
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Enterprise/u }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.skip"] }));
    await expectBranch(core, decision, list);
  });

  it("writes the Outcome with the option; Cancel completes nothing", async () => {
    const { core, decision } = setup();
    const list = await showInbox(core, "Decide: which plan is Acme on?");
    const box = () => within(rowOf(list, "Decide: which plan is Acme on?")).getByRole("checkbox", { name: say("task.complete", { title: "Decide: which plan is Acme on?" }) });
    await userEvent.click(box());
    let dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    await userEvent.click(within(dialog).getByRole("button", { name: en["outcome.cancel"] }));
    expect(core.applied.flatMap((a) => a.ops).filter((op) => op.kind === "complete")).toEqual([]);
    await userEvent.click(box());
    dialog = await screen.findByRole("dialog", { name: en["outcome.title"] });
    await userEvent.click(within(dialog).getByRole("radio", { name: new RegExp("^Standard", "u") }));
    await userEvent.type(within(dialog).getByRole("combobox", { name: en["outcome.label"] }), "Small team{Enter}");
    await waitFor(() => {
      expect(lastOps(core)).toEqual([{ kind: "complete", task: refOf(decision), outcome: "Small team", option: "1" }]);
    });
    await settle();
  });
});
