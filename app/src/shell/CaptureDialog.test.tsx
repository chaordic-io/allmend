// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../core/errors";
import en from "../i18n/locales/en-US.json";
import fr from "../i18n/locales/fr-FR.json";
import { createDemoCore } from "../test/demoData";
import { emptyPreview } from "../test/fakeCore";
import { present, ready, renderApp } from "../test/render";
import { afterPaint } from "./tasks/optimistic";

async function openCapture(languages = ["en-US"], keyboard: "mac" | "other" = "other") {
  const core = createDemoCore({ conflicts: false });
  renderApp({ core, languages, keyboard });
  await ready();
  await userEvent.keyboard("q");
  const dialog = await screen.findByRole("dialog");
  const input = within(dialog).getAllByRole("combobox")[0] as HTMLInputElement;
  return { core, dialog, input };
}

// The question is "Create project “Errands”?" with its name and folder (product owner, 2026-12-26:
// docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md), where
// it was "New project “Errands” in:" with the folder only.
const ERRANDS = "Create project “Errands”?";
const CREATE = en["project.createYes"];
const DROP = en["project.createNo"];

/** The question saving a new project's capture asks: its dialog, its name field and its folder select. */
function folderQuestion() {
  const dialog = screen.getByRole("dialog", { name: ERRANDS });
  return { dialog, name: within(dialog).getByRole("textbox", { name: en["project.createName"] }), folder: within(dialog).getByRole("combobox", { name: en["project.createFolder"] }) };
}

/** Quick capture with "Prune roses #Errands" typed and Enter pressed: its project question asked. */
async function askFolder() {
  const opened = await openCapture();
  await userEvent.type(opened.input, "Prune roses #Errands");
  await screen.findByText("New project: Errands");
  await userEvent.keyboard("{Enter}");
  return { ...opened, ...folderQuestion() };
}

/** Back from the folder question: the capture's text as typed, focused, and nothing saved. */
function expectBackAtText(core: { readonly captured: readonly unknown[] }) {
  const back = within(screen.getByRole("dialog", { name: en["capture.title"] })).getAllByRole("combobox")[0];
  expect(back).toHaveValue("Prune roses #Errands");
  expect(back).toHaveFocus();
  expect(core.captured).toHaveLength(0);
}

describe("R-3.6.18: quick capture with the core's chips", () => {
  it("highlights the phrases the core recognised, inline and as chips", async () => {
    const { core, dialog, input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow 3pm p1 #work");
    const chips = await within(dialog).findByRole("group", { name: en["capture.chips"] });
    expect(within(chips).getAllByRole("button").map((b) => b.textContent)).toEqual(["Due tomorrow 3pm ×", "Priority p1 ×"]);
    const marks = [...dialog.querySelectorAll("mark")].map((m) => m.textContent);
    expect(marks).toEqual(["tomorrow 3pm", "p1"]);
    // The preview names the vault, whose projects a `#Name` matches (R-3.7.15).
    // With the date order the setting gives (null: follow the language; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    expect(core.previews.at(-1)).toEqual({ text: "Call Bob tomorrow 3pm p1 #work", ignored: [], locale: "en-US", vault: "v-personal", dateOrder: null });
  });

  it("turns a chip back into text when clicked, and saves with that span ignored", async () => {
    const { core, dialog, input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow 3pm p1");
    await userEvent.click(await within(dialog).findByRole("button", { name: "Keep “tomorrow 3pm” as text (Due)" }));
    await waitFor(() => {
      expect(within(dialog).queryByRole("button", { name: "Keep “tomorrow 3pm” as text (Due)" })).toBeNull();
    });
    expect(core.previews.at(-1)?.ignored).toEqual([{ start: 9, end: 21 }]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.submit"] }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    // With the date order the setting gives (null: follow the language; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    expect(core.captured[0]).toEqual({ vault: "v-personal", text: "Call Bob tomorrow 3pm p1", ignored: [{ start: 9, end: 21 }], locale: "en-US", date_order: null });
  });

  // Clicking the highlighted words keeps them as text, as Todoist does (product owner, 2026-11-27).
  /** Lays the mark with these words out at x 100–200 (jsdom draws nothing), as the browser would. */
  const layOut = async (dialog: HTMLElement, words: string) => {
    const mark = await waitFor(() => present([...dialog.querySelectorAll("mark")].find((m) => m.textContent === words)));
    mark.getClientRects = () => [new DOMRect(100, 0, 100, 30)] as unknown as DOMRectList;
  };
  const click = (input: HTMLInputElement, x: number, caret: number, to = x) => {
    fireEvent.mouseDown(input, { clientX: x, clientY: 10, button: 0 });
    input.setSelectionRange(caret, caret);
    fireEvent.mouseUp(input, { clientX: to, clientY: 10, button: 0 });
  };

  it("keeps a highlighted phrase as text when it is clicked, with the caret where the click was", async () => {
    const { core, dialog, input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow 3pm p1");
    await layOut(dialog, "tomorrow 3pm");
    click(input, 150, 12);
    await waitFor(() => {
      expect(core.previews.at(-1)?.ignored).toEqual([{ start: 9, end: 21 }]);
    });
    expect(within(dialog).queryByRole("button", { name: "Keep “tomorrow 3pm” as text (Due)" })).toBeNull();
    expect(input).toHaveValue("Call Bob tomorrow 3pm p1");
    expect(input.selectionStart).toBe(12);
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.submit"] }));
    await waitFor(() => {
      expect(core.captured[0]?.ignored).toEqual([{ start: 9, end: 21 }]);
    });
  });

  it("only moves the caret on a click elsewhere, and a drag over the phrase selects as usual", async () => {
    const { core, dialog, input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow 3pm p1");
    await layOut(dialog, "tomorrow 3pm");
    click(input, 40, 3);
    click(input, 110, 10, 190);
    fireEvent.mouseDown(input, { clientX: 150, clientY: 10, button: 0 });
    input.setSelectionRange(9, 15);
    fireEvent.mouseUp(input, { clientX: 150, clientY: 10, button: 0 });
    expect(within(dialog).getByRole("button", { name: "Keep “tomorrow 3pm” as text (Due)" })).toBeInTheDocument();
    expect(core.previews.at(-1)?.ignored).toEqual([]);
  });

  it("says “Keep as text” when the pointer is over a highlighted phrase", async () => {
    const { dialog, input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow 3pm p1");
    await layOut(dialog, "tomorrow 3pm");
    expect(input).not.toHaveAttribute("title");
    fireEvent.mouseMove(input, { clientX: 150, clientY: 10 });
    expect(input).toHaveAttribute("title", en["capture.keepAsText"]);
    expect(input).toHaveClass("capture__input--over-mark");
    fireEvent.mouseMove(input, { clientX: 40, clientY: 10 });
    expect(input).not.toHaveAttribute("title");
  });

  it("keeps the phrase before the caret as text with Ctrl+Shift+Backspace; Ctrl+Backspace still deletes", async () => {
    const { core, dialog, input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow 3pm ");
    await within(dialog).findByRole("button", { name: "Keep “tomorrow 3pm” as text (Due)" });
    // Ctrl+Backspace is the platform's "delete a word": not taken over.
    expect(fireEvent.keyDown(input, { key: "Backspace", ctrlKey: true })).toBe(true);
    expect(core.previews.at(-1)?.ignored).toEqual([]);
    // Right after the phrase (spaces between are fine): kept as text, nothing deleted.
    expect(fireEvent.keyDown(input, { key: "Backspace", ctrlKey: true, shiftKey: true })).toBe(false);
    await waitFor(() => {
      expect(core.previews.at(-1)?.ignored).toEqual([{ start: 9, end: 21 }]);
    });
    expect(input).toHaveValue("Call Bob tomorrow 3pm ");
    // With the caret elsewhere, the key does nothing of its own.
    input.setSelectionRange(4, 4);
    expect(fireEvent.keyDown(input, { key: "Backspace", ctrlKey: true, shiftKey: true })).toBe(true);
  });

  it("keeps the phrase as text with Cmd+Shift+Backspace on the platform the app is given (macOS)", async () => {
    // The capture field reads the app's keyboard platform, as every other shortcut does.
    const { core, dialog, input } = await openCapture(["en-US"], "mac");
    await userEvent.type(input, "Call Bob tomorrow 3pm ");
    await within(dialog).findByRole("button", { name: "Keep “tomorrow 3pm” as text (Due)" });
    // Ctrl+Shift+Backspace is not the key on macOS.
    expect(fireEvent.keyDown(input, { key: "Backspace", ctrlKey: true, shiftKey: true })).toBe(true);
    expect(core.previews.at(-1)?.ignored).toEqual([]);
    expect(fireEvent.keyDown(input, { key: "Backspace", metaKey: true, shiftKey: true })).toBe(false);
    await waitFor(() => {
      expect(core.previews.at(-1)?.ignored).toEqual([{ start: 9, end: 21 }]);
    });
  });

  it("picks a note or project after >, and names the button for a target", async () => {
    const { dialog, input } = await openCapture();
    await userEvent.type(input, "Plan launch >Web");
    const options = await within(dialog).findByRole("listbox", { name: en["capture.pickTarget"] });
    await userEvent.click(within(options).getByRole("button", { name: "Website relaunch" }));
    expect(input).toHaveValue('Plan launch >"Website relaunch" ');
    expect(within(dialog).getByRole("listbox", { hidden: true })).not.toBeVisible();
  });

  it("picks an assignee after @", async () => {
    const { dialog, input } = await openCapture();
    await userEvent.type(input, "Ask @s");
    const options = await within(dialog).findByRole("listbox", { name: en["capture.pickAssignee"] });
    expect(within(options).getAllByRole("button").map((b) => b.textContent)).toEqual(["@sam"]);
    await userEvent.click(within(options).getByRole("button", { name: "@sam" }));
    expect(input).toHaveValue("Ask @sam ");
  });

  it("R-3.6.18: the @ picker finds a word anywhere in the name or handle, as the assignee field does", async () => {
    // Review question delta1#1 (recommended answer): it had matched by the start only.
    const { dialog, input } = await openCapture();
    await userEvent.type(input, "Ask @am");
    const options = await within(dialog).findByRole("listbox", { name: en["capture.pickAssignee"] });
    expect(within(options).getAllByRole("button").map((b) => b.textContent)).toEqual(["@sam"]);
  });

  it("uses the target wording when the core found a target", async () => {
    const { dialog, input } = await openCapture();
    await userEvent.type(input, "Plan launch >Website");
    expect(await within(dialog).findByRole("button", { name: en["capture.submitTo"] })).toBeInTheDocument();
  });

  it("R-3.7.15: picks a project after #, and says the task was added, not to the Inbox", async () => {
    const { core, dialog, input } = await openCapture();
    await userEvent.type(input, "Prune roses #Gar");
    const options = await within(dialog).findByRole("listbox", { name: en["capture.pickProject"] });
    await userEvent.click(within(options).getByRole("button", { name: "Garden" }));
    expect(input).toHaveValue("Prune roses #Garden ");
    const submit = await within(dialog).findByRole("button", { name: en["capture.submitTo"] });
    await userEvent.click(submit);
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(await screen.findByText(en["capture.addedTask"])).toBeInTheDocument();
    expect(screen.queryByText(en["capture.added"])).toBeNull();
  });

  it("R-3.6.18, R-3.7.15: saving a new #Name asks for its folder, the root selected, and says the project was made", async () => {
    // Asked first (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md):
    // nothing is saved until the folder is chosen; Enter keeps the root.
    const { core, dialog, folder, name } = await askFolder();
    expect(folder).toHaveValue("");
    expect(name).toHaveValue("Errands");
    expect(within(dialog).getByRole("button", { name: CREATE })).toHaveFocus();
    expect(core.captured).toHaveLength(0);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.project_folder).toBeUndefined();
    expect(core.captured[0]?.unknown_project).toBe("create");
    expect(core.captured[0]?.project_name).toBeUndefined();
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "Errands"))).toBeInTheDocument();
  });

  it("R-3.7.15: a click no key or pointer in the question began answers nothing", async () => {
    // Regression (e2e captureNewProject): in a browser the Enter that saved the text went on, as a
    // keypress, to Create project once it had the focus, so the project was made unasked.
    const { core, dialog } = await askFolder();
    fireEvent.click(within(dialog).getByRole("button", { name: CREATE }));
    fireEvent.click(within(dialog).getByRole("button", { name: DROP }));
    expect(core.captured).toHaveLength(0);
    expect(screen.getByRole("dialog", { name: ERRANDS })).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: CREATE }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
  });

  it("R-3.7.15: once the question is shown, a bare click answers it, as assistive technology sends one", async () => {
    // Review app-ui#1: a screen reader in browse mode, voice control or switch access clicks the
    // focused button with no key or pointer in the question before it.
    for (const [button, answer] of [
      [CREATE, "create"],
      [DROP, "drop"],
    ] as const) {
      const { core, dialog } = await askFolder();
      await act(async () => {
        await afterPaint();
      });
      fireEvent.click(within(dialog).getByRole("button", { name: button }));
      await waitFor(() => {
        expect(core.captured).toHaveLength(1);
      });
      expect(core.captured[0]?.unknown_project).toBe(answer);
      cleanup();
    }
  });

  it("R-3.7.15: Don't add a project saves the task without the project, in the Inbox", async () => {
    // Owner, 2026-12-26: "if the answer is "no", dont tag the task".
    const { core, dialog } = await askFolder();
    await userEvent.click(within(dialog).getByRole("button", { name: DROP }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.unknown_project).toBe("drop");
    expect(core.data.projects.some((p) => p.title === "Errands")).toBe(false);
    expect(await screen.findByText(en["capture.added"])).toBeInTheDocument();
  });

  it("R-3.7.15: the project is made under the name given, and a typed @project(key) is asked about too", async () => {
    const { core, dialog, name } = await askFolder();
    await userEvent.clear(name);
    expect(within(dialog).getByRole("button", { name: CREATE })).toBeDisabled();
    await userEvent.type(name, "Garden errands");
    await userEvent.click(within(dialog).getByRole("button", { name: CREATE }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ unknown_project: "create", project_name: "Garden errands" });
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "Garden errands"))).toBeInTheDocument();
  });

  it("§Q8: a typed @project(key) naming no project asks with the key prefilled, and keeps it as the key", async () => {
    const { core, dialog, input } = await openCapture();
    core.preview = (text, ignored) => ({ ...emptyPreview(text, ignored), project: text.includes("@project(acme)") ? { name: "acme", key: null, exists: false, token: true } : null });
    await userEvent.type(input, "Call Bob @project(acme)");
    await waitFor(() => {
      expect(core.previews.at(-1)?.text).toBe("Call Bob @project(acme)");
    });
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.submitTo"] }));
    const asked = await screen.findByRole("dialog", { name: "Create project “acme”?" });
    const name = within(asked).getByRole("textbox", { name: en["project.createName"] });
    expect(name).toHaveValue("acme");
    await userEvent.clear(name);
    await userEvent.type(name, "Acme Inc.{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]).toMatchObject({ unknown_project: "create", project_name: "Acme Inc." });
    expect(core.data.projects.find((p) => p.title === "Acme Inc.")?.key).toBe("acme");
  });

  it("R-3.7.15: a typed @project(key) saved before its preview arrived asks the question, not a generic error (review app-ui#3)", async () => {
    const { core, input } = await openCapture();
    core.preview = (text, ignored) => ({ ...emptyPreview(text, ignored), project: text.includes("@project(acme)") ? { name: "acme", key: null, exists: false, token: true } : null });
    // The preview never answers, so the save goes out with no answer and the core refuses it.
    core.capturePreview = () => new Promise(() => undefined);
    await userEvent.type(input, "Call Bob @project(acme){Enter}");
    const asked = await screen.findByRole("dialog", { name: "Create project “acme”?" });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(within(asked).getByRole("textbox", { name: en["project.createName"] })).toHaveValue("acme");
    await userEvent.click(within(asked).getByRole("button", { name: CREATE }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(2);
    });
    expect(core.captured[1]).toMatchObject({ unknown_project: "create", text: "Call Bob @project(acme)" });
    expect(core.data.projects.find((p) => p.key === "acme")).toBeDefined();
  });

  it("R-3.7.15: makes the new project in the folder picked, and Cancel goes back to the text unsaved", async () => {
    const { core, dialog: asked } = await askFolder();
    await userEvent.click(within(asked).getByRole("button", { name: en["capture.cancel"] }));
    expectBackAtText(core);
    await userEvent.keyboard("{Enter}");
    const { dialog, folder } = folderQuestion();
    await within(folder).findByRole("option", { name: "Work" });
    await userEvent.selectOptions(folder, "Work");
    await userEvent.click(within(dialog).getByRole("button", { name: CREATE }));
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.project_folder).toBe("Work");
    expect(core.data.projects.find((p) => p.title === "Errands")?.folder).toBe("Work/Errands");
  });

  it("R-3.7.15: Escape in the folder question goes back to the text, not out of quick capture", async () => {
    const { core } = await askFolder();
    await userEvent.keyboard("{Escape}");
    expectBackAtText(core);
  });

  it("R-3.7.15: the folder is reached and picked with the keyboard", async () => {
    // Regression: the dialog's Tab trap left out `<select>`, so Tab and Shift+Tab only went
    // between the buttons and a keyboard user could keep only the root.
    const { core, dialog, folder, name } = await askFolder();
    await within(folder).findByRole("option", { name: "Work" });
    const save = within(dialog).getByRole("button", { name: CREATE });
    expect(save).toHaveFocus();
    await userEvent.tab();
    expect(name).toHaveFocus();
    await userEvent.tab();
    expect(folder).toHaveFocus();
    await userEvent.tab({ shift: true });
    await userEvent.tab({ shift: true });
    expect(save).toHaveFocus();
    await userEvent.tab({ shift: true });
    await userEvent.tab({ shift: true });
    await userEvent.tab({ shift: true });
    expect(folder).toHaveFocus();
    await userEvent.selectOptions(folder, "Work");
    await userEvent.tab();
    await userEvent.tab();
    await userEvent.tab();
    expect(save).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(core.captured[0]?.project_folder).toBe("Work");
  });

  it("R-3.7.15: a second click on Save while the capture is saving saves nothing more", async () => {
    // Regression: the folder question's Save stayed enabled while the capture was in flight, so a
    // double click wrote the task twice.
    const { core, dialog } = await askFolder();
    const capture = core.capture.bind(core);
    let calls = 0;
    let release: () => void = () => undefined;
    core.capture = (request) => {
      calls += 1;
      return new Promise((resolve, reject) => {
        release = () => {
          capture(request).then(resolve, reject);
        };
      });
    };
    const save = within(dialog).getByRole("button", { name: CREATE });
    await userEvent.dblClick(save);
    await userEvent.keyboard("{Enter}");
    expect(save).toBeDisabled();
    release();
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(calls).toBe(1);
  });

  it("R-3.6.18: names the project the save made, not the one a lagging preview named", async () => {
    const { core, dialog, input } = await openCapture();
    // Every `#Name` is a new project here, named as typed.
    core.preview = (text, ignored) => {
      const name = /#(\w+)/u.exec(text)?.[1];
      return { ...emptyPreview(text, ignored), project: name === undefined ? null : { name, key: null, exists: false } };
    };
    await userEvent.type(input, "Fix #Garden");
    await within(dialog).findByRole("button", { name: en["capture.submitTo"] });
    // The preview stops answering, so its last answer still names Garden when Garage is saved.
    core.capturePreview = () => new Promise(() => undefined);
    await userEvent.type(input, "{Backspace}{Backspace}{Backspace}age{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "Garage"))).toBeInTheDocument();
    expect(screen.queryByText(en["addTask.projectCreated"].replace("{name}", "Garden"))).toBeNull();
  });

  it("R-3.6.18: names a new project as typed even when the preview never answered", async () => {
    const { core, input } = await openCapture();
    core.capturePreview = () => new Promise(() => undefined);
    await userEvent.type(input, "Prune roses #Errands{Enter}");
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "Errands"))).toBeInTheDocument();
  });

  it("names the new project by its key when the projects cannot be listed after the save", async () => {
    const { core, input } = await openCapture();
    await userEvent.type(input, "Prune roses #Errands");
    // The `#` picker has listed the projects already; the listing after the save fails.
    await waitFor(() => {
      expect(core.previews.at(-1)?.text).toBe("Prune roses #Errands");
    });
    core.failNext("listProjects", new CoreError("unavailable"));
    // Enter asks about the new project (R-3.7.15); Enter again makes it at the top level.
    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: ERRANDS });
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "errands"))).toBeInTheDocument();
  });

  it("says where the task went from what was saved, not from a preview that lags", async () => {
    const { core, input } = await openCapture();
    // The preview never answers: the save's result says the task was filed in a project.
    core.capturePreview = () => new Promise(() => undefined);
    await userEvent.type(input, "Prune roses >Website{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(await screen.findByText(en["capture.addedTask"])).toBeInTheDocument();
  });

  it("still saves when the preview fails, and the pickers stay quiet when lookups fail", async () => {
    const { core, dialog, input } = await openCapture();
    core.failNext("capturePreview", new CoreError("internal"));
    // The `@` picker lists the people list since R-3.6.122 (docs/proposals/people-and-agents-list.md §3.6).
    core.failNext("people", new CoreError("internal"));
    await userEvent.type(input, "@");
    expect(within(dialog).queryByRole("listbox")).toBeNull();
    await userEvent.clear(input);
    expect(within(dialog).queryByRole("group", { name: en["capture.chips"] })).toBeNull();
  });

  // R-3.7.12: the core has grammars only for en-US and en-GB (decision
  // 2026-11-25-locale-variants-register-and-capture-parsing), so the dialog sends the grammar chosen
  // for the UI locale, not the UI locale itself.
  it("asks the core with the UI locale's capture grammar and speaks the market's language", async () => {
    const { core, dialog, input } = await openCapture(["fr-FR"]);
    expect(within(dialog).getByRole("heading", { name: fr["capture.title"] })).toBeInTheDocument();
    await userEvent.type(input, "Appeler Bob");
    await waitFor(() => {
      expect(core.previews.at(-1)?.locale).toBe("en-GB");
    });
  });

  it("saves in a locale without a grammar of its own (de-DE)", async () => {
    const { core, dialog, input } = await openCapture(["de-DE"]);
    await userEvent.type(input, "Call Bob tomorrow{Enter}");
    await waitFor(() => {
      expect(core.captured.at(-1)?.locale).toBe("en-GB");
    });
    expect(dialog).not.toBeInTheDocument();
  });
});

describe("R-3.6.3: Mod-K while capturing", () => {
  it("opens the palette and keeps what was typed for when capture opens again", async () => {
    const { input } = await openCapture();
    await userEvent.type(input, "Call Bob tomorrow");
    await userEvent.keyboard("{Control>}k{/Control}");
    expect(await screen.findByRole("combobox", { name: en["palette.title"] })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await userEvent.keyboard("q");
    const dialog = await screen.findByRole("dialog");
    const again = within(dialog).getAllByRole("combobox")[0] as HTMLInputElement;
    expect(again.value).toBe("Call Bob tomorrow");
    // Closing capture itself starts the next one empty.
    await userEvent.keyboard("{Escape}");
    await userEvent.keyboard("q");
    const fresh = within(await screen.findByRole("dialog")).getAllByRole("combobox")[0] as HTMLInputElement;
    expect(fresh.value).toBe("");
  });
});
