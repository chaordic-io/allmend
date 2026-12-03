// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { choiceOf, choiceValue, isAgent, shownName } from "./assignees";

describe("R-3.2.33: assignees are people and agents alike", () => {
  it("knows an agent by its agent: prefix and shows it by its name", () => {
    expect(isAgent("agent:claude")).toBe(true);
    expect(isAgent("Agent:Claude")).toBe(true);
    expect(isAgent("agent:")).toBe(false);
    expect(isAgent("sam")).toBe(false);
    expect(shownName("agent:claude")).toBe("claude");
    expect(shownName("sam")).toBe("sam");
  });

  it("gives every Assigned to choice a control value that reads back as the same choice (R-3.6.68)", () => {
    expect(choiceValue(null)).toBe("");
    expect(choiceOf("")).toBeNull();
    expect(choiceOf("@")).toBeNull();
    fc.assert(
      fc.property(fc.oneof(fc.constant<"me">("me"), fc.constant<"none">("none"), fc.string({ minLength: 1 }).map((handle) => ({ handle }))), (choice) => {
        expect(choiceOf(choiceValue(choice))).toEqual(choice);
      }),
    );
  });
});
