import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CoreError } from "../core/errors";
import en from "../i18n/locales/en-US.json";
import fr from "../i18n/locales/fr-FR.json";
import { createDemoCore } from "../test/demoData";
import { emptyPreview } from "../test/fakeCore";
import { ready, renderApp } from "../test/render";

async function openCapture(languages = ["en-US"]) {
  const core = createDemoCore({ conflicts: false });
  renderApp({ core, languages });
  await ready();
  await userEvent.keyboard("q");
  const dialog = await screen.findByRole("dialog");
  const input = within(dialog).getAllByRole("combobox")[0] as HTMLInputElement;
  return { core, dialog, input };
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

  it("R-3.6.18: saving a new #Name says the project was made", async () => {
    const { core, input } = await openCapture();
    await userEvent.type(input, "Prune roses #Errands{Enter}");
    await waitFor(() => {
      expect(core.captured).toHaveLength(1);
    });
    expect(await screen.findByText(en["addTask.projectCreated"].replace("{name}", "Errands"))).toBeInTheDocument();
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
    core.failNext("listAssignees", new CoreError("internal"));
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
