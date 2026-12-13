// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { decodeAppInfo } from "./api";
import fixture from "./fixtures/app-info.json";

describe("decodeAppInfo", () => {
  it("reads the shell's reply (the fixture the Rust side is tested against too)", () => {
    expect(decodeAppInfo(fixture)).toEqual({
      appVersion: "0.1.0",
      released: false,
      formatVersion: 1,
      quickCapture: { accelerator: "CommandOrControl+Shift+Space", registered: true },
    });
  });

  it("rejects anything that isn't an AppInfo", () => {
    const bad = [
      null,
      "x",
      {},
      { ...fixture, appVersion: 1 },
      { ...fixture, released: "yes" },
      { appVersion: "0.1.0", formatVersion: 1, quickCapture: fixture.quickCapture },
      { ...fixture, formatVersion: 1.5 },
      { ...fixture, quickCapture: null },
      { ...fixture, quickCapture: { accelerator: "x" } },
    ];
    for (const raw of bad) expect(() => decodeAppInfo(raw)).toThrow(TypeError);
    fc.assert(
      fc.property(fc.anything(), (raw) => {
        try {
          const info = decodeAppInfo(raw);
          expect(typeof info.appVersion).toBe("string");
        } catch (error) {
          expect(error).toBeInstanceOf(TypeError);
        }
      }),
    );
  });
});
