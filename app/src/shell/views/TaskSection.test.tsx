// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import type { DateValueText, NotePath, PlainDate, VaultScope, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createDemoCore } from "../../test/demoData";
import { task, VAULT, vaultSummary } from "../../test/fakeCore";
import { appStateOf, createFakePlatform, present, ready, renderApp } from "../../test/render";
import { AppStateProvider } from "../AppState";
import { LONG_LIST } from "../tasks/TaskList";
import { ToastProvider } from "../Toast";
import { TaskQueryView } from "./TaskSection";

const TEAM: VaultSummary = vaultSummary("v-team", "Team");

describe("R-3.6.31: an \"All vaults\" list with a vault whose query fails", () => {
  it("names that vault and its error above the other vaults' tasks", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore({ conflicts: false });
    core.data.vaults.push(TEAM);
    core.data.failedIn["today"] = [{ vault: TEAM.id, error: { kind: "unknown_key", start: 0, end: 3 } }];
    renderApp({ core });
    await ready();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(`In Team, this query doesn’t work: ${en["query.unknown_key"]}`);
    // The other vault's tasks are still listed.
    const plain = core.data.tasks["today"]?.find((t) => t.title_marks.length === 0);
    expect(plain?.vault).toBe(VAULT.id);
    expect(await screen.findByText(plain?.title ?? "")).toBeInTheDocument();
  });

  it("R-3.6.32: loads the list again when the device's time zone changes", async () => {
    window.location.hash = "#/today";
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    await ready();
    const plain = core.data.tasks["today"]?.find((t) => t.title_marks.length === 0);
    expect(await screen.findByText(plain?.title ?? "")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    core.data.failedIn["today"] = [{ vault: TEAM.id }];
    act(() => {
      core.emit({ kind: "timeZoneChanged" });
    });
    // Unknown vault, no error kind: its id and the general message.
    expect(await screen.findByRole("alert")).toHaveTextContent(`In v-team, this query doesn’t work: ${en["query.invalid"]}`);
  });
});

describe("R-3.1.62: a row's time follows the device's zone", () => {
  it("shows the core's reading of a UTC time and the new one after the zone changes", async () => {
    window.location.hash = "#/upcoming";
    const core = createDemoCore({ conflicts: false });
    const stored = "2026-12-01T12:00Z" as DateValueText;
    // What the core answers in Berlin, then in New York (it reads the stored value in the zone).
    core.data.tasks["upcoming"] = [task("Board call", { due: "2026-12-01" as PlainDate, due_time: "13:00", due_value: stored })];
    renderApp({ core });
    await ready();
    expect(await screen.findByText(/1:00\sPM/)).toBeInTheDocument();
    core.data.tasks["upcoming"] = [task("Board call", { due: "2026-12-01" as PlainDate, due_time: "07:00", due_value: stored })];
    act(() => {
      core.emit({ kind: "timeZoneChanged" });
    });
    expect(await screen.findByText(/7:00\sAM/)).toBeInTheDocument();
    expect(screen.queryByText(/1:00\sPM/)).toBeNull();
  });
});

/**
 * A row by its title's text: a query by role and name would compute the name of all 200 rows
 * in jsdom, which took this test past five seconds on a loaded machine (2026-12-03; R-3.6.154).
 */
const rowOf = (list: HTMLElement, title: string) => present(within(list).getByText(title).closest<HTMLElement>('[role="treeitem"]') ?? undefined);

describe("R-3.6.67: whether a list is long is decided when it is shown", () => {
  // Its own bound (a bound, not a measurement): 200 rows drawn three times is the most any test
  // here draws; alone it takes about a second (decision 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
  it("keeps the folds when only the list's key changes and the same request reloads", { timeout: 15_000 }, async () => {
    // Regression: the list's key changed alone (a project page's route naming the vault the app's
    // scope already is) loads nothing, so the rows' start must not name the list, or the next
    // reload of the same request would decide again whether the list is long.
    const core = createDemoCore({ conflicts: false });
    const steps = Array.from({ length: LONG_LIST }, (_, i) => task(`Step ${String(i)}`, { path: "Long.md" as NotePath, line: i + 2 }));
    const top = present(steps[0]);
    core.data.tasks["project:website"] = [{ ...top, progress: { done: 0, total: 1 } }, { ...present(steps[1]), depth: 1, parent: { line: top.line, id: top.id, title: top.title, status: "open" } }, ...steps.slice(2)];
    const wrap = (revision: number, children: ReactNode) => (
      <IntlProvider locale="en-US" messages={en}>
        <CoreProvider core={core}>
          <PlatformProvider platform={createFakePlatform()}>
            <ToastProvider>
              <AppStateProvider value={{ ...appStateOf(VAULT), revision }}>{children}</AppStateProvider>
            </ToastProvider>
          </PlatformProvider>
        </CoreProvider>
      </IntlProvider>
    );
    const named: VaultScope = { kind: "vault", vault: VAULT.id };
    const view = (revision: number, scope: VaultScope | undefined, listKey: string) => wrap(revision, <TaskQueryView query={{ kind: "project", key: "website" }} scope={scope} label="Website" listKey={listKey} emptyTitle="project.emptyTitle" emptyBody="project.emptyBody" />);
    const shown = render(view(0, undefined, "project::website"));
    const list = await screen.findByRole("tree", { name: "Website" });
    await within(list).findByText("Step 1");
    shown.rerender(view(0, named, `project:${VAULT.id}:website`));
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "true");
    // One task more makes the list long, but it was shown short: nothing folds.
    core.data.tasks["project:website"] = [task("One more", { path: "Long.md" as NotePath, line: LONG_LIST + 2 }), ...present(core.data.tasks["project:website"])];
    shown.rerender(view(1, named, `project:${VAULT.id}:website`));
    await within(list).findByText("One more");
    expect(rowOf(list, "Step 0")).toHaveAttribute("aria-expanded", "true");
    expect(within(list).getByText("Step 1")).toBeInTheDocument();
  });
});

describe("R-3.6.68: a list narrowed by \"Assigned to\" that shows nothing", () => {
  it("says the choice narrows it rather than the list's own empty text (review answer Q4)", async () => {
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md (Q4): a choice
    // matching nothing showed the list's normal "nothing here" text, as if the list were empty.
    window.location.hash = "#/today";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    const select = await screen.findByRole("combobox", { name: en["tasks.assign.label"] });
    await userEvent.selectOptions(select, "mia");
    const shown = present(within(select).getByRole("option", { selected: true }).textContent);
    expect(await screen.findByRole("heading", { name: en["tasks.emptyAssigned"] })).toBeInTheDocument();
    expect(screen.getByText(en["tasks.emptyAssignedBody"].replace("{choice}", shown))).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: en["empty.today.title"] })).toBeNull();
  });
});
