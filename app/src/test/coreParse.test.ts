// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { CoreError } from "../core/errors";
import { createFakeCore } from "./fakeCore";
import { coreEditTable, coreNewTable, coreParse } from "./coreParse";

describe("the real core's parse in tests", () => {
  it("parses as the core does (R-3.6.49)", () => {
    const parsed = coreParse("a.md", "# A\n\n- [ ] **b**\n");
    expect(parsed.title).toBe("A");
    expect(parsed.tasks).toHaveLength(1);
    expect(parsed.inline_styles?.[0]?.kind).toBe("strong");
  });

  it("answers table ops with the core's, refusals as CoreErrors (R-3.1.69)", async () => {
    const text = "| a | b |\n|---|---|\n";
    expect(coreEditTable(text, 1, { kind: "set_cell", row: 0, col: 1, text: "c" })).toEqual({
      span: { start: 0, end: 10 },
      insert: "| a | c |\n",
      caret: { row: 0, col: 1 },
    });
    expect(coreNewTable(1, 1)).toBe("|     |\n| --- |");
    expect(() => coreEditTable(text, 2, { kind: "tidy" })).toThrow(CoreError);
    expect(() => coreNewTable(0, 1)).toThrow(CoreError);
    // The fake core answers with the same, and fails as the adapters do.
    const core = createFakeCore();
    expect(await core.editTable(text, 1, { kind: "insert_row", at: 1 })).toMatchObject({ insert: "|  |  |\n" });
    expect(await core.newTable(2, 1)).toBe("|     |     |\n| --- | --- |");
    await expect(core.editTable(text, 1, { kind: "delete_row", row: 0 })).rejects.toMatchObject({ code: "invalid" });
  });
});
