// SPDX-License-Identifier: AGPL-3.0-or-later
// app-sync §3.6, §3.7, §Q7 (R-3.6.23, R-3.6.68, R-3.6.70): in a vault on a sync server, the
// Changes feed names other people and devices as the server does, "Me" is the account's member
// handle, and a claim the server can't confirm is worded as such.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { passTime } from "../test/settle";
import { CoreError } from "../core/errors";
import type { VaultId } from "../core/types";
import { AccountsFailure, type SyncPeople } from "../platform/accounts";
import en from "../i18n/locales/en-US.json";
import { createDemoCore } from "../test/demoData";
import { createFakeAccounts } from "../test/fakeAccounts";
import { VAULT } from "../test/fakeCore";
import type { NotePath } from "../core/types";
import { createFakePlatform, present, renderApp } from "../test/render";
import { errorReason } from "./errors";
import { ASK_GAP_MS, meOver, namesFrom } from "./syncPeople";

const SAM_DEVICE = "device:0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

/** The demo vault on the desktop at `hash`, with accounts whose server names its people `people`. */
function onDesktop(hash: string, people?: SyncPeople) {
  const core = createDemoCore({ conflicts: false });
  const accounts = createFakeAccounts();
  if (people !== undefined) accounts.peopleData.set(VAULT.id, people);
  const platform = createFakePlatform("desktop");
  platform.accounts = accounts;
  window.location.hash = hash;
  return { core, accounts, platform };
}

describe("app-sync §3.7: who is who in a vault on a server", () => {
  it("names actors by vault, any vault when none is given, and nobody it doesn't know", () => {
    const names = namesFrom(
      new Map([
        ["v-a" as VaultId, { me: "bo", names: { "user:u1": "ana" } }],
        ["v-b" as VaultId, { me: "bo", names: { "user:u2": "kim" } }],
      ]),
    );
    expect(names.nameOf("v-a" as VaultId, "user:u1")).toBe("ana");
    expect(names.nameOf("v-a" as VaultId, "user:u2")).toBeUndefined();
    expect(names.nameOf(undefined, "user:u2")).toBe("kim");
    expect(names.nameOf(undefined, "agent:scout")).toBeUndefined();
    expect(names.meOf("v-a" as VaultId)).toBe("bo");
    expect(names.meOf("v-c" as VaultId)).toBeNull();
  });

  it("R-3.6.177: this account's own actor in a vault is the person its server names with the account's handle", () => {
    const names = namesFrom(
      new Map([
        ["v-a" as VaultId, { me: "bo", names: { "user:u1": "ana", "device:d1": "bo", "user:u2": "bo" } }],
        ["v-b" as VaultId, { me: null, names: { "user:u2": "bo" } }],
      ]),
    );
    expect(names.selfOf("v-a" as VaultId)).toBe("user:u2");
    expect(names.selfOf("v-b" as VaultId)).toBeNull();
    expect(names.selfOf("v-c" as VaultId)).toBeNull();
  });

  it('R-3.6.68: "Me" over a list\'s vaults is the one handle they know, none when they differ', () => {
    const names = namesFrom(
      new Map([
        ["v-a" as VaultId, { me: "bo", names: {} }],
        ["v-b" as VaultId, { me: "bo", names: {} }],
        ["v-c" as VaultId, { me: "robert", names: {} }],
      ]),
    );
    expect(
      meOver(names, ["v-a" as VaultId, "v-b" as VaultId, "v-local" as VaultId]),
    ).toBe("bo");
    expect(meOver(names, ["v-a" as VaultId, "v-c" as VaultId])).toBeNull();
    expect(meOver(names, ["v-local" as VaultId])).toBeNull();
  });

  it("R-3.6.23: the Changes feed names another person by their handle and this account's device by its name", async () => {
    const core = createDemoCore({ conflicts: false });
    const base = present(core.data.history[0]);
    core.data.history = [
      { ...base, id: "c-ana", actor: "user:u-ana", at: "2026-12-22T10:00:00Z" },
      { ...base, id: "c-phone", actor: SAM_DEVICE, at: "2026-12-22T09:00:00Z" },
      { ...base, id: "c-kim", actor: "user:u-kim", at: "2026-12-22T08:00:00Z" },
    ];
    const accounts = createFakeAccounts();
    accounts.peopleData.set(VAULT.id, {
      me: "bo",
      names: { "user:u-ana": "ana", [SAM_DEVICE]: "Phone" },
    });
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    window.location.hash = "#/changes";
    renderApp({ core, platform });
    const feed = await screen.findByRole("main");
    expect(
      await within(feed).findByRole("heading", { name: /^ana/ }),
    ).toBeInTheDocument();
    expect(
      within(feed).getByRole("heading", {
        name: new RegExp(
          `^${en["actor.device"].replace("{name}", "Phone").replace(/[()]/g, "\\$&")}`,
        ),
      }),
    ).toBeInTheDocument();
    // A member the server didn't name keeps the id as recorded.
    expect(
      within(feed).getByRole("heading", { name: /^u-kim/ }),
    ).toBeInTheDocument();
    // "Undo all" and its dialog name the person as the heading does.
    const undoAll = within(feed).getByRole("button", {
      name: new RegExp(
        `^${en["changes.bulk.undoAllFrom"].split(" {actor}")[0] ?? ""} ana `,
      ),
    });
    await userEvent.click(undoAll);
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByRole("heading", {
        name: en["changes.bulk.title"].replace("{actor}", "ana"),
      }),
    ).toBeInTheDocument();
    expect(
      accounts.calls.some(
        (c) =>
          c.method === "people" &&
          (c.args as { vault: string }).vault === VAULT.id,
      ),
    ).toBe(true);
  });

  it("R-3.6.72: the overwrite band names the writer and the authors as the server does", async () => {
    const core = createDemoCore({ conflicts: false });
    const base = present(core.data.history[0]);
    core.data.history = [
      {
        ...base,
        id: "c-kim",
        actor: "user:u-kim",
        at: "2026-12-22T10:05:00Z",
        overwrote: {
          changes: [
            { id: "c-ana", actor: "user:u-ana", at: "2026-12-22T10:02:00Z" },
          ],
          restored: false,
        },
      },
    ];
    const accounts = createFakeAccounts();
    accounts.peopleData.set(VAULT.id, {
      me: "bo",
      names: { "user:u-ana": "ana", "user:u-kim": "kim" },
    });
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    window.location.hash = "#/changes";
    renderApp({ core, platform });
    const feed = await screen.findByRole("main");
    await within(feed).findByRole("heading", { name: /^kim/ });
    expect(
      within(feed).getByText(/^kim’s write replaced a change by ana from /),
    ).toBeInTheDocument();
    expect(within(feed).queryByText(/u-kim|u-ana/)).toBeNull();
  });

  it("asks again once the vault's sync is synced again", async () => {
    const core = createDemoCore({ conflicts: false });
    const accounts = createFakeAccounts();
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    window.location.hash = "#/inbox";
    renderApp({ core, platform });
    const asked = () =>
      accounts.calls.filter((c) => c.method === "people").length;
    await waitFor(() => {
      expect(asked()).toBe(1);
    });
    act(() => {
      core.emit({
        kind: "syncStatus",
        vault: VAULT.id,
        status: { state: "syncing" },
      });
      core.emit({
        kind: "syncStatus",
        vault: VAULT.id,
        status: { state: "synced" },
      });
    });
    await waitFor(() => {
      expect(asked()).toBe(2);
    });
    // Still synced: nothing new to ask.
    act(() => {
      core.emit({
        kind: "syncStatus",
        vault: VAULT.id,
        status: { state: "synced" },
      });
    });
    expect(asked()).toBe(2);
  });

  it("asks again after offline, not after each round while synced", async () => {
    const { core, accounts, platform } = onDesktop("#/inbox");
    renderApp({ core, platform });
    const asked = () =>
      accounts.calls.filter((c) => c.method === "people").length;
    const status = (state: "syncing" | "synced" | "offline") => {
      act(() => {
        core.emit({
          kind: "syncStatus",
          vault: VAULT.id,
          status: state === "offline" ? { state, pending: 0 } : { state },
        });
      });
    };
    await waitFor(() => {
      expect(asked()).toBe(1);
    });
    status("synced");
    await waitFor(() => {
      expect(asked()).toBe(2);
    });
    // Rounds while synced: syncing, synced, again and again; nothing new to ask.
    for (let round = 0; round < 3; round += 1) {
      status("syncing");
      status("synced");
    }
    expect(asked()).toBe(2);
    // Back online: the server may name more.
    status("offline");
    status("syncing");
    status("synced");
    await waitFor(() => {
      expect(asked()).toBe(3);
    });
  });
});

describe("app-sync §3.7: a member who joined after the vault was synced", () => {
  // The clock moves only through passTime (src/test/settle.ts, task app-sync/19).
  const changed = async (core: ReturnType<typeof createDemoCore>) => {
    await act(async () => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Inbox.md" as NotePath] });
      await vi.advanceTimersByTimeAsync(150);
    });
  };

  it("R-3.6.23: is named in Changes once changes come in, while the vault stays synced", async () => {
    // Regression (task app-sync/08's journey 1, 2026-12-22): names were asked again only when the
    // sync became synced after another state, so a member who joined later showed as their id.
    vi.useFakeTimers();
    try {
      const { core, accounts, platform } = onDesktop("#/changes", { me: "bo", names: {} });
      const base = present(core.data.history[0]);
      core.data.history = [{ ...base, id: "c-lee", actor: "user:u-lee", at: "2026-12-22T10:00:00Z" }];
      renderApp({ core, platform });
      await passTime();
      const feed = screen.getByRole("main");
      expect(within(feed).getByRole("heading", { name: /^u-lee/ })).toBeInTheDocument();
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
      });
      // Lee joins and completes a task; the vault's next round pulls it and stays synced.
      accounts.peopleData.set(VAULT.id, { me: "bo", names: { "user:u-lee": "lee" } });
      await passTime(ASK_GAP_MS);
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "syncing" } });
      });
      await changed(core);
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
      });
      await passTime();
      expect(within(feed).getByRole("heading", { name: /^lee/ })).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  /** The app on the desktop with the demo vault on a server, asked once; `asked` counts the asks. */
  const askedOnce = async () => {
    const { core, accounts, platform } = onDesktop("#/inbox");
    renderApp({ core, platform });
    const asked = () => accounts.calls.filter((c) => c.method === "people").length;
    await passTime();
    expect(asked()).toBe(1);
    return { core, asked };
  };

  it("a busy vault asks at most once per gap, the changes of the gap at its end", async () => {
    vi.useFakeTimers();
    try {
      const { core, asked } = await askedOnce();
      // Changes come in right after the first ask, round after round: one ask, at the gap's end.
      for (let round = 0; round < 5; round += 1) await changed(core);
      expect(asked()).toBe(1);
      await passTime(ASK_GAP_MS - 3_000);
      await changed(core);
      expect(asked()).toBe(1);
      await passTime(3_000);
      expect(asked()).toBe(2);
      // A change long after the last ask is asked about at once.
      await passTime(ASK_GAP_MS);
      expect(asked()).toBe(2);
      await changed(core);
      expect(asked()).toBe(3);
      // A change of another vault, or one that names no file, asks nothing.
      act(() => {
        core.emit({ kind: "vaultChanged", vault: "v-other" as VaultId, paths: ["Inbox.md" as NotePath] });
        core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: [] });
      });
      await passTime(ASK_GAP_MS);
      expect(asked()).toBe(3);
    } finally {
      vi.useRealTimers();
    }
  });

  // Review finding app-ui#1: the ask when the sync is synced again left the gap-end ask of an
  // earlier change waiting, and that one asked a second time within the gap.
  it("an ask when synced again covers the change a gap-end ask waited for", async () => {
    vi.useFakeTimers();
    try {
      const { core, asked } = await askedOnce();
      await changed(core);
      expect(asked()).toBe(1);
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "offline", pending: 0 } });
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
      });
      await passTime();
      expect(asked()).toBe(2);
      await passTime(ASK_GAP_MS);
      expect(asked()).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('app-sync §Q7: "Me" in a vault on a server', () => {
  it("R-3.6.68: offers Me and asks for the tasks of the account's handle", async () => {
    const core = createDemoCore({ conflicts: false });
    const accounts = createFakeAccounts();
    accounts.peopleData.set(VAULT.id, { me: "mia", names: {} });
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    const query = vi.spyOn(core, "queryTasks");
    window.location.hash = "#/today";
    renderApp({ core, platform });
    const select = await screen.findByRole("combobox", {
      name: en["tasks.assign.label"],
    });
    const me = await within(select).findByRole("option", {
      name: en["tasks.assign.me"],
    });
    await userEvent.selectOptions(select, me);
    await waitFor(() => {
      expect(query.mock.calls.at(-1)?.[3]).toEqual({ handle: "mia" });
    });
  });
});

/** Today's list set to "Me" in the demo vault on a server whose account is `mia`, then closed. */
async function rememberedOnMe() {
  const desktop = onDesktop("#/today", { me: "mia", names: {} });
  const first = renderApp({ core: desktop.core, platform: desktop.platform });
  const select = await screen.findByRole("combobox", {
    name: en["tasks.assign.label"],
  });
  await userEvent.selectOptions(
    select,
    await within(select).findByRole("option", {
      name: en["tasks.assign.me"],
    }),
  );
  first.unmount();
  return desktop;
}

describe('app-sync §Q7: a list remembered on "Me"', () => {
  it("R-3.6.68: waits for the account's handle instead of asking for assign:me", async () => {
    const { core, accounts, platform } = await rememberedOnMe();
    // Restarted: the shell answers late (offline, a slow server).
    let answer: (people: SyncPeople) => void = () => undefined;
    const late = new Promise<SyncPeople>((resolve) => {
      answer = resolve;
    });
    let asked = 0;
    accounts.people = () => {
      asked += 1;
      return late;
    };
    const query = vi.spyOn(core, "queryTasks");
    renderApp({ core, platform });
    await waitFor(() => {
      expect(asked).toBeGreaterThan(0);
    });
    // Everything else of the page has loaded meanwhile.
    await act(() => new Promise((resolve) => setTimeout(resolve, 100)));
    expect(query.mock.calls.some((c) => c[3] === "me")).toBe(false);
    expect(
      screen.queryByText(en["tasks.emptyAssigned"], { exact: false }),
    ).toBeNull();
    act(() => {
      answer({ me: "mia", names: {} });
    });
    await waitFor(() => {
      expect(query.mock.calls.at(-1)?.[3]).toEqual({ handle: "mia" });
    });
    expect(query.mock.calls.some((c) => c[3] === "me")).toBe(false);
  });

  it("R-3.6.68: stops waiting when the shell can't say who is who, and asks for assign:me", async () => {
    const { core, accounts, platform } = await rememberedOnMe();
    // Restarted: the vault's remote is unreadable, so the shell refuses the question.
    accounts.failNext(
      "people",
      new AccountsFailure("unavailable", "server unreachable"),
    );
    const query = vi.spyOn(core, "queryTasks");
    renderApp({ core, platform });
    await waitFor(() => {
      expect(query.mock.calls.some((c) => c[3] === "me")).toBe(true);
    });
    expect(
      await screen.findByText(en["tasks.emptyAssigned"], { exact: false }),
    ).toBeVisible();
    expect(
      accounts.calls.filter((call) => call.method === "people"),
    ).not.toHaveLength(0);
  });
});

describe("R-3.4.30: a claim the sync server can't confirm", () => {
  const t = (key: string) => (en as Record<string, string>)[key] ?? key;
  const list = (items: readonly string[]) => items.join(", ");
  it("is worded as offline, as not confirmed, or as a claim that changes nothing", () => {
    expect(
      errorReason(
        t,
        list,
        new CoreError("unavailable", "can't claim while offline", "server"),
      ),
    ).toBe(en["error.claimOffline"]);
    expect(
      errorReason(t, list, new CoreError("unavailable", "busy", "sync")),
    ).toBe(en["error.claimNotConfirmed"]);
    expect(errorReason(t, list, new CoreError("unavailable", "down"))).toBe(
      en["error.unavailable"],
    );
    expect(
      errorReason(
        t,
        list,
        new CoreError("conflict", "x", undefined, {
          kind: "claimRefused",
          reason: { reason: "unconfirmable" },
        }),
      ),
    ).toBe(en["error.claimUnconfirmable"]);
  });
});
