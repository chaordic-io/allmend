// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.4.36, R-3.8.7 (app-sync §3.13a, §Q11 (a), §3.17, §Q22 (b)): Settings → Agents lists the
// account's agent tokens on each server signed in to, marks the ones this computer sends a local
// agent's changes with, says when the server refused one, and revokes or stops using them.
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { AccountsFailure } from "../../platform/accounts";
import { createDemoCore } from "../../test/demoData";
import { accountCalls, agentToken, createFakeAccounts, signedIn } from "../../test/fakeAccounts";
import { createFakePlatform, renderApp } from "../../test/render";

const HOME = "https://home.example.com";
const WORK = "https://work.example.com";

function openSettings(prepare: (accounts: ReturnType<typeof createFakeAccounts>) => void) {
  const accounts = createFakeAccounts();
  prepare(accounts);
  const platform = createFakePlatform("desktop");
  platform.accounts = accounts;
  window.location.hash = "#/settings";
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  return accounts;
}

const tokens = () => screen.findByRole("group", { name: en["agents.tokens.title"] });

describe("Settings → Agents: server tokens", () => {
  it("lists each signed-in server's tokens, the ones kept here marked and a refused one said so", async () => {
    openSettings((accounts) => {
      accounts.accountsData = [signedIn(HOME), { ...signedIn(WORK), signedIn: false, storedIn: null }];
      accounts.agentTokensData.set(HOME, [
        agentToken("ci", { role: "viewer", lastUsedAt: "2026-12-22T09:00:00Z" }),
        agentToken("claude", { keptHere: true }),
        agentToken("codex", { keptHere: true, refused: true, createdAt: null }),
      ]);
      accounts.agentTokensData.set(WORK, [agentToken("other")]);
    });
    const group = await tokens();
    expect(await within(group).findByText("agent:ci")).toBeInTheDocument();
    // A server not signed in to is not asked.
    expect(within(group).queryByText(WORK)).toBeNull();
    expect(within(group).queryByText("agent:other")).toBeNull();
    const rows = within(group).getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    const [ci, claude, codex] = rows as [HTMLElement, HTMLElement, HTMLElement];
    expect(ci).toHaveTextContent(en["agents.access.read"]);
    expect(ci).toHaveTextContent("1 vault");
    expect(ci).not.toHaveTextContent(en["agents.tokens.keptHere"]);
    expect(within(ci).queryByRole("button", { name: "Stop using the token of agent:ci" })).toBeNull();
    expect(claude).toHaveTextContent(en["agents.tokens.keptHere"]);
    expect(claude).toHaveTextContent(en["agents.tokens.neverUsed"]);
    expect(codex).toHaveTextContent(en["agents.tokens.refused"]);
    // Only this computer lists it: nothing on the server to revoke, its use can be stopped.
    expect(within(codex).queryByRole("button", { name: "Revoke the token of agent:codex" })).toBeNull();
    expect(within(codex).getByRole("button", { name: "Stop using the token of agent:codex" })).toBeEnabled();
  });

  it("revokes a token and stops using one, then reads the list again", async () => {
    const accounts = openSettings((fake) => {
      fake.accountsData = [signedIn(HOME)];
      fake.agentTokensData.set(HOME, [agentToken("ci"), agentToken("claude", { keptHere: true })]);
    });
    const group = await tokens();
    await userEvent.click(await within(group).findByRole("button", { name: "Revoke the token of agent:ci" }));
    await waitFor(() => {
      expect(within(group).queryByText("agent:ci")).toBeNull();
    });
    await userEvent.click(within(group).getByRole("button", { name: "Revoke the token of agent:claude" }));
    // Kept here, it stays, refused, so the agent's changes wait.
    expect(await within(group).findByText(en["agents.tokens.refused"])).toBeInTheDocument();
    await userEvent.click(within(group).getByRole("button", { name: "Stop using the token of agent:claude" }));
    expect(await within(group).findByText(en["agents.tokens.none"])).toBeInTheDocument();
    expect(accountCalls(accounts, "revokeAgentToken")).toEqual([
      { server: HOME, id: "tok-ci" },
      { server: HOME, id: "tok-claude" },
    ]);
    expect(accountCalls(accounts, "forgetAgentToken")).toEqual([{ server: HOME, agent: "claude" }]);
  });

  it("words a server's refusal by its code, and a failed revoke as well", async () => {
    openSettings((accounts) => {
      accounts.accountsData = [signedIn(HOME)];
      accounts.agentTokensData.set(HOME, [agentToken("ci")]);
      accounts.failNext("revokeAgentToken", new AccountsFailure("unavailable", "offline"));
    });
    const group = await tokens();
    await userEvent.click(await within(group).findByRole("button", { name: "Revoke the token of agent:ci" }));
    expect(await within(group).findByRole("alert")).toHaveTextContent(en["accounts.error.unavailable"]);
    expect(within(group).getByText("agent:ci")).toBeInTheDocument();
  });

  it("says nothing before this computer is signed in to a server", async () => {
    openSettings((accounts) => {
      accounts.accountsData = [];
    });
    await screen.findByRole("button", { name: en["agents.connect"] });
    expect(screen.queryByRole("group", { name: en["agents.tokens.title"] })).toBeNull();
  });
});
