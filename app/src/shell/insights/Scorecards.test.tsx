// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.132, R-3.6.133: agent scorecards in the app: the card's sentences in every locale (plurals,
// "too few to say", ranges), the Agents card's track record, and the Insights comparison with its
// same-work banner, sorting on request only, and its breakdown.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createIntl, IntlProvider } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import type { AgentScorecard, Rate, Stats, StatsRequest, VaultId } from "../../core/types";
import { LOCALES } from "../../i18n/locales";
import en from "../../i18n/locales/en-US.json";
import { agentsPage } from "../../test/agentsPage";
import { createDemoCore, withAgents } from "../../test/demoData";
import { agentOf, VAULT, type FakeCore } from "../../test/fakeCore";
import { renderApp } from "../../test/render";
import { AgentsView } from "../agents/AgentsView";
import { durationText, modelText, rateText, TrackRecordSentences } from "./Scorecards";
import { AgentComparison, AgentComparisonResult } from "./Scorecards";

const catalogues = import.meta.glob<{ default: Record<string, string> }>("../../i18n/locales/*.json", { eager: true });
const messagesOf = (locale: string) => catalogues[`../../i18n/locales/${locale}.json`]?.default ?? {};

/** A rate as the core gives it (R-3.2.44): the show by the thresholds, the interval for a few cases. */
function rate(hits: number, n: number, low = 0.67, high = 0.95): Rate {
  return { hits, n, rate: n === 0 ? null : hits / n, low: n === 0 ? null : low, high: n === 0 ? null : high, show: n < 5 ? "few" : n < 30 ? "range" : "rate" };
}

const WORK = { taken: 22, unclaimed: 1, finished: 19, handed_back: 2, released_by_others: 1, closed_by_others: 0, closed_with_parent: 0, still_open: 1, went_stale: 0, external: 0 };

function scorecard(agent: string, extra: Partial<AgentScorecard> = {}): AgentScorecard {
  return {
    agent,
    model: null,
    client: null,
    client_version: null,
    models: ["claude-opus-4-5"],
    model_unstated: false,
    claim: "assigned",
    work: WORK,
    finish_rate: rate(19, 21),
    claim_to_done: { n: 18, median_minutes: 42, p80_minutes: 130 },
    working_time: { n: 18, median_minutes: 30, p80_minutes: 100 },
    waiting_minutes: 180,
    questions: 4,
    answered: 4,
    answer_time: { n: 4, median_minutes: 65, p80_minutes: 90 },
    outcomes: rate(3, 3),
    reopened: rate(1, 15),
    reopened_pending: 4,
    reopened_count: 1,
    changes: 140,
    undone: rate(2, 120, 0.005, 0.06),
    undone_pending: 20,
    undone_count: 2,
    reworked: rate(3, 200, 0.005, 0.04),
    reworked_pending: 10,
    reworked_count: 3,
    lint: rate(0, 80),
    lint_codes: {},
    finished_per_week: [
      { day: "2026-11-04", count: 5 },
      { day: "2026-11-11", count: 6 },
      { day: "2026-11-18", count: 4 },
      { day: "2026-11-25", count: 4 },
    ],
    groups: [{ group: "project:web", counts: { ...WORK, taken: 12, finished: 10, handed_back: 1 } }],
    coverage: null,
    ...extra,
  };
}

function sentences(card: AgentScorecard, locale = "en-US"): string {
  render(
    <IntlProvider locale={locale} messages={messagesOf(locale)}>
      <TrackRecordSentences card={card} />
    </IntlProvider>,
  );
  return document.querySelector(".scorecard__sentences")?.textContent ?? "";
}

describe("R-3.6.132: the track record's sentences", () => {
  it("says what the agent took and finished, with the rate's likely range, and what others had to do", () => {
    // The waiting is the sum over the finished tasks, so it is worded as a total of its own, not
    // as part of the median (R-3.6.132, assumed 2026-12-01, not confirmed; review questions
    // app-ui-core#1, app-ui#1).
    expect(sentences(scorecard("agent:claude"))).toBe(
      "Took 22 tasks and finished 19 (90%, likely between 67% and 95%). Median 42 min from claim to done; 3 hr waiting on people in all. Afterwards, by someone else: 2 changes undone, 1 task reopened, and 3 lines reworked. Asked 4 questions. Gave an Outcome for 3 of the 3 tasks others were waiting on. Model, as stated by the agent: claude-opus-4-5. Cost: not reported.",
    );
  });

  it("says too few to say under 5 cases, leaves out what is 0, and states questions as a fact", () => {
    const card = scorecard("agent:claude", {
      work: { ...WORK, taken: 3, finished: 2, handed_back: 1 },
      finish_rate: rate(2, 3),
      claim_to_done: null,
      undone: rate(0, 4),
      undone_count: 0,
      reopened: rate(0, 0),
      reopened_count: 0,
      reworked: rate(0, 2),
      reworked_count: 0,
      lint: rate(2, 9),
      questions: 0,
      outcomes: rate(0, 0),
      models: [],
      model_unstated: true,
    });
    expect(sentences(card)).toBe("Took 3 tasks and finished 2 (too few to say). Nothing undone, reopened or reworked by someone else. 2 changes left new format problems in a note. Asked no questions. Model not stated. Cost: not reported.");
  });

  it("says when another app changed tasks the agent held (§3.2)", () => {
    expect(sentences(scorecard("agent:claude", { work: { ...WORK, external: 2 } }))).toContain(
      "Another app changed 2 tasks while this agent held them; some of those changes may be the agent’s own, made outside Allmend. Model, as stated by the agent: claude-opus-4-5. Cost: not reported.",
    );
  });

  it("names the model as the agent stated it, the models of its work, or that none was stated (R-3.6.134)", () => {
    const intl = createIntl({ locale: "en-US", messages: en });
    const t = (key: string, values?: Record<string, unknown>) => intl.formatMessage({ id: key }, values as never);
    const text = (extra: Partial<AgentScorecard>) => modelText(t, intl, scorecard("agent:claude", extra));
    expect(text({})).toBe("Model, as stated by the agent: claude-opus-4-5.");
    expect(text({ models: ["opus", "sonnet"] })).toBe("Models, as stated by the agent: opus and sonnet.");
    expect(text({ models: ["opus"], model_unstated: true })).toBe("Model, as stated by the agent: opus; not stated for some of its work.");
    expect(text({ models: [], model_unstated: true })).toBe("Model not stated.");
    // A model's row names its own model, even when the agent's other work stated none.
    expect(text({ model: "opus", models: ["opus"], model_unstated: false })).toBe("Model, as stated by the agent: opus.");
    for (const locale of LOCALES) {
      const li = createIntl({ locale, messages: messagesOf(locale) });
      const lt = (key: string, values?: Record<string, unknown>) => li.formatMessage({ id: key }, values as never);
      for (const extra of [{ models: ["a", "b"], model_unstated: true }, { models: [], model_unstated: true }]) {
        const words = modelText(lt, li, scorecard("agent:claude", extra));
        expect(words, locale).not.toMatch(/[{}]/u);
        if (!locale.startsWith("en")) expect(words, locale).not.toBe(text(extra));
      }
    }
  });

  it("is written in every locale, plurals and lists included, never with a placeholder left", () => {
    for (const locale of LOCALES) {
      const text = sentences(scorecard("agent:claude"), locale);
      expect(text, locale).not.toMatch(/[{}]/u);
      expect(text.length, locale).toBeGreaterThan(60);
      document.body.innerHTML = "";
    }
  });

  it("words a rate by its show and a duration in the language's units", () => {
    const intl = createIntl({ locale: "en-US", messages: en });
    const t = (key: string, values?: Record<string, unknown>) => intl.formatMessage({ id: key }, values as never);
    expect(rateText(t as never, intl, rate(19, 22))).toBe("86%, likely between 67% and 95%");
    expect(rateText(t as never, intl, rate(40, 50))).toBe("80%");
    expect(rateText(t as never, intl, rate(1, 2))).toBe("too few to say");
    expect(durationText(intl, 42)).toBe("42 min");
    expect(durationText(intl, 90)).toBe("1.5 hr");
    expect(durationText(intl, 60 * 30)).toBe("1.3 days");
    const de = createIntl({ locale: "de-DE", messages: messagesOf("de-DE") });
    expect(durationText(de, 42)).toBe("42 Min.");
  });
});

describe("R-3.6.132: the track record on an Agents card", () => {
  it("shows the last 30 days per agent, how it is counted, and a way to Insights", async () => {
    const core = createDemoCore();
    withAgents(core);
    core.data.stats[`${VAULT.id}|agents`] = { kind: "agents", from: "2026-10-27", to: "2026-11-25", project: null, tag: null, same_work: null, agents: [scorecard("agent:Claude")] };
    render(agentsPage(core, <AgentsView />));
    const card = await screen.findByRole("article", { name: "Claude (agent)" });
    const record = await within(card).findByRole("region", { name: "Track record (last 30 days)" });
    await waitFor(() => {
      expect(within(record).getByText(/^Took 22 tasks and finished 19/u)).toBeInTheDocument();
    });
    expect(within(record).getByText(en["scorecard.how"])).toBeInTheDocument();
    expect(within(record).getByRole("link", { name: en["scorecard.more"] })).toHaveAttribute("href", "#/insights?tab=people");
    // An agent with no record in the answer: no tasks taken.
    const codex = await screen.findByRole("article", { name: /^codex \(agent\)$/iu });
    const other = await within(codex).findByRole("region", { name: "Track record (last 30 days)" });
    expect(await within(other).findByText(en["scorecard.tookNone"])).toBeInTheDocument();
  });

  it("asks the core once per vault for every card's record, not once per card", async () => {
    const core = createDemoCore();
    withAgents(core);
    const asked = vi.spyOn(core, "stats");
    render(agentsPage(core, <AgentsView />));
    const codex = await screen.findByRole("article", { name: /^codex \(agent\)$/iu });
    await within(codex).findByText(en["scorecard.tookNone"]);
    const agents = asked.mock.calls.filter(([, request]) => request.kind === "agents");
    expect(agents).toEqual([[VAULT.id, { kind: "agents", days: 30, same_work: false }]]);
  });

  it("names each vault of a card that spans several", async () => {
    const core = createDemoCore();
    withAgents(core);
    const second = { ...VAULT, id: "v-work" as VaultId, name: "Work" };
    core.data.agents = [...core.data.agents, agentOf("claude", { vault: second.id })];
    core.data.stats[`${VAULT.id}|agents`] = { kind: "agents", from: "2026-10-27", to: "2026-11-25", project: null, tag: null, same_work: null, agents: [scorecard("agent:Claude")] };
    render(agentsPage(core, <AgentsView />, { vaults: [VAULT, second] }));
    const card = await screen.findByRole("article", { name: "Claude (agent)" });
    const record = await within(card).findByRole("region", { name: "Track record (last 30 days)" });
    expect(await within(record).findByRole("heading", { name: "In Personal" })).toBeInTheDocument();
    expect(within(record).getByRole("heading", { name: "In Work" })).toBeInTheDocument();
    expect(await within(record).findByText(/^Took 22 tasks and finished 19/u)).toBeInTheDocument();
    expect(within(record).getByText(en["scorecard.tookNone"])).toBeInTheDocument();
  });
});

describe("R-3.6.133: the comparison asks for what the person chose", () => {
  it("passes the tab's Period, the Project, the Tag and 'Compare on the same work' to the core", async () => {
    window.location.hash = "#/insights?tab=people";
    const core = createDemoCore({ conflicts: false });
    const asked = vi.spyOn(core, "stats");
    renderApp({ core });
    const last = () => asked.mock.calls.filter(([, request]) => request.kind === "agents").at(-1)?.[1];
    const expectAsked = async (request: StatsRequest) => {
      await waitFor(() => {
        expect(last()).toEqual(request);
      });
    };
    const same = await screen.findByRole("checkbox", { name: en["scorecard.sameWork"] });
    const base = { kind: "agents", days: 28, project: null, tag: null, same_work: true, by: "agent" } as const;
    await expectAsked(base);
    const section = same.closest("section") ?? document.body;
    await userEvent.selectOptions(await within(section).findByRole("combobox", { name: en["stats.project"] }), "Website relaunch");
    await expectAsked({ ...base, project: "website" });
    await userEvent.type(within(section).getByRole("searchbox", { name: en["graph.tag"] }), "#ops");
    await userEvent.click(within(section).getByRole("button", { name: en["graph.apply"] }));
    await expectAsked({ ...base, project: "website", tag: "ops" });
    await userEvent.click(same);
    await expectAsked({ ...base, project: "website", tag: "ops", same_work: false });
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["stats.window"] }), "Last 90 days");
    await expectAsked({ ...base, days: 90, project: "website", tag: "ops", same_work: false });
    // R-3.6.134: rows per agent and model, or per agent, model and client version.
    await userEvent.selectOptions(within(section).getByRole("combobox", { name: en["scorecard.by"] }), en["scorecard.by.model"]);
    await expectAsked({ ...base, days: 90, project: "website", tag: "ops", same_work: false, by: "model" });
    await userEvent.selectOptions(within(section).getByRole("combobox", { name: en["scorecard.by"] }), en["scorecard.by.client"]);
    await expectAsked({ ...base, days: 90, project: "website", tag: "ops", same_work: false, by: "client" });
  });
});

/** Renders the comparison and waits for the people list its names come from. */
async function comparison(stats: Extract<Stats, { kind: "agents" }>, setup: (core: FakeCore) => void = () => undefined, by: "agent" | "model" | "client" = "agent") {
  const core = createDemoCore();
  setup(core);
  let asked = 0;
  const people = core.people.bind(core);
  core.people = (scope) => {
    asked += 1;
    return people(scope);
  };
  render(agentsPage(core, <AgentComparisonResult vault={VAULT.id} stats={stats} revision={0} by={by} />));
  await waitFor(() => {
    expect(asked).toBeGreaterThan(0);
  });
  await screen.findAllByText(/./u);
}

const BASE = { kind: "agents", from: "2026-10-29", to: "2026-11-25", project: null, tag: null } as const;

describe("R-3.6.133: the agents' comparison", () => {
  it("lists agents by name with counts, rates and pending counts, and says what it compares on", async () => {
    await comparison({
      ...BASE,
      same_work: ["project:web", "#ops"],
      agents: [scorecard("agent:claude", { coverage: rate(18, 22) }), scorecard("agent:codex", { work: { ...WORK, taken: 9 }, finish_rate: rate(40, 50), coverage: rate(9, 9) })],
    });
    expect(screen.getByText("Compared on the same work: Project web and #ops.")).toBeInTheDocument();
    const [table = document.body] = screen.getAllByRole("table");
    const rows = within(table).getAllByRole("row");
    const model = "Model, as stated by the agent: claude-opus-4-5.";
    expect(rows.map((r) => within(r).queryByRole("rowheader")?.textContent ?? "")).toEqual(["", `claude (agent)${model}${en["agentsPage.claim.assigned"]}`, `codex (agent)${model}${en["agentsPage.claim.assigned"]}`]);
    const claude = rows[1] ?? table;
    expect(within(claude).getByText("19 of 21")).toBeInTheDocument();
    expect(within(claude).getAllByText("20 pending").length).toBe(1);
    expect(within(claude).getByText("18 of 22")).toBeInTheDocument();
    expect(within(rows[2] ?? table).getByText("80%")).toBeInTheDocument();
  });

  it("sorts only when the person picks a column", async () => {
    await comparison({ ...BASE, same_work: null, agents: [scorecard("agent:alpha", { work: { ...WORK, taken: 2 } }), scorecard("agent:beta", { work: { ...WORK, taken: 30 } })] });
    expect(screen.getByText(en["scorecard.differentWork"])).toBeInTheDocument();
    const names = () => within(screen.getAllByRole("table")[0] ?? document.body).getAllByRole("rowheader").map((h) => h.textContent);
    expect(names()[0]).toMatch(/^alpha/u);
    await userEvent.selectOptions(screen.getByLabelText(en["scorecard.sortBy"]), en["scorecard.col.taken"]);
    expect(names()[0]).toMatch(/^beta/u);
  });

  it("sorts a rate shown as too few to say after every stated rate, like no rate at all", async () => {
    // R-3.6.133 (assumed 2026-12-01, not confirmed; review question app-ui#3): 1 of 1 (100%, too
    // few to say) does not rank above 45 of 50 (90%).
    const agents = [scorecard("agent:alpha", { finish_rate: rate(1, 1) }), scorecard("agent:beta", { finish_rate: rate(0, 0) }), scorecard("agent:gamma", { finish_rate: rate(45, 50) })];
    await comparison({ ...BASE, same_work: null, agents });
    // The name alone: the row header's first text, before its model and claim lines.
    const names = () => within(screen.getAllByRole("table")[0] ?? document.body).getAllByRole("rowheader").map((h) => h.childNodes[0]?.textContent);
    await userEvent.selectOptions(screen.getByLabelText(en["scorecard.sortBy"]), en["scorecard.col.finished"]);
    expect(names()).toEqual(["gamma (agent)", "alpha (agent)", "beta (agent)"]);
  });

  it("lists agents in the order of the names shown, letter case aside, also between rows a column ties", async () => {
    // R-3.6.133: name order of the names as R-3.6.130 shows them, not the handles' bytes.
    const agents = [scorecard("agent:Zed"), scorecard("agent:aaa"), scorecard("agent:alpha")];
    await comparison({ ...BASE, same_work: null, agents }, (core) => {
      core.data.agents = [agentOf("aaa", { label: "Writer" })];
    });
    // The name alone: the row header's first text, before its model and claim lines.
    const names = () => within(screen.getAllByRole("table")[0] ?? document.body).getAllByRole("rowheader").map((h) => h.childNodes[0]?.textContent);
    await waitFor(() => {
      expect(names()).toEqual(["alpha (agent)", "Writer", "Zed (agent)"]);
    });
    await userEvent.selectOptions(screen.getByLabelText(en["scorecard.sortBy"]), en["scorecard.col.taken"]);
    expect(names()).toEqual(["alpha (agent)", "Writer", "Zed (agent)"]);
  });

  it("says when nothing is in common, and shows each agent's breakdown with its weeks as a table", async () => {
    await comparison({ ...BASE, same_work: [], agents: [scorecard("agent:claude"), scorecard("agent:codex")] });
    expect(screen.getByText(en["scorecard.nothingInCommon"])).toBeInTheDocument();
    await userEvent.click(screen.getByText("Breakdown: claude (agent)"));
    expect(screen.getAllByText("Project web").length).toBeGreaterThan(0);
    expect(screen.getAllByRole("img", { name: /^Tasks finished per week: 19 in total/u }).length).toBe(2);
  });

  it("shows a row per agent and model, each naming its model and client, and 'Model not stated' (R-3.6.134)", async () => {
    const opus = scorecard("agent:claude", { model: "opus", models: ["opus"], client: "claude-code", client_version: "2.0.1" });
    const sonnet = scorecard("agent:claude", { model: "sonnet", models: ["sonnet"], client: "claude-code", client_version: "2.1.3" });
    const none = scorecard("agent:claude", { models: [], model_unstated: true });
    await comparison({ ...BASE, same_work: null, agents: [sonnet, none, opus] }, undefined, "client");
    const [table = document.body] = screen.getAllByRole("table");
    const headers = within(table)
      .getAllByRole("rowheader")
      .map((h) => h.textContent.replace(en["agentsPage.claim.assigned"], ""));
    // In the order of the rows' names ("claude (agent), model not stated", "…, opus", "…, sonnet").
    expect(headers).toEqual([
      "claude (agent)Model not stated.",
      "claude (agent)Model, as stated by the agent: opus.Client: claude-code 2.0.1.",
      "claude (agent)Model, as stated by the agent: sonnet.Client: claude-code 2.1.3.",
    ]);
    // By client the names also carry the client (R-3.6.134 as amended for review question app-ui#2, assumed 2026-12-02).
    expect(screen.getByText("Breakdown: claude (agent), opus, claude-code 2.0.1")).toBeInTheDocument();
    expect(screen.getByText("Breakdown: claude (agent), model not stated, client not recorded")).toBeInTheDocument();
  });

  it("by client, names and sorts rows that differ only in client version by their client and version (R-3.6.134)", async () => {
    const newer = scorecard("agent:claude", { model: "opus", models: ["opus"], client: "claude-code", client_version: "2.1.3" });
    const older = scorecard("agent:claude", { model: "opus", models: ["opus"], client: "claude-code", client_version: "2.0.1" });
    await comparison({ ...BASE, same_work: null, agents: [newer, older] }, undefined, "client");
    const [table = document.body] = screen.getAllByRole("table");
    const clients = within(table)
      .getAllByRole("rowheader")
      .map((h) => h.querySelectorAll(".scorecard__model")[1]?.textContent);
    expect(clients).toEqual(["Client: claude-code 2.0.1.", "Client: claude-code 2.1.3."]);
    const breakdowns = screen.getAllByText(/^Breakdown: /u).map((s) => s.textContent);
    expect(breakdowns).toEqual(["Breakdown: claude (agent), opus, claude-code 2.0.1", "Breakdown: claude (agent), opus, claude-code 2.1.3"]);
  });

  it("by client, sorts the numbers in names by value: 2.9.0 before 2.10.0 (R-3.6.134)", async () => {
    const versions = ["2.10.0", "2.9.0"].map((v) => scorecard("agent:claude", { model: "opus", models: ["opus"], client: "claude-code", client_version: v }));
    await comparison({ ...BASE, same_work: null, agents: versions }, undefined, "client");
    expect(screen.getAllByText(/^Breakdown: /u).map((s) => s.textContent.split(", ").at(-1))).toEqual(["claude-code 2.9.0", "claude-code 2.10.0"]);
  });

  it("by model, names rows by agent and model only (R-3.6.134)", async () => {
    const opus = scorecard("agent:claude", { model: "opus", models: ["opus"], client: "claude-code", client_version: "2.0.1" });
    await comparison({ ...BASE, same_work: null, agents: [opus] }, undefined, "model");
    expect(screen.getByText("Breakdown: claude (agent), opus")).toBeInTheDocument();
  });

  it("names the rows shown by the choice they were asked with until the new answer arrives (R-3.6.134)", async () => {
    const core = createDemoCore();
    const byAgent: Stats = { ...BASE, same_work: null, agents: [scorecard("agent:claude", { models: ["opus", "sonnet"] })] };
    const byModel: Stats = {
      ...BASE,
      same_work: null,
      agents: [scorecard("agent:claude", { model: "opus", models: ["opus"] }), scorecard("agent:claude", { model: "sonnet", models: ["sonnet"] })],
    };
    let answer: (stats: Stats) => void = () => undefined;
    const asked = vi.spyOn(core, "stats").mockImplementation((_vault, request) =>
      request.by === "model"
        ? new Promise<Stats>((resolve) => {
            answer = resolve;
          })
        : Promise.resolve(byAgent),
    );
    render(agentsPage(core, <AgentComparison vault={VAULT.id} days={30} />));
    expect(await screen.findByText("Breakdown: claude (agent)")).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["scorecard.by"] }), en["scorecard.by.model"]);
    await waitFor(() => {
      expect(asked).toHaveBeenCalledWith(VAULT.id, expect.objectContaining({ by: "model" }));
    });
    // The answer by model is held back: the per-agent row still shows, named as a per-agent row.
    expect(screen.getByText("Breakdown: claude (agent)")).toBeInTheDocument();
    expect(screen.queryByText("Breakdown: claude (agent), model not stated")).not.toBeInTheDocument();
    answer(byModel);
    expect(await screen.findByText("Breakdown: claude (agent), opus")).toBeInTheDocument();
    expect(screen.getByText("Breakdown: claude (agent), sonnet")).toBeInTheDocument();
    expect(screen.queryByText("Breakdown: claude (agent)")).not.toBeInTheDocument();
  });

  it("says when no agent did anything", async () => {
    await comparison({ ...BASE, same_work: null, agents: [] });
    expect(screen.getByText(en["scorecard.noAgents"])).toBeInTheDocument();
  });
});
