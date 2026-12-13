// SPDX-License-Identifier: AGPL-3.0-or-later
import type { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { previewCost } from "../../test/frameCost";
import { liveEditor } from "../../test/liveEditor";
import { UNDER_COVERAGE, withinBudget } from "../../test/timing";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) {
    view.dom.parentElement?.remove();
    view.destroy();
  }
});

describe("R-3.6.102: formulas in the live preview, timed", () => {
  // R-3.6.102: a note with many formulas stays within the live preview's budget (R-3.6.49: one
  // frame, 16 ms): the specs of a note with 500 formulas, and the decorations for a cursor move, are
  // made well within it (about 1 ms here). The median of 15 runs after a warm-up decides, so one
  // slow run (a GC pause, a busy CI machine) does not. Checked through withinBudget, so CI only
  // reports it (decision 2026-12-12-ci-reports-the-typescript-timing-tests-times-too).
  // Timed without coverage only, alone (src/test/timing.ts): `make app-timing` runs every
  // *.timing.test.ts so, in the gate's timed pass (decision
  // 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone; it took 17.98 ms here
  // under coverage beside the gate's other steps, 2026-12-13).
  it.skipIf(UNDER_COVERAGE)("keep a note with 500 formulas within one frame per update", () => {
    const lines: string[] = [];
    for (let i = 0; i < 500; i += 1) {
      lines.push(i % 5 === 0 ? `$$\n\\sum_{k=0}^{${String(i)}} k^2\n$$` : `Line ${String(i)} with $x_{${String(i)}}^2 + y$ and $5 in prose.`);
    }
    const text = `# Formulas\n\n${lines.join("\n\n")}\n`;
    const parsed = coreParse("a.md", text);
    expect(parsed.math?.length).toBe(500);
    const view = liveEditor(views, "x", 1);
    const { specs, build, decorations } = previewCost(view, text, parsed);
    expect(specs.filter((s) => s.type === "math")).toHaveLength(500);
    const took = build + decorations;
    withinBudget("a note with 500 formulas (median of 15)", took, 16, `specs ${build.toFixed(2)} ms, decorations ${decorations.toFixed(2)} ms`);
  });
});
