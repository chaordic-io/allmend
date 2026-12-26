// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.78 to R-3.6.80: the Connect dialog's steps on each path, against the fake connect engine
// (app/src/test/fakeAgents.ts).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { VaultId, VaultSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { AccountsFailure, type AgentTokenView } from "../../platform/accounts";
import { createDemoCore } from "../../test/demoData";
import { accountCalls, agentToken, createFakeAccounts, signedIn } from "../../test/fakeAccounts";
import { callsOf, type FakeAgents } from "../../test/fakeAgents";
import { agentOf, VAULT, type FakeCore } from "../../test/fakeCore";
import { createFakePlatform, present, renderApp, type FakePlatform } from "../../test/render";
import { lastCheck } from "../agents/sandboxChecks";
import { CHECK_POLL_MS, HINT_AFTER_MS, mcpAddress, POLL_MS, tokenNameOk } from "./ConnectDialog";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

type User = ReturnType<typeof userEvent.setup>;

async function openConnect({ platform = createFakePlatform("desktop"), vaults, prepare }: { platform?: FakePlatform; vaults?: VaultSummary[]; prepare?: (core: FakeCore) => void } = {}) {
  window.location.hash = "#/settings";
  const core = createDemoCore({ conflicts: false });
  if (vaults !== undefined) core.data.vaults = vaults;
  prepare?.(core);
  const user: User = vi.isFakeTimers() ? userEvent.setup({ advanceTimers: vi.advanceTimersByTime.bind(vi) }) : userEvent.setup();
  renderApp({ core, platform });
  const open = await screen.findByRole("button", { name: en["agents.connect"] });
  await user.click(open);
  const dialog = await screen.findByRole("dialog", { name: en["connect.title"] });
  await within(dialog).findByRole("heading", { name: en["connect.step.agent"] });
  return { dialog, user, open, agents: present(platform.agents), core };
}

const choose = (dialog: HTMLElement, name: RegExp | string) => within(dialog).getByRole("button", { name: typeof name === "string" ? new RegExp(`^${name}`) : name });

/** Picks the agent and the way, and waits for the name and access step. */
async function toDetails(dialog: HTMLElement, user: User, target: string, way?: string) {
  await user.click(choose(dialog, target));
  if (way !== undefined) {
    await within(dialog).findByRole("heading", { name: new RegExp(`^How should`) });
    await user.click(choose(dialog, way));
  }
  await within(dialog).findByRole("heading", { name: en["connect.step.details"] });
}

/** Picks Cursor's Connect, reviews the change and presses Connect. */
async function connectCursor(dialog: HTMLElement, user: User) {
  await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
  await connectReviewed(dialog, user);
}

/** From the name and access step: reviews the change and presses Connect. */
async function connectReviewed(dialog: HTMLElement, user: User) {
  await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
  await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
  await user.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
}

const PLAN_REQUEST = (target: string, agent: string, readOnly = false) => ({ target, vault: VAULT.id, agent, readOnly });

describe("R-3.6.78: the Connect dialog", () => {
  it("is a modal dialog: focus moves into it, and Escape closes it and gives focus back", async () => {
    const { dialog, user, open } = await openConnect();
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog.contains(document.activeElement)).toBe(true);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(open).toHaveFocus();
  });

  it("lists the agents found on this computer first and marked, then the rest, then Another agent", async () => {
    const { dialog } = await openConnect();
    const names = within(within(dialog).getByRole("list", { name: en["connect.step.agent"] }))
      .getAllByRole("button")
      .map((b) => b.textContent);
    expect(names[0]).toBe(`Claude Code ${en["connect.found"]}`);
    expect(names[1]).toBe(`Cursor ${en["connect.found"]}`);
    expect(names.slice(2, -1).every((n) => !n.includes(en["connect.found"]))).toBe(true);
    expect(names.at(-1)).toMatch(new RegExp(`^${en["connect.other"]}`));
    expect(names).toHaveLength(10);
  });

  it("connects Claude Code by its own command: the exact command and folder, then the live check", async () => {
    const { dialog, user, agents } = await openConnect();
    await user.click(choose(dialog, "Claude Code"));
    const ways = within(await within(dialog).findByRole("list", { name: "How should Claude Code connect?" })).getAllByRole("button");
    expect(ways.map((b) => b.textContent.split(" ")[0])).toEqual(["Connect", "Use", "Copy"]);
    expect(ways[1]).toHaveTextContent(en["connect.recommended"]);
    await user.click(choose(dialog, en["connect.how.connect"]));
    await within(dialog).findByRole("heading", { name: en["connect.step.details"] });
    // The default name comes from the engine; "Can edit" is the default access.
    expect(within(dialog).getByRole("textbox", { name: en["connect.name"] })).toHaveValue("claude");
    expect(within(dialog).getByRole("radio", { name: en["agents.access.edit"] })).toBeChecked();
    expect(dialog).toHaveTextContent("agent:");
    // One vault open: named, no picker.
    expect(within(dialog).getByText("Vault: Personal")).toBeInTheDocument();
    expect(within(dialog).queryByRole("combobox")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    const review = await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(review).toHaveFocus();
    expect(within(dialog).getByText(/^claude mcp add --scope local allmend-personal -- /)).toBeInTheDocument();
    expect(dialog).toHaveTextContent(`${en["connect.review.folder"]} /home/me/Personal`);
    await user.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
    expect(await within(dialog).findByRole("heading", { name: "Waiting for Claude Code…" })).toBeInTheDocument();
    expect(callsOf(agents, "plan")).toEqual([PLAN_REQUEST("claude-code", "claude")]);
    expect(callsOf(agents, "connect")).toEqual([{ ...PLAN_REQUEST("claude-code", "claude"), token: "t-1" }]);
    expect(within(dialog).getByText("What’s in my Allmend inbox?")).toBeInTheDocument();
  });

  it("connects Cursor by its file: the path, the diff as text, and that nothing secret is written", async () => {
    const { dialog, user, agents } = await openConnect();
    await user.click(choose(dialog, "Cursor"));
    const ways = within(await within(dialog).findByRole("list", { name: "How should Cursor connect?" })).getAllByRole("button");
    // No sandbox for a desktop app.
    expect(ways.map((b) => b.textContent.split(" ")[0])).toEqual(["Connect", "Copy"]);
    expect(ways[0]).toHaveTextContent("Adds Allmend to /home/me/.cursor/mcp.json. You see the change first.");
    await user.click(present(ways[0]));
    await within(dialog).findByRole("heading", { name: en["connect.step.details"] });
    await user.click(within(dialog).getByRole("radio", { name: en["agents.access.read"] }));
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(dialog).toHaveTextContent("/home/me/.cursor/mcp.json");
    expect(within(dialog).queryByText(en["connect.review.created"])).toBeNull();
    const diff = within(dialog).getByLabelText("Change to /home/me/.cursor/mcp.json");
    // Text a screen reader reads, + and - kept; the marks are only styling.
    expect(diff.textContent).toContain('+    "allmend-personal": {');
    expect(diff.textContent).toContain('-    "other": { "command": "other" }');
    expect(diff.textContent).toContain("--read-only");
    expect(diff.querySelectorAll(".connect__diff-line--add").length).toBeGreaterThan(1);
    expect(diff.querySelectorAll(".connect__diff-line--del")).toHaveLength(1);
    expect(within(dialog).getByText(en["connect.review.secret"])).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
    expect(callsOf(agents, "connect")).toEqual([{ ...PLAN_REQUEST("cursor", "cursor", true), token: "t-1" }]);
    // The new connection is in Settings behind the dialog, in place of the vault's earlier Cursor
    // connection (connecting a vault again on a row replaces its record, R-3.6.76).
    await waitFor(() => {
      expect(callsOf(agents, "connections").length).toBeGreaterThan(1);
    });
    expect(screen.getAllByRole("listitem", { name: /^Cursor / })).toHaveLength(1);
  });

  it("marks a file Connect would create", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    const plan = agents.plan.bind(agents);
    agents.plan = async (request) => {
      const planned = await plan(request);
      return planned.change?.kind === "file" ? { ...planned, change: { ...planned.change, created: true } } : planned;
    };
    const { dialog, user } = await openConnect({ platform });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    expect(await within(dialog).findByText(en["connect.review.created"])).toBeInTheDocument();
  });

  it("shows an invalid agent name at the field, from the engine's error", async () => {
    const { dialog, user, agents } = await openConnect();
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    await user.clear(name);
    await user.type(name, "my agent");
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    expect(await within(dialog).findByText(en["connect.name.invalid"])).toBeInTheDocument();
    expect(name).toHaveAttribute("aria-invalid", "true");
    expect(name).toHaveAccessibleDescription(en["connect.name.invalid"]);
    expect(callsOf(agents, "plan")).toEqual([]);
    await user.clear(name);
    await user.type(name, "my-agent");
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(callsOf(agents, "plan")).toEqual([PLAN_REQUEST("cursor", "my-agent")]);
  });

  it("R-3.6.76: a file changed since the review is planned again and shown again", async () => {
    const { dialog, user, agents } = await openConnect();
    agents.connectOutcomes.push("changedSincePlan");
    await connectCursor(dialog, user);
    expect(await within(dialog).findByText(en["connect.review.changed"])).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: en["connect.step.review"] })).toBeInTheDocument();
    expect(callsOf(agents, "plan")).toHaveLength(2);
    await user.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
    // The second connect passes the new plan's token.
    expect(callsOf(agents, "connect").map((c) => (c as { token: string }).token)).toEqual(["t-1", "t-2"]);
  });

  it("R-3.6.76: a command that failed shows its output and stays on the review", async () => {
    const { dialog, user, agents } = await openConnect();
    agents.connectOutcomes.push("failed");
    await toDetails(dialog, user, "Claude Code", en["connect.how.connect"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    await user.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(en["connect.review.failed"]);
    expect(alert).toHaveTextContent("error: unknown option '--scope'");
    expect(within(dialog).getByRole("button", { name: en["connect.connect"] })).toBeEnabled();
  });

  it("offers Copy setup in the review when the engine can't change the file, saying why", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    const plan = agents.plan.bind(agents);
    agents.plan = async (request) => ({ ...(await plan(request)), change: null, copyReason: "unreadable" });
    const { dialog, user } = await openConnect({ platform });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    expect(await within(dialog).findByText("Allmend can’t read Cursor’s setup file or can’t change it safely, so copy the setup in yourself.")).toBeInTheDocument();
    expect(within(dialog).getByText(/"mcpServers"/)).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: en["connect.connect"] })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: en["connect.checkConnection"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
  });

  it("says a read-only setup file (a link into the Nix store) is why Copy setup is offered", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    const plan = agents.plan.bind(agents);
    agents.plan = async (request) => ({ ...(await plan(request)), change: null, copyReason: "readOnly" });
    const { dialog, user } = await openConnect({ platform });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    expect(await within(dialog).findByText("Cursor’s setup file is read-only (a link into the Nix store, for example), so copy the setup in yourself.")).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: en["connect.connect"] })).toBeNull();
  });

  it("offers no Connect where the build has no CLI to point at, or the row has no confirmed way", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    agents.overviewData = { cli: null, targets: agents.overviewData.targets };
    const { dialog, user } = await openConnect({ platform });
    await user.click(choose(dialog, "Claude Code"));
    const ways = within(await within(dialog).findByRole("list", { name: "How should Claude Code connect?" })).getAllByRole("button");
    expect(ways.map((b) => b.textContent.split(" ")[0])).toEqual(["Use", "Copy"]);
  });

  it("goes straight to name and access where Copy setup is the only way", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    agents.overviewData = { ...agents.overviewData, targets: agents.overviewData.targets.map((t) => (t.id === "claude-desktop" ? { ...t, connect: "copy" } : t)) };
    const { dialog, user } = await openConnect({ platform });
    await toDetails(dialog, user, "Claude Desktop");
    expect(within(dialog).getByRole("button", { name: en["connect.next"] })).toBeInTheDocument();
  });

  it("picks the vault when several are open, folder vaults only", async () => {
    const work: VaultSummary = { ...VAULT, id: "v-work" as VaultId, name: "Work", location: { kind: "folder", path: "/home/me/Work" } };
    const browser: VaultSummary = { ...VAULT, id: "v-browser" as VaultId, name: "Browser", location: { kind: "browser" } };
    const { dialog, user, agents } = await openConnect({ vaults: [VAULT, work, browser] });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    const select = within(dialog).getByRole("combobox", { name: en["connect.vault"] });
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["Personal", "Work"]);
    await user.selectOptions(select, "Work");
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(callsOf(agents, "plan")).toEqual([{ ...PLAN_REQUEST("cursor", "cursor"), vault: "v-work" }]);
  });
});

describe("R-3.6.80: Use in your sandbox", () => {
  it("describes the choice as the steps it gives, never as isolation the app enforces", async () => {
    // Review question app-ui-tasks#4: the sandbox is the user's own (decision
    // 2026-11-29-sandboxed-agents-mean-bring-your-own-…), so the copy claims only the steps
    // (review answer Q17, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md).
    expect(en["connect.how.sandbox.detail"]).toBe("Shows the steps to run the agent in your own sandbox with only this vault mounted.");
    const { dialog, user } = await openConnect();
    await user.click(choose(dialog, "Claude Code"));
    await within(dialog).findByRole("heading", { name: /^How should/ });
    expect(choose(dialog, en["connect.how.sandbox"])).toHaveTextContent(en["connect.how.sandbox.detail"]);
    expect(dialog.textContent).not.toMatch(/nothing else/i);
  });

  it("gives three copyable steps: the program, the vault at /vault, the setup inside; then the check", async () => {
    const { dialog, user, agents } = await openConnect();
    await toDetails(dialog, user, "Claude Code", en["connect.how.sandbox"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.sandbox"] });
    expect(callsOf(agents, "sandbox")).toEqual([PLAN_REQUEST("claude-code", "claude")]);
    const steps = within(present(dialog.querySelector("ol"))).getAllByRole("listitem");
    expect(steps).toHaveLength(3);
    const [get, mount, setup] = steps;
    expect(get).toHaveTextContent("Get allmend into the sandbox");
    expect(get).toHaveTextContent("/home/me/.local/share/allmend/bin/allmend");
    expect(get).toHaveTextContent("allmend-x86_64-unknown-linux-musl");
    expect(get).toHaveTextContent("allmend-aarch64-unknown-linux-musl");
    // No download address: none exists before the first release (R-3.6.80, assumed 2026-11-29).
    expect(get?.textContent).not.toMatch(/https?:/);
    expect(mount).toHaveTextContent("Mount only the vault, read-write, at /vault");
    expect(mount).toHaveTextContent("/home/me/Personal → /vault");
    expect(setup).toHaveTextContent("Set up Claude Code inside the sandbox");
    expect(setup).toHaveTextContent("claude mcp add --scope user allmend-personal -- allmend mcp --vault /vault --as agent:claude");
    for (const step of steps) expect(within(step).getAllByRole("button", { name: en["connect.copy"] }).length).toBeGreaterThan(0);
    // The mount's copy button copies the folder, not the arrow.
    await user.click(within(present(mount)).getByRole("button", { name: en["connect.copy"] }));
    expect(await navigator.clipboard.readText()).toBe("/home/me/Personal");
    // Check connection checks the sandbox first (R-3.3.93); Next goes on to the live check.
    await user.click(within(dialog).getByRole("button", { name: en["connect.checkConnection"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.probe"] });
    await user.click(within(dialog).getByRole("button", { name: en["connect.probe.next"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Claude Code…" });
    expect(callsOf(agents, "connect")).toEqual([]);
  });
});

describe("R-3.3.93, R-3.6.88: Check connection for a sandbox", () => {
  /** Opens the sandbox steps for Claude Code with the clock faked, and starts the check. */
  /** From the dialog's start to its sandbox step, for Claude Code. */
  async function toSandboxStep(dialog: HTMLElement, user: User) {
    await toDetails(dialog, user, "Claude Code", en["connect.how.sandbox"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.sandbox"] });
  }

  async function probe(statuses: FakeAgents["checkStatuses"], before?: (agents: FakeAgents) => void): Promise<{ dialog: HTMLElement; user: User; agents: FakeAgents }> {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const platform = createFakePlatform("desktop");
    present(platform.agents).checkStatuses.push(...statuses);
    before?.(present(platform.agents));
    const { dialog, user, agents } = await openConnect({ platform });
    await toSandboxStep(dialog, user);
    await user.click(within(dialog).getByRole("button", { name: en["connect.checkConnection"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.probe"] });
    return { dialog, user, agents };
  }

  const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
  const PASS = { sameVault: "pass", writesReachApp: "pass", locksShared: "pass", ownedByYou: "pass", mount: "fuse" } as const;

  it("shows the command with the code and the sandbox's mount, then waits, polled every second", async () => {
    const { dialog, agents } = await probe([{ state: "waiting" }]);
    expect(callsOf(agents, "checkStart")).toEqual([{ vault: VAULT.id }]);
    expect(await within(dialog).findByText("allmend check --vault /vault --code K7Q2XM")).toBeInTheDocument();
    await advance(CHECK_POLL_MS);
    expect(callsOf(agents, "checkStatus")[0]).toEqual({ vault: VAULT.id, code: "K7Q2XM" });
    expect(dialog).toHaveTextContent(en["connect.probe.waiting"]);
  });

  it("shows four passed lines, remembers the check for the agent's card, and goes on to the live check", async () => {
    const { dialog, user, agents } = await probe([{ state: "running" }, { state: "done", result: PASS }]);
    await advance(CHECK_POLL_MS * 2);
    const results = await within(dialog).findByRole("list", { name: en["connect.probe.results"] });
    const lines = within(results).getAllByRole("listitem");
    expect(lines.map((l) => l.textContent)).toEqual([
      `✓ ${en["connect.probe.sameVault"]} ${en["connect.probe.pass"]}`,
      `✓ ${en["connect.probe.writes"]} ${en["connect.probe.pass"]}`,
      `✓ ${en["connect.probe.locks"]} ${en["connect.probe.pass"]}`,
      `✓ ${en["connect.probe.owner"]} ${en["connect.probe.pass"]}`,
    ]);
    expect(dialog).toHaveTextContent(en["connect.probe.done"]);
    expect(lastCheck([VAULT.id], "claude")).toMatchObject({ allPass: true, locksShared: true });
    // Polling stops once done.
    const polled = callsOf(agents, "checkStatus").length;
    await advance(CHECK_POLL_MS * 3);
    expect(callsOf(agents, "checkStatus")).toHaveLength(polled);
    await user.click(within(dialog).getByRole("button", { name: en["connect.probe.next"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Claude Code…" });
    // Leaving the step ends the check.
    expect(callsOf(agents, "checkCancel")).toEqual([{ vault: VAULT.id, code: "K7Q2XM" }]);
  });

  it("gives each failed line its fix, and warns rather than blocks when the lock isn't shared", async () => {
    const failed = { ...PASS, writesReachApp: "fail", locksShared: "fail", ownedByYou: "not_checked" } as const;
    const { dialog } = await probe([{ state: "done", result: failed }]);
    await advance(CHECK_POLL_MS);
    const results = await within(dialog).findByRole("list", { name: en["connect.probe.results"] });
    const [, writes, locks, owner] = within(results).getAllByRole("listitem");
    expect(writes).toHaveTextContent(`✗ ${en["connect.probe.writes"]}`);
    expect(writes).toHaveTextContent(en["connect.probe.writes.fix"].replace("{product}", "Allmend"));
    expect(locks).toHaveTextContent(en["connect.probe.locks.fix"].replace(/\{product\}/g, "Allmend"));
    expect(owner).toHaveTextContent(`– ${en["connect.probe.owner"]} ${en["connect.probe.notChecked"]}`);
    expect(within(present(owner)).queryByText(en["connect.probe.owner.fix"])).toBeNull();
    // Q-7.1 (assumed): the dialog goes on; nothing is blocked.
    expect(within(dialog).getByRole("button", { name: en["connect.probe.next"] })).toBeEnabled();
    expect(lastCheck([VAULT.id], "claude")).toMatchObject({ allPass: false, locksShared: false });
  });

  it("says an expired code so, and Check again starts a new check", async () => {
    const { dialog, user, agents } = await probe([{ state: "expired" }]);
    await advance(CHECK_POLL_MS);
    expect(await within(dialog).findByText(en["connect.probe.expired"])).toBeInTheDocument();
    agents.checkCode = "M4NP7R";
    await user.click(within(dialog).getByRole("button", { name: en["connect.probe.again"] }));
    expect(await within(dialog).findByText("allmend check --vault /vault --code M4NP7R")).toBeInTheDocument();
    expect(callsOf(agents, "checkStart")).toHaveLength(2);
    expect(callsOf(agents, "checkCancel")).toEqual([{ vault: VAULT.id, code: "K7Q2XM" }]);
  });

  it("is offered, not required: Next goes on without a result (Q-7.2, assumed)", async () => {
    const { dialog, user } = await probe([{ state: "waiting" }]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.probe.next"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Claude Code…" });
  });

  it("explains which sandboxes work, and goes back to where it was opened", async () => {
    const { dialog, user } = await probe([{ state: "waiting" }]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.help.open"] }));
    expect(await within(dialog).findByRole("heading", { name: en["connect.help.title"] })).toHaveFocus();
    for (const key of ["connect.help.linux.title", "connect.help.desktop.title", "connect.help.check.title", "connect.help.remote.title"] as const) {
      expect(within(dialog).getByRole("region", { name: en[key] })).toBeInTheDocument();
    }
    expect(dialog).toHaveTextContent("--userns=keep-id");
    expect(dialog).toHaveTextContent("Never use synchronized file shares or a named volume");
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    expect(await within(dialog).findByRole("heading", { name: en["connect.step.probe"] })).toHaveFocus();
  });

  /** A check with its result on screen, then its help opened. */
  async function helpOverResult(): Promise<{ dialog: HTMLElement; user: User; agents: FakeAgents }> {
    const opened = await probe([{ state: "done", result: PASS }]);
    const { dialog, user } = opened;
    await advance(CHECK_POLL_MS);
    await within(dialog).findByRole("list", { name: en["connect.probe.results"] });
    await user.click(within(dialog).getByRole("button", { name: en["connect.help.open"] }));
    await within(dialog).findByRole("heading", { name: en["connect.help.title"] });
    return opened;
  }

  /** Back on the check: the same code, its result, never started again nor cancelled (R-3.6.88). */
  async function checkKept(dialog: HTMLElement, agents: FakeAgents) {
    await within(dialog).findByRole("heading", { name: en["connect.step.probe"] });
    expect(within(dialog).getByText("allmend check --vault /vault --code K7Q2XM")).toBeInTheDocument();
    expect(within(dialog).getByRole("list", { name: en["connect.probe.results"] })).toBeInTheDocument();
    expect(callsOf(agents, "checkStart")).toHaveLength(1);
    expect(callsOf(agents, "checkCancel")).toEqual([]);
  }

  it("keeps the check running while the help is read: the same code and its result after Back (R-3.6.88)", async () => {
    const { dialog, user, agents } = await helpOverResult();
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    await checkKept(dialog, agents);
  });

  it("opens “Why a sandbox?” inside the dialog from the help, keeping the check and the hash (R-3.6.95, R-3.6.88)", async () => {
    const { dialog, user, agents } = await helpOverResult();
    const before = window.location.hash;
    // A button in the dialog, not a link that leaves the page.
    expect(within(dialog).queryByRole("link", { name: en["help.agents.link"] })).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: en["help.agents.link"] }));
    expect(await within(dialog).findByRole("heading", { name: en["help.agents.title"] })).toHaveFocus();
    expect(within(dialog).getByRole("heading", { name: en["help.agents.why.title"] })).toBeInTheDocument();
    // Its sections sit under the step's h3, not at the dialog title's level (WCAG 1.3.1).
    expect(within(dialog).getByRole("heading", { name: en["help.agents.why.title"], level: 4 })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading", { name: en["help.agents.how.title"], level: 4 })).toBeInTheDocument();
    // Inside the dialog it doesn't link away to Settings.
    expect(within(dialog).queryByRole("link", { name: "Settings → Agents" })).toBeNull();
    expect(window.location.hash).toBe(before);
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    await within(dialog).findByRole("heading", { name: en["connect.help.title"] });
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    await checkKept(dialog, agents);
  });

  it("offers “Why a sandbox?” on the sandbox step, and Back returns to it (R-3.6.95)", async () => {
    const { dialog, user } = await openConnect({ platform: createFakePlatform("desktop") });
    await toSandboxStep(dialog, user);
    await user.click(within(dialog).getByRole("button", { name: en["help.agents.link"] }));
    expect(await within(dialog).findByRole("heading", { name: en["help.agents.title"] })).toHaveFocus();
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    expect(await within(dialog).findByRole("heading", { name: en["connect.step.sandbox"] })).toHaveFocus();
  });

  it("gives the step's heading focus after Check again, as the button goes with the round", async () => {
    const { dialog, user } = await probe([{ state: "expired" }]);
    await advance(CHECK_POLL_MS);
    await user.click(await within(dialog).findByRole("button", { name: en["connect.probe.again"] }));
    expect(within(dialog).getByRole("heading", { name: en["connect.step.probe"] })).toHaveFocus();
  });

  it("says a refused start, and Check again tries once more", async () => {
    const { dialog, user, agents } = await probe([{ state: "waiting" }], (fake) => {
      const start = fake.checkStart.bind(fake);
      let refuse = true;
      fake.checkStart = (vault) => {
        if (!refuse) return start(vault);
        refuse = false;
        return Promise.reject(new CoreError("io", "probe folder not writable"));
      };
    });
    expect(await within(dialog).findByRole("alert")).toBeInTheDocument();
    expect(within(dialog).queryByText(/--code/)).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: en["connect.probe.again"] }));
    expect(await within(dialog).findByText("allmend check --vault /vault --code K7Q2XM")).toBeInTheDocument();
    expect(within(dialog).queryByRole("alert")).toBeNull();
    // The refused start, then the one the shell answered.
    expect(callsOf(agents, "checkStart")).toEqual([{ vault: VAULT.id }]);
  });

  it("says a check that is gone as expired, stops asking, and offers Check again", async () => {
    const { dialog, agents } = await probe([{ state: "gone" }]);
    await advance(CHECK_POLL_MS);
    expect(await within(dialog).findByText(en["connect.probe.expired"])).toBeInTheDocument();
    const polled = callsOf(agents, "checkStatus").length;
    await advance(CHECK_POLL_MS * 3);
    expect(callsOf(agents, "checkStatus")).toHaveLength(polled);
    expect(within(dialog).getByRole("button", { name: en["connect.probe.again"] })).toBeInTheDocument();
  });

  it("asks again a second after a failed status, and shows the result then", async () => {
    const { dialog } = await probe([{ state: "done", result: PASS }], (fake) => {
      vi.spyOn(fake, "checkStatus").mockRejectedValueOnce(new CoreError("io", "read failed"));
    });
    await advance(CHECK_POLL_MS);
    expect(within(dialog).queryByRole("list", { name: en["connect.probe.results"] })).toBeNull();
    await advance(CHECK_POLL_MS);
    expect(await within(dialog).findByRole("list", { name: en["connect.probe.results"] })).toBeInTheDocument();
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });
});

describe("R-3.6.80: a read-only agent in the sandbox", () => {
  it("gets a setup that keeps --read-only, as the engine's does", async () => {
    const { dialog, user, agents } = await openConnect();
    await toDetails(dialog, user, "Claude Code", en["connect.how.sandbox"]);
    await user.click(within(dialog).getByRole("radio", { name: en["agents.access.read"] }));
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.sandbox"] });
    expect(callsOf(agents, "sandbox")).toEqual([PLAN_REQUEST("claude-code", "claude", true)]);
    const setup = within(present(dialog.querySelector("ol"))).getAllByRole("listitem").at(-1);
    expect(within(present(setup)).getByText(/^claude mcp add .* -- allmend mcp --vault \/vault --as agent:claude --read-only$/)).toBeInTheDocument();
  });
});

describe("R-3.6.78: going back", () => {
  it("goes back from the name and access step to how, for a row with several ways", async () => {
    const { dialog, user } = await openConnect();
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    expect(await within(dialog).findByRole("heading", { name: "How should Cursor connect?" })).toBeInTheDocument();
  });

  it("goes back to the agents for Another agent, which has one way only", async () => {
    const { dialog, user } = await openConnect();
    await toDetails(dialog, user, en["connect.other"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    expect(await within(dialog).findByRole("heading", { name: en["connect.step.agent"] })).toBeInTheDocument();
  });
});

describe("R-3.6.78: a copy the webview refuses", () => {
  /** Opens Copy setup for Cursor and clicks the first copy button. */
  async function copyOnce(prepare: () => void) {
    const { dialog, user } = await openConnect();
    await toDetails(dialog, user, "Cursor", en["connect.how.copy"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.copy"] });
    prepare();
    await user.click(present(within(dialog).getAllByRole("button", { name: en["connect.copy"] })[0]));
    return dialog;
  }

  it("says so when the clipboard refuses, and leaves the text to select", async () => {
    const dialog = await copyOnce(() => {
      vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
    });
    expect(await within(dialog).findByText(en["connect.copyFailed"])).toBeInTheDocument();
    expect(within(dialog).queryByText(en["connect.copied"])).toBeNull();
    expect(within(dialog).getByText(/--as agent:cursor$/)).toBeInTheDocument();
  });

  it("says so when there is no clipboard at all", async () => {
    const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    try {
      const dialog = await copyOnce(() => {
        Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true });
      });
      expect(await within(dialog).findByText(en["connect.copyFailed"])).toBeInTheDocument();
    } finally {
      if (original !== undefined) Object.defineProperty(navigator, "clipboard", original);
    }
  });
});

describe("R-3.6.78: Copy setup", () => {
  it("shows the server line and the setup block, each copyable, then the check", async () => {
    const { dialog, user, agents } = await openConnect();
    await toDetails(dialog, user, "Cursor", en["connect.how.copy"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.copy"] });
    const line = "/home/me/.local/share/allmend/bin/allmend mcp --vault /home/me/Personal --as agent:cursor";
    expect(within(dialog).getByText(line)).toBeInTheDocument();
    const copies = within(dialog).getAllByRole("button", { name: en["connect.copy"] });
    expect(copies).toHaveLength(2);
    await user.click(present(copies[0]));
    expect(await navigator.clipboard.readText()).toBe(line);
    expect(await within(dialog).findByText(en["connect.copied"])).toBeInTheDocument();
    await user.click(present(copies[1]));
    expect(await navigator.clipboard.readText()).toContain('"allmend-personal"');
    await user.click(within(dialog).getByRole("button", { name: en["connect.checkConnection"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
    expect(callsOf(agents, "connect")).toEqual([]);
  });

  it("Another agent: Copy setup only, its name typed by the user, waited for as agent:<name>", async () => {
    const { dialog, user, agents } = await openConnect();
    await toDetails(dialog, user, en["connect.other"]);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    expect(name).toHaveValue("");
    await user.type(name, "helper");
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.copy"] });
    expect(callsOf(agents, "plan")).toEqual([PLAN_REQUEST("other", "helper")]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.checkConnection"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for agent:helper…" });
  });
});

describe("R-3.6.124: Connect records the agent in the vault's list", () => {
  /** Another agent named "helper", to its Copy setup step. */
  const toHelperCopy = async (dialog: HTMLElement, user: Awaited<ReturnType<typeof openConnect>>["user"]) => {
    await toDetails(dialog, user, en["connect.other"]);
    await user.type(within(dialog).getByRole("textbox", { name: en["connect.name"] }), "helper");
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.copy"] });
  };
  const say = (key: keyof typeof en, values: Record<string, string>) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);

  it("says what the name becomes, then records the agent with the row's product name once it is connected", async () => {
    const { dialog, user, core } = await openConnect();
    await toDetails(dialog, user, "Claude Code", en["connect.how.connect"]);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    const hint = say("connect.name.hint", { handle: "@agent:claude" });
    expect(name).toHaveAccessibleDescription(hint);
    await user.clear(name);
    await user.type(name, "claude-laptop");
    expect(name).toHaveAccessibleDescription(say("connect.name.hint", { handle: "@agent:claude-laptop" }));
    expect(core.registered).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(core.registered).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Claude Code…" });
    await waitFor(() => {
      expect(core.registered).toEqual([{ vault: VAULT.id, name: "claude-laptop", label: "Claude Code" }]);
    });
    // The agent is in the people list at once, with its product name.
    expect((await core.people({ kind: "vault", vault: VAULT.id })).map((p) => [p.handle, p.name])).toContainEqual(["agent:claude-laptop", "Claude Code"]);
  });

  it("says when the vault knows the agent already: its tasks and history carry over", async () => {
    const { dialog, user } = await openConnect({
      prepare: (core) => {
        core.data.agents = [agentOf("Claude", { configured: true })];
      },
    });
    await toDetails(dialog, user, "Claude Code", en["connect.how.connect"]);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    await waitFor(() => {
      expect(name).toHaveAccessibleDescription(en["connect.name.known"]);
    });
  });

  it("records it as soon as Copy setup is shown, Another agent without a label", async () => {
    const { dialog, user, core } = await openConnect();
    await toHelperCopy(dialog, user);
    await waitFor(() => {
      expect(core.registered).toEqual([{ vault: VAULT.id, name: "helper", label: undefined }]);
    });
  });

  it("says a failed write in the dialog and keeps the connection", async () => {
    const { dialog, user, core, agents } = await openConnect();
    core.failNext("registerAgent", new CoreError("io"));
    await connectCursor(dialog, user);
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["connect.registerFailed"]);
    expect(callsOf(agents, "connect")).toHaveLength(1);
    expect(callsOf(agents, "disconnect")).toEqual([]);
  });

  it("records it as soon as the sandbox setup is shown, with the row's product name", async () => {
    const { dialog, user, core } = await openConnect();
    await toDetails(dialog, user, "Claude Code", en["connect.how.sandbox"]);
    expect(core.registered).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.sandbox"] });
    await waitFor(() => {
      expect(core.registered).toEqual([{ vault: VAULT.id, name: "claude", label: "Claude Code" }]);
    });
  });

  it("never says the agent is connected when the write fails as a setup is shown", async () => {
    const { dialog, user, core } = await openConnect();
    core.failNext("registerAgent", new CoreError("io"));
    await toHelperCopy(dialog, user);
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(en["connect.registerFailedSetup"]);
    expect(alert).not.toHaveTextContent(en["connect.registerFailed"]);
  });

  it("clears the failure once a later write succeeds", async () => {
    const { dialog, user, core } = await openConnect();
    core.failNext("registerAgent", new CoreError("io"));
    await toHelperCopy(dialog, user);
    await within(dialog).findByRole("alert");
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    await user.clear(name);
    await user.type(name, "helper-2");
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.copy"] });
    await waitFor(() => {
      expect(core.registered).toContainEqual({ vault: VAULT.id, name: "helper-2", label: undefined });
    });
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });
});

describe("R-3.6.79: the live check", () => {
  /** Opens the dialog with the clock faked, and goes to the live check for Cursor's Copy setup. */
  async function check(): Promise<{ dialog: HTMLElement; agents: FakeAgents }> {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { dialog, user, agents } = await openConnect();
    await toDetails(dialog, user, "Cursor", en["connect.how.copy"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.next"] }));
    await user.click(await within(dialog).findByRole("button", { name: en["connect.checkConnection"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
    return { dialog, agents };
  }

  const advance = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

  it("turns to Connected once presence is newer than the check's start, polled every second", async () => {
    const { dialog, agents } = await check();
    const key = `${VAULT.id} cursor`;
    // Seen before the check started: not this connection.
    agents.seen.set(key, new Date(Date.now() - 60_000).toISOString());
    await advance(POLL_MS);
    expect(within(dialog).getByRole("heading", { name: "Waiting for Cursor…" })).toBeInTheDocument();
    const polled = callsOf(agents, "presence").length;
    expect(polled).toBeGreaterThan(0);
    expect(callsOf(agents, "presence")[0]).toEqual({ vault: VAULT.id, agent: "cursor" });
    agents.seen.set(key, new Date(Date.now() + 10).toISOString());
    await advance(POLL_MS);
    expect(await within(dialog).findByRole("heading", { name: en["connect.check.connected"] })).toBeInTheDocument();
    expect(dialog).toHaveTextContent("Cursor reached the vault as agent:cursor.");
    // Polling stops once connected.
    const after = callsOf(agents, "presence").length;
    await advance(POLL_MS * 3);
    expect(callsOf(agents, "presence")).toHaveLength(after);
  });

  it("adds the row's hint after two minutes, and keeps waiting", async () => {
    const { dialog, agents } = await check();
    await advance(HINT_AFTER_MS - POLL_MS);
    expect(within(dialog).queryByText(/Nothing yet/)).toBeNull();
    await advance(POLL_MS);
    expect(await within(dialog).findByText("Nothing yet? Quit Cursor and open it again: it reads its setup when it starts.")).toBeInTheDocument();
    const polled = callsOf(agents, "presence").length;
    await advance(POLL_MS * 2);
    expect(callsOf(agents, "presence").length).toBeGreaterThan(polled);
    expect(within(dialog).getByRole("heading", { name: "Waiting for Cursor…" })).toBeInTheDocument();
  });
});

const SERVER = "https://sync.example.com";

/** A desktop signed in to SERVER, and a core whose vault syncs with it. */
function syncing(accounts = createFakeAccounts()) {
  const platform = createFakePlatform("desktop");
  accounts.accountsData = [signedIn(SERVER)];
  platform.accounts = accounts;
  return {
    accounts,
    platform,
    prepare: (core: FakeCore) => {
      core.data.sync = { state: "synced", server: SERVER };
    },
  };
}

describe("R-3.4.36, R-3.6.78: the agent's own sign-in in Connect (§3.17, §Q22 (b))", () => {
  const own = (agent: string) => `Give agent:${agent} its own sign-in on ${SERVER}`;

  it("is offered only for a vault on a server, and asks the shell for the token before the setup", async () => {
    const { accounts, platform, prepare } = syncing();
    const { dialog, user, agents } = await openConnect({ platform, prepare });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    const box = await within(dialog).findByRole("checkbox", { name: own("cursor") });
    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription(en["connect.ownToken.hint"]);
    await user.click(box);
    await user.click(within(dialog).getByRole("radio", { name: en["agents.access.read"] }));
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(accountCalls(accounts, "issueAgentToken")).toEqual([{ vault: VAULT.id, agent: "cursor", readOnly: true }]);
    expect(callsOf(agents, "plan")).toEqual([PLAN_REQUEST("cursor", "cursor", true)]);
  });

  it("is not offered for a vault on this device only", async () => {
    const accounts = createFakeAccounts();
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    const { dialog, user } = await openConnect({ platform });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    expect(within(dialog).queryByRole("checkbox")).toBeNull();
  });

  it("can't be chosen for a name a token can't have, and says why", async () => {
    const { platform, prepare } = syncing();
    const { dialog, user } = await openConnect({ platform, prepare });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    await user.clear(name);
    await user.type(name, "x".repeat(65));
    const box = within(dialog).getByRole("checkbox", { name: own("x".repeat(65)) });
    expect(box).toBeDisabled();
    expect(box).toHaveAccessibleDescription(en["connect.ownToken.badName"]);
  });

  it("stays on the step when the server refuses, a taken name worded as such", async () => {
    const { accounts, platform, prepare } = syncing();
    accounts.failNext("issueAgentToken", new AccountsFailure("refused", "taken", { serverCode: "token_name_taken" }));
    const { dialog, user, agents } = await openConnect({ platform, prepare });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.click(await within(dialog).findByRole("checkbox", { name: own("cursor") }));
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["connect.ownToken.nameTaken"].replace("{agent}", "agent:cursor"));
    expect(within(dialog).getByRole("heading", { name: en["connect.step.details"] })).toBeInTheDocument();
    expect(callsOf(agents, "plan")).toEqual([]);
  });

  it("trims the name as the setup does: a stray space still offers the option, for the trimmed name", async () => {
    const { accounts, platform, prepare } = syncing();
    const { dialog, user } = await openConnect({ platform, prepare });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    await user.type(name, " ");
    const box = await within(dialog).findByRole("checkbox", { name: own("cursor") });
    expect(box).toBeEnabled();
    expect(box).toHaveAccessibleDescription(en["connect.ownToken.hint"]);
    await user.click(box);
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    expect(accountCalls(accounts, "issueAgentToken")).toEqual([{ vault: VAULT.id, agent: "cursor", readOnly: false }]);
  });

  // R-3.4.36, R-3.6.78 (assumed 2026-12-23, not confirmed): what the sync uses matches what the
  // dialog last showed.
  /** Ticks the own sign-in for Cursor and reviews the change, which issues the token. */
  async function ownAndReview(dialog: HTMLElement, user: User) {
    await user.click(await within(dialog).findByRole("checkbox", { name: own("cursor") }));
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
  }

  /** Cursor's Connect with its own sign-in, reviewed (which issues the token), then Back. */
  async function reviewThenBack(dialog: HTMLElement, user: User) {
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await ownAndReview(dialog, user);
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
  }

  /** Connect opened on a syncing vault where Cursor has a token kept from before the dialog, as `had` says. */
  async function withKept(had: Partial<AgentTokenView>) {
    const { accounts, platform, prepare } = syncing();
    accounts.issueServer = SERVER;
    accounts.agentTokensData.set(SERVER, [agentToken("cursor", { keptHere: true, ...had })]);
    const { dialog, user } = await openConnect({ platform, prepare });
    return { accounts, dialog, user };
  }

  /** Cursor's own sign-in reviewed over a token kept from before (`had`), then Cancel: issued once, nothing forgotten. */
  async function cancelledOverKept(had: Partial<AgentTokenView>) {
    const { accounts, dialog, user } = await withKept(had);
    await reviewThenCancel(dialog, user);
    expect(accountCalls(accounts, "issueAgentToken")).toEqual([{ vault: VAULT.id, agent: "cursor", readOnly: false }]);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([]);
    return accounts;
  }

  /** Cancel on the review: the dialog closes. */
  async function cancelAndClose(dialog: HTMLElement, user: User) {
    await user.click(within(dialog).getByRole("button", { name: en["connect.cancel"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
  }

  /** The details submitted again, reviewed, then Cancel: the dialog closes. */
  async function reviewAgainThenCancel(dialog: HTMLElement, user: User) {
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    await cancelAndClose(dialog, user);
  }

  /** Cursor's Connect with its own sign-in, reviewed, then Cancel: the dialog closes. */
  async function reviewThenCancel(dialog: HTMLElement, user: User) {
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await ownAndReview(dialog, user);
    await cancelAndClose(dialog, user);
  }

  it("forgets the token it issued when the option is unticked and the details submitted again", async () => {
    const { accounts, platform, prepare } = syncing();
    const { dialog, user } = await openConnect({ platform, prepare });
    await reviewThenBack(dialog, user);
    // Unticked this time: the review goes on without the token.
    await ownAndReview(dialog, user);
    expect(accountCalls(accounts, "issueAgentToken")).toHaveLength(1);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([{ server: SERVER, agent: "cursor" }]);
  });

  it("forgets the token it issued when closed before connecting, and keeps it once connected", async () => {
    const { accounts, platform, prepare } = syncing();
    const { dialog, user } = await openConnect({ platform, prepare });
    await reviewThenCancel(dialog, user);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([{ server: SERVER, agent: "cursor" }]);

    // Connected: the token is the connection's, and closing keeps it.
    await user.click(screen.getByRole("button", { name: en["agents.connect"] }));
    const again = await screen.findByRole("dialog", { name: en["connect.title"] });
    await within(again).findByRole("heading", { name: en["connect.step.agent"] });
    await toDetails(again, user, "Cursor", en["connect.how.connect"]);
    await user.click(await within(again).findByRole("checkbox", { name: own("cursor") }));
    await connectReviewed(again, user);
    await within(again).findByRole("heading", { name: "Waiting for Cursor…" });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(accountCalls(accounts, "issueAgentToken")).toHaveLength(2);
    expect(accountCalls(accounts, "forgetAgentToken")).toHaveLength(1);
  });

  it("never forgets a token the agent had before the dialog", async () => {
    const { accounts, platform, prepare } = syncing();
    accounts.agentTokensData.set(SERVER, [agentToken("cursor", { keptHere: true })]);
    const { dialog, user } = await openConnect({ platform, prepare });
    await reviewThenCancel(dialog, user);
    expect(accountCalls(accounts, "issueAgentToken")).toHaveLength(1);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([]);
  });

  // Regression (review of task app-sync/17, 2026-12-23): a kept token of another role, or one the
  // server refused, is issued anew with a new id; the dialog took that for a token of its own and
  // Cancel forgot it, leaving the agent with no sign-in of its own (R-3.6.78).
  it("never forgets a token the agent had before the dialog that was reissued (refused)", async () => {
    const accounts = await cancelledOverKept({ refused: true });
    // A refused token that was renewed keeps the renewal: it restores access granted earlier.
    expect(accountCalls(accounts, "restoreAgentToken")).toEqual([]);
    expect(accounts.agentTokensData.get(SERVER)?.map((t) => t.id)).toEqual(["tok-cursor+"]);
  });

  // R-3.6.78 (assumed 2026-12-23, not confirmed; review question app-ui-tasks#1): Cancel never
  // leaves the agent with more access than it had. A read-only token the dialog reissued able to
  // edit is given back read-only, with its vaults, never forgotten. (Earlier this test expected the
  // editor token to stay; the assumption replaced that expectation.)
  it("never forgets a token the agent had before the dialog that was reissued (read-only), and gives its access back", async () => {
    const accounts = await cancelledOverKept({ role: "viewer" });
    expect(accountCalls(accounts, "restoreAgentToken")).toEqual([{ server: SERVER, agent: "cursor", role: "viewer", vaultIds: ["v1"] }]);
    expect(accounts.agentTokensData.get(SERVER)?.map((t) => [t.id, t.role])).toEqual([["tok-cursor+-", "viewer"]]);
  });

  it("gives a replaced token's access back when the option is unticked, and not again on Cancel", async () => {
    const { accounts, dialog, user } = await withKept({ role: "viewer" });
    await reviewThenBack(dialog, user);
    // Unticked this time: the review goes on, and the agent has its read-only token back.
    await ownAndReview(dialog, user);
    expect(accountCalls(accounts, "restoreAgentToken")).toEqual([{ server: SERVER, agent: "cursor", role: "viewer", vaultIds: ["v1"] }]);
    await cancelAndClose(dialog, user);
    expect(accountCalls(accounts, "restoreAgentToken")).toHaveLength(1);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([]);
  });

  // Regression (review delta, 2026-12-23; R-3.6.78, assumed 2026-12-23, not confirmed): Cancel
  // threw away a failure to give the agent its earlier access back, and closed, leaving it able
  // to edit unknown to the user.
  it("shows a failure to give a replaced token's access back on Cancel, and closes on a second Cancel", async () => {
    const { accounts, dialog, user } = await withKept({ role: "viewer" });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await ownAndReview(dialog, user);
    await cancelFailingRestore(accounts, dialog, user);
    await cancelAndClose(dialog, user);
    expect(accountCalls(accounts, "restoreAgentToken")).toHaveLength(1);
  });

  /**
   * Cancel while the server can't do `failing` (give the replaced token's access back, or forget
   * the token issued here): the dialog stays open and says the agent keeps it.
   */
  async function cancelFailing(accounts: ReturnType<typeof syncing>["accounts"], dialog: HTMLElement, user: User, failing: "restoreAgentToken" | "forgetAgentToken") {
    accounts.failNext(failing, new AccountsFailure("unavailable", "down"));
    await user.click(within(dialog).getByRole("button", { name: en["connect.cancel"] }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      en["connect.ownToken.restoreFailed"].replace("{agent}", "agent:cursor").replace("{server}", SERVER),
    );
    expect(screen.getByRole("dialog")).toBe(dialog);
    expect(accountCalls(accounts, failing)).toHaveLength(1);
  }

  /** {@link cancelFailing} for the give-back of a replaced token's access. */
  const cancelFailingRestore = (accounts: ReturnType<typeof syncing>["accounts"], dialog: HTMLElement, user: User) => cancelFailing(accounts, dialog, user, "restoreAgentToken");

  // Regression (review of the Cancel failure path, 2026-12-23; R-3.6.78, assumed 2026-12-23, not
  // confirmed): the failure stayed noted for the rest of the dialog's life, so after the details
  // were submitted again a later Cancel closed without giving the access back.
  it("tries again to give a replaced token's access back on a Cancel after the details were submitted again", async () => {
    const { accounts, dialog, user } = await withKept({ role: "viewer" });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await ownAndReview(dialog, user);
    await cancelFailingRestore(accounts, dialog, user);
    // The option is still ticked: submitting the details again takes up the token work.
    await reviewAgainThenCancel(dialog, user);
    expect(accountCalls(accounts, "restoreAgentToken")).toEqual([
      { server: SERVER, agent: "cursor", role: "viewer", vaultIds: ["v1"] },
      { server: SERVER, agent: "cursor", role: "viewer", vaultIds: ["v1"] },
    ]);
  });

  // Regression (review delta1#1, 2026-12-23; R-3.6.78, assumed 2026-12-23, not confirmed): picking
  // another agent changed the name but kept the failure noted, so the next Cancel closed without
  // trying again to give the access back.
  it("tries again to give a replaced token's access back on a Cancel after another agent was picked", async () => {
    const { accounts, dialog, user } = await withKept({ role: "viewer" });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await ownAndReview(dialog, user);
    await cancelFailingRestore(accounts, dialog, user);
    // Back from the details to the ways, and from there to the agents.
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    await within(dialog).findByRole("heading", { name: /^How should/ });
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.agent"] });
    await toDetails(dialog, user, "Claude Code", en["connect.how.copy"]);
    await cancelAndClose(dialog, user);
    expect(accountCalls(accounts, "restoreAgentToken")).toHaveLength(2);
  });

  // R-3.6.78 (assumed 2026-12-23, not confirmed): after a failed give-back, changing the access,
  // the name or the option makes the next Cancel try again (review of the Cancel failure path:
  // each of these clears the noted failure, and none was pinned).
  for (const [what, change] of [
    ["the access", async (dialog: HTMLElement, user: User) => {
      await user.click(within(dialog).getByRole("radio", { name: en["agents.access.read"] }));
    }],
    ["the name", async (dialog: HTMLElement, user: User) => {
      const field = within(dialog).getByRole("textbox", { name: en["connect.name"] });
      await user.type(field, "x");
      await user.type(field, "{Backspace}");
    }],
    ["the option", async (dialog: HTMLElement, user: User) => {
      const option = within(dialog).getByRole("checkbox", { name: own("cursor") });
      await user.click(option);
      await user.click(option);
    }],
  ] as const) {
    it(`tries again to give a replaced token's access back on a Cancel after ${what} changed`, async () => {
      const { accounts, dialog, user } = await withKept({ role: "viewer" });
      await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
      await ownAndReview(dialog, user);
      await cancelFailingRestore(accounts, dialog, user);
      await change(dialog, user);
      await cancelAndClose(dialog, user);
      expect(accountCalls(accounts, "restoreAgentToken")).toHaveLength(2);
    });
  }

  // R-3.6.78 (assumed 2026-12-23, not confirmed): a token the dialog issued that Cancel cannot
  // forget is said so, naming the agent and the server; the next Cancel closes and leaves it.
  it("shows a failure to forget the token it issued on Cancel, and closes on a second Cancel", async () => {
    const { accounts, platform, prepare } = syncing();
    const { dialog, user } = await openConnect({ platform, prepare });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await ownAndReview(dialog, user);
    await cancelFailing(accounts, dialog, user, "forgetAgentToken");
    await cancelAndClose(dialog, user);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([{ server: SERVER, agent: "cursor" }]);
  });

  it("keeps a token it issued over one the agent had once connected, with the access chosen", async () => {
    const { accounts, dialog, user } = await withKept({ role: "viewer" });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.click(await within(dialog).findByRole("checkbox", { name: own("cursor") }));
    await connectReviewed(dialog, user);
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(accountCalls(accounts, "restoreAgentToken")).toEqual([]);
    expect(accounts.agentTokensData.get(SERVER)?.map((t) => t.role)).toEqual(["editor"]);
  });

  // Regression (review app-ui-tasks#2, 2026-12-23): a listing that failed counted as "no token
  // before", so Cancel forgot the token the agent had before the dialog.
  it("never forgets a token when the server's list could not be read before issuing it", async () => {
    const { accounts, platform, prepare } = syncing();
    accounts.agentTokensData.set(SERVER, [agentToken("cursor", { keptHere: true })]);
    const { dialog, user } = await openConnect({ platform, prepare });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    // The listing the option asks for just before issuing fails; the issue itself goes through.
    accounts.failNext("agentTokens", new AccountsFailure("unavailable", "down"));
    await ownAndReview(dialog, user);
    await cancelAndClose(dialog, user);
    expect(accountCalls(accounts, "agentTokens").length).toBeGreaterThan(0);
    expect(accountCalls(accounts, "issueAgentToken")).toHaveLength(1);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([]);
  });

  // Regression (review delta1#2, 2026-12-23; R-3.6.78, assumed 2026-12-23, not confirmed): when
  // the list could not be read at all, a read-only token was revoked and an editor one issued
  // over it, and Cancel left the agent able to edit.
  it("issues nothing over a token it could not see when the server's list cannot be read", async () => {
    const { accounts, dialog, user } = await withKept({ role: "viewer" });
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    const down = vi.spyOn(accounts, "agentTokens").mockRejectedValue(new AccountsFailure("unavailable", "down"));
    await user.click(await within(dialog).findByRole("checkbox", { name: own("cursor") }));
    await user.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await waitFor(() => {
      expect(down).toHaveBeenCalledTimes(2);
    });
    expect(within(dialog).queryByRole("heading", { name: en["connect.step.review"] })).toBeNull();
    expect(accountCalls(accounts, "issueAgentToken")).toEqual([]);
    down.mockRestore();
    await user.click(within(dialog).getByRole("button", { name: en["connect.cancel"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(accounts.agentTokensData.get(SERVER)?.map((t) => [t.id, t.role])).toEqual([["tok-cursor", "viewer"]]);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([]);
  });

  it("never forgets a token the agent had before the dialog, after a rename to that agent", async () => {
    const { accounts, platform, prepare } = syncing();
    accounts.agentTokensData.set(SERVER, [agentToken("claude", { keptHere: true })]);
    const { dialog, user } = await openConnect({ platform, prepare });
    await reviewThenBack(dialog, user);
    const name = within(dialog).getByRole("textbox", { name: en["connect.name"] });
    await user.clear(name);
    await user.type(name, "claude");
    expect(within(dialog).getByRole("checkbox", { name: own("claude") })).toBeChecked();
    await reviewAgainThenCancel(dialog, user);
    expect(accountCalls(accounts, "issueAgentToken")).toHaveLength(2);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([{ server: SERVER, agent: "cursor" }]);
  });
});

describe("R-3.6.78: connect by URL, for an agent in the cloud (docs/proposals/app-sync.md §3.13a)", () => {
  /** Opens Connect on a vault that syncs and picks the agent in the cloud. */
  async function toCloud(accounts = createFakeAccounts()) {
    const { platform, prepare } = syncing(accounts);
    const opened = await openConnect({ platform, prepare });
    await opened.user.click(await within(opened.dialog).findByRole("button", { name: new RegExp(`^${en["connect.cloud"]}`) }));
    await within(opened.dialog).findByRole("heading", { name: en["connect.step.cloud"] });
    return opened;
  }

  it("is offered last, for a vault that syncs, and gives the server's /mcp address to copy", async () => {
    const { dialog, user, agents, core } = await toCloud();
    expect(within(dialog).getByRole("heading", { name: en["connect.step.cloud"] })).toHaveFocus();
    const address = within(dialog).getByText(`${SERVER}/mcp`);
    expect(address).toHaveAccessibleName(en["connect.cloud.address"].replace("{server}", SERVER));
    // How it signs in, under its own name, and that the provider must reach the address.
    expect(dialog).toHaveTextContent(en["connect.cloud.intro"]);
    expect(dialog).toHaveTextContent(en["connect.cloud.signIn"]);
    expect(dialog).toHaveTextContent(en["connect.cloud.reach"]);
    await user.click(within(dialog).getByRole("button", { name: en["connect.copy"] }));
    expect(await navigator.clipboard.readText()).toBe(`${SERVER}/mcp`);
    // Nothing is planned, issued or recorded here: the server's sign-in page issues its token.
    await user.click(within(dialog).getByRole("button", { name: en["connect.done"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(callsOf(agents, "plan")).toEqual([]);
    expect(core.registered).toEqual([]);
  });

  it("lists the choice after Another agent, and Back returns to the agents", async () => {
    const { dialog, user } = await toCloud();
    await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    const list = await within(dialog).findByRole("list", { name: en["connect.step.agent"] });
    const names = within(list).getAllByRole("button").map((b) => b.textContent);
    expect(names.at(-2)).toMatch(new RegExp(`^${en["connect.other"]}`));
    expect(names.at(-1)).toBe(`${en["connect.cloud"]} ${en["connect.cloud.detail"]}`);
  });

  it("gives the server's public URL where the server names one (R-3.8.20, R-3.11.5)", async () => {
    const accounts = createFakeAccounts();
    accounts.info = (server) =>
      Promise.resolve({ name: "Home", url: server === SERVER ? "https://allmend.example.org/" : server, signup: "invite", signIn: ["password"], vaultsPerAccount: null, membersPerVault: null, storagePerAccount: null, fileBytes: 1 });
    const { dialog } = await toCloud(accounts);
    expect(await within(dialog).findByText("https://allmend.example.org/mcp")).toBeInTheDocument();
    expect(within(dialog).queryByText(`${SERVER}/mcp`)).toBeNull();
  });

  it("keeps the address it syncs with when the server can't say its public URL", async () => {
    const accounts = createFakeAccounts();
    accounts.info = () => Promise.reject(new AccountsFailure("unavailable", "offline"));
    const { dialog } = await toCloud(accounts);
    expect(within(dialog).getByText(`${SERVER}/mcp`)).toBeInTheDocument();
  });

  /** A fake whose cloud agent tokens are made as the shell makes them: never kept here. */
  function withCloudTokens(failure?: AccountsFailure) {
    const accounts = createFakeAccounts();
    const issue = vi.fn((vault: string, agent: string, readOnly: boolean) =>
      failure === undefined
        ? Promise.resolve({ token: agentToken(agent, { role: readOnly ? "viewer" : "editor", vaultIds: [vault] }), secret: `vlt_agt_secret_${agent}` })
        : Promise.reject(failure),
    );
    accounts.issueCloudAgentToken = issue;
    return { accounts, issue };
  }
  const tokenForm = (dialog: HTMLElement) => within(dialog).getByRole("form", { name: en["connect.cloud.token"] });

  it("issues a token for the vault, name and access chosen, and shows its secret once beside the address (product owner 2026-12-25)", async () => {
    const { accounts, issue } = withCloudTokens();
    const { dialog, user } = await toCloud(accounts);
    const form = tokenForm(dialog);
    expect(form).toHaveTextContent(en["connect.cloud.token.intro"]);
    expect(form).toHaveTextContent(en["agents.vault"].replace("{vault}", VAULT.name));
    const create = within(form).getByRole("button", { name: en["connect.cloud.token.create"] });
    // No name yet: nothing to create.
    expect(create).toBeDisabled();
    await user.type(within(form).getByRole("textbox", { name: en["connect.name"] }), "  chatgpt ");
    await user.click(within(form).getByRole("radio", { name: en["agents.access.read"] }));
    await user.click(create);
    const label = en["connect.cloud.token.secret"].replace("{agent}", "agent:chatgpt").replace("{server}", SERVER);
    const secret = await within(dialog).findByText("vlt_agt_secret_chatgpt");
    expect(secret).toHaveAccessibleName(label);
    // The trimmed name, the vault open here, and viewer for "Can only read".
    expect(issue).toHaveBeenCalledExactlyOnceWith(VAULT.id, "chatgpt", true);
    expect(dialog).toHaveTextContent(en["connect.cloud.token.once"]);
    // Beside the address: the server's address, then its token.
    expect(within(dialog).getAllByRole("button", { name: en["connect.copy"] })).toHaveLength(2);
    const block = secret.closest<HTMLElement>(".connect__block");
    expect(block?.previousElementSibling).toHaveTextContent(`${SERVER}/mcp`);
    await user.click(within(block ?? dialog).getByRole("button", { name: en["connect.copy"] }));
    expect(await navigator.clipboard.readText()).toBe("vlt_agt_secret_chatgpt");
    // Done closes and revokes nothing: the token is listed and revoked under Server tokens (A163).
    await user.click(within(dialog).getByRole("button", { name: en["connect.done"] }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(accountCalls(accounts, "revokeAgentToken")).toEqual([]);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([]);
  });

  const WORK: VaultSummary = { ...VAULT, id: "v-work" as VaultId, name: "Work", location: { kind: "folder", path: "/home/me/Work" } };
  const WORK_SERVER = "https://work.example";
  /** Connect with Personal and Work open, Personal syncing as `personal` says and Work with its own server. */
  async function withWork(personal: "synced" | "local") {
    const { accounts, issue } = withCloudTokens();
    const { platform } = syncing(accounts);
    const opened = await openConnect({
      platform,
      vaults: [VAULT, WORK],
      prepare: (core) => {
        core.data.sync = {
          state: "synced",
          server: WORK_SERVER,
          vaults: [personal === "synced" ? { vault: VAULT.id, state: "synced", server: SERVER } : { vault: VAULT.id, state: "local" }, { vault: WORK.id, state: "synced", server: WORK_SERVER }],
        };
      },
    });
    return { ...opened, issue };
  }
  /** Names the token `chatgpt`, creates it, and answers the secret's field. */
  async function createChatgpt(dialog: HTMLElement, user: User) {
    const form = tokenForm(dialog);
    await user.type(within(form).getByRole("textbox", { name: en["connect.name"] }), "chatgpt");
    await user.click(within(form).getByRole("button", { name: en["connect.cloud.token.create"] }));
    return within(dialog).findByText("vlt_agt_secret_chatgpt");
  }
  const secretLabel = (server: string) => en["connect.cloud.token.secret"].replace("{agent}", "agent:chatgpt").replace("{server}", server);

  it("starts on the vault chosen in the dialog when several sync, and issues the token for the one picked (R-3.6.78)", async () => {
    const { dialog, user, issue } = await withWork("synced");
    // The vault chosen in the details, then back to the agents and on to the cloud.
    await toDetails(dialog, user, "Cursor", en["connect.how.connect"]);
    await user.selectOptions(within(dialog).getByRole("combobox", { name: en["connect.vault"] }), "Work");
    while (within(dialog).queryByRole("heading", { name: en["connect.step.agent"] }) === null) {
      await user.click(within(dialog).getByRole("button", { name: en["connect.back"] }));
    }
    await user.click(choose(dialog, en["connect.cloud"]));
    await within(dialog).findByRole("heading", { name: en["connect.step.cloud"] });
    const select = within(tokenForm(dialog)).getByRole("combobox", { name: en["connect.vault"] });
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([VAULT.name, "Work"]);
    expect(select).toHaveValue(WORK.id);
    // Both servers' addresses, each its own.
    expect(within(dialog).getByText(`${SERVER}/mcp`)).toBeInTheDocument();
    expect(within(dialog).getByText(`${WORK_SERVER}/mcp`)).toBeInTheDocument();
    await user.selectOptions(select, VAULT.name);
    expect(select).toHaveValue(VAULT.id);
    const secret = await createChatgpt(dialog, user);
    expect(issue).toHaveBeenCalledExactlyOnceWith(VAULT.id, "chatgpt", false);
    expect(secret).toHaveAccessibleName(secretLabel(SERVER));
    expect(secret.closest<HTMLElement>(".connect__block")?.previousElementSibling).toHaveTextContent(`${SERVER}/mcp`);
  });

  it("issues the token for the vault that syncs when the open one doesn't", async () => {
    const { dialog, user, issue } = await withWork("local");
    await user.click(choose(dialog, en["connect.cloud"]));
    const form = await within(dialog).findByRole("form", { name: en["connect.cloud.token"] });
    expect(within(form).queryByRole("combobox")).toBeNull();
    expect(form).toHaveTextContent(en["agents.vault"].replace("{vault}", "Work"));
    const secret = await createChatgpt(dialog, user);
    expect(issue).toHaveBeenCalledExactlyOnceWith(WORK.id, "chatgpt", false);
    expect(secret).toHaveAccessibleName(secretLabel(WORK_SERVER));
  });

  it("keeps Back, Done, Escape and the backdrop from closing while a token is being made, so its one-time secret is never thrown away", async () => {
    const { accounts } = withCloudTokens();
    let settle: (made: { token: AgentTokenView; secret: string }) => void = () => undefined;
    accounts.issueCloudAgentToken = () =>
      new Promise((resolve) => {
        settle = resolve;
      });
    const { dialog, user } = await toCloud(accounts);
    const form = tokenForm(dialog);
    const name = within(form).getByRole("textbox", { name: en["connect.name"] });
    await user.type(name, "chatgpt");
    await user.click(within(form).getByRole("button", { name: en["connect.cloud.token.create"] }));
    const done = within(dialog).getByRole("button", { name: en["connect.done"] });
    const back = within(dialog).getByRole("button", { name: en["connect.back"] });
    expect(done).toBeDisabled();
    expect(back).toBeDisabled();
    // Escape is pressed inside the dialog: the disabled Create button gave focus up.
    await user.click(name);
    await user.keyboard("{Escape}");
    const backdrop = dialog.parentElement;
    expect(backdrop).toHaveClass("dialog-backdrop");
    if (backdrop !== null) fireEvent.mouseDown(backdrop);
    expect(screen.getByRole("dialog")).toBe(dialog);
    act(() => {
      settle({ token: agentToken("chatgpt", { role: "editor", vaultIds: [VAULT.id] }), secret: "vlt_agt_secret_chatgpt" });
    });
    expect(await within(dialog).findByText("vlt_agt_secret_chatgpt")).toBeInTheDocument();
    expect(done).toBeEnabled();
    expect(back).toBeEnabled();
    await user.click(name);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("refuses a name a token cannot have before asking, and says when the account has a token of that name", async () => {
    const { accounts, issue } = withCloudTokens(new AccountsFailure("refused", "taken", { serverCode: "token_name_taken" }));
    const { dialog, user } = await toCloud(accounts);
    const form = tokenForm(dialog);
    const name = within(form).getByRole("textbox", { name: en["connect.name"] });
    await user.type(name, "chat gpt");
    expect(name).toHaveAccessibleDescription(en["connect.ownToken.badName"]);
    expect(within(form).getByRole("button", { name: en["connect.cloud.token.create"] })).toBeDisabled();
    await user.clear(name);
    await user.type(name, "chatgpt");
    await user.click(within(form).getByRole("button", { name: en["connect.cloud.token.create"] }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(en["connect.ownToken.nameTaken"].replace("{agent}", "agent:chatgpt"));
    expect(issue).toHaveBeenCalledExactlyOnceWith(VAULT.id, "chatgpt", false);
    expect(within(dialog).getAllByRole("button", { name: en["connect.copy"] })).toHaveLength(1);
  });

  it("offers no token where the platform cannot issue one", async () => {
    const { dialog } = await toCloud();
    expect(within(dialog).queryByRole("form", { name: en["connect.cloud.token"] })).toBeNull();
  });

  it("is not offered when no open vault syncs", async () => {
    const { dialog } = await openConnect();
    expect(within(dialog).queryByRole("button", { name: new RegExp(`^${en["connect.cloud"]}`) })).toBeNull();
  });
});

describe("mcpAddress", () => {
  it("is the public URL, else the address it syncs with, with one /mcp after it", () => {
    expect(mcpAddress("https://a.example", null)).toBe("https://a.example/mcp");
    expect(mcpAddress("https://a.example", "https://b.example/sync/")).toBe("https://b.example/sync/mcp");
    fc.assert(
      fc.property(fc.webUrl(), fc.option(fc.webUrl(), { nil: null }), fc.nat(3), (server, publicUrl, slashes) => {
        const base = (publicUrl ?? server) + "/".repeat(slashes);
        const address = mcpAddress(publicUrl === null ? base : server, publicUrl === null ? null : base);
        return address.endsWith("/mcp") && !address.endsWith("//mcp") && address.startsWith((publicUrl ?? server).replace(/\/+$/, ""));
      }),
    );
  });
});

describe("tokenNameOk", () => {
  it("accepts exactly the server's token names: 1 to 64 of A-Z a-z 0-9 . - _", () => {
    const allowed = fc.constantFrom(..."abcXYZ019.-_".split(""));
    fc.assert(fc.property(fc.array(allowed, { minLength: 1, maxLength: 64 }), (chars) => tokenNameOk(chars.join(""))));
    fc.assert(fc.property(fc.array(allowed, { minLength: 65, maxLength: 80 }), (chars) => !tokenNameOk(chars.join(""))));
    fc.assert(fc.property(fc.string(), fc.constantFrom(" ", "/", "é", ":", "@"), fc.string(), (a, bad, b) => !tokenNameOk(a + bad + b)));
    expect(tokenNameOk("")).toBe(false);
  });
});
