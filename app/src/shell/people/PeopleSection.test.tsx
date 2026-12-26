// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.123: Settings → People. A local vault's collaborators (add with the handle the core would
// give, edit a name, remove after asking), a damaged file and "Start a new list", and a synced
// vault's members with the collaborators left from before.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { Person } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { task, VAULT, type FakeCore } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);

async function openPeople(prepare: (core: FakeCore) => void = () => undefined) {
  window.location.hash = "#/settings";
  const core = createDemoCore({ conflicts: false });
  core.data.collaborators = [{ vault: VAULT.id, handle: "sam", name: "Sam Meier" }];
  prepare(core);
  renderApp({ core });
  const heading = await screen.findByRole("heading", { level: 2, name: en["settings.people"] });
  const section = present(heading.closest("section"));
  return { core, section, user: userEvent.setup() };
}

describe("R-3.6.123: Settings → People in a local vault", () => {
  it("lists the collaborators and says they get no access", async () => {
    const { section } = await openPeople();
    expect(within(section).getByText(en["settings.people.help"])).toBeInTheDocument();
    expect(await within(section).findByText("Sam Meier")).toBeInTheDocument();
    // Sam has an open task in the demo's lists.
    expect(within(section).getByText(/^@sam · \d+ open tasks?$/)).toBeInTheDocument();
  });

  it("adds a collaborator with the handle the core would give, editable before saving", async () => {
    const { core, section, user } = await openPeople();
    const form = within(section).getByRole("form", { name: en["settings.people.add"] });
    await user.type(within(form).getByLabelText(en["settings.people.name"]), "Lee Chen");
    const handle = within(form).getByLabelText(en["settings.people.handle"]);
    await waitFor(() => {
      expect(handle).toHaveValue("lee-chen");
    });
    expect(handle).toHaveAccessibleDescription(say("settings.people.willAssign", { handle: "@lee-chen" }));
    await user.click(within(form).getByRole("button", { name: en["settings.people.save"] }));
    expect(await within(section).findByText("Lee Chen")).toBeInTheDocument();
    expect(core.data.collaborators.map((c) => c.handle)).toEqual(["sam", "lee-chen"]);
    // A handle typed over the default is written as typed, lower case.
    await user.type(within(form).getByLabelText(en["settings.people.name"]), "Mia");
    await waitFor(() => {
      expect(within(form).getByLabelText(en["settings.people.handle"])).toHaveValue("mia");
    });
    await user.clear(within(form).getByLabelText(en["settings.people.handle"]));
    await user.type(within(form).getByLabelText(en["settings.people.handle"]), "MK");
    await user.click(within(form).getByRole("button", { name: en["settings.people.save"] }));
    await waitFor(() => {
      expect(core.data.collaborators.at(-1)).toEqual({ vault: VAULT.id, handle: "mk", name: "Mia" });
    });
  });

  it("says a handle the core refuses at the field", async () => {
    const { section, user } = await openPeople();
    const form = within(section).getByRole("form", { name: en["settings.people.add"] });
    await user.type(within(form).getByLabelText(en["settings.people.name"]), "Sam");
    await user.clear(within(form).getByLabelText(en["settings.people.handle"]));
    await user.type(within(form).getByLabelText(en["settings.people.handle"]), "sam");
    await user.click(within(form).getByRole("button", { name: en["settings.people.save"] }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(en["settings.people.invalidHandle"]);
    expect(within(form).getByLabelText(en["settings.people.handle"])).toHaveAttribute("aria-invalid", "true");
  });

  it("edits a name in place; the handle stays", async () => {
    const { core, section, user } = await openPeople();
    await user.click(await within(section).findByRole("button", { name: say("settings.people.renameLabel", { name: "Sam Meier" }) }));
    const field = within(section).getByLabelText(say("settings.people.newName", { handle: "@sam" }));
    await user.clear(field);
    await user.type(field, "Sam M.{Enter}");
    expect(await within(section).findByText("Sam M.")).toBeInTheDocument();
    expect(core.data.collaborators).toEqual([{ vault: VAULT.id, handle: "sam", name: "Sam M." }]);
  });

  it("asks before removing, saying how many open tasks keep the assignment", async () => {
    const { core, section, user } = await openPeople((c) => {
      c.data.tasks = { inbox: [task("A", { assignees: ["sam"] }), task("B", { assignees: ["sam"] }), task("C", { assignees: ["mia"] })] };
    });
    await user.click(await within(section).findByRole("button", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) }));
    const ask = within(section).getByRole("group", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) });
    expect(ask).toHaveTextContent("Remove Sam Meier? 2 open tasks are assigned to them and keep the assignment.");
    await user.click(within(ask).getByRole("button", { name: en["settings.people.cancel"] }));
    expect(core.data.collaborators).toHaveLength(1);
    await user.click(within(section).getByRole("button", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) }));
    await user.click(within(within(section).getByRole("group", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) })).getByRole("button", { name: en["settings.people.remove"] }));
    expect(await within(section).findByText(en["settings.people.none"])).toBeInTheDocument();
    expect(core.data.collaborators).toEqual([]);
  });

  it("says a file it can't read, never offers to add to it, and starts a new list on request", async () => {
    const { section, user } = await openPeople((c) => {
      c.data.membersDamaged = { [VAULT.id]: "not JSON" };
    });
    expect(await within(section).findByText(en["settings.people.damaged"])).toBeInTheDocument();
    expect(within(section).queryByRole("form", { name: en["settings.people.add"] })).toBeNull();
    await user.click(within(section).getByRole("button", { name: en["settings.people.startOver"] }));
    expect(await within(section).findByRole("status")).toHaveTextContent(say("settings.people.setAside", { path: ".allmend/members.json.damaged-20261201T100000Z" }));
    expect(await within(section).findByRole("form", { name: en["settings.people.add"] })).toBeInTheDocument();
  });
});

describe("R-3.6.123, R-3.10.46: Settings → People says what the core refused", () => {
  const rename = async (to: string, prepare: (core: FakeCore) => void) => {
    const opened = await openPeople(prepare);
    const { section, user } = opened;
    await user.click(await within(section).findByRole("button", { name: say("settings.people.renameLabel", { name: "Sam Meier" }) }));
    const field = within(section).getByLabelText(say("settings.people.newName", { handle: "@sam" }));
    await user.clear(field);
    await user.type(field, `${to}{Enter}`);
    return { ...opened, field };
  };

  it("says a name the core refuses at the field, and keeps the old one", async () => {
    const { core, section, field } = await rename("x".repeat(65), (c) => {
      c.failNext("setPerson", new CoreError("invalid", "too long", "name"));
    });
    expect(await within(section).findByRole("alert")).toHaveTextContent(en["settings.people.invalidName"]);
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(core.data.collaborators).toEqual([{ vault: VAULT.id, handle: "sam", name: "Sam Meier" }]);
  });

  it("says any other refusal of a rename in the app's words", async () => {
    const { section, field } = await rename("Sam M.", (c) => {
      c.failNext("setPerson", new CoreError("invalid", "detail", undefined, { kind: "damagedMembersFile" }));
    });
    expect(await within(section).findByText(en["error.damagedMembersFile"])).toBeInTheDocument();
    expect(field).toHaveAttribute("aria-invalid", "false");
  });

  it("reports a failed removal and keeps the row", async () => {
    const { core, section, user } = await openPeople((c) => {
      c.failNext("removePerson", new CoreError("io", "disk"));
    });
    await user.click(await within(section).findByRole("button", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) }));
    await user.click(within(within(section).getByRole("group", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) })).getByRole("button", { name: en["settings.people.remove"] }));
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(within(section).getByText("Sam Meier")).toBeInTheDocument();
    expect(core.data.collaborators).toHaveLength(1);
  });

  it("reports a failed \"Start a new list\" and still offers it", async () => {
    const { section, user } = await openPeople((c) => {
      c.data.membersDamaged = { [VAULT.id]: "not JSON" };
      c.failNext("setAsideMembersFile", new CoreError("io", "disk"));
    });
    await user.click(await within(section).findByRole("button", { name: en["settings.people.startOver"] }));
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: en["settings.people.startOver"] })).toBeInTheDocument();
    expect(within(section).queryByRole("form", { name: en["settings.people.add"] })).toBeNull();
  });
});

describe("R-3.6.123: Settings → People in a vault on a sync server", () => {
  const member = (handle: string, role: string, name: string | null = null): Person => ({
    vault: VAULT.id,
    handle,
    name,
    kind: "person",
    sources: ["member"],
    role,
    former: false,
    color: null,
    open_tasks: 0,
  });

  it("lists the members read-only with their roles, then the collaborators left from before", async () => {
    const { section, user, core } = await openPeople((c) => {
      c.data.synced = [VAULT.id];
      c.data.members = [member("sam", "owner"), member("kim", "viewer", "Kim Lund")];
      c.data.membersAsOf = { [VAULT.id]: "2026-12-01T10:00:00Z" };
    });
    expect(await within(section).findByText("Kim Lund")).toBeInTheDocument();
    expect(within(section).getByText("@kim · Viewer")).toBeInTheDocument();
    expect(within(section).getByText(/^Members as of /)).toBeInTheDocument();
    expect(within(section).queryByRole("form", { name: en["settings.people.add"] })).toBeNull();
    expect(within(section).queryByRole("button", { name: say("settings.people.renameLabel", { name: "Kim Lund" }) })).toBeNull();
    // The leftover collaborator: listed under "Not members", removable, never renamed (R-3.1.82).
    expect(within(section).getByRole("heading", { name: en["settings.people.notMembers"] })).toBeInTheDocument();
    expect(within(section).queryByRole("button", { name: say("settings.people.renameLabel", { name: "Sam Meier" }) })).toBeNull();
    await user.click(within(section).getByRole("button", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) }));
    await user.click(within(within(section).getByRole("group", { name: say("settings.people.removeLabel", { name: "Sam Meier" }) })).getByRole("button", { name: en["settings.people.remove"] }));
    await waitFor(() => {
      expect(within(section).queryByRole("heading", { name: en["settings.people.notMembers"] })).toBeNull();
    });
    expect(core.data.collaborators).toEqual([]);
  });

  // Regression (task open-vaults-and-unknown-projects/06, found by invites.e2e.ts): after an
  // Upload the section still showed a local vault's collaborators, as no file changed.
  it("follows the vault onto a server: its members, no longer Add a collaborator", async () => {
    const { section, core } = await openPeople((c) => {
      c.data.collaborators = [];
    });
    expect(await within(section).findByRole("form", { name: en["settings.people.add"] })).toBeInTheDocument();
    core.data.synced = [VAULT.id];
    act(() => {
      core.emit({ kind: "syncStatus", vault: VAULT.id, status: { state: "synced" } });
    });
    expect(await within(section).findByText(en["settings.people.membersLater"])).toBeInTheDocument();
    expect(within(section).queryByRole("form", { name: en["settings.people.add"] })).toBeNull();
  });

  it("says the members come at the next sync when none are cached yet", async () => {
    const { section } = await openPeople((c) => {
      c.data.synced = [VAULT.id];
      c.data.collaborators = [];
    });
    expect(await within(section).findByText(en["settings.people.membersLater"])).toBeInTheDocument();
  });
});
