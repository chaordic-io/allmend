// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.69: blockers in the app (docs/proposals/agent-collaboration.md step 2): a blocked row's
// "Blocked by …" chip beside its status chip, and the detail panel's "Blocked by" (states, links,
// Remove, missing ones), "Add blocker…" (a combobox over a search of the open tasks) and "Blocks".
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { Blocker, LinkedTask, NotePath, Op, TaskId, TaskRow, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { detailOf, keyOf, refOf, task } from "../../test/fakeCore";
import { openDetails, present, rowOf, showInbox } from "../../test/render";
import { BLOCKER_MATCHES, blockerQuery, openBlockers } from "./Blockers";
import { REST_MS } from "./rest";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: { applied: { ops: readonly Op[] }[] }) => core.applied.at(-1)?.ops ?? [];

const PLAN = "Plan.md" as NotePath;
const linked = (row: TaskRow): LinkedTask => ({ id: row.id, path: row.path, line: row.line, title: row.title, status: row.status, open: row.status === "open" });
const blocker = (row: TaskRow): Blocker => ({ id: row.id as string, task: linked(row) });

/** The demo vault's Inbox holding blocked and blocking tasks, their details and the task search. */
function setup() {
  const core = createDemoCore({ conflicts: false });
  const ship = task("Ship the landing page", { path: PLAN, id: "t-ship" as TaskId, note_title: "Plan" });
  const banners = task("Order the banners", { path: PLAN, id: "t-banners" as TaskId, note_title: "Plan" });
  const drafted = task("Draft the copy", { path: PLAN, id: "t-draft" as TaskId, note_title: "Plan", status: "done" });
  const dropped = task("Hire a photographer", { path: PLAN, id: "t-photo" as TaskId, note_title: "Plan", status: "cancelled" });
  const review = task("Review the copy", { path: PLAN, id: "t-review" as TaskId, note_title: "Plan" });
  const budget = task("Review the budget", { path: PLAN, id: "t-budget" as TaskId, note_title: "Plan" });
  // No `@id`: it can still be chosen, the core giving it one (R-3.10.29).
  const room = task("Review the room", { path: PLAN, id: null, note_title: "Plan", line: 9 });
  const post = task("Write the launch post", {
    path: PLAN,
    id: "t-post" as TaskId,
    note_title: "Plan",
    status_name: "In progress",
    blocked: true,
    blocked_by: [blocker(ship), blocker(drafted), blocker(dropped), { id: "t-gone", task: null }],
  });
  const venue = task("Book the venue", { path: PLAN, id: "t-venue" as TaskId, note_title: "Plan", blocked: true, blocked_by: [blocker(ship), blocker(banners), blocker(drafted)] });
  const snacks = task("Order snacks", { path: PLAN, id: "t-snacks" as TaskId, note_title: "Plan", blocked: false, blocked_by: [blocker(drafted), { id: "t-gone", task: null }] });
  const rows = [post, venue, snacks, ship, banners, review];
  core.data.tasks["inbox"] = rows;
  for (const r of [...rows, drafted, budget]) core.data.details[keyOf(refOf(r))] = detailOf(r);
  core.data.details[keyOf(refOf(ship))] = detailOf(ship, { blocks: [linked(post), linked(venue)] });
  // What the core's task query answers for the typed words (open tasks only, R-3.2.4): the task
  // itself and its blockers come back too, and the panel leaves them out.
  core.data.tasks[blockerQuery("the")] = [post, ship, review, budget];
  core.data.tasks[blockerQuery("review")] = [review, budget, room];
  return { core, post, venue, snacks, ship, banners, drafted, review, budget, room };
}

async function openInbox() {
  const fixture = setup();
  return { ...fixture, list: await showInbox(fixture.core, "Write the launch post") };
}

/** A promise the test lets go of, for an answer that is still on its way. */
function held() {
  let release = (): void => undefined;
  const until = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { until, release };
}

/** The words of a blocker query: each quoted group, unescaped (R-3.2.2: `\"` is `"`, `\\` is `\`). */
function wordsOf(query: string): string[] {
  const words: string[] = [];
  let i = 0;
  while (i < query.length) {
    if (words.length > 0) {
      expect(query[i]).toBe(" ");
      i += 1;
    }
    expect(query[i]).toBe('"');
    i += 1;
    let word = "";
    while (query[i] !== '"') {
      if (query[i] === "\\") i += 1;
      word += present(query[i]);
      i += 1;
    }
    i += 1;
    words.push(word);
  }
  return words;
}

const searchOptions = (panel: HTMLElement) => [...panel.querySelectorAll(".blocker-search__option")];
const chipOf = (row: HTMLElement) => row.querySelector<HTMLElement>(".chip--blocked");


describe("R-3.6.69: a blocked task's row", () => {
  it("names its one open blocker in a chip beside the status chip, never in its place", async () => {
    const { list } = await openInbox();
    const row = rowOf(list, "Write the launch post");
    const chip = present(chipOf(row));
    expect(chip).toHaveTextContent("Blocked by Ship the landing page");
    expect(chip).toHaveAttribute("title", "Blocked by Ship the landing page");
    // The status chip stays, beside it: a status and the blockers side by side (R-3.2.34).
    const status = present(row.querySelector<HTMLElement>(".chip--status"));
    expect(status).toHaveTextContent("In progress");
    expect(status.nextElementSibling).toBe(chip);
  });

  it("counts several open blockers, naming each in its tooltip and to screen readers", async () => {
    const { list } = await openInbox();
    const chip = present(chipOf(rowOf(list, "Book the venue")));
    // Two open; the done one blocks nothing (R-3.1.70).
    expect(within(chip).getByText("Blocked by 2 tasks")).toHaveAttribute("aria-hidden", "true");
    const named = "Blocked by Ship the landing page and Order the banners";
    expect(chip).toHaveAttribute("title", named);
    expect(within(chip).getByText(named)).toHaveClass("visually-hidden");
  });

  it("shows no chip when every blocker is closed or missing, nor on a task without blockers", async () => {
    const { list } = await openInbox();
    expect(chipOf(rowOf(list, "Order snacks"))).toBeNull();
    expect(chipOf(rowOf(list, "Ship the landing page"))).toBeNull();
  });

  it("takes the open blockers' titles in written order, leaving out closed and missing ones", () => {
    const { post, venue, snacks } = setup();
    expect(openBlockers(post)).toEqual(["Ship the landing page"]);
    expect(openBlockers(venue)).toEqual(["Ship the landing page", "Order the banners"]);
    expect(openBlockers(snacks)).toEqual([]);
  });

  it("leaves out a blocker closed with a task above it, as the core counts it (R-3.2.41)", () => {
    const { ship, banners } = setup();
    // Its own checkbox is open, but the core says it is not open: never an open blocker.
    const underClosed: Blocker = { id: "t-ship", task: { ...linked(ship), open: false } };
    const waiter = task("Pack the stand", { path: PLAN, blocked: true, blocked_by: [underClosed, blocker(banners)] });
    expect(underClosed.task?.status).toBe("open");
    expect(openBlockers(waiter)).toEqual(["Order the banners"]);
  });
});

describe("R-3.6.69: Blocked by and Blocks in the detail panel", () => {
  it("lists each blocker with its state, closed ones struck through, and a missing one by its id", async () => {
    const { list } = await openInbox();
    const panel = await openDetails(list, "Write the launch post");
    const blockers = within(panel).getByRole("list", { name: en["detail.blockedBy"] });
    const items = within(blockers).getAllByRole("listitem");
    expect(items.map((li) => li.textContent)).toEqual(["Ship the landing pageOpen×", "Draft the copyDone×", "Hire a photographerCanceled×", "Missing task t-gone×"]);
    expect(within(blockers).getByRole("button", { name: "Ship the landing page" })).not.toHaveClass("blocker__title--closed");
    expect(within(blockers).getByRole("button", { name: "Draft the copy" })).toHaveClass("blocker__title--closed");
    expect(within(blockers).getByRole("button", { name: "Hire a photographer" })).toHaveClass("blocker__title--closed");
    expect(within(blockers).getByRole("button", { name: say("detail.removeBlocker", { title: "t-gone" }) })).toBeInTheDocument();
    // It blocks nothing: no "Blocks" list.
    expect(within(panel).queryByRole("list", { name: en["detail.blocks"] })).toBeNull();
  });

  it("removes a blocker, a missing one too, with remove_blocker by the id as written", async () => {
    const { list, core, post } = await openInbox();
    const panel = await openDetails(list, "Write the launch post");
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.removeBlocker", { title: "Draft the copy" }) }));
    expect(lastOps(core)).toEqual([{ kind: "remove_blocker", task: refOf(post), id: "t-draft" }]);
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.removeBlocker", { title: "t-gone" }) }));
    expect(lastOps(core)).toEqual([{ kind: "remove_blocker", task: refOf(post), id: "t-gone" }]);
  });

  it("moves the focus on from a removed blocker: to the next one's Remove, after the last to Add blocker…", async () => {
    const { list } = await openInbox();
    const panel = await openDetails(list, "Write the launch post");
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.removeBlocker", { title: "Draft the copy" }) }));
    expect(within(panel).getByRole("button", { name: say("detail.removeBlocker", { title: "Hire a photographer" }) })).toHaveFocus();
    await userEvent.click(within(panel).getByRole("button", { name: say("detail.removeBlocker", { title: "t-gone" }) }));
    expect(within(panel).getByRole("button", { name: en["detail.addBlocker"] })).toHaveFocus();
  });

  it("shows a blocker it opens as loading, never as not found, until its details arrive", async () => {
    const { list, core } = await openInbox();
    const panel = await openDetails(list, "Write the launch post");
    const getTask = core.getTask.bind(core);
    const wait = held();
    const spy = vi.spyOn(core, "getTask").mockImplementation(async (ref) => {
      await wait.until;
      return getTask(ref);
    });
    await userEvent.click(within(panel).getByRole("button", { name: "Draft the copy" }));
    await waitFor(() => {
      expect(spy).toHaveBeenCalled();
    });
    expect(within(panel).getByText(en["list.loading"])).toBeInTheDocument();
    expect(within(panel).queryByRole("alert")).toBeNull();
    wait.release();
    expect(await screen.findByRole("complementary", { name: "Draft the copy" })).toBeInTheDocument();
  });

  it("opens a blocker's details from its title", async () => {
    const { list } = await openInbox();
    const panel = await openDetails(list, "Write the launch post");
    await userEvent.click(within(panel).getByRole("button", { name: "Draft the copy" }));
    // The done blocker isn't in the list; its details open all the same.
    expect(await screen.findByRole("complementary", { name: "Draft the copy" })).toBeInTheDocument();
  });

  it("lists the tasks it blocks, each title opening that task's details", async () => {
    const { list } = await openInbox();
    const panel = await openDetails(list, "Ship the landing page");
    const blocks = within(panel).getByRole("list", { name: en["detail.blocks"] });
    expect(within(blocks).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Write the launch post", "Book the venue"]);
    // Nothing blocks it: an empty "Blocked by" shows no list, only Add blocker….
    expect(within(panel).queryByRole("list", { name: en["detail.blockedBy"] })).toBeNull();
    await userEvent.click(within(blocks).getByRole("button", { name: "Book the venue" }));
    expect(await screen.findByRole("complementary", { name: "Book the venue" })).toBeInTheDocument();
  });
});

describe("R-3.6.69: Add blocker…", () => {
  /** Opens the panel of "Write the launch post" and its blocker search. */
  async function openSearch() {
    const opened = await openInbox();
    const panel = await openDetails(opened.list, "Write the launch post");
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.addBlocker"] }));
    const field = within(panel).getByRole("combobox", { name: en["detail.blockerSearch"] });
    return { ...opened, panel, field };
  }

  it("quotes each typed word, so it matches as text and never reads as a query term", () => {
    expect(blockerQuery(' due:today  "x\\ ')).toBe('"due:today" "\\"x\\\\"');
    expect(blockerQuery("   ")).toBe("");
  });

  it("quotes any text so that the core reads back exactly its words (R-3.2.2)", () => {
    const text = fc.string({ unit: fc.constantFrom("a", "é", '"', "\\", " ", "\t", "\n", "\u00a0", "\u2003", "\u3000", ":", "-", "(") });
    fc.assert(
      fc.property(text, (typed) => {
        expect(wordsOf(blockerQuery(typed))).toEqual(typed.split(/\s+/u).filter((w) => w !== ""));
      }),
    );
  });

  it("asks the core for no more than it lists plus what it leaves out, and lists at most 20", async () => {
    const opened = await openInbox();
    const many = Array.from({ length: 30 }, (_, i) => task(`Task ${String(i + 1)}`, { path: PLAN, id: `t-many${String(i)}` as TaskId, note_title: "Plan", line: 100 + i }));
    opened.core.data.tasks[blockerQuery("task")] = many;
    const panel = await openDetails(opened.list, "Write the launch post");
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.addBlocker"] }));
    await userEvent.type(within(panel).getByRole("combobox", { name: en["detail.blockerSearch"] }), "task");
    await within(panel).findByText("Task 1");
    expect(searchOptions(panel)).toHaveLength(BLOCKER_MATCHES);
    // The panel's task has four blockers: 20 + 4 + the task itself.
    expect(opened.core.queried.at(-1)?.query).toEqual({ kind: "query", text: blockerQuery("task"), limit: BLOCKER_MATCHES + 5 });
  });

  it("says in place when the search fails", async () => {
    const { panel, field, core } = await openSearch();
    const queryTasks = core.queryTasks.bind(core);
    vi.spyOn(core, "queryTasks").mockImplementation((scope, query, status, assign) =>
      query.kind === "query" && query.text === blockerQuery("review") ? Promise.reject(new CoreError("io")) : queryTasks(scope, query, status, assign),
    );
    await userEvent.type(field, "review");
    expect(await within(panel).findByRole("alert")).toBeInTheDocument();
    expect(searchOptions(panel)).toEqual([]);
  });

  it("never offers or adds the last word's matches while the new ones are on their way", async () => {
    const { panel, field, core, post, review } = await openSearch();
    await userEvent.type(field, "review");
    await within(panel).findByText("Review the copy");
    const queryTasks = core.queryTasks.bind(core);
    const wait = held();
    const spy = vi.spyOn(core, "queryTasks").mockImplementation(async (scope, query, status, assign) => {
      await wait.until;
      return queryTasks(scope, query, status, assign);
    });
    fireEvent.change(field, { target: { value: "the" } });
    await waitFor(() => {
      expect(spy).toHaveBeenCalled();
    });
    expect(searchOptions(panel)).toEqual([]);
    expect(within(panel).queryByText(en["detail.blockerNoMatch"])).toBeNull();
    fireEvent.keyDown(field, { key: "Enter" });
    expect(core.applied).toEqual([]);
    await act(async () => {
      wait.release();
      await wait.until;
    });
    await within(panel).findByText("Review the budget");
    await userEvent.keyboard("{Enter}");
    expect(lastOps(core)).toEqual([{ kind: "add_blocker", task: refOf(post), blocker: refOf(review) }]);
  });

  it("takes the focus only when it opens: a refresh leaves it where the user put it", async () => {
    const { panel, field, core, post } = await openSearch();
    await userEvent.type(field, "the");
    await within(panel).findByText("Review the copy");
    const close = within(panel).getByRole("button", { name: en["detail.close"] });
    close.focus();
    const asked = core.queried.length;
    act(() => {
      core.emit({ kind: "vaultChanged", vault: post.vault, paths: [post.path] });
    });
    await waitFor(() => {
      expect(core.queried.length).toBeGreaterThan(asked);
    });
    await within(panel).findByText("Review the copy");
    expect(close).toHaveFocus();
  });

  // R-3.6.154: the panel's task details and its blocker search follow the task's own vault only.
  it("asks the details and the search nothing again for a change in another vault, and again for one in the task's", async () => {
    const { panel, field, core, post } = await openSearch();
    await userEvent.type(field, "the");
    await within(panel).findByText("Review the copy");
    // The pointer left resting on the row's details button asks for them ahead once (R-3.6.154): done before counting.
    await act(async () => {
      await new Promise((r) => setTimeout(r, REST_MS + 50));
    });
    const details = vi.spyOn(core, "getTask");
    const searches = () => core.queried.filter((q) => q.query.kind === "query" && q.query.text === blockerQuery("the")).length;
    const asked = searches();
    const change = async (vault: VaultId) => {
      act(() => {
        core.emit({ kind: "vaultChanged", vault, paths: [post.path] });
      });
      await act(async () => {
        await new Promise((r) => setTimeout(r, 150));
      });
    };
    await change("v-other" as VaultId);
    expect(details).not.toHaveBeenCalled();
    expect(searches()).toBe(asked);
    await change(post.vault);
    await waitFor(() => {
      expect(details).toHaveBeenCalled();
      expect(searches()).toBeGreaterThan(asked);
    });
  });

  it("searches the vault's open tasks, leaving out the task itself and its blockers", async () => {
    const { panel, field, core } = await openSearch();
    expect(field).toHaveFocus();
    expect(field).toHaveAttribute("aria-expanded", "false");
    await userEvent.type(field, "the");
    const listbox = within(panel).getByRole("listbox", { name: en["detail.blockerSearch"] });
    await waitFor(() => {
      expect(within(listbox).getAllByRole("option").map((o) => o.querySelector(".blocker-search__title")?.textContent)).toEqual(["Review the copy", "Review the budget"]);
    });
    expect(field).toHaveAttribute("aria-expanded", "true");
    expect(field).toHaveAttribute("aria-controls", listbox.id);
    // Nothing written by searching.
    expect(core.applied).toEqual([]);
  });

  it("moves with the arrow keys and adds the one chosen with Enter, then gives the focus back", async () => {
    const { panel, field, core, post, budget } = await openSearch();
    await userEvent.type(field, "review");
    const listbox = within(panel).getByRole("listbox");
    await within(listbox).findByText("Review the budget");
    const options = within(listbox).getAllByRole("option");
    expect(options[0]).toHaveAttribute("aria-selected", "true");
    expect(field).toHaveAttribute("aria-activedescendant", options[0]?.id);
    await userEvent.keyboard("{ArrowDown}");
    expect(options[1]).toHaveAttribute("aria-selected", "true");
    expect(field).toHaveAttribute("aria-activedescendant", options[1]?.id);
    await userEvent.keyboard("{Enter}");
    expect(lastOps(core)).toEqual([{ kind: "add_blocker", task: refOf(post), blocker: refOf(budget) }]);
    expect(within(panel).queryByRole("combobox", { name: en["detail.blockerSearch"] })).toBeNull();
    await waitFor(() => {
      expect(within(panel).getByRole("button", { name: en["detail.addBlocker"] })).toHaveFocus();
    });
  });

  it("adds the one clicked", async () => {
    const { panel, field, core, post, review } = await openSearch();
    await userEvent.type(field, "review");
    await userEvent.click(await within(panel).findByText("Review the copy"));
    expect(lastOps(core)).toEqual([{ kind: "add_blocker", task: refOf(post), blocker: refOf(review) }]);
  });

  it("says in words when the core refuses a blocker whose @id another task has too (assumed 2026-11-29)", async () => {
    // Review question vault-core-session#1, built on the conservative option: the core refuses
    // a blocker whose duplicate id would link another task, naming the id; the toast says so,
    // and any other refusal is still worded by its code.
    const { panel, field, core } = await openSearch();
    core.failNext("applyOps", new CoreError("invalid", "duplicate", undefined, { kind: "duplicateBlockerId", id: "t-review" }));
    await userEvent.type(field, "review");
    await userEvent.click(await within(panel).findByText("Review the copy"));
    expect(await screen.findByText(say("error.duplicateBlockerId", { id: "t-review" }))).toBeInTheDocument();
    core.failNext("applyOps", new CoreError("invalid", "own"));
    await userEvent.click(within(panel).getByRole("button", { name: en["detail.addBlocker"] }));
    await userEvent.type(within(panel).getByRole("combobox", { name: en["detail.blockerSearch"] }), "review");
    await userEvent.click(await within(panel).findByText("Review the budget"));
    expect(await screen.findByText(en["error.invalid"])).toBeInTheDocument();
  });

  it("offers a task without an @id, which the core then gives one (R-3.10.29)", async () => {
    const { panel, field, core, post, room } = await openSearch();
    await userEvent.type(field, "review");
    await userEvent.click(await within(panel).findByText("Review the room"));
    expect(lastOps(core)).toEqual([{ kind: "add_blocker", task: refOf(post), blocker: refOf(room) }]);
  });

  it("closes on Escape, adding nothing and leaving the panel open, the focus back on the button", async () => {
    const { panel, field, core } = await openSearch();
    await userEvent.type(field, "review");
    await within(panel).findByText("Review the copy");
    await userEvent.keyboard("{Escape}");
    expect(within(panel).queryByRole("combobox", { name: en["detail.blockerSearch"] })).toBeNull();
    expect(screen.getByRole("complementary", { name: "Write the launch post" })).toBeInTheDocument();
    await waitFor(() => {
      expect(within(panel).getByRole("button", { name: en["detail.addBlocker"] })).toHaveFocus();
    });
    expect(core.applied).toEqual([]);
  });

  it("says so when no task matches, and Enter then adds nothing", async () => {
    const { panel, field, core } = await openSearch();
    await userEvent.type(field, "zebra");
    expect(await within(panel).findByText(en["detail.blockerNoMatch"])).toBeInTheDocument();
    await userEvent.keyboard("{Enter}");
    expect(core.applied).toEqual([]);
  });
});
