// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it, vi } from "vitest";
import { readDeviceSetting, removeDeviceSetting, writeDeviceSetting } from "./deviceSettings";

describe("R-3.6.5, R-3.6.8: settings remembered on the device", () => {
  it("reads back what was written, and null for nothing", () => {
    expect(readDeviceSetting("language")).toBeNull();
    writeDeviceSetting("language", "de-DE");
    expect(readDeviceSetting("language")).toBe("de-DE");
    // Forgotten, the default applies again (R-3.6.150: a handle's double-click).
    removeDeviceSetting("language");
    expect(readDeviceSetting("language")).toBeNull();
  });

  it("works without storage: reads nothing and writes nowhere", () => {
    const blocked = () => {
      throw new Error("blocked");
    };
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(blocked);
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(blocked);
    const remove = vi.spyOn(Storage.prototype, "removeItem").mockImplementation(blocked);
    try {
      expect(() => {
        removeDeviceSetting("language");
      }).not.toThrow();
      expect(() => {
        writeDeviceSetting("language", "fi");
      }).not.toThrow();
      expect(readDeviceSetting("language")).toBeNull();
    } finally {
      get.mockRestore();
      set.mockRestore();
      remove.mockRestore();
    }
  });
});
