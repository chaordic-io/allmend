// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { ContentHash, NotePath, NoteSummary, VaultId } from "../../core/types";
import deCH from "../../i18n/locales/de-CH.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { okResult, VAULT, vaultSummary } from "../../test/fakeCore";
import { folder } from "../../test/fakeFolders";
import { renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { isTemplateNote, isTemplatesFolder, matchTemplates } from "./templates";

// R-3.6.104: the app's template UI (docs/proposals/notes-round.md §3.1), on the core's templates,
// their expansion and the template ops (R-3.10.39).

const MEETING: NoteSummary = { vault: VAULT.id, path: "Meeting notes.md" as NotePath, title: "Meeting" };
const WEEKLY: NoteSummary = { vault: VAULT.id, path: "templates/Weekly review.md" as NotePath, title: "Weekly review" };
const REVIEW: NoteSummary = { vault: VAULT.id, path: "templates/Café review.md" as NotePath, title: "Café review" };

afterEach(() => {
  window.localStorage.clear();
});

/** The app at `hash` on the demo vault, its templates `templates`. */
async function setup(hash: string, templates: NoteSummary[] = [MEETING, REVIEW, WEEKLY]) {
  window.location.hash = hash;
  const core = createDemoCore({ conflicts: false });
  core.data.templates = templates;
  const view = renderApp({ core });
  // The first loads land inside act.
  await settle();
  return { ...view, core };
}

const opsOf = (core: ReturnType<typeof createDemoCore>, kind: string) => core.applied.flatMap((a) => a.ops.filter((op) => op.kind === kind).map((op) => ({ vault: a.vault, op })));
const optionNames = () => screen.queryAllByRole("option").map((o) => o.querySelector(".palette__hit-title")?.textContent);

describe("R-3.6.104: the template picker", () => {
  it("matches a template's title by every typed word, ignoring case and accents, in the core's order", () => {
    const all = [MEETING, REVIEW, WEEKLY];
    expect(matchTemplates(all, "", "en-US")).toEqual(all);
    expect(matchTemplates(all, "review", "en-US")).toEqual([REVIEW, WEEKLY]);
    expect(matchTemplates(all, "CAFE rev", "en-US")).toEqual([REVIEW]);
    expect(matchTemplates(all, "nothing", "en-US")).toEqual([]);
  });

  it("is a combobox over the templates by title: typing filters, the arrows move round the ends, Escape closes", async () => {
    await setup("#/notes");
    await userEvent.click(await screen.findByRole("button", { name: en["notes.new"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["template.newNote"] }));
    const dialog = await screen.findByRole("dialog", { name: en["template.newNoteCommand"] });
    const field = within(dialog).getByRole("combobox", { name: en["template.search"] });
    expect(field).toHaveFocus();
    expect(within(dialog).getByRole("listbox", { name: en["template.list"] })).toBeInTheDocument();
    await waitFor(() => {
      expect(optionNames()).toEqual(["Meeting", "Café review", "Weekly review"]);
    });
    const selected = () => screen.getAllByRole("option").find((o) => o.getAttribute("aria-selected") === "true");
    expect(field).toHaveAttribute("aria-activedescendant", selected()?.id);
    expect(selected()).toHaveTextContent("Meeting");
    await userEvent.keyboard("{ArrowUp}");
    expect(selected()).toHaveTextContent("Weekly review");
    await userEvent.keyboard("{ArrowDown}");
    expect(selected()).toHaveTextContent("Meeting");
    await userEvent.type(field, "review");
    expect(optionNames()).toEqual(["Café review", "Weekly review"]);
    await userEvent.type(field, " zzz");
    expect(optionNames()).toEqual([]);
    expect(within(dialog).getByText(en["template.noMatch"])).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("says where templates come from when the vault has none", async () => {
    await setup("#/notes", []);
    await userEvent.click(await screen.findByRole("button", { name: en["notes.new"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["template.newNote"] }));
    const dialog = await screen.findByRole("dialog", { name: en["template.newNoteCommand"] });
    expect(await within(dialog).findByText(en["template.none"])).toBeInTheDocument();
    expect(within(dialog).queryAllByRole("option")).toEqual([]);
  });
});

describe("R-3.6.104: New note from template", () => {
  it("in the tree's \"+\": the picker, then the name dialog, then `create_note` with the template, and the note opens", async () => {
    const { core } = await setup("#/notes");
    await userEvent.click(await screen.findByRole("button", { name: en["notes.new"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["template.newNote"] }));
    await screen.findByRole("option", { name: /Weekly review/u });
    await userEvent.type(screen.getByRole("combobox", { name: en["template.search"] }), "weekly{Enter}");
    expect(await screen.findByRole("dialog", { name: "New note in Top level" })).toBeInTheDocument();
    await userEvent.type(screen.getByRole("textbox", { name: en["notes.name"] }), "Week 49{Enter}");
    expect(opsOf(core, "create_note")).toEqual([{ vault: VAULT.id, op: { kind: "create_note", folder: "", name: "Week 49", template: WEEKLY.path } }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Week%2049.md");
    });
    await settle();
  });

  it("in a folder's menu: the note goes in that folder, picked with a click", async () => {
    const { core } = await setup("#/notes");
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    fireEvent.contextMenu(await within(tree).findByRole("treeitem", { name: "Work" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["template.newNote"] }));
    await userEvent.click(await screen.findByRole("option", { name: /Meeting/u }));
    expect(await screen.findByRole("dialog", { name: "New note in Work" })).toBeInTheDocument();
    await userEvent.type(screen.getByRole("textbox", { name: en["notes.name"] }), "Kickoff{Enter}");
    expect(opsOf(core, "create_note").map((o) => o.op)).toEqual([{ kind: "create_note", folder: "Work", name: "Kickoff", template: MEETING.path }]);
    expect(await within(tree).findByRole("treeitem", { name: "Kickoff" })).toHaveAttribute("aria-level", "2");
    await settle();
  });

  it("is a command in the one field that makes the note at the vault's top level", async () => {
    const { core } = await setup("#/today");
    await screen.findByRole("heading", { level: 1, name: en["nav.today"] });
    fireEvent.keyDown(window, { key: "k", code: "KeyK", ctrlKey: true });
    await userEvent.type(await screen.findByRole("combobox", { name: en["palette.title"] }), `>${en["template.newNoteCommand"]}`);
    await userEvent.click(screen.getByRole("option", { name: new RegExp(en["template.newNoteCommand"], "u") }));
    await userEvent.click(await screen.findByRole("option", { name: /Café review/u }));
    await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Le Pain{Enter}");
    await waitFor(() => {
      expect(opsOf(core, "create_note").map((o) => o.op)).toEqual([{ kind: "create_note", folder: "", name: "Le Pain", template: REVIEW.path }]);
    });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Le%20Pain.md");
    });
    await settle();
  });
});

describe("R-3.6.104: Use as daily template", () => {
  it("is offered on a template's row only, and sets `daily_template` with a toast", async () => {
    const { core } = await setup("#/notes");
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    fireEvent.contextMenu(await within(tree).findByRole("treeitem", { name: "Landing page" }));
    expect(screen.queryByRole("menuitem", { name: en["template.useDaily"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: en["template.useDaily"] }));
    await waitFor(() => {
      expect(opsOf(core, "set_daily_template")).toEqual([{ vault: VAULT.id, op: { kind: "set_daily_template", template: MEETING.path } }]);
    });
    expect(await screen.findByText(en["template.dailySet"].replace("{name}", "Meeting"))).toBeInTheDocument();
  });
});

describe("R-3.6.104: Add tasks from template", () => {
  /** Picks `name` from the list's "…" → "Add tasks from template…". */
  const addFrom = async (name: RegExp) => {
    await userEvent.click(await screen.findByRole("button", { name: en["print.listMenu"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["template.addTasks"] }));
    await userEvent.click(await screen.findByRole("option", { name }));
  };

  it("in the Inbox's \"…\": adds the template's tasks to the inbox, with Undo", async () => {
    const { core } = await setup("#/inbox");
    core.result = (ops) => (ops.some((op) => op.kind === "add_tasks_from_template") ? okResult({ changes: ["c-tpl"], change: "c-tpl" }) : okResult());
    await addFrom(/Weekly review/u);
    await waitFor(() => {
      expect(opsOf(core, "add_tasks_from_template")).toEqual([{ vault: VAULT.id, op: { kind: "add_tasks_from_template", template: WEEKLY.path, target: { kind: "inbox" } } }]);
    });
    const toast = await screen.findByText(en["template.tasksAdded"].replace("{name}", "Weekly review"));
    expect(within(toast.parentElement ?? toast).getByRole("button", { name: en["toast.undo"] })).toBeInTheDocument();
  });

  it("in a project's \"…\": adds them to the project", async () => {
    const { core } = await setup("#/projects/website");
    await screen.findByRole("heading", { level: 1, name: "Website relaunch" });
    await addFrom(/Meeting/u);
    await waitFor(() => {
      expect(opsOf(core, "add_tasks_from_template").map((o) => o.op)).toEqual([{ kind: "add_tasks_from_template", template: MEETING.path, target: { kind: "project", key: "website", section: null } }]);
    });
    await settle();
  });

  it("in a project's \"…\" of a second vault: writes to that project's vault", async () => {
    window.location.hash = "#/projects/website?vault=v-team";
    const core = createDemoCore({ conflicts: false });
    const team = "v-team" as VaultId;
    core.data.vaults = [...core.data.vaults, vaultSummary(team, "Team")];
    core.data.projects = [...core.data.projects, { vault: team, key: "website", title: "Website relaunch", path: PROJECT_PATH, open_tasks: 5, status: "active", folder: "projects/Website relaunch", index: PROJECT_PATH }];
    core.data.templates = [{ ...MEETING, vault: team }];
    renderApp({ core });
    await settle();
    await screen.findByRole("heading", { level: 1, name: "Website relaunch" });
    await addFrom(/Meeting/u);
    await waitFor(() => {
      expect(opsOf(core, "add_tasks_from_template")).toEqual([{ vault: team, op: { kind: "add_tasks_from_template", template: MEETING.path, target: { kind: "project", key: "website", section: null } } }]);
    });
    await settle();
  });

  it("says when the template has no tasks, and why any other failure happened", async () => {
    const { core } = await setup("#/inbox");
    core.failNext("applyOps", new CoreError("invalid", "the template `templates/Weekly review.md` has no tasks", "template"));
    await addFrom(/Weekly review/u);
    expect(await screen.findByText(en["template.noTasks"].replace("{name}", "Weekly review"))).toBeInTheDocument();
    core.failNext("applyOps", new CoreError("io"));
    await addFrom(/Weekly review/u);
    expect(await screen.findByText(en["template.addFailed"].replace("{name}", "Weekly review").replace("{reason}", en["error.io"]))).toBeInTheDocument();
  });

  it("is not offered where a list has no one place tasks go (Today)", async () => {
    await setup("#/today");
    await userEvent.click(await screen.findByRole("button", { name: en["print.listMenu"] }));
    expect(screen.queryByRole("menuitem", { name: en["template.addTasks"] })).toBeNull();
    act(() => {
      fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    });
  });
});

describe("R-3.6.146: Add starter templates", () => {
  const STARTERS = ["Meeting notes", "Daily note", "Project brief", "Agent task brief", "Decision record", "Weekly review", "1-1 notes", "Research note"];
  const added = (count: number) => okResult({ files: STARTERS.slice(0, count).map((n) => ({ path: `templates/${n}.md` as NotePath, hash: "h-1" as ContentHash })), changes: STARTERS.slice(0, count).map((_, i) => `c-${String(i)}`), change: `c-${String(count - 1)}` });

  it("is a button on each vault in Settings: writes the missing ones in the app's language, with Undo", async () => {
    const { core } = await setup("#/settings");
    core.result = (ops) => (ops.some((op) => op.kind === "add_starter_templates") ? added(8) : okResult());
    await userEvent.click(await screen.findByRole("button", { name: en["template.addStartersTo"].replace("{vault}", VAULT.name) }));
    await waitFor(() => {
      expect(opsOf(core, "add_starter_templates")).toEqual([{ vault: VAULT.id, op: { kind: "add_starter_templates", locale: "en-US" } }]);
    });
    const toast = await screen.findByText(`Added 8 starter templates to ${VAULT.name}.`);
    await userEvent.click(within(toast.parentElement ?? toast).getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-7", "c-6", "c-5", "c-4", "c-3", "c-2", "c-1", "c-0"]);
    });
  });

  it("says when all of them are there already, and why it failed", async () => {
    const { core } = await setup("#/settings");
    const button = await screen.findByRole("button", { name: en["template.addStartersTo"].replace("{vault}", VAULT.name) });
    expect(button).toHaveTextContent(en["template.addStarters"]);
    await userEvent.click(button);
    expect(await screen.findByText(en["template.startersThere"].replace("{vault}", VAULT.name))).toBeInTheDocument();
    core.failNext("applyOps", new CoreError("io"));
    await userEvent.click(button);
    expect(await screen.findByText(en["template.startersFailed"].replace("{vault}", VAULT.name).replace("{reason}", en["error.io"]))).toBeInTheDocument();
  });

  it("is in the templates folder's row menu only (its name, letter case ignored), in the language the app speaks", async () => {
    window.location.hash = "#/notes";
    const core = createDemoCore({ conflicts: false });
    const [root, ...rest] = core.data.folders;
    if (root === undefined) throw new Error("the demo vault has a root");
    core.data.folders = [{ ...root, folders: [...root.folders, "Templates"] }, ...rest, folder(VAULT.id, "Templates", ["Weekly review"])];
    core.result = (ops) => (ops.some((op) => op.kind === "add_starter_templates") ? added(1) : okResult());
    renderApp({ core, languages: ["de-CH"] });
    await settle();
    const tree = await screen.findByRole("tree", { name: deCH["nav.notes"] });
    fireEvent.contextMenu(await within(tree).findByRole("treeitem", { name: "Work" }));
    expect(screen.queryByRole("menuitem", { name: deCH["template.addStarters"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Templates" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: deCH["template.addStarters"] }));
    await waitFor(() => {
      expect(opsOf(core, "add_starter_templates")).toEqual([{ vault: VAULT.id, op: { kind: "add_starter_templates", locale: "de-CH" } }]);
    });
    expect(await screen.findByText(`Eine Startvorlage wurde zu ${VAULT.name} hinzugefügt.`)).toBeInTheDocument();
  });

  it("knows the templates folder by the vault's setting", () => {
    expect(isTemplatesFolder(VAULT, "templates")).toBe(true);
    expect(isTemplatesFolder(VAULT, "Templates")).toBe(true);
    expect(isTemplatesFolder(VAULT, "templates/sub")).toBe(false);
    expect(isTemplatesFolder({ ...VAULT, templates: "Blueprints/" }, "blueprints")).toBe(true);
    expect(isTemplatesFolder({ ...VAULT, templates: "" }, "")).toBe(false);
  });

  it("knows a template note by the templates folder, at any depth, letter case ignored (R-3.1.75)", () => {
    expect(isTemplateNote(VAULT, "templates/Weekly review.md")).toBe(true);
    expect(isTemplateNote(VAULT, "Templates/sub/1-1.md")).toBe(true);
    expect(isTemplateNote(VAULT, "templates.md")).toBe(false);
    expect(isTemplateNote(VAULT, "templatesX/a.md")).toBe(false);
    expect(isTemplateNote(VAULT, "notes/templates/a.md")).toBe(false);
    expect(isTemplateNote({ ...VAULT, templates: "Blueprints/" }, "blueprints/a.md")).toBe(true);
    expect(isTemplateNote({ ...VAULT, templates: "" }, "a.md")).toBe(false);
  });
});
