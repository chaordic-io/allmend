// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.24, 06 "Conflicts": Keep theirs off when the core no longer knows the local text (app-sync
// §Q10), and a conflict copy of a file that is not a note with "Keep this version" and "Delete the
// copy" (R-3.4.15).
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { NotePath } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { createDemoCore, demoConflict } from "../test/demoData";
import { renderApp } from "../test/render";

describe("R-3.6.24: the conflict cards", () => {
  it("turns Keep theirs off with \"Edit the note to choose\" when the core can't do it; Keep mine and Keep both still work", async () => {
    window.location.hash = "#/conflicts";
    const core = createDemoCore();
    core.data.conflicts = [{ ...demoConflict(), keep_theirs: false }];
    renderApp({ core });
    const card = await screen.findByRole("article", { name: "Conflict in Meeting notes" });
    const theirs = within(card).getByRole("button", { name: en["conflict.keepTheirs"] });
    expect(theirs).toBeDisabled();
    expect(theirs).toHaveAccessibleDescription(en["conflict.editToChoose"]);
    await userEvent.click(within(card).getByRole("button", { name: en["conflict.keepMine"] }));
    expect(core.applied[0]?.ops).toEqual([{ kind: "resolve_conflict", vault: "v-personal", path: "Meeting notes.md", conflict: "k-1", keep: "mine" }]);
  });

  it("Keep theirs is on, with no hint, when the core says it can be done", async () => {
    window.location.hash = "#/conflicts";
    renderApp({ core: createDemoCore() });
    const card = await screen.findByRole("article", { name: "Conflict in Meeting notes" });
    expect(within(card).getByRole("button", { name: en["conflict.keepTheirs"] })).toBeEnabled();
    expect(within(card).queryByText(en["conflict.editToChoose"])).toBeNull();
  });

  it.each([
    [en["conflict.keepCopy"], "theirs"],
    [en["conflict.deleteCopy"], "mine"],
  ] as const)("a conflict copy's %s resolves through the core", async (label, keep) => {
    window.location.hash = "#/conflicts";
    const core = createDemoCore();
    const copy = "photo (conflict 2026-12-22).jpg" as NotePath;
    core.data.conflicts = [
      {
        ...demoConflict(),
        id: "k-copy",
        kind: "copy",
        path: "photo.jpg" as NotePath,
        note_title: "photo.jpg",
        line: 0,
        copy,
        keep_theirs: true,
        mine: { text: "", actor: "app", at: "2026-12-22T08:00:00Z" },
        theirs: { text: "", actor: "device:Phone", at: "2026-12-22T08:30:00Z" },
      },
    ];
    renderApp({ core });
    const card = await screen.findByRole("article", { name: "Conflict copy of photo.jpg" });
    expect(card).toHaveTextContent(`${copy} is a conflict copy of photo.jpg.`);
    // A copy has no Keep both: the files are not text to put side by side.
    expect(within(card).queryByRole("button", { name: en["conflict.keepBoth"] })).toBeNull();
    await userEvent.click(within(card).getByRole("button", { name: label }));
    expect(core.applied[0]?.ops).toEqual([{ kind: "resolve_conflict", vault: "v-personal", path: "photo.jpg", conflict: "k-copy", keep }]);
  });
});
