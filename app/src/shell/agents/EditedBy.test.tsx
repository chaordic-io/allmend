// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import type { NotePath } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH, withAgents } from "../../test/demoData";
import { agentOf, VAULT, type FakeCore } from "../../test/fakeCore";
import { appStateOf, present } from "../../test/render";
import { AppStateProvider } from "../AppState";
import { EditedBy } from "./EditedBy";
import { SharedAgents } from "./SharedAgents";

function show(core: FakeCore, path: NotePath, locale = "en-US", messages: Record<string, string> = en) {
  return render(
    <IntlProvider locale={locale} messages={messages}>
      <CoreProvider core={core}>
        <AppStateProvider value={appStateOf(VAULT)}>
          <SharedAgents>
            <EditedBy vault={VAULT.id} path={path} />
          </SharedAgents>
        </AppStateProvider>
      </CoreProvider>
    </IntlProvider>,
  );
}

/** History of one change two minutes ago per `[actor, note]`, the demo's first change otherwise. */
function editedTwoMinutesAgo(core: FakeCore, changes: readonly (readonly [string, string])[]) {
  const base = present(core.data.history[0]);
  const at = new Date(Date.now() - 120_000).toISOString();
  core.data.history = changes.map(([actor, path], i) => ({ ...base, id: `c-x${String(i + 1)}`, actor, at, paths: [path as NotePath] }));
}

describe("R-3.6.84: a note says who edited it last", () => {
  it("names an agent by its display name, with its mark on its colour", async () => {
    const core = createDemoCore();
    withAgents(core);
    show(core, PROJECT_PATH);
    expect(await screen.findByText("Last edited by Claude (agent) 4 minutes ago")).toBeInTheDocument();
    expect(document.querySelector(".note__edited .agent-mark--orange")).not.toBeNull();
  });

  it("finds an agent whose history spells its name in another case, and names it as its card does", async () => {
    // R-3.3.88, R-3.6.84, review question vault-core-session#2 (assumed 2026-11-30, not confirmed):
    // `agent:claude` is the agent the page lists as `Claude`, so the note shows that spelling and colour.
    const core = createDemoCore();
    editedTwoMinutesAgo(core, [["agent:claude", "Inbox.md"]]);
    core.data.agents = [agentOf("Claude", { color: "violet", color_set: true })];
    show(core, "Inbox.md" as NotePath);
    expect(await screen.findByText("Last edited by Claude (agent) 2 minutes ago")).toBeInTheDocument();
    expect(document.querySelector(".note__edited .agent-mark--violet")).not.toBeNull();
  });

  it("words other actors as the Changes feed does, without a mark, and says nothing without history", async () => {
    const core = createDemoCore();
    show(core, "Inbox.md" as NotePath);
    // Worded for its place in the sentence, as the feed words an actor in one (R-3.6.84, R-3.6.72's
    // changes.overwrote.author): "by this app", not the standalone label "This app".
    expect(await screen.findByText(/^Last edited by this app /)).toBeInTheDocument();
    expect(document.querySelector(".note__edited .agent-mark")).toBeNull();
    const { container } = show(core, "Nowhere.md" as NotePath);
    await screen.findAllByText(/^Last edited by/);
    expect(container.querySelector(".note__edited")).toBeNull();
  });

  it("puts the actor in the case its sentence needs (de-DE: dative after „von“)", async () => {
    const core = createDemoCore();
    editedTwoMinutesAgo(core, [
      ["app", "Inbox.md"],
      ["external", "Plan.md"],
      ["cli", "Ideas.md"],
    ]);
    show(core, "Inbox.md" as NotePath, "de-DE", de);
    show(core, "Plan.md" as NotePath, "de-DE", de);
    show(core, "Ideas.md" as NotePath, "de-DE", de);
    expect(await screen.findByText(/^Zuletzt bearbeitet von dieser App, /)).toBeInTheDocument();
    expect(await screen.findByText(/^Zuletzt bearbeitet von einer anderen App, /)).toBeInTheDocument();
    expect(await screen.findByText(/^Zuletzt bearbeitet von der Kommandozeile, /)).toBeInTheDocument();
  });
});
