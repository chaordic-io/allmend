// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { createIntl, IntlProvider } from "react-intl";
import { describe, expect, it, vi } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { NotePath, VaultId, VaultScope } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import fi from "../../i18n/locales/fi.json";
import fr from "../../i18n/locales/fr-FR.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createDemoCore, withAgents, withHandoff } from "../../test/demoData";
import { VAULT, agentOf } from "../../test/fakeCore";
import { appStateOf, createFakePlatform, present } from "../../test/render";
import { AppStateProvider, type AppState } from "../AppState";
import { ToastProvider } from "../Toast";
import { CHANGES_PAGE, ChangesView } from "./ChangesView";
import { SharedAgents } from "../agents/SharedAgents";
import { formatDateValue } from "../format";

describe("R-3.6.23: Show older changes", () => {
  it("starts again at the first page in another scope", async () => {
    const core = createDemoCore();
    const base = present(core.data.history[0]);
    core.data.history = Array.from({ length: 3 * CHANGES_PAGE }, (_, i) => ({ ...base, id: `c-${String(i)}`, at: new Date(Date.parse("2026-11-27T12:00:00Z") - i * 60_000).toISOString() }));
    const history = vi.spyOn(core, "history");
    const state = (scope: VaultScope): AppState => appStateOf(VAULT, scope);
    const wrap = (scope: VaultScope, children: ReactNode) => (
      <IntlProvider locale="en-US" messages={en}>
        <CoreProvider core={core}>
          <PlatformProvider platform={createFakePlatform()}>
            <ToastProvider>
              <AppStateProvider value={state(scope)}>
                <SharedAgents>{children}</SharedAgents>
              </AppStateProvider>
            </ToastProvider>
          </PlatformProvider>
        </CoreProvider>
      </IntlProvider>
    );
    const all: VaultScope = { kind: "all" };
    const view = render(wrap(all, <ChangesView />));
    /** Waits until the feed shows `pages` pages of changes. */
    const shows = (pages: number) =>
      waitFor(() => {
        expect(document.querySelectorAll("li.change")).toHaveLength(pages * CHANGES_PAGE);
      });
    await shows(1);
    await userEvent.click(screen.getByRole("button", { name: en["changes.showOlder"] }));
    await shows(2);
    view.rerender(wrap({ kind: "vault", vault: "v-personal" as VaultId }, <ChangesView />));
    await shows(1);
    expect(history.mock.calls.at(-1)?.[1]).toMatchObject({ limit: CHANGES_PAGE + 1 });
  });
});

describe("R-3.6.72: an outside write over a recent change", () => {
  const wrap = (core: ReturnType<typeof createDemoCore>, locale = "en-US", messages: Record<string, string> = en) => (
    <IntlProvider locale={locale} messages={messages}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform()}>
          <ToastProvider>
            <AppStateProvider value={appStateOf(VAULT, { kind: "all" })}>
              <SharedAgents>
                <ChangesView />
              </SharedAgents>
            </AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );

  /** The demo's overwrite, over changes by sam and by this app. */
  const twoAuthors = () => {
    const core = createDemoCore();
    withHandoff(core);
    const at = new Date().toISOString();
    core.data.history = core.data.history.map((e) =>
      e.overwrote === null ? e : { ...e, overwrote: { changes: [{ id: "c-a", actor: "user:sam", at }, { id: "c-b", actor: "app", at }], restored: false } },
    );
    return core;
  };

  it("is flagged with who replaced whose change and when, and Restore merges it back", async () => {
    const core = createDemoCore();
    withHandoff(core);
    const flagged = present(core.data.history.find((e) => e.overwrote !== null));
    const time = new Intl.DateTimeFormat("en-US", { timeStyle: "short" }).format(new Date(present(flagged.overwrote?.changes[0]).at));
    // Authors sit mid-sentence, so `changes.overwrote.author` words them in lower case ("by this app").
    const text = `Claude (agent)’s write replaced a change by this app from ${time}.`;
    const view = render(wrap(core));
    expect(await screen.findByText(text)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: `Restore: ${text}` }));
    expect(await screen.findByText(en["changes.restoredToast"])).toBeInTheDocument();
    expect(core.restored).toEqual([flagged.id]);
    // The fake marks it restored, as the core does once the text is back.
    view.rerender(wrap(core));
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: `Restore: ${text}` })).toBeNull();
    });
  });

  it("says the note shows both when the merge kept both versions in a conflict callout", async () => {
    const core = createDemoCore();
    withHandoff(core);
    const restore = core.restore.bind(core);
    vi.spyOn(core, "restore").mockImplementation(async (vault, change) => ({
      ...(await restore(vault, change)),
      merges: [{ path: "Plan.md" as NotePath, conflicts: [{ kind: "text", line: 3, local: "B", remote: "C", separated: false }] }],
    }));
    render(wrap(core));
    await userEvent.click(await screen.findByRole("button", { name: /^Restore: / }));
    expect(await screen.findByText(en["changes.restoredBoth"])).toBeInTheDocument();
    expect(screen.queryByText(en["changes.restoredToast"])).toBeNull();
  });

  it("reports a failed restore and keeps Restore offered", async () => {
    const core = createDemoCore();
    withHandoff(core);
    core.failNext("restore", new CoreError("conflict", "the note kept changing while it was restored; try again"));
    render(wrap(core));
    const button = await screen.findByRole("button", { name: /^Restore: / });
    await userEvent.click(button);
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
    expect(core.restored).toEqual([]);
    expect(screen.queryByText(en["changes.restoredToast"])).toBeNull();
    expect(screen.getByRole("button", { name: /^Restore: / })).toBeInTheDocument();
  });

  it.each([
    ["de-DE", de, "Eine andere App hat beim Speichern eine Änderung von dieser App überschrieben"],
    ["fr-FR", fr, "En enregistrant, une autre app a écrasé une modification apportée par cette app à"],
    ["fi", fi, "Toinen sovellus korvasi tallentaessaan tämän sovelluksen klo"],
  ])("%s words the actors for their place in the sentence", async (locale, messages, sentence) => {
    const core = createDemoCore();
    withHandoff(core);
    core.data.history = core.data.history.map((e) => (e.overwrote === null ? e : { ...e, actor: "external" }));
    render(wrap(core, locale, messages));
    expect(await screen.findByText((text) => text.startsWith(sentence))).toBeInTheDocument();
  });

  it("fi: several authors in the genitive, the count after the participle so it counts the changes", async () => {
    const core = twoAuthors();
    render(wrap(core, "fi", fi));
    expect(await screen.findByText(/^Claude \(agentti\) korvasi tallentaessaan käyttäjän sam ja tämän sovelluksen klo .+ alkaen tekemät 2 muutosta\.$/)).toBeInTheDocument();
  });

  it("shows Restored, and no Restore, once the text is back", async () => {
    const core = createDemoCore();
    withHandoff(core);
    core.data.history = core.data.history.map((e) => (e.overwrote === null ? e : { ...e, overwrote: { ...e.overwrote, restored: true } }));
    render(wrap(core));
    expect(await screen.findByText(en["changes.restored"])).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Restore: / })).toBeNull();
  });

  it("names several authors and counts their changes", async () => {
    const core = twoAuthors();
    render(wrap(core));
    // `changes.overwrote.author` words authors for their mid-sentence place: "this app", not "This app".
    expect(await screen.findByText(/Claude \(agent\)’s write replaced 2 changes by sam and this app from/)).toBeInTheDocument();
  });
});

describe("R-3.6.83: the feed filtered to one agent", () => {
  const wrap = (core: ReturnType<typeof createDemoCore>, actor?: string) => (
    <IntlProvider locale="en-US" messages={en}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform()}>
          <ToastProvider>
            <AppStateProvider value={appStateOf(VAULT, { kind: "all" })}>
              <SharedAgents>
                <ChangesView {...(actor === undefined ? {} : { actor })} />
              </SharedAgents>
            </AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );

  it("offers each agent by its display name and asks the core for that actor's changes only", async () => {
    const core = createDemoCore();
    withAgents(core);
    const history = vi.spyOn(core, "history");
    render(wrap(core));
    const select = screen.getByRole("combobox", { name: en["changes.filterActor"] });
    await screen.findByRole("option", { name: "Claude (agent)" });
    expect(within(select).getByRole("group", { name: en["changes.filterOneAgent"] })).toBeInTheDocument();
    await userEvent.selectOptions(select, "Claude (agent)");
    await waitFor(() => {
      expect(history.mock.calls.at(-1)?.[1]).toMatchObject({ actor: "agent:claude" });
    });
    expect(history.mock.calls.at(-1)?.[1]).not.toHaveProperty("actorKind");
    // Only Claude's group is left, headed by its mark and display name.
    await waitFor(() => {
      expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual([expect.stringMatching(/^Claude \(agent\)/)]);
    });
    expect(document.querySelector(".change-group__title .agent-mark--orange")).not.toBeNull();
  });

  it("tells clashing display names apart by handle and orders the options by what they show", async () => {
    // Review question app-ui-editor#5, answered as built (review answer Q22,
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md).
    const core = createDemoCore();
    core.data.agents = [agentOf("claude", { label: "Claude" }), agentOf("bot", { label: "Claude" }), agentOf("zeta", { label: "Ada" })];
    render(wrap(core));
    const group = await screen.findByRole("group", { name: en["changes.filterOneAgent"] });
    await screen.findByRole("option", { name: "Ada (agent)" });
    expect(within(group).getAllByRole("option").map((o) => o.textContent)).toEqual(["Ada (agent)", "Claude (agent) · agent:bot", "Claude (agent) · agent:claude"]);
  });

  it("tells a label apart from another agent's name it matches (review answer Q22)", async () => {
    const core = createDemoCore();
    core.data.agents = [agentOf("claude"), agentOf("bot", { label: "claude" })];
    render(wrap(core));
    const group = await screen.findByRole("group", { name: en["changes.filterOneAgent"] });
    await within(group).findByRole("option", { name: /agent:bot$/ });
    expect(within(group).getAllByRole("option").map((o) => o.textContent)).toEqual(["claude (agent) · agent:bot", "claude (agent) · agent:claude"]);
  });

  it("selects an agent the address spells in another case as its card spells it", async () => {
    // Review question vault-core-session#2: the core matches every spelling of the name.
    const core = createDemoCore();
    withAgents(core);
    const history = vi.spyOn(core, "history");
    render(wrap(core, "agent:CLAUDE"));
    const select = screen.getByRole("combobox", { name: en["changes.filterActor"] });
    await screen.findByRole("option", { name: "Claude (agent)" });
    expect(select).toHaveValue("agent:claude");
    expect(within(select).getAllByRole("option", { name: "Claude (agent)" })).toHaveLength(1);
    expect(history.mock.calls[0]?.[1]).toMatchObject({ actor: "agent:CLAUDE" });
  });

  it("starts filtered to the actor the address names, even one it doesn't know", async () => {
    const core = createDemoCore();
    const history = vi.spyOn(core, "history");
    render(wrap(core, "agent:ghost"));
    expect(await screen.findByRole("combobox", { name: en["changes.filterActor"] })).toHaveValue("agent:ghost");
    expect(history.mock.calls[0]?.[1]).toMatchObject({ actor: "agent:ghost" });
  });
});

describe("R-3.6.89: each change lists what it did to tasks", () => {
  const view = (core: ReturnType<typeof createDemoCore>, locale: string, messages: Record<string, string>) =>
    render(
      <IntlProvider locale={locale} messages={messages}>
        <CoreProvider core={core}>
          <PlatformProvider platform={createFakePlatform()}>
            <ToastProvider>
              <AppStateProvider value={appStateOf(VAULT, { kind: "all" })}>
                <SharedAgents>
                  <ChangesView />
                </SharedAgents>
              </AppStateProvider>
            </ToastProvider>
          </PlatformProvider>
        </CoreProvider>
      </IntlProvider>,
    );

  it("under the change's sentence, a person's decision as a question, the date in the locale's format", async () => {
    const core = createDemoCore();
    view(core, "en-US", en);
    const asked = await screen.findByText("Asked for a decision: “Which domain do we launch on?”");
    const change = present(asked.closest<HTMLElement>("li.change"));
    const lines = within(change).getAllByRole("listitem").map((li) => li.textContent);
    expect(lines.slice(0, 3)).toEqual(["Completed “Pick hosting”", "Wrote the outcome of “Pick hosting”", "Asked for a decision: “Which domain do we launch on?”"]);
    // As the feed's date lines and the task's own due date show it (R-3.6.7).
    const date = formatDateValue(createIntl({ locale: "en-US", messages: en }), "2026-12-04");
    expect(lines[3]).toBe(`Set the due date of “Draft copy” to ${date}`);
  });

  it("is worded for the market", async () => {
    const core = createDemoCore();
    view(core, "de-DE", de);
    expect(await screen.findByText("Um eine Entscheidung gebeten: „Which domain do we launch on?“")).toBeInTheDocument();
    expect(screen.getByText("„Pick hosting“ erledigt")).toBeInTheDocument();
  });

  it("names an agent assignee by its display name", async () => {
    const core = createDemoCore();
    withAgents(core);
    const first = present(core.data.history[0]);
    core.data.history = [
      {
        ...first,
        id: "c-assign",
        events: [{ kind: "assigned", task: null, title: "Draft copy", value: "agent:CLAUDE", blocker: null, blocker_title: null, asks: false, context: [] }],
      },
      ...core.data.history,
    ];
    view(core, "en-US", en);
    expect(await screen.findByText("Assigned “Draft copy” to Claude (agent)")).toBeInTheDocument();
  });
});
