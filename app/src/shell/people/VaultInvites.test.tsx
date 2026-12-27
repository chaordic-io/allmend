// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.8.8, R-3.8.22 (docs/proposals/open-vaults-and-unknown-projects.md, task 06; the product
// owner, 2026-12-26: "How/where can I invite someone?" … "Can we add the invite as well to this
// batch?"): beside a vault's members in Settings → People, its owner invites an address as editor
// or viewer and gets the link to pass on (the server sends no email), sees the open invites and
// revokes one after confirming; nobody else is offered any of it.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Person } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { AccountsFailure, type CreatedInvite, type InviteRole, type VaultInvite, type VaultInvites } from "../../platform/accounts";
import { createDemoCore } from "../../test/demoData";
import { accountsChanged } from "../settings/accountsRevision";
import { accountCalls, createFakeAccounts, type FakeAccounts } from "../../test/fakeAccounts";
import { VAULT } from "../../test/fakeCore";
import { createFakePlatform, present, renderApp } from "../../test/render";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);

const LINK = "https://sync.example.org/#/settings?invite=vlt_inv_abc";

const member = (handle: string, role: string): Person => ({ vault: VAULT.id, handle, name: null, kind: "person", sources: ["member"], role, former: false, color: null, open_tasks: 0 });

const invite = (email: string, role: InviteRole = "editor"): VaultInvite => ({ id: `inv-${email}`, email, role, createdAt: "2026-12-26T10:00:00Z", expiresAt: "2027-01-02T10:00:00Z" });

/** The fake accounts with a server's invites for the vault: `owner` as the server says, the open invites in memory. */
function withInvites(fake: FakeAccounts, owner: boolean, open: VaultInvite[]) {
  const failures = new Map<string, AccountsFailure>();
  const answer = <T,>(method: "vaultInvites" | "invite" | "revokeInvite", args: unknown, work: () => T): Promise<T> => {
    fake.calls.push({ method, args });
    const failure = failures.get(method);
    if (failure !== undefined) {
      failures.delete(method);
      return Promise.reject(failure);
    }
    return Promise.resolve(work());
  };
  const api: FakeAccounts = {
    ...fake,
    vaultInvites: (vault) => answer("vaultInvites", { vault }, (): VaultInvites => ({ owner, invites: owner ? [...open] : [] })),
    invite: (vault, email, role) =>
      answer("invite", { vault, email, role }, (): CreatedInvite => {
        const made = invite(email, role);
        open.unshift(made);
        return { invite: made, link: LINK };
      }),
    revokeInvite: (vault, inviteId) =>
      answer("revokeInvite", { vault, inviteId }, () => {
        open.splice(
          open.findIndex((i) => i.id === inviteId),
          1,
        );
      }),
  };
  return { api, fail: (method: "vaultInvites" | "invite" | "revokeInvite", failure: AccountsFailure) => failures.set(method, failure) };
}

async function openPeople({ owner = true, open = [] as VaultInvite[], synced = true, me = "bo", roles = { bo: "owner" }, unreachable = false, signedOut = false } = {}) {
  const fake = createFakeAccounts();
  fake.peopleData.set(VAULT.id, { me, names: {} });
  const { api, fail } = withInvites(fake, owner, open);
  if (unreachable) fail("vaultInvites", new AccountsFailure("unavailable", "offline"));
  if (signedOut) fail("vaultInvites", new AccountsFailure("signedOut", "expired"));
  const platform = createFakePlatform("desktop");
  platform.accounts = api;
  const core = createDemoCore({ conflicts: false });
  core.data.collaborators = [];
  if (synced) {
    core.data.synced = [VAULT.id];
    core.data.members = Object.entries(roles).map(([handle, role]) => member(handle, role));
    core.data.membersAsOf = { [VAULT.id]: "2026-12-26T09:00:00Z" };
  }
  window.location.hash = "#/settings";
  renderApp({ core, platform });
  const heading = await screen.findByRole("heading", { level: 2, name: en["settings.people"] });
  const section = present(heading.closest("section"));
  return { api, core, fail, section, user: userEvent.setup() };
}

const inviteButton = (section: HTMLElement) => within(section).findByRole("button", { name: say("settings.invites.inviteLabel", { vault: VAULT.name }) });

async function startInvite(section: HTMLElement, user: ReturnType<typeof userEvent.setup>, email: string) {
  await user.click(await inviteButton(section));
  const dialog = await screen.findByRole("dialog", { name: say("settings.invites.title", { vault: VAULT.name }) });
  await user.type(within(dialog).getByLabelText(en["settings.invites.email"]), email);
  return dialog;
}

describe("Settings → People: Invite… (R-3.8.8)", () => {
  it("invites an address as editor by default, shows the link once with Copy link, says the server sends no email, and lists the invite after Done", async () => {
    const { api, section, user } = await openPeople();
    const dialog = await startInvite(section, user, "ana@example.org");
    expect(within(dialog).getByLabelText(en["settings.invites.role"])).toHaveValue("editor");
    expect(within(dialog).getByText(en["settings.invites.editorHelp"])).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: en["settings.invites.create"] }));
    expect(await within(dialog).findByText(en["settings.invites.noEmail"])).toBeInTheDocument();
    expect(within(dialog).getByText(/^The invite for ana@example\.org is ready\. The link works until Jan 2, 2027, and only for that address\.$/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(en["settings.invites.link"])).toHaveValue(LINK);
    await user.click(within(dialog).getByRole("button", { name: en["settings.invites.copy"] }));
    expect(await within(dialog).findByText(en["settings.invites.copied"])).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe(LINK);
    await user.click(within(dialog).getByRole("button", { name: en["settings.invites.done"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    const list = await within(section).findByRole("list", { name: en["settings.invites.open"] });
    expect(within(list).getByText("ana@example.org")).toBeInTheDocument();
    expect(within(list).getByText(`${en["settings.people.role.editor"]} · expires Jan 2, 2027`)).toBeInTheDocument();
    expect(accountCalls(api, "invite")).toEqual([{ vault: VAULT.id, email: "ana@example.org", role: "editor" }]);
    // Asked again after the invite: once on open, once after Done.
    expect(accountCalls(api, "vaultInvites")).toHaveLength(2);
  });

  it("invites as viewer when chosen", async () => {
    const { api, section, user } = await openPeople();
    const dialog = await startInvite(section, user, " kim@example.org ");
    await user.selectOptions(within(dialog).getByLabelText(en["settings.invites.role"]), "viewer");
    expect(within(dialog).getByText(en["settings.invites.viewerHelp"])).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: en["settings.invites.create"] }));
    await within(dialog).findByText(en["settings.invites.noEmail"]);
    expect(accountCalls(api, "invite")).toEqual([{ vault: VAULT.id, email: "kim@example.org", role: "viewer" }]);
  });

  it("says when the link can't be copied, and the link stays to select", async () => {
    const { section, user } = await openPeople();
    const dialog = await startInvite(section, user, "ana@example.org");
    await user.click(within(dialog).getByRole("button", { name: en["settings.invites.create"] }));
    await within(dialog).findByText(en["settings.invites.noEmail"]);
    const original = navigator.clipboard;
    Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true });
    try {
      await user.click(within(dialog).getByRole("button", { name: en["settings.invites.copy"] }));
      expect(await within(dialog).findByText(en["settings.invites.copyFailed"])).toBeInTheDocument();
    } finally {
      Object.defineProperty(navigator, "clipboard", { value: original, configurable: true });
    }
    expect(within(dialog).getByLabelText(en["settings.invites.link"])).toHaveValue(LINK);
  });

  it.each([
    ["already a member", new AccountsFailure("refused", "x", { serverCode: "already_member" }), "settings.invites.error.alreadyMember"],
    ["an open invite to the address", new AccountsFailure("refused", "x", { serverCode: "invite_pending" }), "settings.invites.error.pending"],
    ["the member quota", new AccountsFailure("refused", "x", { field: "quota", serverCode: "quota_exceeded" }), "settings.invites.error.quota"],
    ["not the owner (desktop)", new AccountsFailure("refused", "x", { serverCode: "forbidden" }), "settings.invites.error.notOwner"],
    ["not the owner (web)", new AccountsFailure("accessLost", "x", { serverCode: "forbidden" }), "settings.invites.error.notOwner"],
    ["offline", new AccountsFailure("unavailable", "x"), "settings.invites.error.offline"],
    ["an address that is none", new AccountsFailure("refused", "x", { field: "email", serverCode: "validation_failed" }), "settings.invites.error.email"],
    ["anything else", new AccountsFailure("signedOut", "x"), "accounts.error.signedOut"],
  ] as const)("says %s in the app's words and keeps the dialog", async (_, failure, key) => {
    const { fail, section, user } = await openPeople();
    fail("invite", failure);
    const dialog = await startInvite(section, user, "ana@example.org");
    await user.click(within(dialog).getByRole("button", { name: en["settings.invites.create"] }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en[key]);
    expect(within(dialog).queryByLabelText(en["settings.invites.link"])).toBeNull();
    expect(within(dialog).getByLabelText(en["settings.invites.email"])).toHaveValue("ana@example.org");
  });
});

describe("Settings → People: open invites (R-3.8.8)", () => {
  it("lists the open invites and revokes one after asking, then reads them again", async () => {
    const { api, section, user } = await openPeople({ open: [invite("ana@example.org"), invite("kim@example.org", "viewer")] });
    const list = await within(section).findByRole("list", { name: en["settings.invites.open"] });
    expect(within(list).getByText(`${en["settings.people.role.viewer"]} · expires Jan 2, 2027`)).toBeInTheDocument();
    const revoke = say("settings.invites.revokeLabel", { email: "kim@example.org" });
    await user.click(within(list).getByRole("button", { name: revoke }));
    const ask = within(list).getByRole("group", { name: revoke });
    expect(ask).toHaveTextContent(say("settings.invites.revokeAsk", { email: "kim@example.org" }));
    await user.click(within(ask).getByRole("button", { name: en["settings.people.cancel"] }));
    expect(accountCalls(api, "revokeInvite")).toEqual([]);
    await user.click(within(list).getByRole("button", { name: revoke }));
    await user.click(within(within(list).getByRole("group", { name: revoke })).getByRole("button", { name: en["settings.invites.revoke"] }));
    await waitFor(() => {
      expect(within(section).queryByText("kim@example.org")).toBeNull();
    });
    expect(within(section).getByText("ana@example.org")).toBeInTheDocument();
    expect(accountCalls(api, "revokeInvite")).toEqual([{ vault: VAULT.id, inviteId: "inv-kim@example.org" }]);
  });

  it("says a refused revoke and keeps the invite", async () => {
    const { fail, section, user } = await openPeople({ open: [invite("ana@example.org")] });
    fail("revokeInvite", new AccountsFailure("unavailable", "x"));
    const revoke = say("settings.invites.revokeLabel", { email: "ana@example.org" });
    await user.click(await within(section).findByRole("button", { name: revoke }));
    await user.click(within(within(section).getByRole("group", { name: revoke })).getByRole("button", { name: en["settings.invites.revoke"] }));
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["settings.invites.error.offline"]);
    expect(within(section).getByText("ana@example.org")).toBeInTheDocument();
  });
});

describe("Settings → People: only an owner is offered invites (R-3.8.8)", () => {
  it("offers nothing to a member the server says is no owner, whatever the members last heard said", async () => {
    const { api, section } = await openPeople({ owner: false, roles: { bo: "owner" } });
    await waitFor(() => {
      expect(accountCalls(api, "vaultInvites")).toEqual([{ vault: VAULT.id }]);
    });
    expect(within(section).queryByRole("button", { name: say("settings.invites.inviteLabel", { vault: VAULT.name }) })).toBeNull();
    expect(within(section).queryByText(en["settings.invites.open"])).toBeNull();
  });

  it("asks nothing for a vault on this device only", async () => {
    const { api, section } = await openPeople({ synced: false });
    expect(await within(section).findByText(en["settings.people.none"])).toBeInTheDocument();
    expect(accountCalls(api, "vaultInvites")).toEqual([]);
    expect(within(section).queryByRole("button", { name: say("settings.invites.inviteLabel", { vault: VAULT.name }) })).toBeNull();
  });

  it("tells an owner why Invite… is missing while the server can't be reached", async () => {
    const { section } = await openPeople({ unreachable: true });
    expect(await within(section).findByText(en["settings.invites.offline"])).toBeInTheDocument();
    expect(within(section).queryByRole("button", { name: say("settings.invites.inviteLabel", { vault: VAULT.name }) })).toBeNull();
  });

  it("offers Invite… once the account is signed in again in Settings → Accounts", async () => {
    const { api, section } = await openPeople({ signedOut: true });
    await waitFor(() => {
      expect(accountCalls(api, "vaultInvites")).toHaveLength(1);
    });
    expect(within(section).queryByRole("button", { name: say("settings.invites.inviteLabel", { vault: VAULT.name }) })).toBeNull();
    act(() => {
      accountsChanged();
    });
    expect(await inviteButton(section)).toBeInTheDocument();
    expect(accountCalls(api, "vaultInvites")).toHaveLength(2);
  });

  it("asks again once the server can be reached and the vault syncs again", async () => {
    const { api, core, section } = await openPeople({ unreachable: true });
    expect(await within(section).findByText(en["settings.invites.offline"])).toBeInTheDocument();
    act(() => {
      core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "offline", pending: 0 } });
    });
    expect(accountCalls(api, "vaultInvites")).toHaveLength(1);
    act(() => {
      core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
    });
    expect(await inviteButton(section)).toBeInTheDocument();
    expect(within(section).queryByText(en["settings.invites.offline"])).toBeNull();
    expect(accountCalls(api, "vaultInvites")).toHaveLength(2);
  });

  it("doesn't ask again after an ordinary sync round", async () => {
    const { api, core, section } = await openPeople();
    // The demo vault starts "local"; its first sync is a server coming back and asks once more.
    act(() => {
      core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
    });
    expect(await inviteButton(section)).toBeInTheDocument();
    await waitFor(() => {
      expect(accountCalls(api, "vaultInvites")).toHaveLength(2);
    });
    for (const round of [1, 2]) {
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "syncing" } });
      });
      act(() => {
        core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
      });
      expect(await inviteButton(section), `round ${String(round)}`).toBeInTheDocument();
    }
    expect(accountCalls(api, "vaultInvites")).toHaveLength(2);
  });

  it("tells a member who isn't an owner nothing while the server can't be reached", async () => {
    const { api, section } = await openPeople({ unreachable: true, roles: { bo: "editor" } });
    await waitFor(() => {
      expect(accountCalls(api, "vaultInvites")).toHaveLength(1);
    });
    expect(await within(section).findByText("@bo")).toBeInTheDocument();
    expect(within(section).queryByText(en["settings.invites.offline"])).toBeNull();
  });
});
