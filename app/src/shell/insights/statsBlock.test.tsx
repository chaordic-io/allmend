// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.1.85, R-3.6.131: a `stats` block through the real core's parse (../../test/coreParse.ts):
// the editor draws it off the cursor's lines with the request the core read, shows its code on
// the cursor's lines, and says why a block it couldn't read isn't shown.
import { act, waitFor, within } from "@testing-library/react";
import { EditorSelection } from "@codemirror/state";
import { describe, expect, it, vi } from "vitest";
import type { NotePath } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { coreParse } from "../../test/coreParse";
import { createDemoCore } from "../../test/demoData";
import { openedEditor } from "../../test/editor";
import { VAULT } from "../../test/fakeCore";
import { renderApp } from "../../test/render";
import { buildSpecs } from "../editor/specs";
import { printLayout } from "../print/layout";

const PATH = "Dashboard.md" as NotePath;
const TEXT = "# Dashboard\n\n```stats\nshow: notes\n```\n\nBetween.\n\n```stats\ncolour: red\n```\n";

/** The note with its stats blocks open in the editor, the core answering the notes stats. */
async function openDashboard() {
  const core = createDemoCore({ conflicts: false });
  core.data.notes[PATH] = { text: TEXT, parsed: coreParse(PATH, TEXT), hash: "h-stats" };
  core.data.stats[`${VAULT.id}|notes`] = { kind: "notes", notes: 42, links: 7, broken: 1, orphans: 3 };
  window.location.hash = `#/notes/${PATH}`;
  renderApp({ core });
  return { core, ...(await openedEditor()) };
}

describe("R-3.1.85, R-3.6.131: a stats block in a note", () => {
  it("is read by the core: its request, or the line it couldn't read", () => {
    const parsed = coreParse(PATH, TEXT);
    expect(parsed.stats_blocks.map((b) => [b.line, b.request, b.error])).toEqual([
      [3, { kind: "notes", days: null, project: null, actor: null }, null],
      [9, null, { line: 10, code: "unknown_key", key: "colour" }],
    ]);
    const specs = buildSpecs(parsed, TEXT);
    // Drawn as stats, never as a code block (as a query block isn't).
    expect(specs.filter((s) => s.type === "stats")).toHaveLength(2);
    expect(specs.filter((s) => s.type === "codeblock")).toHaveLength(0);
    // Printed and embedded notes draw it too.
    expect(printLayout(TEXT, specs).flatMap((i) => (i.kind === "block" ? [i.block.kind] : []))).toEqual(["stats", "stats"]);
  });

  it("is drawn off the cursor's lines with the core's numbers, and as its text on them", async () => {
    const { root, editor } = await openDashboard();
    await waitFor(() => {
      expect(root.querySelectorAll(".cm-stats")).toHaveLength(2);
    });
    const [first = root.host as HTMLElement, second = root.host as HTMLElement] = [...root.querySelectorAll<HTMLElement>(".cm-stats")];
    const region = await within(first).findByRole("region", { name: en["insights.notes"] });
    expect((await within(region).findByText(en["stats.orphans"], { selector: "dt" })).nextElementSibling).toHaveTextContent("3");
    expect(within(second).getByRole("note")).toHaveTextContent("“colour” on line 10 isn’t a setting it knows.");
    // On its lines the block shows as typed, to edit.
    act(() => {
      editor.dispatch({ selection: EditorSelection.cursor(TEXT.indexOf("show: notes")) });
    });
    await waitFor(() => {
      expect(root.querySelectorAll(".cm-stats")).toHaveLength(1);
    });
    expect(root.querySelector(".cm-content")?.textContent).toContain("show: notes");
  });

  it("draws its numbers again on a new revision while the note stays open", async () => {
    const { core, root } = await openDashboard();
    const orphans = async () => {
      const [first = root.host as HTMLElement] = [...root.querySelectorAll<HTMLElement>(".cm-stats")];
      const region = await within(first).findByRole("region", { name: en["insights.notes"] });
      return within(region).getByText(en["stats.orphans"], { selector: "dt" }).nextElementSibling;
    };
    await waitFor(async () => {
      expect(await orphans()).toHaveTextContent("3");
    });
    const asked = vi.spyOn(core, "stats");
    // Another note changes: the open note isn't reloaded, but its block asks the core again.
    core.data.stats[`${VAULT.id}|notes`] = { kind: "notes", notes: 43, links: 7, broken: 1, orphans: 4 };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Other.md" as NotePath] });
    });
    await waitFor(async () => {
      expect(await orphans()).toHaveTextContent("4");
    });
    expect(asked).toHaveBeenCalledWith(VAULT.id, expect.objectContaining({ kind: "notes" }));
    expect(root.querySelectorAll(".cm-stats")).toHaveLength(2);
  });
});
