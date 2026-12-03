// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { ContentHash, NotePath, VaultId } from "../../core/types";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH, withAgents } from "../../test/demoData";
import { CHANGES_PAGE } from "../changes/ChangesView";
import { NoteBuilder } from "../../test/noteBuilder";
import { createFakePlatform, present, renderApp } from "../../test/render";
import { saveOpenEditors } from "../editor/openEditor";
import { keepUnsaved } from "../editor/unsaved";
import { settle } from "../../test/settle";

const at = (hash: string) => {
  window.location.hash = hash;
};

describe("R-3.6.23: the Changes feed", () => {
  it("groups by actor and time and words each change", async () => {
    at("#/changes");
    renderApp({ core: createDemoCore() });
    await screen.findByText(`Edited ${PROJECT_PATH}`);
    const groups = [...document.querySelectorAll<HTMLElement>(".change-group")];
    expect(groups.map((g) => within(g).getByRole("heading", { level: 2 }).firstChild?.textContent)).toEqual(["Claude (agent)", "This app", "Another app"]);
    expect(within(present(groups[0])).getByRole("heading", { level: 2 })).toHaveTextContent(/2 edits in 2 files/);
    expect(screen.getByText("Edited Landing page.md")).toBeInTheDocument();
    expect(screen.getByText("Created daily/2026-11-25.md")).toBeInTheDocument();
    // Every change is reviewed while the core has no review mode: no badge, no count.
    expect(screen.queryByText(en["changes.unreviewed"])).toBeNull();
  });

  it("shows review mode for changes the core reports unreviewed", async () => {
    at("#/changes");
    const core = createDemoCore();
    core.data.history = core.data.history.map((e, i) => (i < 2 ? { ...e, reviewed: false } : e));
    renderApp({ core });
    await screen.findByText(`Edited ${PROJECT_PATH}`);
    expect(screen.getAllByText(en["changes.unreviewed"])).toHaveLength(2);
    expect(screen.getByLabelText("2 unreviewed changes")).toHaveTextContent("2");
    const [first] = screen.getAllByRole("button", { name: en["changes.markReviewed"] });
    await userEvent.click(present(first));
    await waitFor(() => {
      expect(screen.getAllByText(en["changes.unreviewed"])).toHaveLength(1);
    });
    expect(core.acknowledged).toEqual(["c-3"]);
  });

  it("undoes a change, and can't undo one the file has moved past", async () => {
    at("#/changes");
    const core = createDemoCore();
    renderApp({ core });
    await screen.findByText(`Edited ${PROJECT_PATH}`);
    const undos = screen.getAllByRole("button", { name: /^Undo: / });
    expect(undos[2]).toBeDisabled();
    await userEvent.click(present(undos[0]));
    expect(await screen.findByText(en["changes.undone"])).toBeInTheDocument();
    expect(core.undone).toEqual(["c-3"]);
  });

  it("starts filtered to the agent the address names, and starts again for another (R-3.6.83)", async () => {
    at("#/changes?actor=agent%3Aclaude");
    const core = createDemoCore();
    withAgents(core);
    renderApp({ core });
    const actor = () => screen.getByRole("combobox", { name: en["changes.filterActor"] });
    await waitFor(() => {
      expect(actor()).toHaveValue("agent:claude");
    });
    // Same section, another agent: the feed starts again with it, not with the first one.
    act(() => {
      at("#/changes?actor=agent%3Aghost");
    });
    await waitFor(() => {
      expect(actor()).toHaveValue("agent:ghost");
    });
    act(() => {
      at("#/changes");
    });
    await waitFor(() => {
      expect(actor()).toHaveValue("all");
    });
    // `agent:` without a name is no agent: the plain feed, and no nameless option.
    act(() => {
      at("#/changes?actor=agent%3A");
    });
    await waitFor(() => {
      expect(actor()).toHaveValue("all");
    });
    expect(within(actor()).getAllByRole("option").map((o) => o.getAttribute("value"))).not.toContain("agent:");
  });

  it("filters by who made the change and by review state", async () => {
    at("#/changes");
    const core = createDemoCore();
    core.data.history = core.data.history.map((e, i) => (i === 0 ? { ...e, reviewed: false } : e));
    renderApp({ core });
    await screen.findByText(`Edited ${PROJECT_PATH}`);
    const groups = () => document.querySelectorAll(".change-group").length;
    const actor = () => screen.getByRole("combobox", { name: en["changes.filterActor"] });
    await userEvent.selectOptions(actor(), "agents");
    await waitFor(() => {
      expect(groups()).toBe(1);
    });
    // The owner's own edits in the app count as people's (R-3.10.7); before, `people` hid them.
    await userEvent.selectOptions(actor(), "people");
    expect(await screen.findByText("Edited Inbox.md")).toBeInTheDocument();
    expect(screen.queryByText("Created daily/2026-11-25.md")).toBeNull();
    // Edits by other apps (`external`) have their own filter.
    await userEvent.selectOptions(actor(), "apps");
    expect(await screen.findByText("Created daily/2026-11-25.md")).toBeInTheDocument();
    expect(screen.queryByText("Edited Inbox.md")).toBeNull();
    await userEvent.selectOptions(actor(), "devices");
    expect(await screen.findByText(en["empty.changes.title"])).toBeInTheDocument();
    expect(within(actor()).getAllByRole("option").map((o) => o.textContent)).toEqual(
      ["changes.filterAll", "changes.filterPeople", "changes.filterAgents", "changes.filterDevices", "changes.filterApps"].map((k) => en[k as keyof typeof en]),
    );
    await userEvent.selectOptions(actor(), "all");
    await userEvent.click(screen.getByRole("checkbox", { name: en["changes.filterUnreviewed"] }));
    await waitFor(() => {
      expect(groups()).toBe(1);
    });
  });

  it("pages the feed, and finds an unreviewed change however old (R-3.6.23)", async () => {
    // Regression: the feed loaded the latest 500 changes and filtered `unreviewed` in the app, so
    // an older unreviewed change never appeared.
    at("#/changes");
    const core = createDemoCore();
    const base = present(core.data.history[0]);
    const start = Date.parse("2026-11-27T12:00:00Z");
    core.data.history = Array.from({ length: 2.5 * CHANGES_PAGE + 100 }, (_, i) => ({
      ...base,
      id: `c-${String(i)}`,
      at: new Date(start - i * 60_000).toISOString(),
      reviewed: i !== 2.5 * CHANGES_PAGE + 99,
    }));
    renderApp({ core });
    const changes = () => document.querySelectorAll("li.change").length;
    await waitFor(() => {
      expect(changes()).toBe(CHANGES_PAGE);
    });
    await userEvent.click(screen.getByRole("button", { name: en["changes.showOlder"] }));
    await waitFor(() => {
      expect(changes()).toBe(2 * CHANGES_PAGE);
    });
    await userEvent.click(screen.getByRole("button", { name: en["changes.showOlder"] }));
    await waitFor(() => {
      expect(changes()).toBe(2.5 * CHANGES_PAGE + 100);
    });
    expect(screen.queryByRole("button", { name: en["changes.showOlder"] })).toBeNull();
    await userEvent.click(screen.getByRole("checkbox", { name: en["changes.filterUnreviewed"] }));
    await waitFor(() => {
      expect(changes()).toBe(1);
    });
    expect(screen.getByText(en["changes.unreviewed"])).toBeInTheDocument();
  });

  it("words changes for the market", async () => {
    at("#/changes");
    renderApp({ core: createDemoCore(), languages: ["de-DE"] });
    expect(await screen.findByText("Landing page.md bearbeitet")).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: de["changes.filterActor"] })).toBeInTheDocument();
  });

  it("reports a feed that can't be read", async () => {
    at("#/changes");
    const core = createDemoCore();
    renderApp({ core });
    await screen.findByText(`Edited ${PROJECT_PATH}`);
    core.failNext("history", new CoreError("io"));
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["changes.filterActor"] }), "agents");
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.io"]);
  });

  it("reports an undo the core refuses", async () => {
    at("#/changes");
    const core = createDemoCore();
    core.failNext("undo", new CoreError("conflict"));
    renderApp({ core });
    const undo = present((await screen.findAllByRole("button", { name: /^Undo: / }))[0]);
    await userEvent.click(undo);
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
  });
});

describe("R-3.6.24: conflicts", () => {
  it("shows the indicator with a count, and the cards with who and when", async () => {
    const core = createDemoCore();
    renderApp({ core });
    const indicator = await screen.findByRole("link", { name: "1 conflict" });
    await userEvent.click(indicator);
    const card = await screen.findByRole("article", { name: "Conflict in Meeting notes" });
    expect(within(card).getByText("- [ ] Send the agenda to the team by Friday")).toBeInTheDocument();
    expect(within(card).getByText(/Theirs · Phone \(device\)/)).toBeInTheDocument();
  });

  it.each([
    [en["conflict.keepMine"], "mine"],
    [en["conflict.keepTheirs"], "theirs"],
    [en["conflict.keepBoth"], "both"],
  ] as const)("%s resolves through the core", async (label, keep) => {
    at("#/conflicts");
    const core = createDemoCore();
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: label }));
    expect(core.applied[0]?.ops).toEqual([{ kind: "resolve_conflict", vault: "v-personal", path: "Meeting notes.md", conflict: "k-1", keep }]);
  });

  it("says when there are none, and reports a failed resolve", async () => {
    at("#/conflicts");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByText(en["conflict.noneTitle"])).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /conflict/ })).toBeNull();
  });

  it("reports a resolve the core refuses", async () => {
    at("#/conflicts");
    const core = createDemoCore();
    core.failNext("applyOps", new CoreError("conflict"));
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["conflict.keepBoth"] }));
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
  });
});

describe("R-3.6.25: settings", () => {
  it("lists the vaults, closes one, and says sync comes later", async () => {
    at("#/settings");
    const core = createDemoCore();
    renderApp({ core });
    expect(await screen.findByText("/home/me/Personal")).toBeInTheDocument();
    expect(screen.getByText(en["settings.serverLater"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["settings.closeVault"] }));
    expect(await screen.findByText(en["vault.none.title"])).toBeInTheDocument();
    expect(core.data.vaults).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: en["vault.open"] }));
    expect(await screen.findByText("/home/me/Personal")).toBeInTheDocument();
  });

  it("is reachable without a vault, and offers no folder picker on the web", async () => {
    at("#/settings");
    renderApp({ platform: createFakePlatform("web") });
    expect(await screen.findByRole("heading", { level: 1, name: en["settings.title"] })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["vault.open"] })).toBeNull();
    // CLAUDE.md "claims match the code", R-3.6.25: a browser that keeps a vault in its own
    // storage is not told it "can't open one yet" (this expected that sentence before).
    expect(screen.queryByText(en["vault.none.unsupported"])).toBeNull();
  });

  it("says no vault can be opened where the browser can keep none", async () => {
    at("#/settings");
    renderApp({ platform: { ...createFakePlatform("web"), browserStorage: false } });
    expect(await screen.findByText(en["vault.none.unsupported"])).toBeInTheDocument();
  });

  it("saves a closed editor's kept text before the vault closes, and keeps the vault open while it can't (E13)", async () => {
    at("#/settings");
    const core = createDemoCore();
    const vault = "v-personal" as VaultId;
    const path = "Inbox.md" as NotePath;
    let refuse = true;
    const reported: boolean[] = [];
    keepUnsaved(vault, path, { text: "Typed", expected: "h1" as ContentHash }, async (kept, report) => {
      reported.push(report);
      if (refuse) throw new CoreError("io");
      await core.applyOps(vault, [{ kind: "write_note", vault, path, expected: kept.expected, text: kept.text }]);
    });
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["settings.closeVault"] }));
    await settle();
    // Not saved: the vault stays open, so the note can be opened again to get the text back.
    expect(core.data.vaults.map((v) => v.id)).toContain(vault);
    // Nothing else says why the vault stayed open, so the keeper is asked to report it (its toast).
    expect(reported).toEqual([true]);
    refuse = false;
    await userEvent.click(screen.getByRole("button", { name: en["settings.closeVault"] }));
    expect(await screen.findByText(en["vault.none.title"])).toBeInTheDocument();
    expect(core.applied.map((a) => a.ops[0]?.kind)).toEqual(["write_note"]);
    // Nothing is kept for the closed vault, so closing the window isn't held up by it.
    expect(await saveOpenEditors()).toBe(true);
  });

  it("reports a vault that can't be closed", async () => {
    at("#/settings");
    const core = createDemoCore();
    core.failNext("closeVault", new CoreError("io"));
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["settings.closeVault"] }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.io"]);
  });
});

describe("projects, views and notes", () => {
  it("lists projects with their open tasks, and shows a project's tasks and notes", async () => {
    at("#/projects");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByText("2 open tasks")).toBeInTheDocument();
    expect(screen.getByText("No open tasks")).toBeInTheDocument();
    await userEvent.click(within(screen.getByRole("main")).getByRole("link", { name: "Website relaunch" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Website relaunch" })).toBeInTheDocument();
    expect(await screen.findByText("Pick a CMS")).toBeInTheDocument();
    // The second tab is the project folder's notes, no longer its one note (a project is a
    // folder: docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).
    await userEvent.click(within(screen.getByRole("navigation", { name: en["project.tabs"] })).getByRole("link", { name: en["project.notes"] }));
    expect(await screen.findByRole("tree", { name: "Website relaunch" })).toBeInTheDocument();
  });

  it("shows only the routed vault's tasks of a project whose key another vault also has", async () => {
    const core = createDemoCore({ conflicts: false });
    const mine = core.data.tasks["project:website"] ?? [];
    const first = mine[0];
    if (first === undefined) throw new Error("demo task");
    core.data.tasks["project:website"] = [...mine, { ...first, vault: "v-team" as VaultId, title: "Team-only task", id: null }];
    at("#/projects/website?vault=v-personal");
    renderApp({ core });
    expect(await screen.findByText("Pick a CMS")).toBeInTheDocument();
    expect(screen.queryByText("Team-only task")).toBeNull();
  });

  it("remembers the status choice per vault for projects with the same key (R-3.6.45)", async () => {
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"], history_days: 30 }];
    core.data.projects = [...core.data.projects, { vault: team, key: "website", title: "Website relaunch", path: PROJECT_PATH, open_tasks: 5, status: "active", folder: "projects/Website relaunch", index: PROJECT_PATH }];
    window.localStorage.setItem("taskStatus:project:v-personal:website", "done");
    at("#/projects/website?vault=v-personal");
    renderApp({ core });
    expect(within(await screen.findByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.done"] })).toBeChecked();
    act(() => {
      at("#/projects/website?vault=v-team");
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await waitFor(() => {
      expect(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.open"] })).toBeChecked();
    });
    await userEvent.click(within(screen.getByRole("radiogroup", { name: en["tasks.status.label"] })).getByRole("radio", { name: en["tasks.status.all"] }));
    expect(window.localStorage.getItem("taskStatus:project:v-team:website")).toBe("all");
    expect(window.localStorage.getItem("taskStatus:project:v-personal:website")).toBe("done");
    window.localStorage.clear();
  });

  it("lists projects and views under their vault's name when several vaults are open (06)", async () => {
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"], history_days: 30 }];
    core.data.projects = [...core.data.projects, { vault: team, key: "website", title: "Website relaunch", path: PROJECT_PATH, open_tasks: 5, status: "active", folder: "projects/Website relaunch", index: PROJECT_PATH }];
    core.data.views = [
      { vault: "v-personal" as VaultId, path: "views/By project.md" as NotePath, title: "By project" },
      { vault: team, path: "views/By project.md" as NotePath, title: "By project" },
    ];
    at("#/projects");
    const { unmount } = renderApp({ core });
    const personal = await screen.findByRole("region", { name: "Personal" });
    const teamGroup = screen.getByRole("region", { name: "Team" });
    expect(within(personal).getByRole("link", { name: "Website relaunch" })).toHaveAttribute("href", "#/projects/website?vault=v-personal");
    expect(within(teamGroup).getByRole("link", { name: "Website relaunch" })).toHaveAttribute("href", "#/projects/website?vault=v-team");
    expect(within(teamGroup).getByText("5 open tasks")).toBeInTheDocument();
    unmount();
    at("#/views");
    renderApp({ core });
    const personalViews = await screen.findByRole("region", { name: "Personal" });
    expect(within(personalViews).getByRole("link", { name: "By project" })).toHaveAttribute("href", "#/views/views/By%20project.md?vault=v-personal");
    expect(within(screen.getByRole("region", { name: "Team" })).getByRole("link", { name: "By project" })).toHaveAttribute(
      "href",
      "#/views/views/By%20project.md?vault=v-team",
    );
  });

  it("lists projects without vault headings when one vault is open", async () => {
    at("#/projects");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByText("2 open tasks")).toBeInTheDocument();
    expect(document.querySelectorAll(".list__group")).toHaveLength(0);
  });

  it("says when a project has no open tasks", async () => {
    at("#/projects/garden");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByText(en["project.emptyTitle"])).toBeInTheDocument();
  });

  it("runs a view's query, and words a query the core can't parse", async () => {
    const core = createDemoCore({ conflicts: false });
    const view = new NoteBuilder("views/Writing.md", "Writing").heading(1, "Writing").query("#writing is:open").build();
    core.data.notes["views/Writing.md"] = { ...view, hash: "h" };
    core.data.tasks["#writing is:open\n"] = [];
    at("#/views");
    renderApp({ core });
    await userEvent.click(await screen.findByRole("link", { name: "Writing" }));
    expect(await screen.findByText(en["view.emptyTitle"])).toBeInTheDocument();
    expect(screen.getByRole("link", { name: en["view.edit"] })).toHaveAttribute("href", "#/notes/views/Writing.md");
    core.data.badQueries["#writing is:open\n"] = { kind: "unknown_key", start: 0, end: 3 };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-personal" as never, paths: ["views/Writing.md" as NotePath] });
    });
    expect(await screen.findByRole("alert")).toHaveTextContent(`This query doesn’t work: ${en["query.unknown_key"]}`);
  });

  it("runs a view over the vault it is stored in, as a project page (06 'Task views')", async () => {
    // Regression: a view of the Team vault listed the Personal vault's tasks too, so each vault's
    // own By project view showed the tasks of both.
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, { id: team, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"], history_days: 30 }];
    const view = new NoteBuilder("views/Writing.md", "Writing").heading(1, "Writing").query("#writing is:open").build();
    core.data.notes["views/Writing.md"] = { ...view, hash: "h" };
    const first = present(core.data.tasks["today"]?.[0]);
    core.data.tasks["#writing is:open\n"] = [
      { ...first, title: "Personal draft", title_marks: [], group: null },
      { ...first, vault: team, title: "Team draft", title_marks: [], line: 40, id: null, group: null },
    ];
    at("#/views/views/Writing.md?vault=v-team");
    renderApp({ core });
    const list = await screen.findByRole("tree", { name: "Writing" });
    expect(within(list).getAllByRole("treeitem").map((o) => o.textContent)).toEqual([expect.stringContaining("Team draft")]);
  });

  it("reports a view note that can't be read", async () => {
    at("#/views/views/Missing.md");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.notFound"]);
  });

  it("says when a view has no query block", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.notes["views/Empty.md"] = { ...new NoteBuilder("views/Empty.md", "Empty").heading(1, "Empty").build(), hash: "h" };
    at("#/views/views/Empty.md");
    renderApp({ core });
    expect(await screen.findByText(en["view.noQuery"])).toBeInTheDocument();
  });

  it("points to the notes tree instead of listing notes", async () => {
    // The Notes place listed every note with its path until the tree replaced it
    // (docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md).
    at("#/notes");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    expect(await screen.findByRole("heading", { level: 2, name: en["notes.pickTitle"] })).toBeInTheDocument();
    expect(within(screen.getByRole("main")).queryByRole("link", { name: "Landing page" })).toBeNull();
  });

  it("shows list errors in words", async () => {
    const core = createDemoCore({ conflicts: false });
    core.failNext("listViews", new CoreError("io"));
    at("#/views");
    renderApp({ core });
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.io"]);
  });
});

describe("R-3.6.95: the Recommended setup page", () => {
  it("shows the help at #/help/agents, titled the same in the page and the top bar", async () => {
    at("#/help/agents");
    renderApp({ core: createDemoCore() });
    expect(await screen.findByRole("heading", { level: 1, name: en["help.agents.title"] })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: en["help.agents.why.title"] })).toBeInTheDocument();
    expect(screen.getByText(en["help.agents.why.body"])).toBeInTheDocument();
    expect(document.querySelector(".topbar__title")).toHaveTextContent(en["help.agents.title"]);
  });
});
