// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.1.61, R-3.6.17 (docs/decisions/2026-12-08-the-task-details-description-box-holds-only-the-prose.md):
// the task details' description box shows and saves the task's prose alone. Its comments, context
// list and Outcome have their own sections; editing or clearing the box keeps them as written.
// The box opens with "Edit" since decision 2026-12-12-a-task-s-description-is-added-on-request-
// and-edited-in-the-o (read first, edited on request; leaving it saves).
// The detail and the write are the real core's (vault-core's WASM build), so this pins what the
// person sees and what reaches the file, not a made-up detail.
import { act, fireEvent, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import type { ApplyResult, NotePath, Op, TaskDetail } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { coreWasm } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { keyOf, refOf, VAULT } from "../../test/fakeCore";
import { openDetails, present, showInbox } from "../../test/render";

interface RealVault {
  getTask(task: unknown): TaskDetail;
  /** The core's ops as JSON: `write_note` with `expected: null` creates a note (session::api `Op`). */
  applyOps(ops: readonly unknown[]): ApplyResult;
  readNote(path: string): { text: string };
  flush(): Promise<unknown>;
}

const PATH = "Offsite.md" as NotePath;
const TITLE = "Plan the offsite";
const BLOCKS = "  Context:\n    - [[Budget]] the numbers\n  Comments:\n    - 2026-12-06 14:02 agent:claude: Looked at\n      three vendors.\n  Outcome: Sanity\n";
const NOTE = `# Offsite\n\n- [ ] ${TITLE} @id(t-plan1)\n  Compare three venues.\n  Ask the agency.\n${BLOCKS}`;

/** A real vault holding NOTE under the fake core's vault id. */
async function realVault(): Promise<RealVault> {
  const vault = (await coreWasm().openVault(VAULT.id, new MemoryStorage(), { init: { name: "V", timezone: "UTC" } })) as RealVault;
  vault.applyOps([{ kind: "write_note", vault: VAULT.id, path: PATH, expected: null, text: NOTE }]);
  return vault;
}

/** The app with the real core's detail of the task, its panel open, and the description box. */
async function boxFor(vault: RealVault) {
  const detail = vault.getTask({ vault: VAULT.id, path: PATH, line: 3, id: "t-plan1" });
  const core = createDemoCore({ conflicts: false });
  core.data.tasks["inbox"] = [...(core.data.tasks["inbox"] ?? []), detail.task];
  core.data.details[keyOf(refOf(detail.task))] = detail;
  const list = await showInbox(core, TITLE);
  const panel = await openDetails(list, TITLE);
  fireEvent.click(within(panel).getByRole("button", { name: en["detail.editDescription"] }));
  return { core, panel, field: within(panel).getByRole("combobox", { name: en["detail.description"] }) };
}

/** Leaves the box, then applies what the app sent to the real vault: the note's text after it. */
async function leave(field: HTMLElement, core: { applied: { ops: readonly Op[] }[] }, vault: RealVault): Promise<string> {
  await act(async () => {
    fireEvent.blur(field, { relatedTarget: document.body });
    await Promise.resolve();
  });
  const ops = present(core.applied.at(-1)).ops;
  expect(ops[0]).toMatchObject({ kind: "set_description" });
  vault.applyOps(ops);
  return vault.readNote(PATH).text;
}

describe("R-3.6.17: the task details' description box", () => {
  it("shows the prose alone, not the comments, context or Outcome", async () => {
    const vault = await realVault();
    const { panel, field } = await boxFor(vault);
    expect(field).toHaveValue("Compare three venues.\nAsk the agency.");
    expect(present(panel.querySelector(".detail__description")).textContent).not.toMatch(/Sanity|three vendors|Budget/u);
  });

  it("saves an edited word and keeps the comments, context and Outcome as written", async () => {
    // Regression: the box held the lists, and saving a changed word was refused.
    const vault = await realVault();
    const { core, field } = await boxFor(vault);
    fireEvent.change(field, { target: { value: "Compare four venues.\nAsk the agency." } });
    const text = await leave(field, core, vault);
    expect(text).toBe(NOTE.replace("three venues", "four venues"));
  });

  it("clears the prose and keeps the comments, context and Outcome", async () => {
    // Regression: clearing the box deleted the lists and the Outcome with it.
    const vault = await realVault();
    const { core, field } = await boxFor(vault);
    fireEvent.change(field, { target: { value: "" } });
    const text = await leave(field, core, vault);
    expect(text).toBe(`# Offsite\n\n- [ ] ${TITLE} @id(t-plan1)\n${BLOCKS}`);
    expect(vault.getTask({ vault: VAULT.id, path: PATH, line: 3, id: "t-plan1" })).toMatchObject({
      description: [],
      outcome: "Sanity",
      comments: [{ author: "agent:claude", text: "Looked at\nthree vendors." }],
    });
  });
});
