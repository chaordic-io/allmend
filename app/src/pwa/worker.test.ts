// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.13, R-3.12.17: the worker's entry binds its events only in a service worker's scope.
import { afterEach, describe, expect, it, vi } from "vitest";

describe("R-3.12.13: the service worker's entry", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it("binds nothing in a page", async () => {
    const listen = vi.spyOn(self, "addEventListener");
    await import("./worker");
    expect(listen).not.toHaveBeenCalled();
  });

  it("binds install, activate, fetch and message in a service worker's scope", async () => {
    // Any value: the entry only asks whether the global is there.
    vi.stubGlobal("ServiceWorkerGlobalScope", Object);
    const listen = vi.spyOn(self, "addEventListener").mockImplementation(() => undefined);
    await import("./worker");
    // "message": a page asks the waiting worker to take over, or its version (R-3.12.17).
    expect(listen.mock.calls.map(([type]) => type)).toEqual(["install", "activate", "fetch", "message"]);
  });
});
