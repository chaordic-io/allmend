// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.86: the empty Agents page offers three starter tasks for an agent; only the click writes.
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { describe, expect, it } from "vitest";
import { CoreProvider } from "../../core/CoreProvider";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createFakeCore, VAULT, type FakeCore } from "../../test/fakeCore";
import { appStateOf, createFakePlatform } from "../../test/render";
import { AppStateProvider } from "../AppState";
import { ToastProvider } from "../Toast";
import { AgentsView } from "./AgentsView";
import { SharedAgents } from "./SharedAgents";
import { validAgentName } from "./StarterTasks";

function wrap(core: FakeCore, children: ReactNode, locale = "en-US", messages: Record<string, string> = en) {
  return (
    <IntlProvider locale={locale} messages={messages}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform()}>
          <ToastProvider>
            <AppStateProvider value={appStateOf(VAULT)}>
              <SharedAgents>{children}</SharedAgents>
            </AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );
}

/** The Agents page with no agents, the starter offer's agent set to `name` and its button clicked. */
async function addAs(name: string) {
  const core = createFakeCore({ vaults: [VAULT] });
  render(wrap(core, <AgentsView />));
  const offer = await screen.findByRole("region", { name: en["agentsPage.starter.title"] });
  const field = within(offer).getByRole("textbox", { name: en["agentsPage.starter.agent"] });
  await userEvent.clear(field);
  await userEvent.type(field, name);
  await userEvent.click(within(offer).getByRole("button", { name: en["agentsPage.starter.add"] }));
  return { core, field };
}

describe("R-3.6.86: starter tasks on the empty Agents page", () => {
  it("offers the three tasks and writes nothing until the click", async () => {
    const core = createFakeCore({ vaults: [VAULT] });
    render(wrap(core, <AgentsView />));
    const offer = await screen.findByRole("region", { name: en["agentsPage.starter.title"] });
    for (const key of ["agentsPage.starter.task1", "agentsPage.starter.task2", "agentsPage.starter.task3"] as const) expect(within(offer).getByText(en[key])).toBeInTheDocument();
    expect(within(offer).getByRole("textbox", { name: en["agentsPage.starter.agent"] })).toHaveValue("claude");
    expect(core.applied).toEqual([]);
  });

  it("adds the project and its three tasks, each assigned to the chosen agent", async () => {
    const { core } = await addAs("codex");
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    expect(core.applied[0]?.ops).toEqual([{ kind: "create_project", name: "Getting started with agents", folder: "" }]);
    const target = { kind: "note", path: "Getting started with agents/index.md", heading: null };
    expect(core.applied[1]?.ops).toEqual(
      ["Summarize my inbox into a note", "Find tasks without a due date and suggest one", "Ask me one question about what matters this week"].map((title) => ({
        kind: "create_task",
        task: { title, tokens: [["assign", "agent:codex"]] },
        target,
      })),
    );
    expect(await screen.findByText("Three starter tasks added to “Getting started with agents”.")).toBeInTheDocument();
  });

  it("refuses a name that isn't one word, writing nothing", async () => {
    const { core, field } = await addAs("my agent");
    expect(field).toHaveAccessibleDescription(en["agentsPage.starter.invalid"]);
    expect(core.applied).toEqual([]);
  });

  it("takes the names the core takes as an actor, and only those @assign can hold (review finding app-ui#3)", async () => {
    // R-3.3.41 (history/actor.rs `valid_name`): any name without whitespace or control characters, up to 128 bytes.
    for (const name of ["my+agent", "codex@work", "@scope/inspector", "a(b)c", "é".repeat(64)]) expect(validAgentName(name), name).toBe(true);
    // Over 128 UTF-8 bytes; a control character; what `@assign(…)` can't hold (R-3.1.27).
    for (const name of ["a".repeat(129), "é".repeat(65), "a\u0007b", "a\u00a0b", "a)b", "a(b", "a`b", "a]]b"]) expect(validAgentName(name), name).toBe(false);
    const { core } = await addAs("my+agent");
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    expect(core.applied[1]?.ops[0]).toMatchObject({ task: { tokens: [["assign", "agent:my+agent"]] } });
  });

  it("refuses a name over 128 bytes, writing nothing", async () => {
    const { core, field } = await addAs("a".repeat(129));
    expect(field).toHaveAccessibleDescription(en["agentsPage.starter.invalid"]);
    expect(core.applied).toEqual([]);
  });

  it("adds them again to the project when it is there already", async () => {
    const core = createFakeCore({ vaults: [VAULT] });
    render(wrap(core, <AgentsView />));
    const offer = await screen.findByRole("region", { name: en["agentsPage.starter.title"] });
    const add = within(offer).getByRole("button", { name: en["agentsPage.starter.add"] });
    await userEvent.click(add);
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    await userEvent.click(add);
    await waitFor(() => {
      expect(core.applied).toHaveLength(4);
    });
    expect(core.applied[3]?.ops[0]).toMatchObject({ kind: "create_task", target: { path: "Getting started with agents/index.md" } });
  });

  it("writes the titles in the UI's language", async () => {
    const core = createFakeCore({ vaults: [VAULT] });
    render(wrap(core, <AgentsView />, "de-DE", de));
    const offer = await screen.findByRole("region", { name: de["agentsPage.starter.title"] });
    await userEvent.click(within(offer).getByRole("button", { name: de["agentsPage.starter.add"] }));
    await waitFor(() => {
      expect(core.applied).toHaveLength(2);
    });
    expect(core.applied[0]?.ops[0]).toMatchObject({ name: de["agentsPage.starter.project"] });
    expect(core.applied[1]?.ops.map((op) => (op.kind === "create_task" ? op.task.title : ""))).toEqual([de["agentsPage.starter.task1"], de["agentsPage.starter.task2"], de["agentsPage.starter.task3"]]);
  });
});
