// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: over the vault chosen in the vault menu (R-3.6.149), a list's loads (its rows, its
// "Assigned to" names and people), the Projects page and the Views page follow that vault's
// changes only: one in another open vault reloads none of them, one in the chosen vault does.
import { act, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi, type MockInstance } from "vitest";
import type { NotePath, VaultId, VaultSummary } from "../../core/types";
import { createFakeCore, VAULT, type FakeCore } from "../../test/fakeCore";
import { ready, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { VAULT_CHOICE_KEY } from "../useVaultState";

const TEAM: VaultSummary = { ...VAULT, id: "v-team" as VaultId, name: "Team", location: { kind: "folder", path: "/home/me/Team" } };

afterEach(() => {
  window.location.hash = "";
  window.localStorage.clear();
});

/** The app at `hash` over two open vaults, the first chosen, with the core's `methods` watched. */
async function start(hash: string, methods: readonly ("queryTasks" | "listAssignees" | "people" | "listProjects" | "listViews")[]) {
  const core = createFakeCore({ vaults: [VAULT, TEAM] });
  const spies: MockInstance[] = methods.map((method) => vi.spyOn(core, method));
  window.localStorage.setItem(VAULT_CHOICE_KEY, VAULT.id);
  window.location.hash = hash;
  renderApp({ core });
  await ready();
  await settle();
  return { core, spies };
}

/** A change outside the app in `vault`, and long enough for it to be taken in (100 ms at most). */
async function changeIn(core: FakeCore, vault: VaultId): Promise<void> {
  act(() => {
    core.emit({ kind: "vaultChanged", vault, paths: ["Inbox.md" as NotePath] });
  });
  await act(async () => {
    await new Promise((r) => setTimeout(r, 150));
  });
}

/** The loads `spies` are asked nothing again for a change in another vault, and again for one in the chosen vault. */
async function followOnlyTheChosenVault(core: FakeCore, spies: readonly MockInstance[]): Promise<void> {
  for (const spy of spies) expect(spy).toHaveBeenCalled();
  const before = spies.map((spy) => spy.mock.calls.length);
  await changeIn(core, TEAM.id);
  expect(spies.map((spy) => spy.mock.calls.length)).toEqual(before);
  await changeIn(core, VAULT.id);
  await waitFor(() => {
    spies.forEach((spy, i) => {
      expect(spy.mock.calls.length).toBeGreaterThan(before[i] ?? 0);
    });
  });
}

describe("R-3.6.154: loads over the chosen vault follow its changes only", () => {
  it("a list's rows, its \"Assigned to\" names and its people", async () => {
    const { core, spies } = await start("#/inbox", ["queryTasks", "listAssignees", "people"]);
    await followOnlyTheChosenVault(core, spies);
  });

  it("the Projects page", async () => {
    const { core, spies } = await start("#/projects", ["listProjects"]);
    await followOnlyTheChosenVault(core, spies);
  });

  it("the Views page", async () => {
    const { core, spies } = await start("#/views", ["listViews"]);
    await followOnlyTheChosenVault(core, spies);
  });
});
