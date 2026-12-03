// SPDX-License-Identifier: AGPL-3.0-or-later
import { afterEach, describe, expect, it, vi } from "vitest";
import { FOLDS_KEPT, rememberedAssign, rememberAssign, rememberedFolds, rememberFolds, rememberedStatus, rememberStatus } from "./statusMemory";

/** Storage that refuses every read and write (a private window, a preview). */
function denyStorage(): void {
  for (const method of ["getItem", "setItem"] as const)
    vi.spyOn(Storage.prototype, method).mockImplementation(() => {
      throw new Error("denied");
    });
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("R-3.6.45: the status toggle's choice per list, per device", () => {
  it("remembers each list's choice on its own, To do by default", () => {
    expect(rememberedStatus("today")).toBe("open");
    rememberStatus("today", "done");
    rememberStatus("view:v:views/Writing.md", "all");
    expect(rememberedStatus("today")).toBe("done");
    expect(rememberedStatus("upcoming")).toBe("open");
    expect(rememberedStatus("view:v:views/Writing.md")).toBe("all");
    rememberStatus("today", "open");
    expect(rememberedStatus("today")).toBe("open");
  });

  it("shows To do when storage holds something else or refuses", () => {
    window.localStorage.setItem("taskStatus:inbox", "everything");
    expect(rememberedStatus("inbox")).toBe("open");
    denyStorage();
    expect(() => {
      rememberStatus("inbox", "done");
    }).not.toThrow();
    expect(rememberedStatus("inbox")).toBe("open");
  });
});

describe("R-3.6.68: the Assigned to choice per list, per device", () => {
  it("remembers each list's choice on its own, everyone by default", () => {
    expect(rememberedAssign("today")).toBeNull();
    rememberAssign("today", { handle: "agent:claude" });
    rememberAssign("inbox", "none");
    expect(rememberedAssign("today")).toEqual({ handle: "agent:claude" });
    expect(rememberedAssign("inbox")).toBe("none");
    expect(rememberedAssign("upcoming")).toBeNull();
    rememberAssign("today", null);
    expect(rememberedAssign("today")).toBeNull();
  });

  it("means everyone when storage holds something else or refuses", () => {
    window.localStorage.setItem("taskAssign:x", "someone");
    expect(rememberedAssign("x")).toBeNull();
    denyStorage();
    expect(() => {
      rememberAssign("x", "me");
    }).not.toThrow();
    expect(rememberedAssign("x")).toBeNull();
  });
});

describe("R-3.6.67: folded parents per list, per device", () => {
  it("remembers the folds, the latest kept when there are too many", () => {
    expect(rememberedFolds("today").size).toBe(0);
    rememberFolds("today", new Map([["v:t-1", true], ["v:t-2", false]]));
    expect([...rememberedFolds("today")]).toEqual([
      ["v:t-1", true],
      ["v:t-2", false],
    ]);
    const many = new Map(Array.from({ length: FOLDS_KEPT + 10 }, (_, i) => [`v:t-${String(i)}`, true] as const));
    rememberFolds("today", many);
    const kept = rememberedFolds("today");
    expect(kept.size).toBe(FOLDS_KEPT);
    expect(kept.has("v:t-0")).toBe(false);
    expect(kept.has(`v:t-${String(FOLDS_KEPT + 9)}`)).toBe(true);
    rememberFolds("today", new Map());
    expect(window.localStorage.getItem("taskFolds:today")).toBeNull();
  });

  it("starts afresh when storage holds something else or refuses", () => {
    window.localStorage.setItem("taskFolds:bad", "{not json");
    expect(rememberedFolds("bad").size).toBe(0);
    window.localStorage.setItem("taskFolds:bad", JSON.stringify([["ok", true], [1, true], "x"]));
    expect([...rememberedFolds("bad")]).toEqual([["ok", true]]);
    window.localStorage.setItem("taskFolds:bad", JSON.stringify({ a: 1 }));
    expect(rememberedFolds("bad").size).toBe(0);
    denyStorage();
    expect(() => {
      rememberFolds("bad", new Map([["k", true]]));
    }).not.toThrow();
    expect(rememberedFolds("bad").size).toBe(0);
  });
});
