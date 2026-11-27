import { afterEach, describe, expect, it, vi } from "vitest";
import { rememberedStatus, rememberStatus } from "./statusMemory";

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
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(() => {
      rememberStatus("inbox", "done");
    }).not.toThrow();
    expect(rememberedStatus("inbox")).toBe("open");
  });
});
