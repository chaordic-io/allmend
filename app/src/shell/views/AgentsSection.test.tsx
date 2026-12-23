// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.78, R-3.6.81, R-3.6.87: Settings → Agents from the fake connect engine's fixtures
// (app/src/platform/fixtures/agents.json).
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError, toCoreError } from "../../core/errors";
import en from "../../i18n/locales/en-US.json";
import { decodeTerminal } from "../../platform/agents";
import { CHANGE_CHECK_STORAGE_KEY, parseChangeCheck, readChangeCheck } from "../../platform/changeCheck";
import { createDemoCore } from "../../test/demoData";
import { accountCalls, createFakeAccounts, signedIn } from "../../test/fakeAccounts";
import { AGENTS_FIXTURE, callsOf, type FakeAgents } from "../../test/fakeAgents";
import { createFakePlatform, present, renderApp, type FakePlatform } from "../../test/render";

async function openSettings(platform: FakePlatform = createFakePlatform("desktop")) {
  window.location.hash = "#/settings";
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  const section = await screen.findByRole("region", { name: en["agents.title"] });
  return { section, platform, agents: present(platform.agents) };
}

/** A connection's row, by its product name. */
const rowOf = async (section: HTMLElement, target: string) => within(section).findByRole("listitem", { name: new RegExp(`^${target} `) });

/** Forget on Claude Code's row drops its record (c-1) and only it. */
async function forgetsClaudeCode(section: HTMLElement, row: HTMLElement, agents: FakeAgents) {
  await userEvent.click(within(row).getByRole("button", { name: en["agents.forget"] }));
  expect(callsOf(agents, "forget")).toEqual([{ id: "c-1" }]);
  await within(section).findByRole("listitem", { name: /^Cursor / });
  expect(within(section).queryByRole("listitem", { name: /^Claude Code / })).toBeNull();
}

describe("R-3.6.78: the connected agents", () => {
  it("comes right after the vaults and lists each connection with its agent, vault, access, how and last seen", async () => {
    const { section } = await openSettings();
    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(headings.slice(0, 2)).toEqual([en["settings.vaults"], en["agents.title"]]);
    const claude = await rowOf(section, "Claude Code");
    expect(claude).toHaveTextContent("agent:claude");
    expect(claude).toHaveTextContent("Vault: Personal");
    expect(claude).toHaveTextContent(en["agents.access.edit"]);
    expect(claude).toHaveTextContent(en["agents.row.command"]);
    expect(claude).toHaveTextContent(/Last seen .*2026/);
    // A command connection's Undo is its Disconnect (R-3.6.77): no Undo of its own.
    expect(within(claude).queryByRole("button", { name: en["agents.undo"] })).toBeNull();
    const cursor = await rowOf(section, "Cursor");
    expect(cursor).toHaveTextContent("agent:cursor");
    expect(cursor).toHaveTextContent(en["agents.access.read"]);
    expect(cursor).toHaveTextContent("In /home/me/.cursor/mcp.json");
    expect(cursor).toHaveTextContent(en["agents.row.notSeen"]);
    expect(within(cursor).getByRole("button", { name: en["agents.undo"] })).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: en["agents.connect"] })).toBeInTheDocument();
  });

  it("disconnects a connection, which leaves the list", async () => {
    const { section, agents } = await openSettings();
    await userEvent.click(within(await rowOf(section, "Claude Code")).getByRole("button", { name: en["agents.disconnect"] }));
    expect(callsOf(agents, "disconnect")).toEqual([{ id: "c-1" }]);
    await within(section).findByRole("listitem", { name: /^Cursor / });
    expect(within(section).queryByRole("listitem", { name: /^Claude Code / })).toBeNull();
  });

  it("leaves a key changed by hand alone, says so, and offers Forget", async () => {
    const { section, agents } = await openSettings();
    agents.disconnectOutcome = "changed";
    await userEvent.click(within(await rowOf(section, "Claude Code")).getByRole("button", { name: en["agents.disconnect"] }));
    expect(await within(section).findByText(en["agents.disconnect.changed"].replace("{target}", "Claude Code"))).toBeInTheDocument();
    const row = await rowOf(section, "Claude Code");
    expect(await within(row).findByText(en["agents.row.changed"])).toBeInTheDocument();
    expect(within(row).queryByRole("button", { name: en["agents.disconnect"] })).toBeNull();
    await forgetsClaudeCode(section, row, agents);
  });

  it("shows the output of a remove command that failed, keeps the record and offers Forget", async () => {
    const { section, agents } = await openSettings();
    agents.disconnectOutcome = "failed";
    await userEvent.click(within(await rowOf(section, "Claude Code")).getByRole("button", { name: en["agents.disconnect"] }));
    const row = await rowOf(section, "Claude Code");
    const alert = await within(row).findByRole("alert");
    expect(alert).toHaveTextContent("Disconnecting didn’t work: Claude Code’s command failed");
    expect(alert).toHaveTextContent("error: unknown option '--scope'");
    await forgetsClaudeCode(section, row, agents);
  });

  it("shows a connection whose key is gone, with Forget only", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    agents.connectionsData = agents.connectionsData.map((c) => (c.id === "c-1" ? { ...c, state: "gone" } : c));
    const { section } = await openSettings(platform);
    const row = await rowOf(section, "Claude Code");
    expect(row).toHaveTextContent("No longer in Claude Code’s setup");
    expect(within(row).getAllByRole("button").map((b) => b.textContent)).toEqual([en["agents.forget"]]);
  });

  it("undoes a file connection, and says when the file changed since", async () => {
    const { section, agents } = await openSettings();
    agents.undoOutcome = "changed";
    await userEvent.click(within(await rowOf(section, "Cursor")).getByRole("button", { name: en["agents.undo"] }));
    expect(callsOf(agents, "undo")).toEqual([{ id: "c-2" }]);
    expect(await within(section).findByText(en["agents.undo.changed"].replace("{path}", "/home/me/.cursor/mcp.json"))).toBeInTheDocument();
    agents.undoOutcome = "restored";
    await userEvent.click(within(await rowOf(section, "Cursor")).getByRole("button", { name: en["agents.undo"] }));
    await within(section).findByRole("listitem", { name: /^Claude Code / });
    expect(within(section).queryByRole("listitem", { name: /^Cursor / })).toBeNull();
  });

  it("waits for a slow Disconnect: it says so, and its buttons wait too, so a second click sends nothing", async () => {
    const { section, agents } = await openSettings();
    // The fake's Disconnect, answering only once `finish` is called.
    const disconnect = agents.disconnect.bind(agents);
    const calls: string[] = [];
    let finish: () => void = () => undefined;
    agents.disconnect = (id) => {
      calls.push(id);
      return new Promise((resolve, reject) => {
        finish = () => {
          disconnect(id).then(resolve, reject);
        };
      });
    };
    const row = await rowOf(section, "Claude Code");
    const button = within(row).getByRole("button", { name: en["agents.disconnect"] });
    await userEvent.click(button);
    expect(await within(row).findByRole("status")).toHaveTextContent(en["agents.disconnecting"]);
    expect(button).toBeDisabled();
    // Every row waits: the record is one file, changed one action at a time.
    for (const other of within(await rowOf(section, "Cursor")).getAllByRole("button")) expect(other).toBeDisabled();
    await userEvent.click(button);
    expect(calls).toEqual(["c-1"]);
    finish();
    await waitFor(() => {
      expect(within(section).queryByRole("listitem", { name: /^Claude Code / })).toBeNull();
    });
    expect(within(section).queryByRole("alert")).toBeNull();
    for (const other of within(await rowOf(section, "Cursor")).getAllByRole("button")) expect(other).toBeEnabled();
  });

  it("lists a connection of an agent app this build doesn't know, under its id", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    agents.connectionsData = [...agents.connectionsData, { ...present(agents.connectionsData[0]), id: "c-9", target: "vscode", targetName: "vscode" }];
    const { section } = await openSettings(platform);
    expect(await rowOf(section, "vscode")).toHaveTextContent("agent:claude");
    expect(await rowOf(section, "Cursor")).toBeInTheDocument();
  });

  it("says a row this build doesn't have can't be disconnected here, offers only Forget, and Forget drops it", async () => {
    // Review question app-shell#4: the shell lists it as "unknown" and refuses its Disconnect. The
    // wording says to remove it in that app or with a newer version (Q21, decision
    // 2026-12-21-the-owner-answers-the-21-open-review-questions, which replaced the earlier text).
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    agents.connectionsData = [...agents.connectionsData, { ...present(agents.connectionsData[0]), id: "c-9", target: "vscode", targetName: "vscode", state: "unknown", canUndo: false }];
    const { section } = await openSettings(platform);
    const row = await rowOf(section, "vscode");
    expect(row).toHaveTextContent("vscode may still have this connection, and this version of Allmend can’t remove it. Remove it in vscode itself, or with a newer version of Allmend. Forget only takes it off this list; vscode’s setup stays as it is.");
    expect(within(row).getAllByRole("button").map((b) => b.textContent)).toEqual([en["agents.forget"]]);
    await userEvent.click(within(row).getByRole("button", { name: en["agents.forget"] }));
    expect(callsOf(agents, "forget")).toEqual([{ id: "c-9" }]);
    await waitFor(() => {
      expect(within(section).queryByRole("listitem", { name: /^vscode / })).toBeNull();
    });
    expect(callsOf(agents, "disconnect")).toEqual([]);
  });

  it("keeps a connection whose Disconnect the engine refused as a row it doesn't have, says why and offers Forget", async () => {
    // A list read before the record changed: the refusal leaves the record, and the row says why.
    const { section, agents } = await openSettings();
    agents.disconnectOutcome = "unknown";
    await userEvent.click(within(await rowOf(section, "Claude Code")).getByRole("button", { name: en["agents.disconnect"] }));
    const said = en["agents.row.unknown"].replaceAll("{product}", "Allmend").replaceAll("{target}", "Claude Code");
    expect(await within(section).findByText(said)).toBeInTheDocument();
    const row = await rowOf(section, "Claude Code");
    expect(within(row).queryByRole("button", { name: en["agents.disconnect"] })).toBeNull();
    await forgetsClaudeCode(section, row, agents);
  });

  it("says when none is connected", async () => {
    const platform = createFakePlatform("desktop");
    present(platform.agents).connectionsData = [];
    const { section } = await openSettings(platform);
    expect(await within(section).findByText(en["agents.none"])).toBeInTheDocument();
  });

  it("reports an action the engine refused, in words", async () => {
    const { section, agents } = await openSettings();
    agents.disconnect = () => Promise.reject(new CoreError("io", "can't write"));
    await userEvent.click(within(await rowOf(section, "Claude Code")).getByRole("button", { name: en["agents.disconnect"] }));
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.io"]);
  });

  it("names a file made read-only since, for Disconnect and Undo, instead of saying to try again", async () => {
    // Regression: the refusal read "changed somewhere else in the meantime. Try again.", which can never work.
    const { section, agents } = await openSettings();
    const readOnly = () => Promise.reject(toCoreError({ code: "conflict", message: "read-only", refusal: { kind: "readOnly", path: "/nix/store/abc-mcp.json" } }));
    const said = en["error.readOnly"].replace("{path}", "/nix/store/abc-mcp.json");
    agents.disconnect = readOnly;
    await userEvent.click(within(await rowOf(section, "Cursor")).getByRole("button", { name: en["agents.disconnect"] }));
    expect(await within(section).findByRole("alert")).toHaveTextContent(said);
    expect(within(section).getByRole("alert")).not.toHaveTextContent(en["error.conflict"]);
    agents.undo = readOnly;
    await userEvent.click(within(await rowOf(section, "Cursor")).getByRole("button", { name: en["agents.undo"] }));
    expect(await within(section).findByRole("alert")).toHaveTextContent(said);
    expect(await rowOf(section, "Cursor")).toBeInTheDocument();
  });

  it("says once that a damaged list of connections was kept aside (R-3.6.77)", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    const { path, kept } = AGENTS_FIXTURE.recordsMovedAside.movedAside;
    agents.recordsData = { movedAside: { path, kept }, locked: null };
    const { section } = await openSettings(platform);
    const said = en["agents.records.movedAside"].replace("{product}", "Allmend").replace("{path}", path).replace("{kept}", kept);
    expect(await within(section).findByText(said)).toBeInTheDocument();
    // Told once: the shell answers it a single time, and a reload keeps the notice up meanwhile.
    await userEvent.click(within(await rowOf(section, "Claude Code")).getByRole("button", { name: en["agents.disconnect"] }));
    await waitFor(() => {
      expect(callsOf(agents, "records").length).toBeGreaterThan(1);
    });
    expect(within(section).getByText(said)).toBeInTheDocument();
    expect(agents.recordsData.movedAside).toBeNull();
  });

  it("says why connections can't be changed now, and names it when an action is refused (R-3.6.77)", async () => {
    const platform = createFakePlatform("desktop");
    const agents = present(platform.agents);
    const path = AGENTS_FIXTURE.recordsLocked.lockedPath;
    agents.recordsData = { movedAside: null, locked: { path, why: "newerVersion" } };
    const { section } = await openSettings(platform);
    const newer = en["error.connectionsNewer"].replace("{product}", "Allmend").replace("{path}", path);
    expect(await within(section).findByText(newer)).toBeInTheDocument();
    const unreadable = en["error.connectionsUnreadable"].replace("{product}", "Allmend").replace("{path}", path);
    agents.undo = () => Promise.reject(toCoreError({ code: "unavailable", message: "locked", refusal: { kind: "connectionsLocked", path, why: "unreadable" } }));
    await userEvent.click(within(await rowOf(section, "Cursor")).getByRole("button", { name: en["agents.undo"] }));
    expect(await within(section).findByRole("alert")).toHaveTextContent(unreadable);
    expect(within(section).getByRole("alert")).not.toHaveTextContent(en["error.unavailable"]);
  });

  it("reads the records again after a refused action, so the standing notice follows the refusal's reason (R-3.6.77)", async () => {
    // Regression: only a successful action re-read the records, so a refusal of a record locked
    // since the section opened left the notice missing, or saying an older reason.
    const { section, agents } = await openSettings();
    const path = AGENTS_FIXTURE.recordsLocked.lockedPath;
    const state = en["error.connectionsUnreadable"].replace("{product}", "Allmend").replace("{path}", path);
    expect(await rowOf(section, "Cursor")).toBeInTheDocument();
    expect(within(section).queryByText(state)).toBeNull();
    agents.recordsData = { movedAside: null, locked: { path, why: "unreadable" } };
    agents.undo = () => Promise.reject(toCoreError({ code: "unavailable", message: "locked", refusal: { kind: "connectionsLocked", path, why: "unreadable" } }));
    await userEvent.click(within(await rowOf(section, "Cursor")).getByRole("button", { name: en["agents.undo"] }));
    // The refusal says nothing was changed; the standing notice states only why, as a state.
    expect(await within(section).findByRole("alert")).toHaveTextContent(`${state} ${en["error.nothingChanged"]}`);
    expect(await within(section).findByText(state)).toHaveAttribute("role", "status");
  });

  it("says so when the records can't be read at all, and still lists the connections", async () => {
    const platform = createFakePlatform("desktop");
    present(platform.agents).records = () => Promise.reject(new CoreError("unavailable", "home folder unknown"));
    const { section } = await openSettings(platform);
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.unavailable"]);
    expect(await rowOf(section, "Claude Code")).toBeInTheDocument();
    expect(await rowOf(section, "Cursor")).toBeInTheDocument();
  });

  it("on the web, says to connect from the desktop app instead", async () => {
    window.location.hash = "#/settings";
    renderApp({ core: createDemoCore({ conflicts: false }), platform: createFakePlatform("web") });
    const section = await screen.findByRole("region", { name: en["agents.title"] });
    expect(section).toHaveTextContent(en["agents.webOnly"]);
    expect(within(section).queryByRole("button")).toBeNull();
  });
});

describe("R-3.6.81: Use allmend in my terminal", () => {
  const terminal = async (section: HTMLElement) => within(section).findByRole("group", { name: "Use allmend in my terminal" });

  it("shows the exact lines before adding them, adds them, and undoes them", async () => {
    const { section, agents } = await openSettings();
    const group = await terminal(section);
    expect(group).toHaveTextContent("these lines go at the end of /home/me/.zshrc");
    expect(group).toHaveTextContent("# >>> allmend >>>");
    await userEvent.click(within(group).getByRole("button", { name: en["agents.terminal.add"] }));
    expect(callsOf(agents, "terminalAdd")).toEqual([null]);
    expect(await within(group).findByText("Added to /home/me/.zshrc. Terminals you open from now on find allmend.")).toBeInTheDocument();
    await userEvent.click(within(group).getByRole("button", { name: en["agents.undo"] }));
    expect(callsOf(agents, "terminalUndo")).toEqual([null]);
    expect(await within(group).findByRole("button", { name: en["agents.terminal.add"] })).toBeInTheDocument();
  });

  it("names a shell file made read-only since when Undo leaves it, instead of saying to try again", async () => {
    const { section, agents } = await openSettings();
    const group = await terminal(section);
    await userEvent.click(within(group).getByRole("button", { name: en["agents.terminal.add"] }));
    agents.terminalUndo = () => Promise.reject(toCoreError({ code: "conflict", message: "read-only", refusal: { kind: "readOnly", path: "/home/me/.zshrc" } }));
    await userEvent.click(await within(group).findByRole("button", { name: en["agents.undo"] }));
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.readOnly"].replace("{path}", "/home/me/.zshrc"));
  });

  it("says where allmend is when it is on PATH already, and that there is none in a build without it", async () => {
    const platform = createFakePlatform("desktop");
    present(platform.agents).terminalData = decodeTerminal(AGENTS_FIXTURE.terminalOnPath);
    const { section } = await openSettings(platform);
    const group = await terminal(section);
    expect(group).toHaveTextContent("allmend is already on your PATH: /usr/bin/allmend");
    expect(within(group).queryByRole("button")).toBeNull();
  });

  it("on Windows, says the folder is added to the user's Path, not lines to a file", async () => {
    const platform = createFakePlatform("desktop");
    present(platform.agents).terminalData = decodeTerminal(AGENTS_FIXTURE.terminalWindows);
    const { section, agents } = await openSettings(platform);
    const group = await terminal(section);
    expect(group).toHaveTextContent("So that your terminal finds allmend, this folder is added to your user Path:");
    expect(group).not.toHaveTextContent("these lines");
    expect(group).toHaveTextContent("C:\\Users\\me\\AppData\\Local\\Allmend\\bin");
    await userEvent.click(within(group).getByRole("button", { name: en["agents.terminal.add"] }));
    expect(callsOf(agents, "terminalAdd")).toEqual([null]);
    expect(await within(group).findByText("Added to your user Path. Terminals you open from now on find allmend.")).toBeInTheDocument();
  });

  it("shows the lines to add by hand, with no button, when the shell's file can't be written", async () => {
    // A ~/.zshrc linked into the read-only Nix store (home-manager), or a link that loops.
    const platform = createFakePlatform("desktop");
    present(platform.agents).terminalData = decodeTerminal(AGENTS_FIXTURE.terminalReadOnly);
    const { section } = await openSettings(platform);
    const group = await terminal(section);
    expect(group).toHaveTextContent("/home/me/.zshrc can’t be written to (it’s read-only, or a link that loops), so add these lines to your shell setup yourself:");
    expect(group).toHaveTextContent("export PATH=\"/home/me/.local/share/allmend/bin:$PATH\"");
    expect(within(group).queryByRole("button")).toBeNull();
  });

  it("says the shell's file can't be read, not that it is read-only, and shows the lines to add by hand", async () => {
    const platform = createFakePlatform("desktop");
    present(platform.agents).terminalData = decodeTerminal(AGENTS_FIXTURE.terminalUnreadable);
    const { section } = await openSettings(platform);
    const group = await terminal(section);
    expect(group).toHaveTextContent("/home/me/.zshrc can’t be read, so it’s left as it is. Add these lines to your shell setup yourself:");
    expect(group).not.toHaveTextContent("read-only");
    expect(group).toHaveTextContent("export PATH=\"/home/me/.local/share/allmend/bin:$PATH\"");
    expect(within(group).queryByRole("button")).toBeNull();
  });

  it("says the build carries no allmend", async () => {
    const platform = createFakePlatform("desktop");
    present(platform.agents).terminalData = decodeTerminal(AGENTS_FIXTURE.terminalNoCli);
    const { section } = await openSettings(platform);
    expect(await terminal(section)).toHaveTextContent("This copy of the app doesn’t include the allmend program.");
  });
});

describe("R-3.6.87: Check for changes by other programs", () => {
  const setting = async (section: HTMLElement) => within(section).findByRole("combobox", { name: en["agents.changeCheck.label"] });

  it("is 2 seconds by default, applied at start, with its help line", async () => {
    window.localStorage.removeItem(CHANGE_CHECK_STORAGE_KEY);
    const { section, agents } = await openSettings();
    const select = await setting(section);
    expect(select).toHaveValue("2");
    expect(select).toHaveAccessibleDescription(en["agents.changeCheck.help"]);
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["Off", "Every second", "Every 2 seconds", "Every 5 seconds", "Every 10 seconds", "Every 30 seconds"]);
    // The shell hears this device's choice when the app starts, before anyone opens Settings.
    await waitFor(() => {
      expect(callsOf(agents, "setChangeCheck")).toContainEqual({ seconds: 2 });
    });
  });

  it("applies a change at once and remembers it on this device; Off too", async () => {
    window.localStorage.removeItem(CHANGE_CHECK_STORAGE_KEY);
    const { section, agents } = await openSettings();
    const select = await setting(section);
    await userEvent.selectOptions(select, "10");
    expect(agents.changeCheck).toBe(10);
    expect(window.localStorage.getItem(CHANGE_CHECK_STORAGE_KEY)).toBe("10");
    await userEvent.selectOptions(select, "0");
    expect(agents.changeCheck).toBe(0);
    expect(readChangeCheck()).toBe(0);
  });

  it("starts from the remembered choice, and a stored value it doesn't offer is the default", async () => {
    window.localStorage.setItem(CHANGE_CHECK_STORAGE_KEY, "30");
    const { section, agents } = await openSettings();
    expect(await setting(section)).toHaveValue("30");
    await waitFor(() => {
      expect(callsOf(agents, "setChangeCheck")).toContainEqual({ seconds: 30 });
    });
    expect(parseChangeCheck("3")).toBe(2);
    expect(parseChangeCheck(null)).toBe(2);
    window.localStorage.removeItem(CHANGE_CHECK_STORAGE_KEY);
  });

  it("shows a refusal of the shell as an error", async () => {
    const { section, agents } = await openSettings();
    agents.setChangeCheck = () => Promise.reject(new CoreError("invalid", "3 s is not one of the intervals offered"));
    await userEvent.selectOptions(await setting(section), "5");
    expect(await within(section).findByRole("alert")).toBeInTheDocument();
    window.localStorage.removeItem(CHANGE_CHECK_STORAGE_KEY);
  });

  it("clears a refusal once a later change is accepted, so it never contradicts the choice shown", async () => {
    const { section, agents } = await openSettings();
    const accept = agents.setChangeCheck.bind(agents);
    agents.setChangeCheck = () => Promise.reject(new CoreError("invalid", "refused"));
    await userEvent.selectOptions(await setting(section), "5");
    expect(await within(section).findByRole("alert")).toBeInTheDocument();
    agents.setChangeCheck = accept;
    await userEvent.selectOptions(await setting(section), "10");
    await waitFor(() => {
      expect(within(section).queryByRole("alert")).toBeNull();
    });
    expect(agents.changeCheck).toBe(10);
    window.localStorage.removeItem(CHANGE_CHECK_STORAGE_KEY);
  });
});

describe("R-3.6.90: what agents read", () => {
  async function open(on: boolean, reads: number) {
    window.location.hash = "#/settings";
    const core = createDemoCore({ conflicts: false });
    core.data.readLog = { on, reads };
    const platform = createFakePlatform("desktop");
    renderApp({ core, platform });
    const section = await screen.findByRole("region", { name: en["agents.title"] });
    const name = en["agents.readLog.label"].replace("{product}", "Allmend");
    return { core, platform, section, box: await within(section).findByRole("checkbox", { name }) };
  }

  /** Confirms "Forget what agents read" in its dialog. */
  async function forgetAll(section: HTMLElement) {
    await userEvent.click(within(section).getByRole("button", { name: en["agents.readLog.forget"] }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: en["agents.readLog.forgetConfirm"] }));
  }

  it("reads the switch again when a vault is opened on the same page", async () => {
    // Review finding app-ui-tasks#1: a vault opened with the log off turns the switch off, so
    // turning it on there is offered.
    const { core, platform, box } = await open(true, 0);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    core.data.readLog.on = false;
    platform.picked = "/home/me/Work";
    await userEvent.click(screen.getByRole("button", { name: en["vault.open"] }));
    await waitFor(() => {
      expect(box).not.toBeChecked();
    });
  });

  it("reports a switch it can't read, and leaves it disabled", async () => {
    window.location.hash = "#/settings";
    const core = createDemoCore({ conflicts: false });
    core.failNext("readsEnabled", new CoreError("io"));
    renderApp({ core, platform: createFakePlatform("desktop") });
    const section = await screen.findByRole("region", { name: en["agents.title"] });
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.io"]);
    const name = en["agents.readLog.label"].replace("{product}", "Allmend");
    expect(within(section).getByRole("checkbox", { name })).toBeDisabled();
  });

  it("reports a switch it can't change, and shows the vaults as they are after it", async () => {
    const { core, section, box } = await open(true, 0);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    // The change failed part way: some vaults have the log off now.
    core.failNext("setReadsEnabled", new CoreError("io"));
    core.data.readLog.on = false;
    await userEvent.click(box);
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.io"]);
    await waitFor(() => {
      expect(box).not.toBeChecked();
    });
  });

  it("keeps the switch as it was when the change failed in every vault", async () => {
    const { core, section, box } = await open(true, 0);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    core.failNext("setReadsEnabled", new CoreError("io"));
    await userEvent.click(box);
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.io"]);
    expect(box).toBeChecked();
    expect(core.data.readLog.on).toBe(true);
  });

  it("reports reads it can't forget, and says nothing of how many", async () => {
    const { core, section } = await open(true, 3);
    core.failNext("forgetReads", new CoreError("io"));
    await forgetAll(section);
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["error.io"]);
    expect(within(section).queryByRole("status")).toBeNull();
    expect(core.data.readLog.reads).toBe(3);
  });

  it("shows the switch as the vaults have it, and turns the log off and on again", async () => {
    const { core, box } = await open(true, 0);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    await userEvent.click(box);
    await waitFor(() => {
      expect(box).not.toBeChecked();
    });
    expect(core.data.readLog.on).toBe(false);
    await userEvent.click(box);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    expect(core.data.readLog.on).toBe(true);
  });

  it("starts off where a vault has it off", async () => {
    const { box } = await open(false, 0);
    await waitFor(() => {
      expect(box).toBeEnabled();
    });
    expect(box).not.toBeChecked();
  });

  it("asks before forgetting, then says how many reads it forgot", async () => {
    const { core, section } = await open(true, 3);
    const forget = within(section).getByRole("button", { name: en["agents.readLog.forget"] });
    // Cancel forgets nothing.
    await userEvent.click(forget);
    const dialog = await screen.findByRole("dialog", { name: en["agents.readLog.forgetTitle"] });
    expect(within(dialog).getByText(en["agents.readLog.forgetBody"])).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(core.data.readLog.reads).toBe(3);
    // Forget does, and says so.
    await userEvent.click(forget);
    const again = await screen.findByRole("dialog", { name: en["agents.readLog.forgetTitle"] });
    await userEvent.click(within(again).getByRole("button", { name: en["agents.readLog.forgetConfirm"] }));
    expect(await within(section).findByText("Forgot 3 reads.")).toBeInTheDocument();
    expect(core.data.readLog.reads).toBe(0);
    // Nothing left: it says there was nothing to forget.
    await forgetAll(section);
    expect(await within(section).findByText("There was nothing to forget.")).toBeInTheDocument();
  });
});

describe("R-3.6.95: Settings → Agents links the Recommended setup", () => {
  it("offers “Why a sandbox?”, which opens the help page", async () => {
    const { section } = await openSettings();
    expect(within(section).getByRole("link", { name: en["help.agents.link"] })).toHaveAttribute("href", "#/help/agents");
  });
});

describe("R-3.4.36, R-3.6.78: Server tokens after Connect", () => {
  // Review app-ui-tasks#2, app-ui#3: the list is read again when Connect closes, as Connect may
  // have issued the agent its own token.
  it("reads the server tokens again when Connect closes, and lists the token it issued", async () => {
    const SERVER = "https://sync.example.com";
    const accounts = createFakeAccounts();
    accounts.accountsData = [signedIn(SERVER)];
    accounts.issueServer = SERVER;
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    const core = createDemoCore({ conflicts: false });
    core.data.sync = { state: "synced", server: SERVER };
    window.location.hash = "#/settings";
    renderApp({ core, platform });
    const section = await screen.findByRole("region", { name: en["agents.title"] });
    const group = await within(section).findByRole("group", { name: en["agents.tokens.title"] });
    expect(await within(group).findByText(en["agents.tokens.none"])).toBeInTheDocument();

    await userEvent.click(within(section).getByRole("button", { name: en["agents.connect"] }));
    const dialog = await screen.findByRole("dialog", { name: en["connect.title"] });
    await userEvent.click(await within(dialog).findByRole("button", { name: /^Cursor/ }));
    await userEvent.click(await within(dialog).findByRole("button", { name: new RegExp(`^${en["connect.how.connect"]}`) }));
    await userEvent.click(await within(dialog).findByRole("checkbox", { name: `Give agent:cursor its own sign-in on ${SERVER}` }));
    await userEvent.click(within(dialog).getByRole("button", { name: en["connect.review"] }));
    await within(dialog).findByRole("heading", { name: en["connect.step.review"] });
    await userEvent.click(within(dialog).getByRole("button", { name: en["connect.connect"] }));
    await within(dialog).findByRole("heading", { name: "Waiting for Cursor…" });
    const asked = accountCalls(accounts, "agentTokens").length;
    // Still the list from before: nothing is read again while the dialog is open.
    expect(within(group).queryByText("agent:cursor")).toBeNull();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(await within(group).findByText("agent:cursor")).toBeInTheDocument();
    expect(accountCalls(accounts, "agentTokens").length).toBeGreaterThan(asked);
    expect(within(group).getByRole("listitem")).toHaveTextContent(en["agents.tokens.keptHere"]);
  });
});
