// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.91 to R-3.6.94: the Agents page's day and week, bars, timeline and live notices, from the
// demo's activity and reads (test/demoData.ts `withAgents`).
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en-US.json";
import fr from "../../i18n/locales/fr-FR.json";
import { agentsPage } from "../../test/agentsPage";
import { createDemoCore, withAgents } from "../../test/demoData";
import type { FakeCore } from "../../test/fakeCore";
import { present } from "../../test/render";
import { AGENTS_REFRESH_MS, AgentsView } from "./AgentsView";
import { LIVE_EVERY_MS } from "./activityCounts";

function wrap(core: FakeCore, children: ReactNode, locale?: { readonly tag: string; readonly messages: Record<string, string> }) {
  return agentsPage(core, children, locale === undefined ? {} : { locale });
}

function demo(): FakeCore {
  const core = createDemoCore();
  withAgents(core);
  return core;
}

const card = (name: string) => screen.findByRole("article", { name: `${name} (agent)` });

describe("R-3.6.91: today and this week", () => {
  it("says above the cards what each agent did today, as one sentence with the locale's list", async () => {
    render(wrap(demo(), <AgentsView />));
    const band = await screen.findByRole("region", { name: en["agentsPage.activity.bandLabel"] });
    // Codex did nothing today: no sentence for it.
    expect(within(band).getAllByRole("paragraph").map((p) => p.textContent)).toEqual(["Today Claude (agent) completed 4 tasks, created 1 task, edited 6 notes, and asked you 1 question."]);
  });

  it("has no band when nobody did anything today", async () => {
    const core = demo();
    core.data.activity = core.data.activity.map((a) => ({ ...a, days: a.days.map((d) => ({ ...d, completed: 0, created: 0, edited: 0, asked: 0 })) }));
    render(wrap(core, <AgentsView />));
    await card("Claude");
    expect(screen.queryByRole("region", { name: en["agentsPage.activity.bandLabel"] })).toBeNull();
  });

  it("gives each card its today and this week, the counts opening its timeline", async () => {
    render(wrap(demo(), <AgentsView />));
    const claude = await card("Claude");
    expect(within(claude).getByText(/^Today:/)).toHaveTextContent("Today: completed 4 tasks, created 1 task, edited 6 notes, and asked you 1 question.");
    expect(within(claude).getByText(/^This week:/)).toHaveTextContent("This week: completed 9 tasks, created 4 tasks, edited 13 notes, and asked you 2 questions.");
    const codex = await card("codex");
    expect(within(codex).getByText(en["agentsPage.activity.none"])).toBeInTheDocument();
    expect(within(codex).getByText(/^This week:/)).toHaveTextContent("This week: completed 1 task and edited 1 note.");
    // A count opens the timeline and moves focus to it.
    const timeline = within(claude).getByText(en["agentsPage.timeline.title"]).closest("details");
    expect(timeline).not.toHaveAttribute("open");
    await userEvent.click(within(claude).getByRole("button", { name: "completed 4 tasks" }));
    expect(timeline).toHaveAttribute("open");
  });

  it("words the parts after a label as a noun phrase, and after the subject as a verb (fr)", async () => {
    render(wrap(demo(), <AgentsView />, { tag: "fr-FR", messages: fr }));
    const claude = await screen.findByRole("article", { name: "Claude (agent)" });
    expect(within(claude).getByText(/^Aujourd’hui :/)).toHaveTextContent("Aujourd’hui : 4 tâches terminées, 1 tâche créée, 6 notes modifiées et 1 décision demandée.");
    expect(within(claude).getByText(/^7 derniers jours :/)).toHaveTextContent(/^7 derniers jours : 15 tâches terminées/);
    const band = await screen.findByRole("region", { name: fr["agentsPage.activity.bandLabel"] });
    expect(band).toHaveTextContent("Aujourd’hui, Claude (agent) a terminé 4 tâches");
  });
});

describe("R-3.6.93: the last 7 days as bars", () => {
  it("draws them for the eye, and says them in words and as a table", async () => {
    render(wrap(demo(), <AgentsView />));
    const claude = await card("Claude");
    const chart = present(claude.querySelector("svg.agent-bars__chart"));
    expect(chart).toHaveAttribute("aria-hidden", "true");
    // 7 days × 3 series.
    expect(chart.querySelectorAll("rect")).toHaveLength(21 + 1);
    expect(within(claude).getByText(/^Last 7 days:/)).toHaveTextContent("Last 7 days: completed 15 tasks, created 7 tasks, edited 22 notes, and asked you 2 questions.");
    for (const legend of ["agentsPage.bars.completed", "agentsPage.bars.created", "agentsPage.bars.edited"] as const) {
      expect(within(claude).getAllByText(en[legend]).length).toBeGreaterThan(0);
    }
    await userEvent.click(within(claude).getByText(en["agentsPage.bars.table"]));
    const table = within(claude).getByRole("table");
    // A header row and one row per day, each with the day and its three numbers.
    const rows = within(table).getAllByRole("row");
    expect(rows).toHaveLength(8);
    expect(within(present(rows.at(-1))).getAllByRole("cell").map((c) => c.textContent)).toEqual(["4", "1", "6"]);
  });
});

describe("R-3.6.92: the timeline", () => {
  it("lists its changes as the feed does and its reads for a task, newest first", async () => {
    render(wrap(demo(), <AgentsView />));
    const claude = await card("Claude");
    await userEvent.click(within(claude).getByText(en["agentsPage.timeline.title"]));
    const reads = await within(claude).findByText("Read 2 notes and 1 task for “Draft the launch announcement”");
    // Expanded, what was read: the notes' paths and the task's id.
    await userEvent.click(reads);
    const listed = within(present(reads.closest("details"))).getAllByRole("listitem").map((li) => li.textContent);
    expect(listed).toEqual(["Brand voice.md", "projects/Website relaunch/index.md", "t-anno"]);
    // Its changes (the agent's name in any letter case, R-3.3.88), each with Undo, and the reads,
    // newest first: changes 4, 4, 7, 9 and 12 minutes ago, the reads' newest 8 minutes ago.
    const core = demo();
    const changes = core.data.history.filter((e) => e.actor.toLowerCase() === "agent:claude");
    const items = within(claude).getAllByRole("listitem").filter((li) => li.classList.contains("change"));
    expect(items).toHaveLength(changes.length + 1);
    expect(within(present(items[0])).getByRole("button", { name: /Undo/ })).toBeInTheDocument();
    expect(items[3]).toHaveClass("agent-timeline__reads");
    // Each day's list holds list items only: the changes are items themselves, not wrapped.
    for (const list of claude.querySelectorAll(".agent-timeline__day > ul")) {
      expect([...list.children].map((c) => c.tagName)).toEqual([...list.children].map(() => "LI"));
    }
  });

  it("keeps two vaults' reads of the same day apart (R-3.10.36)", async () => {
    const core = demo();
    const loose = core.data.reads[0];
    if (loose === undefined) throw new Error("the demo's reads");
    const group = { ...loose, task: null, task_title: null };
    core.data.reads = [group, { ...group, vault: "v2" as typeof group.vault }];
    const errors = vi.spyOn(console, "error");
    try {
      render(wrap(core, <AgentsView />));
      const claude = await card("Claude");
      await userEvent.click(within(claude).getByText(en["agentsPage.timeline.title"]));
      const entries = await within(claude).findAllByText(/while not working on a task/);
      expect(entries).toHaveLength(2);
      // No duplicate React keys.
      expect(errors).not.toHaveBeenCalled();
    } finally {
      errors.mockRestore();
    }
  });

  it("says when there is nothing in the last 7 days", async () => {
    const core = demo();
    core.data.history = core.data.history.filter((e) => !e.actor.startsWith("agent:codex"));
    render(wrap(core, <AgentsView />));
    const codex = await card("codex");
    await userEvent.click(within(codex).getByText(en["agentsPage.timeline.title"]));
    expect(await within(codex).findByText(en["agentsPage.timeline.empty"])).toBeInTheDocument();
  });
});

/** Today's completed count of the agent `name` grows by `by`. */
function grow(core: FakeCore, name: string, by: number) {
  core.data.activity = core.data.activity.map((a) =>
    a.name === name ? { ...a, days: a.days.map((d, i) => (i === a.days.length - 1 ? { ...d, completed: d.completed + by } : d)) } : a,
  );
}

async function tick(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/** The page over `core` with the clock and the timers the test's, once `name`'s card is shown: its live region. */
async function livePage(core: FakeCore, name: string, run: (live: HTMLElement) => Promise<void>) {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  try {
    render(wrap(core, <AgentsView />));
    await card(name);
    await run(present(document.querySelector('[aria-live="polite"]')));
  } finally {
    vi.useRealTimers();
  }
}

async function says(live: HTMLElement, text: string) {
  await waitFor(() => {
    expect(live).toHaveTextContent(text);
  });
}

describe("R-3.6.94: live while the page is open", () => {
  it("says politely what grew, at most once per 30 seconds per agent, and holds back nothing", async () => {
    const core = demo();
    await livePage(core, "Claude", async (live) => {
      expect(live).toHaveTextContent("");
      // The first read set the baseline; a growth then is said.
      await tick(LIVE_EVERY_MS);
      grow(core, "claude", 1);
      await tick(AGENTS_REFRESH_MS);
      await says(live, "Claude (agent) completed 1 task.");
      // Within 30 seconds of that, more growth waits…
      grow(core, "claude", 2);
      await tick(AGENTS_REFRESH_MS);
      expect(live).toHaveTextContent("Claude (agent) completed 1 task.");
      // …and is said, all of it, once the 30 seconds are over.
      await tick(AGENTS_REFRESH_MS);
      await says(live, "Claude (agent) completed 2 tasks.");
    });
  });

  it("says an agent's first work when it had none in the last 7 days", async () => {
    const core = demo();
    const codex = core.data.activity.find((a) => a.name === "codex");
    if (codex === undefined) throw new Error("the demo's codex");
    // No activity entry at the first read: the core leaves out an agent idle for 7 days.
    core.data.activity = core.data.activity.filter((a) => a !== codex);
    await livePage(core, "codex", async (live) => {
      await tick(LIVE_EVERY_MS);
      const none = { completed: 0, created: 0, edited: 0, asked: 0 };
      core.data.activity = [...core.data.activity, { ...codex, days: codex.days.map((d) => ({ ...d, ...none })), week: none }];
      grow(core, "codex", 1);
      await tick(AGENTS_REFRESH_MS);
      await says(live, "codex (agent) completed 1 task.");
    });
  });

  it("says the same words again as a new notice (WCAG 4.1.3)", async () => {
    const core = demo();
    await livePage(core, "Claude", async (live) => {
      await tick(LIVE_EVERY_MS);
      grow(core, "claude", 1);
      await tick(AGENTS_REFRESH_MS);
      await says(live, "Claude (agent) completed 1 task.");
      const first = live.firstElementChild;
      grow(core, "claude", 1);
      await tick(LIVE_EVERY_MS);
      await waitFor(() => {
        expect(live.firstElementChild).not.toBe(first);
      });
      expect(live).toHaveTextContent("Claude (agent) completed 1 task.");
    });
  });
});
