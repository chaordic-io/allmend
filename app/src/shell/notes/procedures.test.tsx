// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, Op, PreviewStep, ProcedureSummary, RunPreview, RunPreviewRequest, VaultId } from "../../core/types";
import de from "../../i18n/locales/de-CH.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { okResult, VAULT } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { registerEditor } from "../editor/openEditor";
import { defaultPlace, givenInputs, proceduresFolderIn, refusedInput, targetOf } from "./procedures";
import { nestSteps, PREVIEW_PAUSE_MS } from "./RunPreview";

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

/** Runs the one field's `command` from the Inbox. */
async function runCommand(command: string) {
  await screen.findByRole("tree", { name: en["nav.inbox"] });
  await userEvent.keyboard("{Control>}k{/Control}");
  await userEvent.type(await screen.findByRole("combobox", { name: en["palette.title"] }), command);
  await userEvent.click(await screen.findByRole("option", { name: command }));
}

/** Names the new procedure "Hand-over", then expects one `create_procedure` into the vault's procedures/ and the note opened. */
async function madeHandOver(core: ReturnType<typeof createDemoCore>) {
  await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
  await waitFor(() => {
    expect(opsOf(core, "create_procedure")).toEqual([{ kind: "create_procedure", folder: "procedures", name: "Hand-over", locale: "en-US" }]);
  });
  await waitFor(() => {
    expect(window.location.hash).toBe("#/notes/procedures/Hand-over.md");
  });
  await settle();
}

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
    await runCommand(en["procedure.startCommand"]);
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

/** A preview step with nothing but its title (and depth). */
const step = (title: string, more: Partial<PreviewStep> = {}): PreviewStep => ({ depth: 0, title, due: null, start: null, remind: null, decision: false, options: [], ...more });

/** The core's preview of Client onboarding, filled from the request as the core fills it (`{{client}}` while empty). */
function onboardingPreview(_vault: VaultId, request: RunPreviewRequest): RunPreview {
  const client = request.inputs["client"] ?? "{{client}}";
  return {
    title: request.inputs["client"] === undefined ? "Client onboarding" : `Client onboarding: ${client}`,
    target: request.target ?? { kind: "inbox" },
    steps: [
      step(`Create the shared folder for ${client}`),
      step("Send the welcome pack", { due: "2026-11-27" as PreviewStep["due"] }),
      step("Check the address", { depth: 1 }),
      step(`Decide: which plan is ${client} on?`, {
        decision: true,
        options: [
          { label: "Standard", section: "Standard setup" },
          { label: "Enterprise", section: "Enterprise setup" },
          { label: "Undecided", section: null },
        ],
      }),
    ],
    sections: [
      { name: "Standard setup", steps: [step("Turn on the standard workspace")] },
      {
        name: "Enterprise setup",
        steps: [step("Ask security for the review"), step("Decide: did it pass?", { decision: true, options: [{ label: "No", section: "Enterprise setup" }] })],
      },
    ],
  };
}

describe("R-3.6.118, R-3.10.54: the run preview in Start procedure", () => {
  it("nests the steps by depth", () => {
    const tree = nestSteps([step("a"), step("a1", { depth: 1 }), step("a11", { depth: 2 }), step("a2", { depth: 1 }), step("b")]);
    const names = (nodes: ReturnType<typeof nestSteps>): unknown[] => nodes.map((n) => (n.children.length === 0 ? n.step.title : [n.step.title, names(n.children)]));
    expect(names(tree)).toEqual([["a", [["a1", ["a11"]], "a2"]], "b"]);
  });

  it("nests any depths without dropping or reordering a step, each under the last earlier step less deep", () => {
    // A pre-order walk gives the steps back as given, and a step's parent is the last step before
    // it with a lower depth (none: at the top), also for depths the core does not write (a first
    // step at depth 2, a jump from 0 to 3, a step less deep than the one it follows).
    fc.assert(
      fc.property(fc.array(fc.nat({ max: 5 }), { maxLength: 30 }), (depths) => {
        const steps = depths.map((depth, i) => step(String(i), { depth }));
        const parentOf = new Map<PreviewStep, PreviewStep | null>();
        const walked: PreviewStep[] = [];
        const walk = (nodes: ReturnType<typeof nestSteps>, parent: PreviewStep | null) => {
          for (const n of nodes) {
            walked.push(n.step);
            parentOf.set(n.step, parent);
            walk(n.children, n.step);
          }
        };
        walk(nestSteps(steps), null);
        expect(walked).toEqual(steps);
        walked.forEach((s, i) => {
          expect(walked[i]).toBe(steps[i]);
          const before = steps.slice(0, i).filter((p) => p.depth < s.depth);
          expect(parentOf.get(s)).toBe(before.at(-1) ?? null);
        });
      }),
    );
  });

  it("shows the title, where it goes and the steps with values and dates; a branch opens under its option", async () => {
    const { core } = await setup("#/notes");
    core.runPreview = onboardingPreview;
    const dialog = await startFromSidebar("Client onboarding");
    const region = await within(dialog).findByRole("region", { name: en["procedure.previewTitle"] });
    // No live region: a screen reader is not read the whole preview on each keystroke.
    expect(region.closest("[aria-live]")).toBeNull();
    expect(region.querySelector("[aria-live]")).toBeNull();
    expect(await within(region).findByText("Create the shared folder for {{client}}")).toBeInTheDocument();
    await userEvent.type(within(dialog).getByRole("textbox", { name: "client" }), "Acme");
    expect(await within(region).findByText("Client onboarding: Acme")).toBeInTheDocument();
    expect(within(region).getByText(say("procedure.previewGoesTo", { place: en["nav.inbox"] }))).toBeInTheDocument();
    expect(within(region).getByText("Create the shared folder for Acme")).toBeInTheDocument();
    // A relative date as a date in the user's format.
    expect(within(region).getByText(/^Due .*Nov 27/)).toBeInTheDocument();
    // A deeper step is in its parent's list.
    expect(within(region).getByText("Check the address").closest("ul")?.closest("li")).toHaveTextContent("Send the welcome pack");
    // The decision is marked as one, with its options.
    const decision = within(region).getByText("Decide: which plan is Acme on?").closest("li") as HTMLElement;
    expect(within(decision).getByText(en["procedure.helpDecision"])).toBeInTheDocument();
    expect(within(decision).getAllByRole("listitem").map((li) => li.firstChild?.textContent)).toEqual(["Standard", "Enterprise", "Undecided"]);
    // Each branching option has a closed disclosure; one that only records the choice has none.
    const then = within(decision).getByRole("button", { name: say("procedure.previewThen", { section: "Enterprise setup" }) });
    expect(within(decision).getAllByRole("button")).toHaveLength(2);
    expect(then).toHaveAttribute("aria-expanded", "false");
    expect(within(region).queryByText("Ask security for the review")).toBeNull();
    await userEvent.click(then);
    expect(then).toHaveAttribute("aria-expanded", "true");
    const branch = present(document.getElementById(then.getAttribute("aria-controls") ?? ""));
    expect(within(branch).getByText("Ask security for the review")).toBeInTheDocument();
    // A branch back to a section open above it is named, not opened again.
    expect(within(branch).getByText(say("procedure.previewThen", { section: "Enterprise setup" })).tagName).toBe("SPAN");
    await userEvent.click(then);
    expect(within(region).queryByText("Ask security for the review")).toBeNull();
    // Another place: the preview asks with it, and names the project.
    await userEvent.selectOptions(within(dialog).getByRole("combobox", { name: en["procedure.where"] }), "project:website");
    await waitFor(() => {
      expect(core.runPreviews.at(-1)?.request.target).toEqual({ kind: "project", key: "website", section: null });
    });
    expect(await within(region).findByText(say("procedure.previewGoesTo", { place: "Website relaunch" }))).toBeInTheDocument();
    // Nothing is started by the preview.
    expect(opsOf(core, "start_procedure")).toEqual([]);
  });

  it("asks once typing pauses, with only the values typed", async () => {
    const { core } = await setup("#/notes");
    const dialog = await startFromSidebar("Client onboarding");
    await waitFor(() => {
      expect(core.runPreviews).toHaveLength(1);
    });
    expect(core.runPreviews[0]).toEqual({ vault: VAULT.id, request: { procedure: ONBOARDING.path, inputs: {}, target: { kind: "inbox" } } });
    // The pause is timed on a fake clock, so a slow runner cannot end it between two keys.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      // Each key as its own change (user-event waits on a timer of its own, which would not run).
      const field = within(dialog).getByRole("textbox", { name: "client" });
      for (const value of ["A", "Ac", "Acm", "Acme"]) fireEvent.change(field, { target: { value } });
      const advance = (ms: number) =>
        act(async () => {
          await vi.advanceTimersByTimeAsync(ms);
        });
      await advance(PREVIEW_PAUSE_MS - 1);
      expect(core.runPreviews).toHaveLength(1);
      await advance(1);
    } finally {
      vi.useRealTimers();
    }
    await waitFor(() => {
      expect(core.runPreviews.at(-1)?.request.inputs).toEqual({ client: "Acme" });
    });
    // Four keys within the pause: one more question, not four.
    expect(core.runPreviews).toHaveLength(2);
    expect(within(dialog).getByText("Client onboarding: Acme")).toBeInTheDocument();
  });

  it("never lets an older answer replace a newer one", async () => {
    const { core } = await setup("#/notes");
    const pending: { request: RunPreviewRequest; resolve: (p: RunPreview) => void }[] = [];
    core.runPreview = (_vault, request) =>
      new Promise((resolve) => {
        pending.push({ request, resolve });
      });
    const dialog = await startFromSidebar("Client onboarding");
    await waitFor(() => {
      expect(pending).toHaveLength(1);
    });
    await userEvent.type(within(dialog).getByRole("textbox", { name: "client" }), "Acme");
    await waitFor(() => {
      expect(pending).toHaveLength(2);
    });
    const [older, newer] = pending;
    newer?.resolve(onboardingPreview(VAULT.id, present(newer).request));
    const region = within(dialog).getByRole("region", { name: en["procedure.previewTitle"] });
    expect(await within(region).findByText("Client onboarding: Acme")).toBeInTheDocument();
    older?.resolve({ ...onboardingPreview(VAULT.id, present(older).request), title: "Stale" });
    await settle();
    expect(within(region).queryByText("Stale")).toBeNull();
    expect(within(region).getByText("Client onboarding: Acme")).toBeInTheDocument();
  });

  it("marks a value the core refuses on its field, as Start does, until it changes", async () => {
    const { core } = await setup("#/notes");
    core.runPreview = (vault, request) => {
      if ((request.inputs["client"] ?? "").includes("@")) throw new CoreError("invalid", "no", "inputs", { kind: "invalidInput", input: "client" });
      return onboardingPreview(vault, request);
    };
    const dialog = await startFromSidebar("Client onboarding");
    const client = within(dialog).getByRole("textbox", { name: "client" });
    await userEvent.type(client, "Acme @due(+1d)");
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(en["procedure.inputRefused"]);
    expect(client).toHaveAttribute("aria-invalid", "true");
    const region = within(dialog).getByRole("region", { name: en["procedure.previewTitle"] });
    expect(within(region).getByText(en["procedure.previewRefused"])).toBeInTheDocument();
    // Changing the value clears the mark at once; the next answer decides again.
    await userEvent.clear(client);
    expect(client).not.toHaveAttribute("aria-invalid");
    await userEvent.type(client, "Acme");
    expect(await within(region).findByText("Client onboarding: Acme")).toBeInTheDocument();
    expect(within(dialog).queryByRole("alert")).toBeNull();
    // The values together: said above the buttons, as Start says it.
    core.runPreview = () => {
      throw new CoreError("invalid", "together", "inputs", { kind: "invalidInput", input: "" });
    };
    await userEvent.type(client, "!");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["procedure.inputsRefused"]);
    // Any other failure only says the preview isn't there.
    core.runPreview = () => {
      throw new CoreError("io");
    };
    await userEvent.type(client, "?");
    expect(await within(region).findByText(en["procedure.previewFailed"])).toBeInTheDocument();
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });

  it("says when the run would have no steps", async () => {
    await setup("#/notes");
    const dialog = await startFromSidebar("Client onboarding");
    expect(await within(dialog).findByText(en["procedure.previewNoSteps"])).toBeInTheDocument();
  });
});

describe("R-3.6.118: the Start procedure picker with none", () => {
  it("explains what a procedure is; its New procedure closes the picker, asks for a name and makes one in the vault's procedures/", async () => {
    // R-3.6.118 as amended by decision 2026-12-09-procedures-explain-themselves (idea 1).
    const { core } = await setup("#/inbox", [RELEASE]);
    await runCommand(en["procedure.startCommand"]);
    const picker = await screen.findByRole("dialog", { name: en["procedure.startCommand"] });
    const intro = await within(picker).findByRole("region", { name: en["procedure.introTitle"] });
    expect(within(intro).getByText(en["procedure.introMark"])).toBeInTheDocument();
    // The brief is beside the list, not in it (a listbox holds options only).
    expect(within(within(picker).getByRole("listbox")).queryByRole("button")).toBeNull();
    await userEvent.click(within(intro).getByRole("button", { name: en["procedure.new"] }));
    expect(screen.queryByRole("dialog", { name: en["procedure.startCommand"] })).toBeNull();
    await madeHandOver(core);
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

  it("with none, explains what a procedure is, with New procedure into the project's procedures/ and how a note becomes one", async () => {
    // R-3.6.117 as amended by decision 2026-12-09-procedures-explain-themselves (idea 1): the
    // brief replaces the one line that said how a note becomes one.
    const { core } = await setup("#/projects/website?tab=procedures", []);
    const intro = await screen.findByRole("region", { name: en["procedure.introTitle"] });
    expect(within(intro).getByText(en["procedure.introText"])).toBeInTheDocument();
    expect(within(intro).getByText(en["procedure.introMark"])).toBeInTheDocument();
    // One New procedure: the brief's, not a second one in the bar.
    expect(screen.getAllByRole("button", { name: en["procedure.new"] })).toHaveLength(1);
    await userEvent.click(within(intro).getByRole("button", { name: en["procedure.new"] }));
    await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
    await waitFor(() => {
      expect(opsOf(core, "create_procedure")).toEqual([{ kind: "create_procedure", folder: "projects/Website relaunch/procedures", name: "Hand-over", locale: "en-US" }]);
    });
    expect(await screen.findByText(say("procedure.created", { name: "Hand-over" }))).toBeInTheDocument();
    await settle();
  });

  it("with procedures, has no brief and keeps New procedure in its bar", async () => {
    await setup("#/projects/website?tab=procedures");
    await screen.findByRole("region", { name: en["procedure.own"] });
    expect(screen.queryByRole("region", { name: en["procedure.introTitle"] })).toBeNull();
    expect(screen.getByRole("button", { name: en["procedure.new"] })).toBeInTheDocument();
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

describe("R-3.6.119: New procedure", () => {
  // R-3.6.119 and R-3.1.90 as amended by decision 2026-12-09-procedures-explain-themselves (idea 2):
  // one `create_procedure` writes the note with the worked example, marked, in one change, where
  // `create_note` and `mark_procedure` were sent before.

  /** Makes "Hand-over" from the Notes tab's "+" beside Procedures. */
  async function newFromNotesTab() {
    const section = await screen.findByRole("region", { name: en["procedure.list"] });
    await userEvent.click(within(section).getByRole("button", { name: en["procedure.new"] }));
    await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
  }

  it("from the Notes tab's \"+\": one create_procedure in the vault's procedures/, in the app's language, then opened", async () => {
    const { core } = await setup("#/notes");
    await newFromNotesTab();
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/procedures/Hand-over.md");
    });
    expect(core.applied.map((a) => a.ops)).toEqual([[{ kind: "create_procedure", folder: "procedures", name: "Hand-over", locale: "en-US" }]]);
    expect(await screen.findByText(say("procedure.created", { name: "Hand-over" }))).toBeInTheDocument();
    await settle();
  });

  it("writes the example in the language the app is in (§Q1 (a))", async () => {
    window.location.hash = "#/notes";
    const core = createDemoCore({ conflicts: false });
    core.data.procedures = [ONBOARDING];
    renderApp({ core, languages: ["de-CH"] });
    await settle();
    const section = await screen.findByRole("region", { name: de["procedure.list"] });
    await userEvent.click(within(section).getByRole("button", { name: de["procedure.new"] }));
    await userEvent.type(await screen.findByRole("textbox", { name: de["notes.name"] }), "Übergabe{Enter}");
    await waitFor(() => {
      expect(opsOf(core, "create_procedure")).toEqual([{ kind: "create_procedure", folder: "procedures", name: "Übergabe", locale: "de-CH" }]);
    });
    await settle();
  });

  it("its toast's Undo takes back the one change", async () => {
    const { core } = await setup("#/notes");
    await newFromNotesTab();
    await userEvent.click(await screen.findByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toHaveLength(1);
    });
    await settle();
  });

  it("from the one field: made in the vault's procedures/", async () => {
    const { core } = await setup("#/inbox");
    await runCommand(en["procedure.new"]);
    await madeHandOver(core);
  });

  it("says a failed create, and makes and opens nothing", async () => {
    const { core } = await setup("#/notes");
    core.failNext("applyOps", new CoreError("io"));
    await newFromNotesTab();
    expect(await screen.findByText(say("notes.failed", { name: "Hand-over", reason: en["error.io"] }))).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["toast.undo"] })).toBeNull();
    expect(window.location.hash).toBe("#/notes");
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
