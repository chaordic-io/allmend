import { describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { IntlProvider } from "react-intl";
import { CoreProvider } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { AgentMount, VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createDemoCore, withAgents } from "../../test/demoData";
import { agentOf, createFakeCore, refOf, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { appStateOf, createFakePlatform, present } from "../../test/render";
import { AppStateProvider } from "../AppState";
import { ToastProvider } from "../Toast";
import { AGENTS_REFRESH_MS, AgentsView } from "./AgentsView";
import { lastCheck, rememberCheck, SANDBOX_CHECKS_KEY } from "./sandboxChecks";
import { SharedAgents } from "./SharedAgents";

function wrap(core: FakeCore, children: ReactNode, vaults: readonly VaultSummary[] = [VAULT], bump: () => void = () => undefined) {
  const state = { ...appStateOf(VAULT, { kind: "all" }), vaults, bump };
  return (
    <IntlProvider locale="en-US" messages={en}>
      <CoreProvider core={core}>
        <PlatformProvider platform={createFakePlatform()}>
          <ToastProvider>
            <AppStateProvider value={state}>
              <SharedAgents>{children}</SharedAgents>
            </AppStateProvider>
          </ToastProvider>
        </PlatformProvider>
      </CoreProvider>
    </IntlProvider>
  );
}

function demo(): FakeCore {
  const core = createDemoCore();
  withAgents(core);
  return core;
}

/** The card (an article) headed by `name`. */
async function card(name: string): Promise<HTMLElement> {
  return screen.findByRole("article", { name: `${name} (agent)` });
}

describe("R-3.6.82: the Agents page", () => {
  it("lists each agent as an article with its sections, most recently active first", async () => {
    render(wrap(demo(), <AgentsView />));
    const list = await screen.findByRole("list", { name: en["agentsPage.list"] });
    const cards = within(list).getAllByRole("article");
    expect(cards.map((c) => c.getAttribute("aria-labelledby") === null ? "" : present(document.getElementById(present(c.getAttribute("aria-labelledby")))).textContent)).toEqual([
      "Claude (agent)",
      "codex (agent)",
    ]);
    const claude = await card("Claude");
    // Its handle beside the display name, when and through what it was last used.
    expect(within(claude).getByText(/^agent:claude · Last used 2 minutes ago through claude-code · Last change 4 minutes ago$/)).toBeInTheDocument();
    const waiting = within(claude).getByRole("region", { name: en["agentsPage.waiting"] });
    expect(within(waiting).getByRole("heading")).toHaveTextContent(`${en["agentsPage.waiting"]}1`);
    expect(within(waiting).getByRole("link", { name: "Which CMS should we use?" })).toHaveAttribute("href", "#/notes/Inbox.md?line=40");
    expect(within(waiting).getByText("Holding up: Set up the CMS")).toBeInTheDocument();
    expect(within(waiting).getByRole("link", { name: "Answer “Which CMS should we use?”" })).toHaveAttribute("href", "#/notes/Inbox.md?line=40");
    const working = within(claude).getByRole("region", { name: en["agentsPage.working"] });
    expect(within(working).getByRole("link", { name: "Draft the launch announcement" })).toBeInTheDocument();
    expect(within(working).getByText("Taken 12 minutes ago")).toBeInTheDocument();
    expect(within(claude).queryByRole("region", { name: /^Stale/ })).toBeNull();
    expect(within(claude).getByRole("link", { name: en["agentsPage.changes"] })).toHaveAttribute("href", "#/changes?actor=agent%3Aclaude");
    const codex = await card("codex");
    expect(within(codex).getByRole("region", { name: en["agentsPage.stale"] })).toBeInTheDocument();
    expect(within(codex).getByRole("region", { name: en["agentsPage.assigned"] })).toBeInTheDocument();
    expect(within(codex).getByText(/^Last used 6 hours ago through codex-mcp-client · Last change 5 hours ago$/)).toBeInTheDocument();
  });

  it("says when nothing is on an agent's list, when it hasn't been used here, and how many more there are", async () => {
    const core = createFakeCore({ vaults: [VAULT] });
    const rows = Array.from({ length: 3 }, (_, i) => task(`Task ${String(i)}`, { assignees: ["agent:bot"] }));
    core.data.agents = [agentOf("idle"), agentOf("bot", { assigned: rows, counts: { working: 0, stale: 0, waiting: 0, assigned: 53 } })];
    render(wrap(core, <AgentsView />));
    const idle = await card("idle");
    expect(within(idle).getByText(en["agentsPage.idle"])).toBeInTheDocument();
    expect(within(idle).getByText(en["agentsPage.notUsed"])).toBeInTheDocument();
    const bot = await card("bot");
    expect(within(bot).getByText("and 50 more")).toBeInTheDocument();
  });

  it("offers Settings when no agent is known", async () => {
    render(wrap(createFakeCore({ vaults: [VAULT] }), <AgentsView />));
    expect(await screen.findByText(en["agentsPage.emptyTitle"])).toBeInTheDocument();
    expect(screen.getByRole("link", { name: en["agentsPage.connect"] })).toHaveAttribute("href", "#/settings");
  });

  it("writes the claim mode to the vault's config, per vault", async () => {
    const core = demo();
    const second = { ...VAULT, id: "v-work" as VaultId, name: "Work" };
    core.data.agents = [...core.data.agents, agentOf("claude", { vault: second.id })];
    render(wrap(core, <AgentsView />, [VAULT, second]));
    const claude = await card("Claude");
    const inWork = within(claude).getByRole("combobox", { name: "Can take, in Work" });
    expect(within(claude).getByRole("combobox", { name: "Can take, in Personal" })).toHaveValue("unassigned");
    await userEvent.selectOptions(inWork, en["agentsPage.claim.unassigned"]);
    expect(core.agentChanges).toEqual([{ vault: second.id, name: "claude", change: { claim: "unassigned" } }]);
  });

  it("releases a stale claim and says so", async () => {
    const core = demo();
    render(wrap(core, <AgentsView />));
    const codex = await card("codex");
    await userEvent.click(within(codex).getByRole("button", { name: "Release the claim on “Update the dependencies”" }));
    const stale = present(core.data.agents[1]?.stale[0]);
    expect(core.applied.at(-1)).toEqual({ vault: VAULT.id, ops: [{ kind: "release_claim", task: refOf(stale) }] });
    expect(await screen.findByText(en["agentsPage.released"])).toBeInTheDocument();
  });

  it("edits the display name and colour in a labelled dialog, from the keyboard", async () => {
    const core = demo();
    render(wrap(core, <AgentsView />));
    const codex = await card("codex");
    await userEvent.click(within(codex).getByRole("button", { name: "Name and color of codex" }));
    const dialog = screen.getByRole("dialog", { name: "Name and color of codex" });
    const field = within(dialog).getByRole("textbox", { name: en["agentsPage.label"] });
    expect(field).toHaveFocus();
    expect(within(dialog).getByRole("radio", { name: en["agentsPage.colorAuto"] })).toBeChecked();
    expect(within(dialog).getAllByRole("radio")).toHaveLength(13);
    await userEvent.type(field, "  Codex  ");
    await userEvent.click(within(dialog).getByRole("radio", { name: en["agentColor.pink"] }));
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(core.agentChanges).toEqual([{ vault: VAULT.id, name: "codex", change: { label: "Codex", color: "pink" } }]);
    expect(await screen.findByText(en["agentsPage.saved"])).toBeInTheDocument();
  });

  it("clears the name and colour back to the defaults, and says when the core refuses a name", async () => {
    const core = demo();
    render(wrap(core, <AgentsView />));
    const claude = await card("Claude");
    await userEvent.click(within(claude).getByRole("button", { name: "Name and color of Claude" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("radio", { name: en["agentColor.orange"] })).toBeChecked();
    core.failNext("setAgent", new CoreError("invalid", "`claude`'s `label` must be one line"));
    await userEvent.click(within(dialog).getByRole("button", { name: en["agentsPage.save"] }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["agentsPage.labelInvalid"]);
    expect(within(dialog).getByRole("textbox")).toHaveAttribute("aria-invalid", "true");
    await userEvent.clear(within(dialog).getByRole("textbox"));
    await userEvent.click(within(dialog).getByRole("radio", { name: en["agentsPage.colorAuto"] }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["agentsPage.save"] }));
    await waitFor(() => {
      expect(core.agentChanges.at(-1)).toEqual({ vault: VAULT.id, name: "claude", change: { label: null, color: null } });
    });
    // Escape closes it without writing.
    await userEvent.click(within(await card("Claude")).getByRole("button", { name: /^Name and color of/ }));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.agentChanges).toHaveLength(1);
  });

  it("saves the name and colour to every vault the card spans, and shows a vault written before another failed", async () => {
    const core = demo();
    const second = { ...VAULT, id: "v-work" as VaultId, name: "Work" };
    core.data.agents = [...core.data.agents, agentOf("claude", { vault: second.id })];
    const bump = vi.fn();
    render(wrap(core, <AgentsView />, [VAULT, second], bump));
    const open = async () => {
      await userEvent.click(within(await card("Claude")).getByRole("button", { name: "Name and color of Claude" }));
      return screen.getByRole("dialog");
    };
    let dialog = await open();
    await userEvent.click(within(dialog).getByRole("radio", { name: en["agentColor.teal"] }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["agentsPage.save"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const change = { label: "Claude", color: "teal" };
    expect(core.agentChanges).toEqual([
      { vault: VAULT.id, name: "claude", change },
      { vault: second.id, name: "claude", change },
    ]);
    expect(bump).toHaveBeenCalledTimes(1);
    // The second vault's write fails: the first is written, so the page reads the agents again,
    // and the failure is reported.
    const setAgent = core.setAgent.bind(core);
    vi.spyOn(core, "setAgent").mockImplementation((vault, name, c) => (vault === second.id ? Promise.reject(new CoreError("io", "gone")) : setAgent(vault, name, c)));
    dialog = await open();
    await userEvent.click(within(dialog).getByRole("radio", { name: en["agentColor.pink"] }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["agentsPage.save"] }));
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(core.agentChanges.at(-1)).toEqual({ vault: VAULT.id, name: "claude", change: { label: "Claude", color: "pink" } });
    expect(bump).toHaveBeenCalledTimes(2);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("saves each vault under its own spelling of a name that differs only in case", async () => {
    // R-3.3.88, R-3.6.82, review question vault-core-session#2 (assumed 2026-11-30, not confirmed):
    // one card for `Claude` and `claude`; each vault's own table is changed, none is added in the
    // card's case.
    const core = createFakeCore({ vaults: [VAULT] });
    const second = { ...VAULT, id: "v-work" as VaultId, name: "Work" };
    core.data.agents = [agentOf("Claude", { configured: true }), agentOf("claude", { vault: second.id, configured: true })];
    render(wrap(core, <AgentsView />, [VAULT, second]));
    await userEvent.click(within(await card("Claude")).getByRole("button", { name: "Name and color of Claude" }));
    const dialog = screen.getByRole("dialog");
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["agentsPage.label"] }), "Helper");
    await userEvent.click(within(dialog).getByRole("button", { name: en["agentsPage.save"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const change = { label: "Helper", color: null };
    expect(core.agentChanges).toEqual([
      { vault: VAULT.id, name: "Claude", change },
      { vault: second.id, name: "claude", change },
    ]);
    expect(core.data.agents.map((a) => a.label)).toEqual(["Helper", "Helper"]);
  });

  it("reads the agents again every 15 seconds while it is open, and stops once it is gone", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      const core = demo();
      const listAgents = vi.spyOn(core, "listAgents");
      const view = render(wrap(core, <AgentsView />));
      await card("Claude");
      const before = listAgents.mock.calls.length;
      // Claude was used again meanwhile: no change in the vault says so, only the timer.
      core.data.agents = core.data.agents.map((a) => (a.name === "claude" && a.presence !== null ? { ...a, presence: { ...a.presence, last_seen: new Date().toISOString() } } : a));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(AGENTS_REFRESH_MS);
      });
      expect(listAgents.mock.calls.length).toBe(before + 1);
      expect(await within(await card("Claude")).findByText(/Last used now through claude-code/)).toBeInTheDocument();
      view.unmount();
      await vi.advanceTimersByTimeAsync(3 * AGENTS_REFRESH_MS);
      expect(listAgents.mock.calls.length).toBe(before + 1);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("R-3.6.82, R-3.3.83: a sandboxed agent's note", () => {
  const PASS = { sameVault: "pass", writesReachApp: "pass", locksShared: "pass", ownedByYou: "pass", mount: "9p" } as const;

  it("says an agent on a 9P or FUSE mount runs in a sandbox or VM, and whether its connection was checked", async () => {
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
    const { unmount } = render(wrap(demo(), <AgentsView />));
    const codex = await card("codex");
    expect(within(codex).getByText(`In a sandbox or VM (9P mount) · ${en["agentsPage.check.none"]}`)).toBeInTheDocument();
    // An agent on a local folder (or one whose presence doesn't say) has no note.
    const claude = await card("Claude");
    expect(within(claude).queryByText(/In a sandbox/)).toBeNull();
    unmount();
    rememberCheck(VAULT.id, "codex", PASS, new Date("2026-11-30T10:00:00Z"));
    const again = render(wrap(demo(), <AgentsView />));
    expect(within(await card("codex")).getByText(`In a sandbox or VM (9P mount) · ${en["agentsPage.check.ok"]}`)).toBeInTheDocument();
    again.unmount();
    // Q-7.1 (assumed): a lock that isn't shared is said with its fix, as a note, not a block.
    rememberCheck(VAULT.id, "codex", { ...PASS, locksShared: "fail" }, new Date("2026-11-30T11:00:00Z"));
    render(wrap(demo(), <AgentsView />));
    expect(within(await card("codex")).getByText(new RegExp(en["agentsPage.check.locks"].slice(0, 40)))).toBeInTheDocument();
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
  });

  it("says a check that found another problem than the lock, as a writes-only failure on Docker Desktop", async () => {
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
    rememberCheck(VAULT.id, "codex", { ...PASS, writesReachApp: "fail" }, new Date("2026-11-30T10:00:00Z"));
    render(wrap(demo(), <AgentsView />));
    expect(within(await card("codex")).getByText(`In a sandbox or VM (9P mount) · ${en["agentsPage.check.problem"]}`)).toBeInTheDocument();
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
  });

  it("names a FUSE mount, and says nothing for a local folder or an unknown one", async () => {
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
    for (const [mount, note] of [
      ["fuse", `In a sandbox or VM (FUSE mount) · ${en["agentsPage.check.none"]}`],
      ["local", null],
      ["unknown", null],
    ] as const satisfies readonly (readonly [AgentMount, string | null])[]) {
      const core = demo();
      core.data.agents = core.data.agents.map((a) => (a.presence === null ? a : { ...a, presence: { ...a.presence, mount } }));
      const { unmount } = render(wrap(core, <AgentsView />));
      const codex = await card("codex");
      if (note === null) expect(within(codex).queryByText(/In a sandbox/), mount).toBeNull();
      else expect(within(codex).getByText(note)).toBeInTheDocument();
      unmount();
    }
  });

  it("keeps the newest check per vault and agent, and forgets the oldest past 50", () => {
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
    for (let i = 0; i < 55; i += 1) rememberCheck(`v${String(i)}`, "Bot", PASS, new Date(Date.UTC(2026, 10, 30, 0, i)));
    expect(lastCheck(["v0"], "bot")).toBeNull();
    expect(lastCheck(["v54", "v10"], "BOT")?.at).toBe("2026-11-30T00:54:00.000Z");
    window.localStorage.setItem(SANDBOX_CHECKS_KEY, "not json");
    expect(lastCheck(["v54"], "bot")).toBeNull();
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
  });

  it("finds a check under any spelling the cards group as one agent (agentKey)", () => {
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
    // Saved under a decomposed spelling, looked up under the composed one, and Greek final sigma.
    rememberCheck("v1", "Cafe\u0301", PASS, new Date("2026-11-30T10:00:00Z"));
    expect(lastCheck(["v1"], "CAF\u00C9")?.allPass).toBe(true);
    rememberCheck("v1", "\u0391\u03A3", PASS, new Date("2026-11-30T11:00:00Z"));
    expect(lastCheck(["v1"], "\u03B1\u03C3")?.allPass).toBe(true);
    window.localStorage.removeItem(SANDBOX_CHECKS_KEY);
  });
});
