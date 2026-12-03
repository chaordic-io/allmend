// SPDX-License-Identifier: AGPL-3.0-or-later
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CORE_COMMANDS } from "./core/tauri";
import { REFRESH_MS } from "./core/wasm";
import { BROWSER_VAULT } from "./core/webStorage";
import { SHELL_COMMANDS } from "./platform/tauri";
import { createRuntime } from "./runtime";
import { fakeModule } from "./test/fakeWasm";

afterEach(() => {
  clearMocks();
  vi.useRealTimers();
  window.localStorage.clear();
});

describe("createRuntime", () => {
  it("uses the Tauri adapters inside the shell and the web ones in a browser", async () => {
    expect((await createRuntime(true)).platform.kind).toBe("desktop");
    expect((await createRuntime(false, () => Promise.resolve(true))).platform.kind).toBe("web");
    // jsdom is not a Tauri webview, and has no private file system to keep files in.
    const web = (await createRuntime()).platform;
    expect(web.kind).toBe("web");
    expect(web.privateWindow).toBe(true);
  });

  it("R-3.12.7: asks the browser whether its own storage keeps files, only on the web", async () => {
    const probe = vi.fn(() => Promise.resolve(false));
    expect((await createRuntime(true, probe)).platform.privateWindow).toBe(false);
    expect(probe).not.toHaveBeenCalled();
    expect((await createRuntime(false, probe)).platform.privateWindow).toBe(true);
    expect(probe).toHaveBeenCalledOnce();
  });
});

describe("R-3.6.35: internal errors reach the platform's report", () => {
  it("reports a core call that fails with internal once, with its operation, and an expected failure never", async () => {
    const reports: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === SHELL_COMMANDS.reportError) {
        reports.push(args);
        return null;
      }
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd === CORE_COMMANDS.listNotes) throw { code: "internal", message: "index broken" };
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- as above
      if (cmd === CORE_COMMANDS.readNote) throw { code: "notFound", message: "no note" };
      return null;
    });
    const { core } = await createRuntime(true);
    await expect(core.listNotes({ kind: "all" })).rejects.toMatchObject({ code: "internal" });
    await expect(core.readNote("v" as never, "a.md" as never)).rejects.toMatchObject({ code: "notFound" });
    await vi.waitFor(() => {
      expect(reports).toEqual([{ code: "internal", operation: "listNotes", detail: "index broken" }]);
    });
  });

  it("reports the web core's own refresh when it fails with internal, and not an expected failure", async () => {
    vi.useFakeTimers();
    const fake = fakeModule({ refreshFails: { browser: { code: "internal", message: "bug" } } });
    const { core, platform } = await createRuntime(false, () => Promise.resolve(true), () => Promise.resolve(fake.module));
    const report = vi.spyOn(platform, "reportError");
    await core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(report).toHaveBeenCalledTimes(1);
    expect(report.mock.calls[0]?.[0]).toMatchObject({ code: "internal", message: "bug" });
    expect(report.mock.calls[0]?.[1]).toBe("refresh");
    const quiet = fakeModule({ refreshFails: { browser: { code: "io", message: "permission lapsed" } } });
    const web = await createRuntime(false, () => Promise.resolve(true), () => Promise.resolve(quiet.module));
    const none = vi.spyOn(web.platform, "reportError");
    await web.core.openVault(BROWSER_VAULT);
    await vi.advanceTimersByTimeAsync(REFRESH_MS + 10);
    expect(none).not.toHaveBeenCalled();
  });
});
