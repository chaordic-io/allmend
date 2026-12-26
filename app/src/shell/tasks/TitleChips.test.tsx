// SPDX-License-Identifier: AGPL-3.0-or-later
// A title edit is saved with `edit_title` (it was `set_title`): its new `#Name` is read as capture
// reads it (docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md, R-3.7.15).
// Links in task titles as chips (R-3.6.96, R-3.6.97, R-3.6.98; docs/proposals/friendlier-linking.md
// §3.7): the same chips as the editor from one `linkStates` per list, the preview card on hover and,
// in the detail panel, on focus; `[[` and Mod+K while a title is edited.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import fc from "fast-check";
import type { ContentHash, LinkQuery, LinkRef, LinkState, NotePath, TaskId, TaskRow, TitleMark, VaultId } from "../../core/types";
import { linkStatesOf, type Answered } from "./titleChips";
import { shareReads } from "../../core/sharedReads";
import en from "../../i18n/locales/en-US.json";
import { formatHash } from "../../routing/routes";
import { coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { detailOf, keyOf, okResult, refOf, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { CARD_DELAY_MS } from "../editor/linkCard";

const words = (key: keyof typeof en, values: Record<string, string>) => Object.entries(values).reduce((s, [k, v]) => s.replace(`{${k}}`, v), en[key]);

/** The mark the core gives a link written as `written` in `title`. */
function mark(title: string, written: string, link: LinkRef, extra: Partial<TitleMark> = {}): TitleMark {
  const start = title.indexOf(written);
  return { kind: "link", span: { start, end: start + written.length }, target: link.target, link, ...extra };
}

const PLAN: LinkRef = { kind: "note", syntax: "wiki", target: "Plan" };
const SHIP: LinkRef = { kind: "task", syntax: "wiki", target: "t-ship" };
const SHIP_ROW = task("Ship it", { path: "projects/Site.md" as NotePath, line: 3, id: "t-ship" as TaskId, note_title: "Site", status: "done" });
const STATES: Record<string, LinkState> = {
  Plan: { kind: "note", path: "work/Q3 plan.md" as NotePath, title: "Q3 plan", heading_found: true },
  "t-ship": { kind: "task", path: SHIP_ROW.path, line: SHIP_ROW.line, title: "Ship it", status: "done", status_name: null, blocked: false, held_by: [] },
};

function rows(): TaskRow[] {
  const read = "Read [[Plan]]";
  const head = "Check [[Plan#Budget]] then [[@t-ship|shipping]]";
  const daily = "Review [[Plan]]";
  return [
    task(read, { title_marks: [mark(read, "[[Plan]]", PLAN)] }),
    task(head, { title_marks: [mark(head, "[[Plan#Budget]]", PLAN, { heading: "Budget" }), mark(head, "[[@t-ship|shipping]]", SHIP, { text: "shipping" })] }),
    task(daily, { path: "daily/2026-11-30.md" as NotePath, title_marks: [mark(daily, "[[Plan]]", PLAN)] }),
  ];
}

/** Leaves the Inbox for Today. */
async function away() {
  act(() => {
    window.location.hash = "#/today";
  });
  await screen.findByRole("tree", { name: en["nav.today"] });
}

/** Comes back to the Inbox and waits for its chips. */
async function back() {
  act(() => {
    window.location.hash = "#/inbox";
  });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findAllByRole("link", { name: words("link.chip.note", { text: "Q3 plan" }) });
}

async function inbox(prepare: (core: FakeCore) => void = () => undefined) {
  const core = createDemoCore({ conflicts: false });
  const listed = rows();
  core.data.tasks["inbox"] = listed;
  core.data.linkStates = { ...STATES };
  for (const row of [...listed, SHIP_ROW]) core.data.details[keyOf(refOf(row))] = detailOf(row);
  core.data.links[`${VAULT.id}|Inbox.md|t-ship`] = { task: [SHIP_ROW.path, 0] };
  // The linked task in its own note: what the link's task opens.
  const site = "# Site\n\n- [x] Ship it @id(t-ship)\n";
  core.data.notes[SHIP_ROW.path] = { text: site, parsed: coreParse(SHIP_ROW.path, site), hash: "h-site" };
  core.data.linkPreviews["t-ship"] = { kind: "task", task: detailOf(SHIP_ROW) };
  core.data.linkPreviews["Plan"] = { kind: "note", path: "work/Q3 plan.md" as NotePath, title: "Q3 plan", folder: "work", lines: [[{ kind: "text", text: "Goals for the quarter" }]] };
  prepare(core);
  const states = vi.spyOn(core, "linkStates");
  window.location.hash = "#/inbox";
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findAllByRole("link", { name: words("link.chip.note", { text: "Q3 plan" }) });
  return { core, list, states };
}

describe("R-3.6.96: links in task titles are the editor's chips", () => {
  it("a list asks for all its titles' links in one call, each from the note its title is in", async () => {
    const { states } = await inbox();
    expect(states).toHaveBeenCalledTimes(1);
    const [vault, , asked] = states.mock.calls[0] ?? [];
    expect(vault).toBe(VAULT.id);
    expect(asked?.map((q) => [q.target, q.heading ?? null, q.from])).toEqual([
      ["Plan", null, "Inbox.md"],
      ["Plan", "Budget", "Inbox.md"],
      ["t-ship", null, "Inbox.md"],
      ["Plan", null, "daily/2026-11-30.md"],
    ]);
  });

  it("shows what a link points at: a note's title, `Title › Heading`, a task's box and the link's own text", async () => {
    const { list } = await inbox();
    expect(within(list).getAllByRole("link", { name: words("link.chip.note", { text: "Q3 plan" }) })).toHaveLength(2);
    expect(within(list).getByRole("link", { name: words("link.chip.note", { text: "Q3 plan › Budget" }) })).toHaveClass("cm-link-chip", "cm-link-chip--note");
    const ship = within(list).getByRole("link", { name: `${words("link.chip.task", { text: "shipping" })}, ${en["link.chip.done"]}` });
    expect(ship).toHaveTextContent("shipping");
    expect(ship.querySelector(".cm-link-chip__check--done")).not.toBeNull();
    // In a row the chips stay out of Tab: the row's keys open them (R-3.6.14).
    expect(ship).toHaveAttribute("tabindex", "-1");
  });

  it("asks again when the vault changes, still once for the list", async () => {
    const { core, states } = await inbox();
    core.data.linkStates["Plan"] = { kind: "missing" };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["work/Q3 plan.md" as NotePath] });
    });
    await waitFor(() => {
      expect(screen.getAllByRole("link", { name: words("link.chip.missing", { target: "Plan" }) })).toHaveLength(2);
    });
    expect(states).toHaveBeenCalledTimes(2);
  });

  it("asks nothing for a change in another vault (R-3.6.154)", async () => {
    const { core, states } = await inbox();
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-other" as VaultId, paths: ["Inbox.md" as NotePath] });
    });
    // The list's own reload has come and gone; its links were not asked again.
    await act(async () => {
      await new Promise((r) => setTimeout(r, 150));
    });
    expect(states).toHaveBeenCalledTimes(1);
  });

  it("asks nothing again for links its vault answered since its last change, a list left and come back to (R-3.6.154)", async () => {
    const { states } = await inbox();
    await away();
    await back();
    expect(states).toHaveBeenCalledTimes(1);
  });

  // A note the editor saves tells the UI of no change, yet may change what a title's link shows
  // (the linked task ticked, a heading added, the note renamed): a list opened after it asks again.
  it("asks again, in a list opened after it, for links in a vault a write told the UI nothing of (R-3.6.154)", async () => {
    const { core, states } = await inbox();
    await away();
    // Another vault's write asks this vault nothing again.
    await act(async () => {
      await shareReads(core).applyOps("v-other" as VaultId, []);
    });
    await back();
    expect(states).toHaveBeenCalledTimes(1);
    await away();
    await act(async () => {
      await shareReads(core).applyOps(VAULT.id, [{ kind: "write_note", vault: VAULT.id, path: "work/Q3 plan.md" as NotePath, expected: "h-plan" as ContentHash, text: "# Q3 plan\n\n## Goals\n" }]);
    });
    await back();
    await waitFor(() => {
      expect(states).toHaveBeenCalledTimes(2);
    });
  });

  it("shows the preview card after a hover's pause; its task card opens the details or the note", async () => {
    const { list } = await inbox();
    const ship = within(list).getByRole("link", { name: /shipping/ });
    fireEvent.mouseEnter(ship);
    const card = await screen.findByRole("group", { name: words("link.card.label", { target: "t-ship" }) }, { timeout: CARD_DELAY_MS + 2000 });
    expect(within(card).getByRole("button", { name: en["link.card.open"] })).toBeInTheDocument();
    await userEvent.click(within(card).getByRole("button", { name: en["detail.openNote"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe(formatHash({ section: "notes", path: SHIP_ROW.path, line: SHIP_ROW.line }));
    });
  });
});

describe("R-3.6.97, R-3.6.107: a title link's card opens its place in a new tab or to the side", () => {
  const card = async (list: HTMLElement, name: RegExp | string, target: string) => {
    const [first] = within(list).getAllByRole("link", { name });
    fireEvent.mouseEnter(present(first));
    return screen.findByRole("group", { name: words("link.card.label", { target }) }, { timeout: CARD_DELAY_MS + 2000 });
  };
  const buttons = (found: HTMLElement) => within(found).getAllByRole("button").map((b) => b.textContent);

  it("a task's card beside a list: Open, Open note, Open in new tab, Open to the side, Copy link; a new tab shows its note at its line", async () => {
    const { list } = await inbox();
    const found = await card(list, /shipping/, "t-ship");
    expect(buttons(found)).toEqual([en["link.card.open"], en["detail.openNote"], en["tabs.openInNew"], en["tabs.openBeside"], en["link.copy"]]);
    await userEvent.click(within(found).getByRole("button", { name: en["tabs.openInNew"] }));
    await waitFor(() => {
      expect(window.location.hash).toBe(formatHash({ section: "notes", path: SHIP_ROW.path, line: SHIP_ROW.line }));
    });
    expect(within(await screen.findByRole("tablist", { name: en["tabs.label"] })).getAllByRole("tab")).toHaveLength(2);
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: words("link.card.label", { target: "t-ship" }) })).toBeNull();
    });
  });

  it("a note's card opens the note to the side, the list staying in the left pane", async () => {
    const { list } = await inbox((core) => {
      core.data.links[`${VAULT.id}|Inbox.md|Plan`] = { note: "work/Q3 plan.md" as NotePath };
    });
    const found = await card(list, words("link.chip.note", { text: "Q3 plan" }), "Plan");
    expect(buttons(found)).toEqual([en["link.card.open"], en["tabs.openInNew"], en["tabs.openBeside"], en["link.copy"]]);
    await userEvent.click(within(found).getByRole("button", { name: en["tabs.openBeside"] }));
    const right = await screen.findByRole("region", { name: en["pane.right"] });
    await waitFor(() => {
      expect(within(right).getByRole("tab")).toHaveAttribute("title", "Q3 plan");
    });
    expect(within(screen.getByRole("region", { name: en["pane.left"] })).getByRole("tree", { name: en["nav.inbox"] })).toBeInTheDocument();
    // The list stays, so the card it showed must go of itself.
    expect(screen.queryByRole("group", { name: words("link.card.label", { target: "Plan" }) })).toBeNull();
  });
});

describe("R-3.6.97: the detail panel's title links", () => {
  async function panel() {
    const view = await inbox();
    await userEvent.click(within(view.list).getByRole("button", { name: words("task.openDetails", { title: "Check [[Plan#Budget]] then [[@t-ship|shipping]]" }) }));
    const aside = await waitFor(() => {
      const found = document.querySelector<HTMLElement>("aside.detail");
      if (found === null) throw new Error("no detail panel");
      return found;
    });
    const ship = await within(aside).findByRole("link", { name: /shipping/ });
    return { ...view, aside, ship };
  }

  it("are reached by Tab and show their card on focus; Escape closes only the card", async () => {
    const { aside, ship } = await panel();
    expect(ship).toHaveAttribute("tabindex", "0");
    expect(ship.closest("button")).toBeNull();
    act(() => {
      ship.focus();
    });
    const card = await screen.findByRole("group", { name: words("link.card.label", { target: "t-ship" }) });
    expect(card).toBeInTheDocument();
    fireEvent.keyDown(ship, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: words("link.card.label", { target: "t-ship" }) })).toBeNull();
    });
    expect(aside).toBeInTheDocument();
  });

  it("a task card's Open shows that task's details in the same panel", async () => {
    const { aside, ship } = await panel();
    act(() => {
      ship.focus();
    });
    const card = await screen.findByRole("group", { name: words("link.card.label", { target: "t-ship" }) });
    await userEvent.click(within(card).getByRole("button", { name: en["link.card.open"] }));
    await waitFor(() => {
      expect(within(aside).getByRole("button", { name: "Ship it" })).toBeInTheDocument();
    });
  });

  it("a click on the title outside its links still edits it", async () => {
    const { aside } = await panel();
    await userEvent.click(within(aside).getByText(/^Check/));
    expect(within(aside).getByRole("combobox", { name: en["task.editTitle"] })).toHaveValue("Check [[Plan#Budget]] then [[@t-ship|shipping]]");
  });
});

describe("R-3.6.98: links while a title is edited", () => {
  async function editing(title = "Water the plants", prepare: (core: FakeCore) => void = () => undefined) {
    const view = await inbox((core) => {
      core.data.tasks["inbox"] = [...rows(), task(title)];
      prepare(core);
    });
    await userEvent.click(within(view.list).getByRole("button", { name: words("task.editTitleOf", { title }) }));
    const field = within(view.list).getByRole("combobox", { name: en["task.editTitle"] });
    return { ...view, field };
  }

  it("`[[` suggests notes, `[[@` tasks; a task without an id gets one when picked", async () => {
    const { field, core } = await editing("Water", (core) => {
      core.data.search = [
        { kind: "notes", vault: VAULT.id, path: "Garden.md" as NotePath, label: "Garden", insert: "Garden" },
        { kind: "tasks", vault: VAULT.id, path: "Inbox.md" as NotePath, label: "Buy seeds", insert: "", task: { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 40, id: null } },
      ];
      core.result = () => okResult({ task: { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 40, id: "t-seed" as TaskId } });
    });
    // `[[[[` types `[[` (user-event's escape).
    await userEvent.type(field, " the [[[[gar");
    const listbox = await screen.findByRole("listbox", { name: en["link.suggestions"] });
    await within(listbox).findByRole("option", { name: /Garden/ });
    await userEvent.keyboard("{Enter}");
    expect(field).toHaveValue("Water the [[Garden]]");
    await userEvent.type(field, " for [[[[@buy");
    await within(listbox).findByRole("option", { name: /Buy seeds/ });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(field).toHaveValue("Water the [[Garden]] for [[@t-seed]]");
    });
    expect(core.applied.at(-1)?.ops[0]).toMatchObject({ kind: "ensure_id" });
  });

  it("Mod+K opens the picker at the selection; the link goes in as the core writes it, and the edit goes on", async () => {
    const { field, core } = await editing("Water the plants", (core) => {
      core.data.ranked["plants"] = [{ kind: "note", vault: VAULT.id, path: "Garden.md" as NotePath, line: 1, title: "Garden", snippet: "", highlights: [], score: 1, task: null, page: null, more_pages: [] }];
    });
    act(() => {
      (field as HTMLInputElement).setSelectionRange(10, 16);
    });
    await userEvent.keyboard("{Control>}k{/Control}");
    const dialog = await screen.findByRole("dialog", { name: en["link.picker.title"] });
    expect(screen.queryByRole("dialog", { name: en["palette.title"] })).toBeNull();
    await within(dialog).findByRole("option", { name: /Garden/ });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(field).toHaveValue("Water the [[Garden|plants]]");
    });
    await waitFor(() => {
      expect(field).toHaveFocus();
    });
    await userEvent.keyboard("{Enter}");
    expect(core.applied.at(-1)?.ops[0]).toMatchObject({ kind: "edit_title", title: "Water the [[Garden|plants]]" });
  });

  it("Escape in the picker goes back to the title, still being edited", async () => {
    const { field } = await editing();
    field.focus();
    await userEvent.keyboard("{Control>}k{/Control}");
    await screen.findByRole("dialog", { name: en["link.picker.title"] });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(field).toHaveFocus();
    });
    expect(field).toHaveValue("Water the plants");
  });
});

describe("R-3.6.154: linkStatesOf (each vault's answers kept until its next change)", () => {
  const A = "v-a" as VaultId;
  const B = "v-b" as VaultId;
  const q = (target: string): LinkQuery => ({ kind: "note", syntax: "wiki", target, heading: null, from: "Inbox.md" as NotePath });
  const note = (title: string): LinkState => ({ kind: "note", path: `${title}.md` as NotePath, title, heading_found: true });
  const queries = (byVault: Record<string, readonly string[]>) => new Map(Object.entries(byVault).map(([v, ts]) => [v as VaultId, new Map(ts.map((t) => [`${v}|${t}`, q(t)] as const))] as const));

  it("asks each vault once for what it lacks, nothing for what it answered at the same revision, all again at a new one", async () => {
    const answered = new Map<VaultId, Answered>();
    const ask = vi.fn((_vault: VaultId, _from: NotePath, asked: readonly LinkQuery[]) => Promise.resolve(asked.map((x) => note(x.target))));
    const first = await linkStatesOf(queries({ [A]: ["Plan"], [B]: ["Ship"] }), new Map([[A, "1"], [B, "1"]]), answered, ask);
    expect(first.get(`${A}|Plan`)).toEqual(note("Plan"));
    expect(ask).toHaveBeenCalledTimes(2);
    // Another list over the same vaults: only the new link is asked, of its vault only.
    const second = await linkStatesOf(queries({ [A]: ["Plan", "Goals"], [B]: ["Ship"] }), new Map([[A, "1"], [B, "1"]]), answered, ask);
    expect(ask).toHaveBeenCalledTimes(3);
    expect(ask.mock.calls[2]?.[0]).toBe(A);
    expect(ask.mock.calls[2]?.[2].map((x) => x.target)).toEqual(["Goals"]);
    expect([...second.keys()].sort()).toEqual([`${A}|Goals`, `${A}|Plan`, `${B}|Ship`]);
    // B changed: B is asked for all of its links again, A for none.
    await linkStatesOf(queries({ [A]: ["Plan", "Goals"], [B]: ["Ship"] }), new Map([[A, "1"], [B, "2"]]), answered, ask);
    expect(ask).toHaveBeenCalledTimes(4);
    expect(ask.mock.calls[3]?.[0]).toBe(B);
  });

  it("gives a link with no answer as missing, and asks for it again", async () => {
    const answered = new Map<VaultId, Answered>();
    const ask = vi.fn(() => Promise.resolve([] as LinkState[]));
    const states = await linkStatesOf(queries({ [A]: ["Plan"] }), new Map([[A, "1"]]), answered, ask);
    expect(states.get(`${A}|Plan`)).toEqual({ kind: "missing" });
    await linkStatesOf(queries({ [A]: ["Plan"] }), new Map([[A, "1"]]), answered, ask);
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it("never answers from a revision other than the one asked at: any interleaving of revisions and lists gives the core's answer now", async () => {
    await fc.assert(
      fc.asyncProperty(fc.array(fc.tuple(fc.integer({ min: 0, max: 3 }), fc.subarray(["Plan", "Ship", "Goals"])), { maxLength: 20 }), async (steps) => {
        const answered = new Map<VaultId, Answered>();
        let rev = 0;
        // The core's answer names the revision it was given at: a kept one from another shows.
        const ask = (_v: VaultId, _f: NotePath, asked: readonly LinkQuery[]) => Promise.resolve(asked.map((x) => note(`${x.target}@${String(rev)}`)));
        for (const [r, targets] of steps) {
          rev = r;
          const states = await linkStatesOf(queries({ [A]: targets }), new Map([[A, String(r)]]), answered, ask);
          for (const t of targets) expect(states.get(`${A}|${t}`)).toEqual(note(`${t}@${String(r)}`));
        }
      }),
    );
  });
});
