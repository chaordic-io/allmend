// SPDX-License-Identifier: AGPL-3.0-or-later
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, Op, ProcedureSummary, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { okResult, VAULT } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { registerEditor } from "../editor/openEditor";
import { defaultPlace, givenInputs, proceduresFolderIn, refusedInput, targetOf } from "./procedures";

// R-3.6.117 to R-3.6.119: procedures in the app (docs/proposals/procedures.md step 4), on the
// core's lists of procedures and its procedure ops (R-3.10.43, R-3.10.44).

const ONBOARDING: ProcedureSummary = { vault: VAULT.id, path: "procedures/Client onboarding.md" as NotePath, title: "Client onboarding", project: null, inputs: ["client", "plan owner"] };
const RELEASE: ProcedureSummary = { vault: VAULT.id, path: "projects/Website relaunch/procedures/Release.md" as NotePath, title: "Release", project: "website", inputs: [] };
const OTHER: ProcedureSummary = { vault: "v2" as VaultId, path: "procedures/Elsewhere.md" as NotePath, title: "Elsewhere", project: null, inputs: [] };

afterEach(() => {
  window.localStorage.clear();
});

async function setup(hash: string, procedures: ProcedureSummary[] = [ONBOARDING, RELEASE, OTHER]) {
  window.location.hash = hash;
  const core = createDemoCore({ conflicts: false });
  core.data.procedures = procedures;
  const view = renderApp({ core });
  await settle();
  return { ...view, core };
}

const opsOf = (core: ReturnType<typeof createDemoCore>, kind: Op["kind"]) => core.applied.flatMap((a) => a.ops.filter((op) => op.kind === kind));
const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);

/** Opens the start dialog of `procedure` from the Notes tab's Procedures section. */
async function startFromSidebar(title: string) {
  const section = await screen.findByRole("region", { name: en["procedure.list"] });
  await userEvent.click(within(section).getByRole("button", { name: say("procedure.menu", { title }) }));
  await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.start"] }));
  return screen.findByRole("dialog", { name: say("procedure.startTitle", { title }) });
}

describe("R-3.6.118: where a run goes and what is sent", () => {
  it("goes into the page's project, else the procedure's, else the Inbox (§Q2 (a))", () => {
    expect(defaultPlace(ONBOARDING, null)).toEqual({ kind: "inbox" });
    expect(defaultPlace(RELEASE, null)).toEqual({ kind: "project", key: "website" });
    expect(defaultPlace(ONBOARDING, "garden")).toEqual({ kind: "project", key: "garden" });
    expect(targetOf({ kind: "project", key: "garden" })).toEqual({ kind: "project", key: "garden", section: null });
    expect(targetOf({ kind: "inbox" })).toEqual({ kind: "inbox" });
  });

  it("sends only the values typed, so an empty input keeps its placeholder (R-3.1.78)", () => {
    expect(givenInputs({ client: "Acme", "plan owner": "  " })).toEqual({ client: "Acme" });
  });

  it("names the input a refusal is about, \"\" for the values together, none otherwise (R-3.10.44)", () => {
    expect(refusedInput(new CoreError("invalid", "x", "inputs", { kind: "invalidInput", input: "client" }))).toBe("client");
    expect(refusedInput(new CoreError("invalid", "x", "inputs", { kind: "invalidInput", input: "" }))).toBe("");
    expect(refusedInput(new CoreError("invalid", "x", "inputs"))).toBeNull();
  });

  it("makes a new procedure in `procedures/` of the vault or of the project's folder (R-3.6.119)", () => {
    expect(proceduresFolderIn("")).toBe("procedures");
    expect(proceduresFolderIn("projects/Website relaunch")).toBe("projects/Website relaunch/procedures");
  });
});

describe("R-3.6.117: Procedures in the Notes tab", () => {
  it("lists the vault-wide procedures only, each linking to its note", async () => {
    const { core } = await setup("#/notes");
    const section = await screen.findByRole("region", { name: en["procedure.list"] });
    const links = within(section).getAllByRole("link");
    expect(links.map((l) => l.textContent)).toEqual(["Client onboarding"]);
    expect(links[0]).toHaveAttribute("href", "#/notes/procedures/Client%20onboarding.md");
    // §Q4 (a): the vault-wide ones only, of this vault: not Release (a project's), not another vault's.
    expect(core.data.procedures).toHaveLength(3);
  });

  it("is not shown while the vault has none", async () => {
    await setup("#/notes", [RELEASE]);
    await screen.findByRole("tree", { name: en["nav.notes"] });
    expect(screen.queryByRole("region", { name: en["procedure.list"] })).toBeNull();
  });
});

describe("R-3.6.118: Start procedure", () => {
  it("asks for each input in the procedure's order, labelled, the first field focused; Enter starts it", async () => {
    const { core } = await setup("#/notes");
    const dialog = await startFromSidebar("Client onboarding");
    const fields = within(dialog).getAllByRole("textbox");
    expect(fields.map((f) => f.getAttribute("id") !== null && document.querySelector(`label[for="${f.id}"]`)?.textContent)).toEqual(["client", "plan owner"]);
    expect(fields[0]).toHaveFocus();
    // The intro says what the values do, read with the form.
    expect(within(dialog).getByText(en["procedure.inputsHint"])).toBeInTheDocument();
    expect(within(dialog).getByRole("combobox", { name: en["procedure.where"] })).toHaveValue("inbox");
    await userEvent.keyboard("Acme");
    await userEvent.tab();
    expect(fields[1]).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(opsOf(core, "start_procedure")).toEqual([{ kind: "start_procedure", procedure: ONBOARDING.path, inputs: { client: "Acme" }, target: { kind: "inbox" } }]);
    // A toast says so, with Undo, and the Inbox opens, where the run is.
    expect(await screen.findByText(say("procedure.started", { title: "Client onboarding" }))).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inbox");
    await settle();
  });

  it("marks the field whose value the core refused, says why, and starts nothing until it changes", async () => {
    const { core } = await setup("#/notes");
    core.failNext("applyOps", new CoreError("invalid", "the value of the input `client` cannot be written", "inputs", { kind: "invalidInput", input: "client" }));
    const dialog = await startFromSidebar("Client onboarding");
    const client = within(dialog).getByRole("textbox", { name: "client" });
    await userEvent.type(client, "Acme @due(+1d){Enter}");
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(en["procedure.inputRefused"]);
    expect(client).toHaveAttribute("aria-invalid", "true");
    expect(client).toHaveAttribute("aria-describedby", alert.id);
    expect(within(dialog).getByRole("textbox", { name: "plan owner" })).not.toHaveAttribute("aria-invalid");
    // Typing again clears the mark.
    await userEvent.type(client, "x");
    expect(client).not.toHaveAttribute("aria-invalid");
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });

  it("says a refusal of the values together, and any other failure, above the buttons", async () => {
    const { core } = await setup("#/notes");
    core.failNext("applyOps", new CoreError("invalid", "together", "inputs", { kind: "invalidInput", input: "" }));
    const dialog = await startFromSidebar("Client onboarding");
    await userEvent.click(within(dialog).getByRole("button", { name: en["procedure.startButton"] }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["procedure.inputsRefused"]);
    core.failNext("applyOps", new CoreError("io"));
    await userEvent.click(within(dialog).getByRole("button", { name: en["procedure.startButton"] }));
    await waitFor(() => {
      expect(within(dialog).getByRole("alert")).toHaveTextContent(say("procedure.startFailed", { title: "Client onboarding", reason: en["error.io"] }));
    });
  });

  it("Escape and Cancel start nothing", async () => {
    const { core } = await setup("#/notes");
    await startFromSidebar("Client onboarding");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    const dialog = await startFromSidebar("Client onboarding");
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(opsOf(core, "start_procedure")).toEqual([]);
  });

  it("from the one field: the vault-wide procedures, then the dialog", async () => {
    const { core } = await setup("#/inbox");
    await screen.findByRole("tree", { name: en["nav.inbox"] });
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(await screen.findByRole("combobox", { name: en["palette.title"] }), en["procedure.startCommand"]);
    await userEvent.click(await screen.findByRole("option", { name: en["procedure.startCommand"] }));
    const picker = await screen.findByRole("dialog", { name: en["procedure.startCommand"] });
    const options = await within(picker).findAllByRole("option");
    expect(options.map((o) => o.querySelector(".palette__hit-title")?.textContent)).toEqual(["Client onboarding"]);
    await userEvent.click(present(options[0]));
    const dialog = await screen.findByRole("dialog", { name: say("procedure.startTitle", { title: "Client onboarding" }) });
    await userEvent.click(within(dialog).getByRole("button", { name: en["procedure.startButton"] }));
    await waitFor(() => {
      expect(opsOf(core, "start_procedure")).toHaveLength(1);
    });
    await settle();
  });
});

describe("R-3.6.117: a project's Procedures tab (§Q4 (a))", () => {
  it("lists the project's own procedures first, then the vault-wide ones; a run goes into the project", async () => {
    const { core } = await setup("#/projects/website?tab=procedures");
    const own = await screen.findByRole("region", { name: en["procedure.own"] });
    const wide = screen.getByRole("region", { name: en["procedure.vaultWide"] });
    expect(within(own).getAllByRole("link").map((l) => l.textContent)).toEqual(["Release"]);
    expect(within(wide).getAllByRole("link").map((l) => l.textContent)).toEqual(["Client onboarding"]);
    // Own first in the page's order too.
    expect(own.compareDocumentPosition(wide) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await userEvent.click(within(wide).getByRole("button", { name: say("procedure.menu", { title: "Client onboarding" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.start"] }));
    const dialog = await screen.findByRole("dialog", { name: say("procedure.startTitle", { title: "Client onboarding" }) });
    const where = within(dialog).getByRole("combobox", { name: en["procedure.where"] });
    expect(where).toHaveValue("project:website");
    // Another place can be picked.
    await userEvent.selectOptions(where, "Garden");
    await userEvent.click(within(dialog).getByRole("button", { name: en["procedure.startButton"] }));
    await waitFor(() => {
      expect(opsOf(core, "start_procedure")).toEqual([{ kind: "start_procedure", procedure: ONBOARDING.path, inputs: {}, target: { kind: "project", key: "garden", section: null } }]);
    });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/projects/garden");
    });
    await settle();
  });

  it("says how a note becomes one when there is none; New procedure goes into the project's procedures/ and is marked", async () => {
    const { core } = await setup("#/projects/website?tab=procedures", []);
    expect(await screen.findByText(en["procedure.none"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["procedure.new"] }));
    await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
    await waitFor(() => {
      expect(opsOf(core, "mark_procedure")).toHaveLength(1);
    });
    expect(opsOf(core, "create_note")).toEqual([{ kind: "create_note", folder: "projects/Website relaunch/procedures", name: "Hand-over" }]);
    // The note the core made is the one marked.
    expect(opsOf(core, "mark_procedure")).toEqual([{ kind: "mark_procedure", note: "projects/Website relaunch/procedures/Hand-over.md" }]);
    expect(await screen.findByText(say("procedure.created", { name: "Hand-over" }))).toBeInTheDocument();
    await settle();
  });
});

describe("R-3.6.118: Add to, before the projects are known", () => {
  it("shows the project the run goes to while the projects can't be listed", async () => {
    const { core } = await setup("#/projects/website?tab=procedures");
    const own = await screen.findByRole("region", { name: en["procedure.own"] });
    core.failNext("listProjects", new CoreError("io"));
    await userEvent.click(within(own).getByRole("button", { name: say("procedure.menu", { title: "Release" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.start"] }));
    const dialog = await screen.findByRole("dialog", { name: say("procedure.startTitle", { title: "Release" }) });
    await settle();
    const where = within(dialog).getByRole("combobox", { name: en["procedure.where"] });
    expect(where).toHaveValue("project:website");
    expect(within(where).getByRole("option", { selected: true })).toHaveTextContent("website");
    await userEvent.click(within(dialog).getByRole("button", { name: en["procedure.startButton"] }));
    await waitFor(() => {
      expect(opsOf(core, "start_procedure")).toEqual([{ kind: "start_procedure", procedure: RELEASE.path, inputs: {}, target: { kind: "project", key: "website", section: null } }]);
    });
    await settle();
  });
});

/** Makes every `mark_procedure` fail with `io`; returns the answer to put back. */
function failMarking(core: ReturnType<typeof createDemoCore>) {
  const answer = core.result;
  core.result = (ops) => {
    if (ops.some((op) => op.kind === "mark_procedure")) throw new CoreError("io");
    return answer(ops);
  };
  return answer;
}

describe("R-3.6.119: New procedure", () => {
  /** Makes "Hand-over" from the Notes tab's "+" beside Procedures. */
  async function newFromNotesTab() {
    const section = await screen.findByRole("region", { name: en["procedure.list"] });
    await userEvent.click(within(section).getByRole("button", { name: en["procedure.new"] }));
    await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
  }

  it("from the Notes tab's \"+\": made in the vault's procedures/, marked, then opened", async () => {
    const { core } = await setup("#/notes");
    await newFromNotesTab();
    await waitFor(() => {
      expect(opsOf(core, "mark_procedure")).toHaveLength(1);
    });
    expect(opsOf(core, "create_note")).toEqual([{ kind: "create_note", folder: "procedures", name: "Hand-over" }]);
    expect(opsOf(core, "mark_procedure")).toEqual([{ kind: "mark_procedure", note: "procedures/Hand-over.md" }]);
    expect(await screen.findByText(say("procedure.created", { name: "Hand-over" }))).toBeInTheDocument();
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/procedures/Hand-over.md");
    });
    await settle();
  });

  it("from the one field: made in the vault's procedures/", async () => {
    const { core } = await setup("#/inbox");
    await screen.findByRole("tree", { name: en["nav.inbox"] });
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(await screen.findByRole("combobox", { name: en["palette.title"] }), en["procedure.new"]);
    await userEvent.click(await screen.findByRole("option", { name: en["procedure.new"] }));
    await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
    await waitFor(() => {
      expect(opsOf(core, "mark_procedure")).toEqual([{ kind: "mark_procedure", note: "procedures/Hand-over.md" }]);
    });
    expect(opsOf(core, "create_note")).toEqual([{ kind: "create_note", folder: "procedures", name: "Hand-over" }]);
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/procedures/Hand-over.md");
    });
    await settle();
  });

  it("says a failed create, and makes nothing", async () => {
    const { core } = await setup("#/notes");
    core.failNext("applyOps", new CoreError("io"));
    await newFromNotesTab();
    expect(await screen.findByText(say("notes.failed", { name: "Hand-over", reason: en["error.io"] }))).toBeInTheDocument();
    expect(opsOf(core, "mark_procedure")).toEqual([]);
    expect(window.location.hash).toBe("#/notes");
  });

  it("takes the new note back when marking it fails, so nothing is left, and says so", async () => {
    const { core } = await setup("#/notes");
    const answer = failMarking(core);
    await newFromNotesTab();
    expect(await screen.findByText(say("notes.failed", { name: "Hand-over", reason: en["error.io"] }))).toBeInTheDocument();
    expect(opsOf(core, "create_note")).toHaveLength(1);
    // The create's one change is undone; no toast offers an Undo of what is gone.
    expect(core.undone).toHaveLength(1);
    expect(screen.queryByRole("button", { name: en["toast.undo"] })).toBeNull();
    expect(window.location.hash).toBe("#/notes");
    core.result = answer;
    await settle();
  });

  it("when taking the note back fails too, opens it and offers Undo with the failure", async () => {
    const { core } = await setup("#/notes");
    const answer = failMarking(core);
    core.failNext("undo", new CoreError("conflict"));
    await newFromNotesTab();
    const text = say("notes.failed", { name: "Hand-over", reason: en["error.io"] });
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["toast.undo"] })).toBeInTheDocument();
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/procedures/Hand-over.md");
    });
    core.result = answer;
    await settle();
  });
});

describe("R-3.6.117: Mark as procedure", () => {
  it("in a note's row menu: marks it, then offers Start and Unmark; saves the open editor first", async () => {
    const { core } = await setup("#/notes", []);
    const saved: string[] = [];
    const unregister = registerEditor(VAULT.id, "Meeting notes.md", () => {
      saved.push("Meeting notes.md");
      return Promise.resolve(null);
    });
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    fireEvent.contextMenu(await within(tree).findByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.mark"] }));
    await waitFor(() => {
      expect(opsOf(core, "mark_procedure")).toEqual([{ kind: "mark_procedure", note: "Meeting notes.md" }]);
    });
    // The editor's unsaved text went first (E13).
    expect(saved).toEqual(["Meeting notes.md"]);
    expect(await screen.findByText(say("procedure.marked", { name: "Meeting notes" }))).toBeInTheDocument();
    await settle();
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Meeting notes" }));
    expect(screen.queryByRole("menuitem", { name: en["procedure.mark"] })).toBeNull();
    expect(screen.getByRole("menuitem", { name: en["procedure.start"] })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.unmark"] }));
    await waitFor(() => {
      expect(opsOf(core, "unmark_procedure")).toEqual([{ kind: "unmark_procedure", note: "Meeting notes.md" }]);
    });
    unregister();
    await settle();
  });

  it("says a failed mark or unmark, and the note stays as it was", async () => {
    const { core } = await setup("#/notes", []);
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    const failed = say("notes.failed", { name: "Meeting notes", reason: en["error.io"] });
    core.failNext("applyOps", new CoreError("io"));
    fireEvent.contextMenu(await within(tree).findByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.mark"] }));
    expect(await screen.findByText(failed)).toBeInTheDocument();
    expect(core.data.procedures).toEqual([]);
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.mark"] }));
    expect(await screen.findByText(say("procedure.marked", { name: "Meeting notes" }))).toBeInTheDocument();
    await settle();
    core.failNext("applyOps", new CoreError("io"));
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.unmark"] }));
    await waitFor(() => {
      expect(screen.getAllByText(failed).length).toBeGreaterThan(0);
    });
    expect(core.data.procedures.map((p) => p.path)).toEqual(["Meeting notes.md"]);
    // Unmarked at last, it says so.
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.unmark"] }));
    expect(await screen.findByText(say("procedure.unmarked", { name: "Meeting notes" }))).toBeInTheDocument();
    expect(core.data.procedures).toEqual([]);
    await settle();
  });

  it("writes nothing when the open editor can't save first", async () => {
    const { core } = await setup("#/notes", []);
    const unregister = registerEditor(VAULT.id, "Meeting notes.md", () => Promise.resolve(new CoreError("io")));
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    fireEvent.contextMenu(await within(tree).findByRole("treeitem", { name: "Meeting notes" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["procedure.mark"] }));
    expect(await screen.findByText(say("notes.failed", { name: "Meeting notes", reason: en["error.io"] }))).toBeInTheDocument();
    expect(opsOf(core, "mark_procedure")).toEqual([]);
    unregister();
    core.result = () => okResult();
    await settle();
  });
});
