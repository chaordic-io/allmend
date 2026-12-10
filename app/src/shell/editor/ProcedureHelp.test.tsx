// SPDX-License-Identifier: AGPL-3.0-or-later
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, ProcedureCheck, ProcedureSummary } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { LOCALES } from "../../i18n/locales";
import { coreParse, coreProcedureCheck } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { openedEditor } from "../../test/editor";
import { VAULT } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";

// R-3.6.165 (docs/proposals/procedure-guidance.md §3.3, step 4): a procedure note's side panel
// starts with its problems and "Writing a procedure", from the core's check of the live text
// (`procedureCheck`, R-3.10.52), which the fake core answers with the real core.

const PATH = "procedures/Hand-over.md" as NotePath;
const PROCEDURE = `---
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
`;
const SUMMARY: ProcedureSummary = { vault: VAULT.id, path: PATH, title: "Hand-over", project: null, inputs: ["client"] };

/** The app with the note at `path` holding `text` opened, the procedure listed as the core lists it. */
async function openText(text: string, path: NotePath = PATH, listed = true) {
  const core = createDemoCore({ conflicts: false });
  core.data.notes[path] = { text, parsed: coreParse(path, text), hash: `h-${path}` };
  if (listed) core.data.procedures = [{ ...SUMMARY, path }];
  window.location.hash = `#/notes/${encodeURIComponent(path).replace("%2F", "/")}`;
  const view = renderApp({ core });
  const opened = await openedEditor();
  return { ...view, ...opened, core };
}

const sheet = () => screen.queryByRole("region", { name: en["procedure.helpTitle"] });
const problems = () => screen.queryByRole("region", { name: en["procedure.problemsTitle"] });
const showHelp = () => screen.queryByRole("button", { name: en["procedure.helpShow"] });
const cursorLine = (editor: EditorView) => editor.state.doc.lineAt(editor.state.selection.main.head).number;
const lineOf = (editor: EditorView, needle: string) => editor.state.doc.toString().split("\n").findIndex((l) => l.includes(needle)) + 1;
const say = (key: keyof typeof en, values: Record<string, string | number> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replaceAll(`{${k}}`, String(v)), en[key]);
const status = () => present(document.querySelector<HTMLElement>(".procedure-side [role='status']"));

/** Replaces `from` with `to` in the editor's text, as typing would. */
function replace(editor: EditorView, from: string, to: string) {
  const at = editor.state.doc.toString().indexOf(from);
  expect(at).toBeGreaterThanOrEqual(0);
  act(() => {
    editor.dispatch({ changes: { from: at, to: at + from.length, insert: to } });
  });
}

describe("R-3.6.165: Writing a procedure", () => {
  it("shows on a procedure only, first in the side panel, each part with its example, ending in Start procedure…", async () => {
    await openText(PROCEDURE);
    const region = await waitFor(() => present(sheet()));
    // The first block of the side panel, above the Outline.
    const side = present(region.closest<HTMLElement>(".note__side"));
    const outline = present(side.querySelector("nav.outline"));
    expect(region.compareDocumentPosition(outline) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const parts = within(region).getAllByRole("term").map((t) => t.textContent);
    expect(parts).toEqual([en["procedure.helpStep"], en["procedure.helpDecision"], en["procedure.helpSection"], en["procedure.helpInput"], en["procedure.helpDate"]]);
    const examples = [...region.querySelectorAll("code")].map((c) => c.textContent);
    expect(examples).toEqual([
      "- [ ] Send the welcome email",
      "- [ ] Is a contract needed?\n  - [ ] Yes → [[#Contract]]",
      "## Contract",
      "inputs: [client]\n{{client}}",
      "@due(+3d)",
    ]);
    expect(within(region).getByText(en["procedure.helpDecisionText"])).toBeInTheDocument();
    // The "/" menu's procedure items, before Start procedure… (R-3.6.165, R-3.10.53).
    const slash = within(region).getByText(en["procedure.helpSlash"]);
    expect(slash.compareDocumentPosition(within(region).getByRole("button", { name: en["procedure.start"] })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // A clean procedure has no problems to list.
    expect(problems()).toBeNull();
    expect(status()).toHaveTextContent("");
    // "Start procedure…" opens the start dialog, as the "…" menu's does (R-3.6.118).
    await userEvent.click(within(region).getByRole("button", { name: en["procedure.start"] }));
    expect(await screen.findByRole("dialog", { name: say("procedure.startTitle", { title: "Hand-over" }) })).toBeInTheDocument();
  });

  it("is not on a plain note, and comes the moment the note is marked in its text", async () => {
    const { editor } = await openText("# Plain\n\n- [ ] Pick\n  - [ ] A → [[#Nowhere]]\n", "notes/Plain.md" as NotePath, false);
    // The side panel is drawn (its outline), with no sheet and no problems.
    await screen.findByRole("navigation", { name: en["outline.title"] });
    expect(sheet()).toBeNull();
    expect(problems()).toBeNull();
    expect(showHelp()).toBeNull();
    act(() => {
      editor.dispatch({ changes: { from: 0, insert: "---\ntype: procedure\n---\n" } });
    });
    const region = await waitFor(() => present(sheet()));
    // Not listed by the core yet (unsaved): no Start button.
    expect(within(region).queryByRole("button", { name: en["procedure.start"] })).toBeNull();
    expect(await screen.findByRole("region", { name: en["procedure.problemsTitle"] })).toHaveTextContent(say("procedure.problemMissingSection", { name: "Nowhere" }));
  });

  it("hides, stays hidden on this device, and comes back with “?”", async () => {
    const first = await openText(PROCEDURE);
    const region = await waitFor(() => present(sheet()));
    const hide = within(region).getByRole("button", { name: en["procedure.helpHide"] });
    expect(hide).toHaveAttribute("aria-expanded", "true");
    expect(document.getElementById(present(hide.getAttribute("aria-controls")))).toBeInTheDocument();
    await userEvent.click(hide);
    expect(sheet()).toBeNull();
    const show = present(showHelp());
    expect(show).toHaveAttribute("aria-expanded", "false");
    expect(show).toHaveFocus();
    expect(window.localStorage.getItem("procedureHelpOpen")).toBe("false");
    first.unmount();
    // Another procedure, opened later on this device: closed.
    await openText(PROCEDURE.replace("Hand-over", "Release"), "procedures/Release.md" as NotePath);
    await waitFor(() => {
      expect(showHelp()).toBeInTheDocument();
    });
    expect(sheet()).toBeNull();
    await userEvent.click(present(showHelp()));
    const again = present(sheet());
    expect(within(again).getByRole("button", { name: en["procedure.helpHide"] })).toHaveFocus();
    expect(window.localStorage.getItem("procedureHelpOpen")).toBeNull();
  });

  it("lists the problems of the live text above the sheet, never hidden; a click or Enter goes to the line", async () => {
    const { editor } = await openText(PROCEDURE);
    await waitFor(() => present(sheet()));
    // Break the option's link: the problem appears, named and with its line, and is announced.
    replace(editor, "[[#Contract]]", "[[#Contracts]]");
    const list = await screen.findByRole("region", { name: en["procedure.problemsTitle"] });
    const line = lineOf(editor, "[[#Contracts]]");
    const item = within(list).getByRole("button", { name: new RegExp(say("procedure.problemLine", { line })) });
    expect(item).toHaveTextContent(say("procedure.problemMissingSection", { name: "Contracts" }));
    expect(item).toHaveClass("procedure-problems__item--error");
    expect(list.compareDocumentPosition(present(sheet())) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(status()).toHaveTextContent("1 problem in this procedure");
    await userEvent.click(item);
    expect(cursorLine(editor)).toBe(line);
    expect(editor.hasFocus).toBe(true);
    // An unknown input and an `inputs:` that is no list of names, each with its own message.
    replace(editor, "Draft the contract for {{client}}", "Draft the contract for {{owner}}");
    replace(editor, "inputs: [client]", "inputs: [client, {bad: 1}]");
    await waitFor(() => {
      expect(within(list).getAllByRole("button")).toHaveLength(3);
    });
    const texts = within(list).getAllByRole("button").map((b) => b.textContent);
    expect(texts[0]).toContain(say("procedure.problemInvalidInputs"));
    expect(texts[2]).toContain(say("procedure.problemUnknownInput", { name: "owner" }));
    expect(status()).toHaveTextContent("3 problems in this procedure");
    // Hidden, the sheet takes the problems with it never: they stay; Enter goes to a line too.
    await userEvent.click(within(present(sheet())).getByRole("button", { name: en["procedure.helpHide"] }));
    const unknown = within(present(problems())).getAllByRole("button")[2];
    act(() => {
      present(unknown).focus();
    });
    await userEvent.keyboard("{Enter}");
    expect(cursorLine(editor)).toBe(lineOf(editor, "{{owner}}"));
    // Fixed, the list goes.
    replace(editor, "{{owner}}", "{{client}}");
    replace(editor, "inputs: [client, {bad: 1}]", "inputs: [client]");
    replace(editor, "[[#Contracts]]", "[[#Contract]]");
    await waitFor(() => {
      expect(problems()).toBeNull();
    });
    expect(status()).toHaveTextContent("");
  });

  it("a failed check is reported, keeps the last answer, and the next edit is checked again", async () => {
    const { editor, core } = await openText(PROCEDURE);
    await waitFor(() => present(sheet()));
    replace(editor, "[[#Contract]]", "[[#Contracts]]");
    const list = await screen.findByRole("region", { name: en["procedure.problemsTitle"] });
    // The check of the fixed text fails: said once as a toast, the problem and the sheet stay.
    core.failNext("procedureCheck", new CoreError("io", "the core could not check"));
    replace(editor, "[[#Contracts]]", "[[#Contract]]");
    await waitFor(() => {
      expect(screen.getAllByText(en["error.io"])).toHaveLength(1);
    });
    expect(problems()).toBe(list);
    expect(list).toHaveTextContent(say("procedure.problemMissingSection", { name: "Contracts" }));
    expect(sheet()).toBeInTheDocument();
    // The queue is not stuck: the next edit is checked, and the fixed procedure has no problems.
    replace(editor, "- [ ] No\n", "- [ ] No, not now\n");
    await waitFor(() => {
      expect(problems()).toBeNull();
    });
    expect(screen.getAllByText(en["error.io"])).toHaveLength(1);
  });

  it("Start procedure… saves the editor first and asks for the inputs just written (E13)", async () => {
    const { editor, core } = await openText(PROCEDURE);
    // The core lists a procedure's inputs from its saved file, as the real core does.
    core.procedures = (vault) =>
      Promise.resolve(core.data.procedures.filter((p) => p.vault === vault).map((p) => ({ ...p, inputs: present(coreProcedureCheck(p.path, present(core.data.notes[p.path]).text)).inputs })));
    const region = await waitFor(() => present(sheet()));
    replace(editor, "inputs: [client]", "inputs: [client, owner]");
    // At once, before the editor's own save.
    await userEvent.click(within(region).getByRole("button", { name: en["procedure.start"] }));
    const dialog = await screen.findByRole("dialog", { name: say("procedure.startTitle", { title: "Hand-over" }) });
    expect(within(dialog).getByLabelText("owner")).toBeInTheDocument();
    expect(present(core.data.notes[PATH]).text).toContain("inputs: [client, owner]");
  });

  it("checks one text at a time, the latest last, as the editor parses", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.notes[PATH] = { text: PROCEDURE, parsed: coreParse(PATH, PROCEDURE), hash: "h" };
    core.data.procedures = [SUMMARY];
    let running = 0;
    let most = 0;
    const releases: (() => void)[] = [];
    const asked: string[] = [];
    core.procedureCheck = (path, text) => {
      running += 1;
      most = Math.max(most, running);
      asked.push(text);
      return new Promise<ProcedureCheck | null>((resolve) => {
        releases.push(() => {
          running -= 1;
          resolve(coreProcedureCheck(path, text));
        });
      });
    };
    window.location.hash = `#/notes/${PATH}`;
    renderApp({ core });
    const { editor } = await openedEditor();
    await waitFor(() => {
      expect(releases.length).toBeGreaterThan(0);
    });
    // Three edits while the first check runs: they wait as one, the latest text.
    for (const name of ["A", "AB", "ABC"]) {
      act(() => {
        editor.dispatch({ changes: { from: editor.state.doc.length, insert: `- [ ] Pick ${name}\n  - [ ] ${name} → [[#${name}]]\n` } });
      });
      await waitFor(() => {
        expect(editor.state.doc.toString()).toContain(`[[#${name}]]`);
      });
    }
    await waitFor(() => {
      expect(asked.length).toBe(1);
    });
    while (releases.length > 0) {
      await act(async () => {
        present(releases.shift())();
        await Promise.resolve();
      });
      await new Promise((r) => setTimeout(r, 20));
    }
    expect(most).toBe(1);
    expect(asked.at(-1)).toBe(editor.state.doc.toString());
    expect(asked.length).toBeLessThan(4);
    const list = await screen.findByRole("region", { name: en["procedure.problemsTitle"] });
    expect(within(list).getAllByRole("button")).toHaveLength(3);
  });
});

describe("R-3.6.165: the sheet's words per market", () => {
  const dir = join(import.meta.dirname, "../../i18n/locales");
  it.each(LOCALES)("%s: the closing line names the \"/\" menu's Decision, Section and Input as the menu does (R-3.10.53)", (locale) => {
    const words = JSON.parse(readFileSync(join(dir, `${locale}.json`), "utf8")) as Record<string, string>;
    const line = present(words["procedure.helpSlash"]).toLocaleLowerCase(locale);
    expect(line).toContain("/");
    for (const key of ["procedure.helpDecision", "procedure.helpSection", "procedure.helpInput"]) {
      expect(line).toContain(present(words[key]).toLocaleLowerCase(locale));
    }
  });
  const examples = join(import.meta.dirname, "../../../../crates/vault-core/src/vault/procedure_example");
  it.each(LOCALES)("%s: names the input, section, decision and option of its worked example, and its examples check clean", (locale) => {
    const words = JSON.parse(readFileSync(join(dir, `${locale}.json`), "utf8")) as Record<string, string>;
    const example = readFileSync(join(examples, `${locale}.md`), "utf8");
    const input = present(words["procedure.helpInputExample"]);
    const section = present(words["procedure.helpSectionExample"]);
    const decision = present(words["procedure.helpDecisionExample"]);
    const option = present(words["procedure.helpOptionExample"]);
    // The same words as the example "New procedure" writes (R-3.1.90; proposal §3.6).
    expect(example).toContain(`\ninputs: [${input}]\n`);
    expect(example).toContain(`\n## ${section}\n`);
    expect(example).toContain(`\n- [ ] ${decision}\n  - [ ] ${option} → [[#${section}]]\n`);
    expect(present(words["procedure.problemInvalidInputs"])).toContain(`inputs: [${input}]`);
    // The sheet's examples, put together as a procedure, are one the core finds nothing wrong with.
    const text = `---\ntype: procedure\ninputs: [${input}]\n---\n# P\n\n- [ ] ${present(words["procedure.helpStepExample"])} {{${input}}} @due(+3d)\n- [ ] ${decision}\n  - [ ] ${option} → [[#${section}]]\n\n## ${section}\n- [ ] ${decision}\n`;
    const check = present(coreProcedureCheck("procedures/P.md", text));
    expect(check.problems).toEqual([]);
    expect(check.sections).toEqual([section]);
    expect(check.inputs).toEqual([input]);
  });
});
