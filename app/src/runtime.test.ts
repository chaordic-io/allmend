// SPDX-License-Identifier: AGPL-3.0-or-later
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CORE_COMMANDS } from "./core/tauri";
import { REFRESH_MS } from "./core/wasm";
import { BROWSER_VAULT } from "./core/webStorage";
import { SHELL_COMMANDS } from "./platform/tauri";
import { createRuntime, PROBE_TIMEOUT_MS, servedByServer } from "./runtime";
import { createWebServer } from "./core/webServer";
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

describe("R-3.12.8: the web app served by an allmend-server", () => {
  it("knows it is served by one when its /healthz answers, and remembers it for when it can't be reached", async () => {
    const answer = (status: number, body: string) => () => Promise.resolve(new Response(body, { status }));
    expect(await servedByServer(answer(200, '{"status":"ok"}'))).toBe(true);
    expect(await servedByServer(() => Promise.reject(new TypeError("offline")))).toBe(true);
    // A static host answers its page, or nothing: no server, and none remembered.
    expect(await servedByServer(answer(200, "<html></html>"))).toBe(false);
    expect(await servedByServer(() => Promise.reject(new TypeError("offline")))).toBe(false);
    expect(await servedByServer(answer(404, "not found"))).toBe(false);
  });

  it("takes a gateway's error while the server restarts for out of reach, keeping what it knew", async () => {
    const answer = (status: number, body: string) => () => Promise.resolve(new Response(body, { status }));
    expect(await servedByServer(answer(200, '{"status":"ok"}'))).toBe(true);
    for (const status of [502, 503, 504, 500, 408, 429]) expect(await servedByServer(answer(status, "Bad Gateway"))).toBe(true);
    expect(window.localStorage.getItem("web-served-by-server")).toBe("1");
    // And never served: a gateway's error says nothing new.
    window.localStorage.clear();
    expect(await servedByServer(answer(503, ""))).toBe(false);
  });

  it("names itself on the probe as on every request, with a trace", async () => {
    const seen: RequestInit[] = [];
    await servedByServer((_path, init) => {
      seen.push(init);
      return Promise.resolve(new Response('{"status":"ok"}'));
    });
    expect(seen[0]?.headers).toMatchObject({ "x-allmend-client": "web", traceparent: expect.stringMatching(/^00-[0-9a-f]{32}-[0-9a-f]{16}-01$/u) as unknown });
  });

  it("goes by the last visit when /healthz does not answer in time, and the start does not wait for it longer", async () => {
    vi.useFakeTimers();
    window.localStorage.setItem("web-served-by-server", "1");
    let signal: AbortSignal | undefined;
    const pending = servedByServer((_path, init) => {
      signal = init.signal ?? undefined;
      return new Promise<Response>(() => undefined);
    });
    await vi.advanceTimersByTimeAsync(PROBE_TIMEOUT_MS);
    expect(await pending).toBe(true);
    expect(signal?.aborted).toBe(true);
    expect(PROBE_TIMEOUT_MS).toBeLessThanOrEqual(3000);
  });

  it("checks the storage while the server is probed, not after", async () => {
    const order: string[] = [];
    let answer: (value: null) => void = () => undefined;
    const probe = new Promise<null>((resolve) => {
      answer = resolve;
    });
    const started = createRuntime(
      false,
      () => {
        order.push("keepsFiles");
        return Promise.resolve(true);
      },
      undefined,
      () => {
        order.push("probe");
        return probe;
      },
    );
    await Promise.resolve();
    expect(order).toEqual(["probe", "keepsFiles"]);
    answer(null);
    expect((await started).platform.kind).toBe("web");
  });

  it("gives the web platform its accounts and the core its sync when served by one", async () => {
    const fake = fakeModule();
    const served = await createRuntime(false, () => Promise.resolve(true), () => Promise.resolve(fake.module), () => Promise.resolve(createWebServer("https://s", () => Promise.resolve(new Response(null, { status: 401 })))));
    expect(served.platform.accounts?.fixedServer).toBe("https://s");
    await served.core.openVault(BROWSER_VAULT);
    await vi.waitFor(() => {
      expect(fake.vaults[0]?.calls).toContain("syncRemote");
    });
    const alone = await createRuntime(false, () => Promise.resolve(true), undefined, () => Promise.resolve(null));
    expect(alone.platform.accounts).toBeUndefined();
  });

  it("R-3.12.13, R-3.12.15: starts keeping the app offline in a browser, told whether it keeps files, and never in the shell", async () => {
    const offline = vi.fn((keepsFiles: boolean) => Promise.resolve(keepsFiles ? ("kept" as const) : ("unavailable" as const)));
    const web = await createRuntime(false, () => Promise.resolve(true), undefined, () => Promise.resolve(null), offline);
    expect(offline).toHaveBeenCalledWith(true);
    expect(await web.platform.offlineUse?.()).toBe("kept");
    const desktop = await createRuntime(true, () => Promise.resolve(true), undefined, () => Promise.resolve(null), offline);
    expect(offline).toHaveBeenCalledOnce();
    expect(desktop.platform.offlineUse).toBeUndefined();
    // A development server (as under test) has no worker to register: no offline use to report.
    expect((await createRuntime(false, () => Promise.resolve(true), undefined, () => Promise.resolve(null))).platform.offlineUse).toBeUndefined();
  });
});
