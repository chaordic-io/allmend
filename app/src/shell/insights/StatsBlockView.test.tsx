// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.131: a `stats` block drawn read-only: its title, the core's numbers for its request
// (asked again on a new revision), its chart with the table beside it, and why a block the core
// couldn't read isn't shown, in the language.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { IntlProvider } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import type { Span, Stats, StatsBlock, StatsRequest, VaultId } from "../../core/types";
import de from "../../i18n/locales/de-CH.json";
import en from "../../i18n/locales/en-US.json";
import { createFakeCore, type FakeCore } from "../../test/fakeCore";
import { StatsBlockView } from "./StatsBlockView";

const V = "v" as VaultId;
const SPAN: Span = { start: 0, end: 10 };
const block = (request: StatsRequest | null, error: StatsBlock["error"] = null): StatsBlock => ({ line: 3, span: SPAN, content_span: SPAN, request, error });

function show(b: StatsBlock, core: FakeCore = createFakeCore(), revision = 1, locale = "en-US", messages: Record<string, string> = en) {
  const view = render(
    <IntlProvider locale={locale} messages={messages}>
      <CoreProvider core={core}>
        <StatsBlockView vault={V} block={b} revision={revision} />
      </CoreProvider>
    </IntlProvider>,
  );
  return {
    ...view,
    again: (next: number) => {
      view.rerender(
        <IntlProvider locale={locale} messages={messages}>
          <CoreProvider core={core}>
            <StatsBlockView vault={V} block={b} revision={next} />
          </CoreProvider>
        </IntlProvider>,
      );
    },
  };
}

const TASKS: Stats = {
  kind: "tasks",
  from: "2026-11-24",
  to: "2026-11-25",
  project: "website",
  totals: { open: 4, done: 9, cancelled: 1, overdue: 2 },
  done_per_day: [
    { day: "2026-11-24", count: 2 },
    { day: "2026-11-25", count: 1 },
  ],
};

describe("R-3.6.131: a stats block", () => {
  it("draws a project's task stats under its title, chart and table, and asks again on a new revision", async () => {
    const core = createFakeCore();
    core.data.stats[`${V}|tasks`] = TASKS;
    const asked = vi.spyOn(core, "stats");
    const { again } = show(block({ kind: "tasks", days: 2, project: "website", actor: null }), core);
    const region = await screen.findByRole("region", { name: "Tasks in website" });
    expect(await within(region).findByText(en["stats.overdue"])).toBeInTheDocument();
    expect(within(region).getByRole("img", { name: "Tasks done per day: 3 in total from Nov 24 to Nov 25, at most 2 on a day." })).toBeInTheDocument();
    expect(region.querySelectorAll("rect title")[0]?.textContent).toBe("Nov 24: 2");
    await userEvent.click(within(region).getByText(en["chart.asTable"]));
    expect(within(region).getAllByRole("row")).toHaveLength(3);
    expect(asked).toHaveBeenCalledWith(V, { kind: "tasks", days: 2, project: "website", actor: null });
    again(2);
    await waitFor(() => {
      expect(asked).toHaveBeenCalledTimes(2);
    });
  });

  it("draws the notes' counts", async () => {
    const core = createFakeCore();
    core.data.stats[`${V}|notes`] = { kind: "notes", notes: 1234, links: 5, broken: 0, orphans: 2 };
    show(block({ kind: "notes", days: null, project: null, actor: null }), core);
    const region = await screen.findByRole("region", { name: en["insights.notes"] });
    expect((await within(region).findByText(en["stats.notes"], { selector: "dt" })).nextElementSibling).toHaveTextContent("1,234");
  });

  it("names one actor's block by the actor", async () => {
    show(block({ kind: "actors", days: 7, project: null, actor: "agent:claude" }));
    expect(await screen.findByRole("region", { name: "People and agents: claude (agent)" })).toBeInTheDocument();
    expect(await screen.findByText(en["stats.noActors"])).toBeInTheDocument();
  });

  it("says why a block it couldn't read isn't shown, for each reason", () => {
    const cases: [StatsBlock["error"], string][] = [
      [{ line: 4, code: "unknown_key", key: "colour" }, "This stats block can’t be shown: “colour” on line 4 isn’t a setting it knows."],
      [{ line: 5, code: "bad_value", key: "days" }, "This stats block can’t be shown: the value of “days” on line 5 isn’t one it can use."],
      [{ line: 6, code: "repeated", key: "show" }, "This stats block can’t be shown: “show” is set twice (line 6)."],
      [{ line: 7, code: "not_for_kind", key: "project" }, "This stats block can’t be shown: “project” on line 7 doesn’t apply to what it shows."],
    ];
    for (const [error, text] of cases) {
      const { unmount } = show(block(null, error));
      expect(screen.getByRole("note")).toHaveTextContent(text);
      unmount();
    }
  });

  it("is worded and formatted for the language (de-CH: no ß, its own number format)", async () => {
    const core = createFakeCore();
    core.data.stats[`${V}|notes`] = { kind: "notes", notes: 1234, links: 5, broken: 0, orphans: 2 };
    show(block({ kind: "notes", days: null, project: null, actor: null }), core, 1, "de-CH", de);
    const region = await screen.findByRole("region", { name: de["insights.notes"] });
    expect((await within(region).findByText(de["stats.notes"], { selector: "dt" })).nextElementSibling).toHaveTextContent(new Intl.NumberFormat("de-CH").format(1234));
  });
});
