// SPDX-License-Identifier: AGPL-3.0-or-later
// Procedures through the real core (docs/proposals/procedures.md §5, step 6): a note marked as a
// procedure from its "…" (R-3.6.117), started with an input (R-3.6.118), its decision completed
// with an option in the decision dialog, and the chosen branch's steps in the file, the other
// branch's not, the option not chosen cancelled (R-3.6.121, R-3.1.79); on desktop a run started by an agent through the real CLI
// shows in the app with its progress (R-3.3.102, R-3.6.120); a procedure note's side panel explains
// its parts and lists its problems (R-3.6.165); in a procedure note "/" offers Decision, Section and
// Input, whose text the core writes (R-3.10.53); the Start dialog previews the run as it would be
// written, following what is typed (R-3.6.118, R-3.10.54). Each journey attaches screenshots for the
// visual check.
import { execFileSync } from "node:child_process";
import { keep, localDay, MOD, openNote, openNoteAtEnd, shot, showNotes, showTasks } from "./app";
import { cliBinary, expect, test } from "./fixtures";

const PROCEDURE = `---
inputs: [client]
---
# Onboarding

- [ ] Create the folder for {{client}}
- [ ] Which plan?
  - [ ] Standard → [[#Standard setup]]
  - [ ] Enterprise → [[#Enterprise setup]]
- [ ] Kick-off with {{client}}

## Standard setup
- [ ] Turn on the standard workspace

## Enterprise setup
- [ ] Ask security for a review
`;

test("R-3.6.117, R-3.6.118, R-3.6.121: mark a note as a procedure, start it with an input, decide with an option", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await vault.write("Onboarding.md", PROCEDURE);
  await showNotes(app);
  await app.waitFor({ role: "treeitem", name: "Onboarding" }, 20_000);
  await app.click({ role: "treeitem", name: "Onboarding" });
  await app.waitFor({ role: "textbox", name: "Text of Onboarding" }, 15_000);

  // Mark as procedure, from the note's "…": one line of frontmatter.
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "Mark as procedure" });
  await expect.poll(() => vault.read("Onboarding.md"), { timeout: 10_000 }).toContain("type: procedure\n");
  expect(await vault.read("Onboarding.md")).toBe(PROCEDURE.replace("inputs: [client]\n", "inputs: [client]\ntype: procedure\n"));
  await app.waitForText("“Onboarding” is now a procedure.", 15_000);

  // Start it: one field per input.
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "Start procedure…" });
  const dialog = { role: "dialog", name: "Start “Onboarding”" } as const;
  await app.waitFor(dialog, 15_000);
  await app.type({ role: "textbox", name: "client", within: dialog }, "Acme");
  await shot(app, testInfo, "start dialog");
  await app.click({ role: "button", name: "Start", within: dialog });
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 10_000 }).toContain("Onboarding: Acme [[Onboarding]]");
  const started = await vault.read("Inbox.md");
  expect(started).toContain("@procedure(Onboarding.md)");
  expect(started).toContain("  - [ ] Create the folder for Acme @id(");
  expect(started).not.toContain("Ask security");
  await expect.poll(() => app.hash(), { timeout: 15_000 }).toBe("#/inbox");

  // Decide: the decision dialog asks which option was chosen.
  await showTasks(app);
  await app.waitFor({ role: "checkbox", name: "Complete “Which plan?”" }, 20_000);
  await app.click({ role: "checkbox", name: "Complete “Which plan?”" });
  const decide = { role: "dialog", name: "What was decided?" } as const;
  await app.waitFor(decide, 15_000);
  await app.click({ role: "radio", name: /^Enterprise/, within: decide });
  await shot(app, testInfo, "decision dialog");
  await app.click({ role: "button", name: "Complete", within: decide });
  await expect.poll(() => vault.read("Inbox.md"), { timeout: 10_000 }).toContain("Ask security for a review");
  const decided = await vault.read("Inbox.md");
  expect(decided).not.toContain("standard workspace");
  expect(decided).toMatch(/- \[x\] Enterprise → \[\[Onboarding#Enterprise setup\]\] .*@continued/u);
  // The option not chosen is cancelled with the decision, so it leaves the Inbox's open to-dos
  // (R-3.1.79, review question app-ui-tasks#1).
  expect(decided).toMatch(/- \[-\] Standard → \[\[Onboarding#Standard setup\]\] @cancelled\(/u);
  expect(decided).not.toContain("- [ ] Standard →");
  await app.waitForText("Ask security for a review", 20_000);
  await shot(app, testInfo, "branch in the run");
});

test("R-3.3.102, R-3.6.120: a run an agent starts through the CLI shows in the app with its progress", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name !== "desktop", "desktop only: the CLI writes the vault's folder");
  const { app, vault } = await launch();
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await vault.write("Onboarding.md", PROCEDURE.replace("inputs: [client]\n", "inputs: [client]\ntype: procedure\n"));
  // Once the app has the procedure, the agent starts a run as one without MCP does (R-3.3.84).
  await showNotes(app);
  await app.waitFor({ role: "region", name: "Procedures" }, 20_000);
  execFileSync(cliBinary, ["run", "Onboarding", "--set", "client=Beta", "--as", "agent:scout", "--vault", root], { encoding: "utf8" });
  await expect.poll(() => vault.read("Inbox.md")).toContain("Onboarding: Beta");
  await showTasks(app);
  await app.click({ role: "link", name: "Inbox" });
  await app.waitForText("Which plan?", 20_000);
  // The row's details button shows on hover; clicked as the pointer would.
  expect(await app.evaluate<boolean>("const b = document.querySelector('button[aria-label=\"Details of “Onboarding: Beta [[Onboarding]]”\"]'); b?.click(); return b !== null;")).toBe(true);
  await app.waitFor({ role: "region", name: "Procedure run" }, 15_000);
  await app.waitForText("0 of 3 steps done", 15_000);
  await app.waitForText("Which plan?", 15_000);
  await shot(app, testInfo, "run panel");
});

test("R-3.6.119, R-3.1.90: before there are any, a project's Procedures tab says what one is; New procedure writes an example to run", async ({ launch }, testInfo) => {
  // Decision 2026-12-09-procedures-explain-themselves-…: the brief, then a worked example.
  const { app, vault } = await launch();
  await app.evaluate<null>('location.hash = "#/projects"; return null;');
  await app.click({ role: "link", name: "Website relaunch" });
  await app.click({ role: "link", name: "Procedures" });
  await app.waitFor({ role: "heading", name: "What’s a procedure?" }, 15_000);
  await app.waitForText("A checklist you run again and again", 15_000);
  await app.waitForText("Or turn any note into one with “Mark as procedure” in its “…” menu.", 15_000);
  await keep(app, testInfo, "procedures tab before there are any");
  await app.resize(390, 844);
  // At phone width the sidebar is a drawer: shot once it has slid away.
  await app.waitFor({ role: "button", name: "Open menu" }, 15_000);
  await expect.poll(() => app.evaluate<number>('return document.querySelector("#sidebar").getBoundingClientRect().right;'), { timeout: 10_000 }).toBeLessThanOrEqual(0);
  await keep(app, testInfo, "procedures tab before there are any, phone width");
  await app.resize(1280, 800);

  await app.click({ role: "button", name: "New procedure" });
  await app.type({ role: "textbox", name: "Name" }, "Hand-over");
  await app.press("Enter");
  const path = "projects/Website relaunch/procedures/Hand-over.md";
  await expect.poll(() => vault.readIfThere(path), { timeout: 15_000 }).toContain("type: procedure\n");
  const text = await vault.read(path);
  expect(text).toContain("inputs: [client]\n");
  expect(text).toContain("  - [ ] Yes → [[#Contract]]\n");
  expect(text).toContain("## Contract\n");
  await app.waitForText("Made “Hand-over”, an example you can run right away.", 15_000);
  await app.waitFor({ role: "textbox", name: "Text of Hand-over" }, 15_000);
  await app.waitForText("Draft the contract for {{client}}", 15_000);
  await keep(app, testInfo, "a new procedure with its example");
});

test("R-3.6.165: a procedure note's side panel explains its parts and shows a broken section link as a problem", async ({ launch }, testInfo) => {
  // docs/proposals/procedure-guidance.md §3.3, step 4: "Writing a procedure" first in the side
  // panel, the problems of the live text above it (the core's `procedureCheck`, R-3.10.52).
  const { app, vault } = await launch();
  await vault.write("Hand-over.md", `---
type: procedure
inputs: [client]
---
# Hand-over

- [ ] Send {{client}} the welcome email @due(+1d)
- [ ] Is a contract needed?
  - [ ] Yes → [[#Contract]]
  - [ ] No

## Contract
- [ ] Draft the contract for {{client}} @due(+3d)
`);
  await openNote(app, "Hand-over");
  const sheet = { role: "region", name: "Writing a procedure" } as const;
  await app.waitFor(sheet, 20_000);
  await app.waitForText("Options under a step. The arrow names the section that follows.", 15_000);
  await app.waitFor({ role: "button", name: "Start procedure…", within: sheet }, 15_000);
  await keep(app, testInfo, "writing a procedure");

  // Rename the section the option points at: the option's link breaks, and the problem shows.
  await app.click({ role: "button", name: "Contract", within: { role: "navigation", name: "Outline" } });
  await app.press("End");
  await app.type({ role: "textbox", name: "Text of Hand-over" }, "s");
  const problems = { role: "region", name: "Problems" } as const;
  await app.waitFor(problems, 15_000);
  await app.waitForText("No section “Contract” for this option to lead to.", 15_000);
  await expect.poll(() => vault.read("Hand-over.md"), { timeout: 10_000 }).toContain("\n## Contracts\n");
  await keep(app, testInfo, "a broken section link as a problem");

  // Hide the sheet: "?" takes its place, the problem stays; "?" brings the sheet back.
  await app.click({ role: "button", name: "Hide", within: sheet });
  await app.waitFor({ role: "button", name: "Show procedure help" }, 15_000);
  await app.waitFor(problems, 15_000);
  expect(await app.exists(sheet)).toBe(false);
  await keep(app, testInfo, "procedure help hidden");
  await app.click({ role: "button", name: "Show procedure help" });
  await app.waitFor(sheet, 15_000);
  await keep(app, testInfo, "procedure help shown again");
});

test("R-3.10.53, R-3.6.99: in a procedure note \"/\" adds a decision, a section and an input, the note clean after each", async ({ launch }, testInfo) => {
  // docs/proposals/procedure-guidance.md §3.4, step 6: the three items after Task, each one change
  // written by the core (`editProcedure`); Input asks for a name at the "/", refusing one it can't be.
  const { app, vault } = await launch();
  await vault.write("Hand-over.md", "---\ntype: procedure\ninputs: [client]\n---\n# Hand-over\n\n- [ ] Send {{client}} the welcome email @due(+1d)\n");
  await openNote(app, "Hand-over");
  const sheet = { role: "region", name: "Writing a procedure" } as const;
  await app.waitFor(sheet, 20_000);
  await app.waitForText("Type / for Decision, Section and Input.", 15_000);
  await openNoteAtEnd(app, "Hand-over");
  const editor = { role: "textbox", name: "Text of Hand-over" } as const;
  // CodeMirror takes a pick 75 ms after its list shows (`interactionDelay`).
  const pickShown = async (name: string) => {
    await app.waitFor({ role: "option", name }, 15_000);
    await new Promise((resolve) => setTimeout(resolve, 150));
    await app.press("Enter");
  };

  // Decision: the question selected, so typing replaces it; its section at the end.
  await app.type(editor, "/");
  await app.waitFor({ role: "option", name: "Input" }, 15_000);
  await keep(app, testInfo, "slash menu in a procedure");
  await app.type(editor, "dec");
  await pickShown("Decision");
  await app.type(editor, "Is a contract needed?");
  await expect.poll(() => vault.read("Hand-over.md"), { timeout: 10_000 }).toContain("- [ ] Is a contract needed?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n\n## New section\n- [ ] …\n");
  expect(await app.exists({ role: "region", name: "Problems" })).toBe(false);

  // Section: `## ` and an empty step, at the end.
  await app.press(`${MOD}+End`);
  await app.type(editor, "/sect");
  await pickShown("Section");
  await app.type(editor, "Later");
  await expect.poll(() => vault.read("Hand-over.md"), { timeout: 10_000 }).toContain("\n## Later\n- [ ] ");

  // Input: a name field at the "/"; a template variable is refused with why, a good name goes in.
  await app.press(`${MOD}+End`);
  await app.type(editor, "/inp");
  await pickShown("Input");
  const field = { role: "textbox", name: "Name of the input" } as const;
  await app.waitFor(field, 15_000);
  await app.type(field, "date");
  await app.press("Enter");
  await app.waitForText("title, date, time and cursor are reserved. Pick another name.", 15_000);
  await keep(app, testInfo, "input field refusing a name");
  await app.press(`${MOD}+a`);
  await app.type(field, "owner");
  await app.press("Enter");
  await expect.poll(() => vault.read("Hand-over.md"), { timeout: 10_000 }).toContain("inputs: [client, owner]\n");
  expect(await vault.read("Hand-over.md")).toContain("\n## Later\n- [ ] {{owner}}");
  expect(await app.exists({ role: "region", name: "Problems" })).toBe(false);
  await keep(app, testInfo, "a procedure written with the slash items");
});

test("R-3.6.118, R-3.10.54: the Start dialog previews the run with the values typed, its dates and its branches", async ({ launch }, testInfo) => {
  // docs/proposals/procedure-guidance.md §3.5, step 7: the core's `previewRun`, nothing written.
  const { app, vault } = await launch();
  const text = `---
type: procedure
inputs: [client]
---
# Hand-over

- [ ] Send {{client}} the welcome email @due(+2d)
- [ ] Is a contract needed?
  - [ ] Yes → [[#Contract]]
  - [ ] No

## Contract
- [ ] Draft the contract for {{client}}
`;
  await vault.write("Hand-over.md", text);
  await openNote(app, "Hand-over");
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "Start procedure…" });
  const dialog = { role: "dialog", name: "Start “Hand-over”" } as const;
  await app.waitFor(dialog, 15_000);
  const preview = { role: "region", name: "Preview", within: dialog } as const;
  await app.waitFor(preview, 15_000);
  // Before a value: the run keeps `{{client}}`, as it would be written.
  await app.waitForText("Send {{client}} the welcome email", 15_000);
  await app.type({ role: "textbox", name: "client", within: dialog }, "Acme");
  await app.waitForText("Hand-over: Acme", 15_000);
  await app.waitForText("Send Acme the welcome email", 15_000);
  await app.waitForText("Goes to Inbox", 15_000);
  // The relative date as a date, in the app's date format.
  const due = new Date(`${localDay(2)}T00:00:00Z`).toLocaleDateString("en-US", { timeZone: "UTC", month: "short", day: "numeric" });
  await app.waitForText(new RegExp(`Due .*${due}`, "u"), 15_000);
  await keep(app, testInfo, "start dialog with the run preview");
  // The branch under its option, closed until opened.
  const then = { role: "button", name: "Then: Contract", within: dialog } as const;
  await app.waitFor(then, 15_000);
  expect(await app.evaluate<string | null>('return document.querySelector(".run-preview__then[aria-controls]")?.getAttribute("aria-expanded") ?? null;')).toBe("false");
  await app.click(then);
  await app.waitForText("Draft the contract for Acme", 15_000);
  expect(await app.evaluate<string | null>('return document.querySelector(".run-preview__then[aria-controls]")?.getAttribute("aria-expanded") ?? null;')).toBe("true");
  await keep(app, testInfo, "run preview with a branch open");
  // Nothing was written by the preview.
  expect((await vault.readIfThere("Inbox.md")) ?? "").not.toContain("Hand-over");
  expect(await vault.read("Hand-over.md")).toBe(text);
  await app.press("Escape");
});

test("R-3.6.118: with a long preview the Start dialog keeps its title and its buttons in view, the fields and preview scroll", async ({ launch }, testInfo) => {
  // docs/proposals/procedure-guidance.md, implementation notes, "The dialog": the form scrolls
  // between title and buttons.
  const { app, vault } = await launch();
  const steps = Array.from({ length: 30 }, (_, i) => `- [ ] Step ${String(i + 1)} for {{client}}`).join("\n");
  await vault.write("Long run.md", `---\ntype: procedure\ninputs: [client]\n---\n# Long run\n\n${steps}\n`);
  await openNote(app, "Long run");
  await app.click({ role: "button", name: "More for this note" });
  await app.click({ role: "menuitem", name: "Start procedure…" });
  const dialog = { role: "dialog", name: "Start “Long run”" } as const;
  await app.waitFor(dialog, 15_000);
  // The note itself holds the same step, so wait for it in the dialog's preview (it comes after a
  // 150 ms pause and the core's answer); measuring before it arrived saw a short dialog.
  await expect
    .poll(() => app.evaluate<boolean>(`return document.querySelector(".dialog--procedure .run-preview")?.textContent?.includes("Step 30 for {{client}}") ?? false;`), { timeout: 15_000 })
    .toBe(true);
  const layout = await app.evaluate<{ scrolls: boolean; titleIn: boolean; actionsIn: boolean }>(`
    const d = document.querySelector(".dialog--procedure").getBoundingClientRect();
    const inside = (sel) => { const r = document.querySelector(".dialog--procedure " + sel).getBoundingClientRect(); return r.top >= d.top && r.bottom <= d.bottom; };
    const body = document.querySelector(".dialog--procedure .procedure__body");
    return { scrolls: body.scrollHeight > body.clientHeight, titleIn: inside(".dialog__title"), actionsIn: inside(".dialog__actions") };`);
  expect(layout).toEqual({ scrolls: true, titleIn: true, actionsIn: true });
  await keep(app, testInfo, "start dialog with a long preview");
  await app.press("Escape");
});
