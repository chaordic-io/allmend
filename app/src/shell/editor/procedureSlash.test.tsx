// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.99 as amended for procedures, R-3.10.53 (docs/proposals/procedure-guidance.md §3.4, step 6):
// in a procedure note the "/" menu offers Decision, Section and Input after Task, each one editor
// change (one undo) whose text the core writes (`editProcedure`, which the fake core answers with
// the real core); Input asks for a name in a small field at the "/", marking a refused name with
// why. Elsewhere they are not offered.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { undo } from "@codemirror/commands";
import type { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { coreProcedureCheck } from "../../test/coreParse";
import { acceptPick, menuLabels, openNoteWithText, typeAtEnd } from "../../test/editor";
import { settle } from "../../test/settle";

const PATH = "procedures/Hand-over.md" as NotePath;
const PROCEDURE = "---\ntype: procedure\ninputs: [client]\n---\n# Hand-over\n\n- [ ] Send {{client}} the welcome email @due(+1d)";
const PLAIN = "# Plain\n\n- [ ] Send the welcome email";
const ITEMS = ["Link…", "Link to a task…", "Task", "Heading 1", "Heading 2", "Heading 3", "Bulleted list", "Numbered list", "Quote", "Code block", "Diagram", "Math", "Table", "Date", "Template"];

/** The procedure note opened, its "/" menu showing once the core's check has found it a procedure. */
async function openProcedure(text = PROCEDURE) {
  const opened = await openNoteWithText(PATH, text);
  // The side panel's sheet shows the check has answered (R-3.6.165).
  await screen.findByRole("region", { name: en["procedure.helpTitle"] });
  return opened;
}

/** Types "/" and `filter` on a new line at the end, and picks the one item it leaves. */
async function pick(root: ShadowRoot, editor: EditorView, filter: string, label: string) {
  typeAtEnd(editor, `/${filter}`);
  await waitFor(() => {
    expect(menuLabels(root)).toEqual([label]);
  });
  await acceptPick(editor);
  // The core's answer lands, and what it starts (the edit, the check, a field), inside act.
  await settle();
}

/** One undo, and the parse and check it starts settled: the text it leaves. */
async function undoOnce(editor: EditorView): Promise<string> {
  act(() => {
    expect(undo(editor)).toBe(true);
  });
  await settle();
  return editor.state.doc.toString();
}

const selected = (editor: EditorView) => editor.state.sliceDoc(editor.state.selection.main.from, editor.state.selection.main.to);
const textBeforeCursor = (editor: EditorView) => {
  const head = editor.state.selection.main.head;
  return editor.state.sliceDoc(editor.state.doc.lineAt(head).from, head);
};

describe("R-3.10.53: the \"/\" menu in a procedure note", () => {
  it("offers Decision, Section and Input after Task in a procedure, and not in another note", async () => {
    const { root, editor } = await openProcedure();
    typeAtEnd(editor, "/");
    await waitFor(() => {
      expect(menuLabels(root)).toEqual([...ITEMS.slice(0, 3), en["procedure.helpDecision"], en["procedure.helpSection"], en["procedure.helpInput"], ...ITEMS.slice(3)]);
    });
  });

  it("leaves them out of a note that is no procedure", async () => {
    const { root, editor } = await openNoteWithText("notes/Plain.md" as NotePath, PLAIN);
    typeAtEnd(editor, "/");
    await waitFor(() => {
      expect(menuLabels(root)).toEqual(ITEMS);
    });
    typeAtEnd(editor, "decis", false);
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(menuLabels(root)).toEqual([]);
  });

  it("Decision writes the question with Yes and No and a section at the end, the question selected; the note stays clean; one undo takes it back", async () => {
    const { root, editor } = await openProcedure();
    await pick(root, editor, "decis", en["procedure.helpDecision"]);
    const want = `${PROCEDURE}\n- [ ] Question?\n  - [ ] Yes → [[#New section]]\n  - [ ] No\n\n## New section\n- [ ] …\n`;
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(want);
    });
    expect(selected(editor)).toBe(en["slash.decisionQuestion"]);
    // Lint-clean as the core checks it (R-3.10.52): no problems listed.
    expect(coreProcedureCheck(PATH, want)?.problems).toEqual([]);
    expect(screen.queryByRole("region", { name: en["procedure.problemsTitle"] })).toBeNull();
    expect(await undoOnce(editor)).toBe(`${PROCEDURE}\n`);
  });

  it("Section writes `## ` and an empty step, the cursor after `## `; one undo takes it back", async () => {
    const { root, editor } = await openProcedure();
    await pick(root, editor, "sect", en["procedure.helpSection"]);
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n## \n- [ ] `);
    });
    expect(textBeforeCursor(editor)).toBe("## ");
    expect(await undoOnce(editor)).toBe(`${PROCEDURE}\n`);
  });

  it("says so when the core can't put a Decision where the cursor is", async () => {
    const { root, editor, core } = await openProcedure();
    vi.spyOn(core, "editProcedure").mockRejectedValueOnce(new CoreError("invalid"));
    await pick(root, editor, "decis", en["procedure.helpDecision"]);
    // Said in the note's polite live region (as a table op's result is, R-3.6.65).
    expect(await screen.findByText(en["slash.procedureFailed"])).toHaveAttribute("aria-live", "polite");
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
  });
});

describe("R-3.10.53: Input's name field", () => {
  const field = async () => {
    const dialog = await screen.findByRole("dialog", { name: en["procedure.helpInput"] });
    return { dialog, input: within(dialog).getByLabelText(en["slash.inputLabel"]) };
  };
  /** Picks Input, adds a name and closes the field with Escape before the core answers. */
  const addThenClose = async (root: ShadowRoot, editor: EditorView) => {
    await pick(root, editor, "inp", en["procedure.helpInput"]);
    const { input } = await field();
    await userEvent.type(input, "partner{Enter}");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: en["procedure.helpInput"] })).toBeNull();
    });
  };

  it("opens at the \"/\", marks a name an input can't be with why, then adds a good one to `inputs:` and the cursor; one undo takes both back", async () => {
    const { root, editor } = await openProcedure();
    await pick(root, editor, "inp", en["procedure.helpInput"]);
    const { dialog, input } = await field();
    expect(input).toHaveFocus();
    await userEvent.type(input, "date{Enter}");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["slash.inputVariable"]);
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
    // Typing clears the mark; a colon is refused with its own reason.
    await userEvent.clear(input);
    expect(input).toHaveAttribute("aria-invalid", "false");
    await userEvent.type(input, "a:b{Enter}");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(en["slash.inputCharacter"]);
    await userEvent.clear(input);
    await userEvent.type(input, "plan owner");
    await userEvent.click(within(dialog).getByRole("button", { name: en["slash.inputAdd"] }));
    const want = PROCEDURE.replace("inputs: [client]", "inputs: [client, plan owner]");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`${want}\n{{plan owner}}`);
    });
    expect(screen.queryByRole("dialog", { name: en["procedure.helpInput"] })).toBeNull();
    expect(textBeforeCursor(editor)).toBe("{{plan owner}}");
    expect(editor.hasFocus).toBe(true);
    expect(await undoOnce(editor)).toBe(`${PROCEDURE}\n`);
  });

  it("an input there already changes no frontmatter", async () => {
    const { root, editor } = await openProcedure();
    await pick(root, editor, "inp", en["procedure.helpInput"]);
    const { input } = await field();
    await userEvent.type(input, "Client{Enter}");
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n{{client}}`);
    });
  });

  it("Escape closes it, writes nothing and gives the note the focus", async () => {
    const { root, editor } = await openProcedure();
    await pick(root, editor, "inp", en["procedure.helpInput"]);
    const { input } = await field();
    await userEvent.type(input, "client{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: en["procedure.helpInput"] })).toBeNull();
    });
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
    expect(editor.hasFocus).toBe(true);
  });

  it("closed while the core answers, writes nothing once the answer comes", async () => {
    const { root, editor, core } = await openProcedure();
    const real = core.editProcedure.bind(core);
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.spyOn(core, "editProcedure").mockImplementationOnce((...args) => gate.then(() => real(...args)));
    await addThenClose(root, editor);
    await act(async () => {
      release();
      await gate;
    });
    await settle();
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
  });

  it("closed while the core answers, still reports an unexpected failure", async () => {
    const { root, editor, core } = await openProcedure();
    let fail: () => void = () => undefined;
    const gate = new Promise<never>((_, reject) => {
      fail = () => {
        reject(new CoreError("internal"));
      };
    });
    vi.spyOn(core, "editProcedure").mockImplementationOnce(() => gate);
    await addThenClose(root, editor);
    await act(async () => {
      fail();
      await gate.catch(() => undefined);
    });
    expect(await screen.findByText(en["error.internal"])).toBeInTheDocument();
    expect(screen.queryByText(en["slash.procedureFailed"])).toBeNull();
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
  });

  it("says so and closes when the core can't put the input in, with no reason for the name", async () => {
    const { root, editor, core } = await openProcedure();
    vi.spyOn(core, "editProcedure").mockRejectedValueOnce(new CoreError("invalid"));
    await pick(root, editor, "inp", en["procedure.helpInput"]);
    const { input } = await field();
    await userEvent.type(input, "partner{Enter}");
    expect(await screen.findByText(en["slash.procedureFailed"])).toHaveAttribute("aria-live", "polite");
    expect(screen.queryByRole("dialog", { name: en["procedure.helpInput"] })).toBeNull();
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
  });

  it("reports an unexpected failure and closes", async () => {
    const { root, editor, core } = await openProcedure();
    vi.spyOn(core, "editProcedure").mockRejectedValueOnce(new CoreError("internal"));
    await pick(root, editor, "inp", en["procedure.helpInput"]);
    const { input } = await field();
    await userEvent.type(input, "partner{Enter}");
    expect(await screen.findByText(en["error.internal"])).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: en["procedure.helpInput"] })).toBeNull();
    expect(screen.queryByText(en["slash.procedureFailed"])).toBeNull();
    expect(editor.state.doc.toString()).toBe(`${PROCEDURE}\n`);
  });
});
