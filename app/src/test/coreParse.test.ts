import { describe, expect, it } from "vitest";
import { coreParse } from "./coreParse";

describe("the real core's parse in tests", () => {
  it("parses as the core does (R-3.6.49)", () => {
    const parsed = coreParse("a.md", "# A\n\n- [ ] **b**\n");
    expect(parsed.title).toBe("A");
    expect(parsed.tasks).toHaveLength(1);
    expect(parsed.inline_styles?.[0]?.kind).toBe("strong");
  });
});
