// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.122: the assignee combobox in the task detail panel, the capture `@` picker's names, and
// the "Assigned to" filter's labels, over the core's people list (R-3.10.45).
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { Op, Person } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { agentOf, VAULT, type FakeCore } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const lastOps = (core: FakeCore): readonly Op[] => core.applied.at(-1)?.ops ?? [];
const added = (core: FakeCore) => {
  const op = lastOps(core)[0];
  return op?.kind === "update_task" ? op.changes : null;
};

/** The demo's people: Sam Meier (a collaborator), Claude Code (an agent), mia (in use only). */
function people(core: FakeCore) {
  core.data.collaborators = [{ vault: VAULT.id, handle: "sam", name: "Sam Meier" }];
  core.data.agents = [agentOf("claude", { label: "Claude Code", configured: true, color: "orange" })];
  core.data.assignees = ["sam", "mia"];
}

async function panelFor(title: string, prepare: (core: FakeCore) => void = people) {
  window.location.hash = "#/today";
  const core = createDemoCore({ conflicts: false });
  prepare(core);
  renderApp({ core });
  await waitFor(() => {
    expect(document.querySelector(".tasks__bar")).not.toBeNull();
  });
  await userEvent.click(screen.getByRole("button", { name: say("task.openDetails", { title }) }));
  const panel = await screen.findByRole("complementary", { name: title });
  const field = within(panel).getByRole("combobox", { name: en["detail.assignees"] });
  return { core, panel, field, user: userEvent.setup() };
}

/** The combobox's listbox, by its `aria-controls`, shown or not. */
const listOf = (panel: HTMLElement) => {
  const list = present(document.getElementById(within(panel).getByRole("combobox", { name: en["detail.assignees"] }).getAttribute("aria-controls") ?? ""));
  expect(list).toHaveAttribute("role", "listbox");
  expect(list).toHaveAttribute("aria-label", en["people.list"]);
  return list;
};
const optionNames = (panel: HTMLElement) => within(listOf(panel)).queryAllByRole("option").map((o) => o.textContent);

describe("R-3.6.122: the assignee combobox", () => {
  it("is a WAI-ARIA combobox: closed until asked, opened by Down, Down and Up move, Escape closes then clears", async () => {
    // "Water the plants" is assigned to nobody.
    const { panel, field, user } = await panelFor("Water the plants");
    expect(field).toHaveAttribute("aria-expanded", "false");
    expect(field).toHaveAttribute("aria-autocomplete", "list");
    const list = listOf(panel);
    expect(field).toHaveAttribute("aria-controls", list.id);
    field.focus();
    await user.keyboard("{ArrowDown}");
    expect(field).toHaveAttribute("aria-expanded", "true");
    // Everyone, before anything is typed: people, then agents, then handles in use only; each
    // name with its handle under it (a separate line, not part of its accessible name).
    expect(optionNames(panel)).toEqual(["Sam Meier@sam", "Claude Code (agent)@agent:claude", "@mia"]);
    const options = within(listOf(panel)).getAllByRole("option");
    expect(field).toHaveAttribute("aria-activedescendant", present(options[0]).id);
    await user.keyboard("{ArrowDown}");
    expect(field).toHaveAttribute("aria-activedescendant", present(options[1]).id);
    expect(options[1]).toHaveAttribute("aria-selected", "true");
    // The agent mark is no cue on its own: the option's name says "agent".
    expect(options[1]).toHaveAccessibleName("Claude Code (agent)");
    await user.keyboard("{ArrowUp}");
    expect(field).toHaveAttribute("aria-activedescendant", present(options[0]).id);
    await user.type(field, "x");
    await user.keyboard("{Escape}");
    expect(field).toHaveAttribute("aria-expanded", "false");
    expect(field).toHaveValue("x");
    await user.keyboard("{Escape}");
    expect(field).toHaveValue("");
  });

  it("assigns an agent by typing part of its name: the task gets @assign(agent:claude)", async () => {
    const { core, panel, field, user } = await panelFor("Water the plants");
    await user.type(field, "cla");
    expect(optionNames(panel)[0]).toBe("Claude Code (agent)@agent:claude");
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(added(core)).toEqual([{ kind: "add", key: "assign", value: "agent:claude" }]);
    });
    expect(field).toHaveValue("");
  });

  it("leaves out whoever is assigned already, and finds a person by name, ignoring accents", async () => {
    const { panel, field, user } = await panelFor("Call Bob about the invoice");
    // That task is Sam's already.
    await user.click(field);
    expect(optionNames(panel)).toEqual(["Claude Code (agent)@agent:claude", "@mia"]);
    await user.type(field, "MÍA");
    expect(optionNames(panel)[0]).toBe("@mia");
  });

  it("adds a typed name as a collaborator, with the handle the core gives, and assigns it", async () => {
    const { core, panel, field, user } = await panelFor("Water the plants");
    await user.type(field, "Lee Chen");
    await waitFor(() => {
      expect(optionNames(panel)).toEqual([say("people.option.add", { name: "Lee Chen", handle: "@lee-chen" })]);
    });
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(added(core)).toEqual([{ kind: "add", key: "assign", value: "lee-chen" }]);
    });
    expect(core.data.collaborators.at(-1)).toEqual({ vault: VAULT.id, handle: "lee-chen", name: "Lee Chen" });
  });

  it("assigns a handle on no list as written, without adding anyone", async () => {
    const { core, panel, field, user } = await panelFor("Water the plants");
    await user.type(field, "kim");
    await waitFor(() => {
      expect(optionNames(panel)).toEqual([say("people.option.assign", { handle: "@kim" }), say("people.option.add", { name: "kim", handle: "@kim" })]);
    });
    await user.click(within(listOf(panel)).getByRole("option", { name: say("people.option.assign", { handle: "@kim" }) }));
    await waitFor(() => {
      expect(added(core)).toEqual([{ kind: "add", key: "assign", value: "kim" }]);
    });
    expect(core.data.collaborators.map((c) => c.handle)).toEqual(["sam"]);
  });

  it("R-3.1.82: offers no collaborator when the collaborators file can't be read", async () => {
    const { panel, field, user } = await panelFor("Water the plants", (core) => {
      people(core);
      core.data.membersDamaged = { [VAULT.id]: "not JSON" };
    });
    await user.type(field, "kim");
    await waitFor(() => {
      expect(optionNames(panel)).toEqual([say("people.option.assign", { handle: "@kim" })]);
    });
  });

  it("says why adding a collaborator failed, and assigns nobody", async () => {
    const { core, panel, field, user } = await panelFor("Water the plants");
    core.failNext("addPerson", new CoreError("invalid", "detail", undefined, { kind: "damagedMembersFile" }));
    await user.type(field, "Lee Chen");
    await waitFor(() => {
      expect(optionNames(panel)).toEqual([say("people.option.add", { name: "Lee Chen", handle: "@lee-chen" })]);
    });
    const applied = core.applied.length;
    await user.keyboard("{Enter}");
    expect(await within(panel).findByText(en["error.damagedMembersFile"])).toBeInTheDocument();
    expect(core.applied.length).toBe(applied);
    expect(core.data.collaborators.map((c) => c.handle)).toEqual(["sam"]);
  });

  it("in a synced vault: members, a former member marked, and \"Assign anyway\" instead of adding", async () => {
    const member: Person = { vault: VAULT.id, handle: "sam", name: null, kind: "person", sources: ["member"], role: "editor", former: false, color: null, open_tasks: 1 };
    const { panel, field, user } = await panelFor("Water the plants", (core) => {
      core.data.synced = [VAULT.id];
      core.data.members = [member];
      core.data.assignees = ["sam", "old"];
    });
    await user.click(field);
    expect(optionNames(panel)).toEqual(["@sam", say("people.option.former", { handle: "@old" })]);
    await user.type(field, "kim");
    await waitFor(() => {
      expect(optionNames(panel)).toEqual([say("people.option.assignAnyway", { handle: "@kim" })]);
    });
    // Nothing the format can't hold is offered.
    await user.clear(field);
    await user.type(field, "x)");
    expect(optionNames(panel)).toEqual([]);
    expect(within(panel).getByText(say("people.noMatch", { text: "x)" }))).toBeInTheDocument();
  });
});

describe("R-3.6.122, R-3.6.18: the capture `@` picker lists the people list with names", () => {
  it("offers Claude Code by name and writes @agent:claude, which the core reads as an assignee (R-3.7.9)", async () => {
    window.location.hash = "#/inbox";
    const core = createDemoCore({ conflicts: false });
    people(core);
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["addTask.open"] }));
    const input = screen.getByRole("combobox", { name: en["addTask.label"] });
    await userEvent.type(input, "Draft shortlist @cla");
    const picker = await screen.findByRole("listbox", { name: en["capture.pickAssignee"] });
    await userEvent.click(within(picker).getByRole("button", { name: "Claude Code (agent) · @agent:claude" }));
    expect(input).toHaveValue("Draft shortlist @agent:claude ");
    await userEvent.type(input, "{Enter}");
    await waitFor(() => {
      expect(core.captured.at(-1)?.text.trim()).toBe("Draft shortlist @agent:claude");
    });
  });
});

describe("R-3.6.68, R-3.6.122: the Assigned to filter names people as the list does", () => {
  it("shows display names, agents as agents, a handle without a name as written, a former member marked", async () => {
    window.location.hash = "#/inbox";
    const core = createDemoCore({ conflicts: false });
    people(core);
    core.data.assignees = ["agent:claude", "mia", "sam"];
    renderApp({ core });
    const select = await screen.findByRole("combobox", { name: en["tasks.assign.label"] });
    await waitFor(() => {
      expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual([en["tasks.assign.anyone"], en["tasks.assign.none"], "Claude Code (agent)", "mia", "Sam Meier"]);
    });
    // The value is still the handle the core filters by.
    await userEvent.selectOptions(select, "Sam Meier");
    await waitFor(() => {
      expect(core.queried.at(-1)?.assign).toEqual({ handle: "sam" });
    });
  });
});
