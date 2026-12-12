// SPDX-License-Identifier: AGPL-3.0-or-later
import { Channel } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../core/errors";
import type { NotePath, VaultId } from "../core/types";
import agentsFixture from "./fixtures/agents.json";
import fixture from "./fixtures/app-info.json";
import { AGENT_COMMANDS, CLOSE_TAB_EVENT, createTauriPlatform, OPEN_RECENT_EVENT, QUICK_CAPTURE_EVENT, remoteImageBlob, SHELL_COMMANDS, UPDATE_COMMANDS } from "./tauri";
import type { UpdateProgress } from "./updates";
import { createWebPlatform } from "./web";
import { present } from "../test/render";

afterEach(() => {
  clearMocks();
});

describe("the Tauri platform adapter", () => {
  it("bridges app_info to Rust and checks the reply", async () => {
    mockIPC((cmd) => (cmd === SHELL_COMMANDS.appInfo ? fixture : null));
    expect(await createTauriPlatform().appInfo()).toEqual(fixture);
    mockIPC(() => ({ appVersion: 3 }));
    await expect(createTauriPlatform().appInfo()).rejects.toThrow(TypeError);
  });

  it("returns the picked folder, or null when cancelled", async () => {
    let answer: unknown = "/home/me/Vault";
    mockIPC((cmd) => (cmd === SHELL_COMMANDS.pickFolder ? answer : undefined));
    const platform = createTauriPlatform();
    expect(platform.canPickFolder).toBe(true);
    expect(await platform.pickFolder()).toBe("/home/me/Vault");
    answer = null;
    expect(await platform.pickFolder()).toBeNull();
    answer = 42;
    await expect(platform.pickFolder()).rejects.toThrow(TypeError);
  });

  it("R-3.6.35: reports an error into the shell's log, and never fails when it can't", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      throw new Error("shell gone");
    });
    createTauriPlatform().reportError(new CoreError("internal", "index broken"), "queryTasks");
    await vi.waitFor(() => {
      expect(calls).toEqual([{ cmd: SHELL_COMMANDS.reportError, args: { code: "internal", operation: "queryTasks", detail: "index broken" } }]);
    });
  });

  it("R-3.10.13: opens a file through the shell with the vault and path, and rejects as the core does", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    let refuse: unknown = null;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd === SHELL_COMMANDS.openFile && refuse !== null) throw refuse;
      return null;
    });
    const platform = createTauriPlatform();
    await platform.openFile?.("/home/me/Notes" as VaultId, "attachments/a.pdf" as NotePath);
    expect(calls).toEqual([{ cmd: SHELL_COMMANDS.openFile, args: { vault: "/home/me/Notes", path: "attachments/a.pdf" } }]);
    // A program or script is refused with the shell's code and field; expected, so not reported.
    refuse = { code: "invalid", message: "`run.exe` is a program or script", field: "path" };
    calls.length = 0;
    const refused = platform.openFile?.("/home/me/Notes" as VaultId, "run.exe" as NotePath);
    await expect(refused).rejects.toBeInstanceOf(CoreError);
    await expect(refused).rejects.toMatchObject({ code: "invalid", field: "path" });
    expect(calls.map((c) => c.cmd)).toEqual([SHELL_COMMANDS.openFile]);
  });

  it("R-3.6.35: reports an internal failure to open a file, once, and still rejects with it", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd === SHELL_COMMANDS.openFile) throw { code: "internal", message: "session poisoned" };
      return null;
    });
    await expect(createTauriPlatform().openFile?.("v" as VaultId, "a.pdf" as NotePath)).rejects.toMatchObject({ code: "internal" });
    await vi.waitFor(() => {
      expect(calls).toEqual([
        { cmd: SHELL_COMMANDS.openFile, args: { vault: "v", path: "a.pdf" } },
        { cmd: SHELL_COMMANDS.reportError, args: { code: "internal", operation: "openFile", detail: "session poisoned" } },
      ]);
    });
  });

  it("R-3.6.13: opens a web link through the shell, and reports only an internal failure", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    let refuse: unknown = null;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd === SHELL_COMMANDS.openWebLink && refuse !== null) throw refuse;
      return null;
    });
    const platform = createTauriPlatform();
    await platform.openWebLink("https://example.com/a");
    expect(calls).toEqual([{ cmd: SHELL_COMMANDS.openWebLink, args: { url: "https://example.com/a" } }]);
    // A scheme the shell doesn't open is refused; expected, so not reported.
    refuse = { code: "invalid", message: "only http and https addresses are opened", field: "url" };
    calls.length = 0;
    await expect(platform.openWebLink("file:///etc/passwd")).rejects.toMatchObject({ code: "invalid", field: "url" });
    expect(calls.map((c) => c.cmd)).toEqual([SHELL_COMMANDS.openWebLink]);
    refuse = { code: "internal", message: "shell broken" };
    calls.length = 0;
    await expect(platform.openWebLink("https://example.com/b")).rejects.toMatchObject({ code: "internal" });
    await vi.waitFor(() => {
      expect(calls.map((c) => c.cmd)).toEqual([SHELL_COMMANDS.openWebLink, SHELL_COMMANDS.reportError]);
    });
  });

  it("R-3.6.145: opens the third-party notices through the shell; a build without them is expected, not reported", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    let refuse: unknown = null;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd === SHELL_COMMANDS.openThirdPartyNotices && refuse !== null) throw refuse;
      return null;
    });
    const platform = createTauriPlatform();
    await present(platform.openThirdPartyNotices)();
    expect(calls).toEqual([{ cmd: SHELL_COMMANDS.openThirdPartyNotices, args: {} }]);
    refuse = { code: "notFound", message: "this build carries no third-party notices" };
    calls.length = 0;
    await expect(present(platform.openThirdPartyNotices)()).rejects.toMatchObject({ code: "notFound" });
    expect(calls.map((c) => c.cmd)).toEqual([SHELL_COMMANDS.openThirdPartyNotices]);
  });

  it("R-3.6.4: calls back when the global quick-capture hotkey fires, until stopped", async () => {
    mockIPC(() => undefined, { shouldMockEvents: true });
    const listener = vi.fn();
    const stop = createTauriPlatform().onQuickCapture(listener);
    await vi.waitFor(async () => {
      await emit(QUICK_CAPTURE_EVENT);
      expect(listener).toHaveBeenCalled();
    });
    stop();
    listener.mockClear();
    await emit(QUICK_CAPTURE_EVENT);
    expect(listener).not.toHaveBeenCalled();
  });

  it("R-3.6.107: hears the menu's Close Tab until stopped, closes the window and sends the labels", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC(
      (cmd, args) => {
        calls.push({ cmd, args });
        return null;
      },
      { shouldMockEvents: true },
    );
    const menu = present(createTauriPlatform().menu);
    const listener = vi.fn();
    const stop = menu.onCloseTab(listener);
    await vi.waitFor(async () => {
      await emit(CLOSE_TAB_EVENT);
      expect(listener).toHaveBeenCalled();
    });
    stop();
    listener.mockClear();
    await emit(CLOSE_TAB_EVENT);
    expect(listener).not.toHaveBeenCalled();
    // R-3.6.149: "Open Recent" names the vault's folder; anything else the event carries is no folder.
    const opened = vi.fn();
    const stopRecent = menu.onOpenRecent(opened);
    await vi.waitFor(async () => {
      await emit(OPEN_RECENT_EVENT, "/home/me/Archive");
      expect(opened).toHaveBeenCalledWith("/home/me/Archive");
    });
    opened.mockClear();
    await emit(OPEN_RECENT_EVENT, { folder: 1 });
    expect(opened).not.toHaveBeenCalled();
    stopRecent();
    calls.length = 0;
    await menu.closeWindow();
    await menu.setLabels({ closeTab: "Tab schließen" });
    expect(calls).toEqual([
      { cmd: SHELL_COMMANDS.closeWindow, args: {} },
      { cmd: SHELL_COMMANDS.setMenuLabels, args: { labels: { closeTab: "Tab schließen" } } },
    ]);
    // The web has no app menu.
    expect(createWebPlatform(true).menu).toBeUndefined();
  });

  it("reports a listen the shell refused, without an unhandled rejection, while the listener stays active or once stopped", async () => {
    const reported: { code: unknown; operation: unknown }[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "plugin:event|listen") throw new Error("refused");
      if (cmd === SHELL_COMMANDS.reportError) {
        const { code, operation } = args as { code: unknown; operation: unknown };
        reported.push({ code, operation });
      }
      return undefined;
    });
    const platform = createTauriPlatform();
    const rejections: unknown[] = [];
    const onRejection = (reason: unknown) => rejections.push(reason);
    process.on("unhandledRejection", onRejection);
    try {
      // Active, as the app's menu listener stays: the refusal settles before any stop.
      const stopCloseTab = present(platform.menu).onCloseTab(vi.fn());
      const stopCapture = platform.onQuickCapture(vi.fn());
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(rejections).toEqual([]);
      expect(reported).toEqual(
        expect.arrayContaining([
          { code: "internal", operation: `listen:${CLOSE_TAB_EVENT}` },
          { code: "internal", operation: `listen:${QUICK_CAPTURE_EVENT}` },
        ]),
      );
      expect(reported).toHaveLength(2);
      // Stopped afterwards, or at once: nothing more goes unhandled.
      stopCloseTab();
      stopCapture();
      for (const stop of [present(platform.menu).onCloseTab(vi.fn()), platform.onQuickCapture(vi.fn())]) stop();
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(rejections).toEqual([]);
    } finally {
      process.off("unhandledRejection", onRejection);
    }
  });
});

describe("a capture asked for at start", () => {
  it("R-3.6.73: opens quick capture once, for the listener still listening", async () => {
    let pending = true;
    let asked = 0;
    mockIPC(
      (cmd) => {
        if (cmd !== SHELL_COMMANDS.takeCaptureRequest) return undefined;
        asked += 1;
        const was = pending;
        pending = false;
        return was;
      },
      { shouldMockEvents: true },
    );
    const platform = createTauriPlatform();
    // A listener stopped at once (a remount) never takes it.
    const early = vi.fn();
    platform.onQuickCapture(early)();
    const listener = vi.fn();
    const stop = platform.onQuickCapture(listener);
    await vi.waitFor(() => {
      expect(listener).toHaveBeenCalledTimes(1);
    });
    expect(early).not.toHaveBeenCalled();
    expect(asked).toBe(1);
    // A later listener finds nothing pending.
    const later = vi.fn();
    platform.onQuickCapture(later);
    await vi.waitFor(() => {
      expect(asked).toBe(2);
    });
    expect(later).not.toHaveBeenCalled();
    stop();
  });

  it("R-3.6.73: a shell without the command opens nothing", async () => {
    mockIPC(
      (cmd) => {
        if (cmd === SHELL_COMMANDS.takeCaptureRequest) throw new Error("unknown command");
        return undefined;
      },
      { shouldMockEvents: true },
    );
    const listener = vi.fn();
    const stop = createTauriPlatform().onQuickCapture(listener);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(listener).not.toHaveBeenCalled();
    stop();
  });
});

describe("the web platform", () => {
  it("offers the folder picker where the browser has one, and the browser's own storage where it keeps files", async () => {
    const picked = { storage: true };
    const web = createWebPlatform(true, { can: () => true, pick: () => Promise.resolve(picked) });
    expect(web.kind).toBe("web");
    expect(web.canPickFolder).toBe(true);
    expect(web.browserStorage).toBe(true);
    expect(web.privateWindow).toBe(false);
    expect(await web.appInfo()).toBeNull();
    expect(await web.pickFolder()).toMatch(/^folder:vault/);
    expect(web.onQuickCapture(() => undefined)).not.toThrow();
    // R-3.6.35: no server is connected, so an error is reported nowhere.
    expect(() => {
      web.reportError(new CoreError("internal"), "listNotes");
    }).not.toThrow();
    // A picked folder's own name names its vault.
    const named = createWebPlatform(true, { can: () => true, pick: () => Promise.resolve({ name: "Notizen" }) });
    expect(await named.pickFolder()).toMatch(/^folder:Notizen/);
  });

  it("R-3.6.13: opens a web link in a new tab that can't reach back into the app", async () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const web = createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("none")) });
    await web.openWebLink("https://example.com/a");
    expect(open).toHaveBeenCalledWith("https://example.com/a", "_blank", "noopener,noreferrer");
    open.mockRestore();
  });

  it("R-3.6.13: refuses any address that isn't http or https, as the desktop shell does, opening nothing", async () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const web = createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("none")) });
    for (const url of ["javascript:alert(1)", "file:///etc/passwd", "data:text/html,<p>x</p>", "mailto:sam@example.com", "https://", "example.com"])
      await expect(web.openWebLink(url)).rejects.toMatchObject({ code: "invalid", field: "url" });
    expect(open).not.toHaveBeenCalled();
    open.mockRestore();
  });

  it("treats a closed picker as cancelled, and passes other failures on", async () => {
    const closed = createWebPlatform(true, { can: () => true, pick: () => Promise.reject(new DOMException("closed", "AbortError")) });
    expect(await closed.pickFolder()).toBeNull();
    const broken = createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("denied")) });
    expect(broken.canPickFolder).toBe(false);
    await expect(broken.pickFolder()).rejects.toThrow("denied");
  });

  it("R-3.12.7: in a browser that keeps no files (a private window) offers no browser storage and says so", () => {
    const web = createWebPlatform(false, { can: () => false, pick: () => Promise.reject(new Error("none")) });
    expect(web.browserStorage).toBe(false);
    expect(web.privateWindow).toBe(true);
  });
});

describe("R-3.6.36: remote images through the shell", () => {
  const body = (text: string, bytes: number[]) => new Uint8Array([...new TextEncoder().encode(text), ...bytes]).buffer;

  it("asks the shell for the address and makes a blob of the type it answers", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return body("image/svg+xml\n", [0x3c, 0x73]);
    });
    const blob = await createTauriPlatform().loadRemoteImage?.("https://example.com/a.svg");
    expect(calls).toEqual([{ cmd: SHELL_COMMANDS.loadRemoteImage, args: { url: "https://example.com/a.svg" } }]);
    expect(blob?.type).toBe("image/svg+xml");
    expect([...new Uint8Array((await blob?.arrayBuffer()) ?? new ArrayBuffer(0))]).toEqual([0x3c, 0x73]);
  });

  it("refuses an answer without an image type", () => {
    expect(() => remoteImageBlob(body("", [1]))).toThrow(TypeError);
    expect(() => remoteImageBlob(body("text/html\n", [1]))).toThrow(TypeError);
    expect(remoteImageBlob(body("image/png\n", [])).size).toBe(0);
  });

  it("rejects as the shell does, and reports only an internal failure", async () => {
    const calls: string[] = [];
    let refuse: unknown = { code: "unavailable", message: "status 404" };
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === SHELL_COMMANDS.loadRemoteImage) throw refuse;
      return null;
    });
    const platform = createTauriPlatform();
    await expect(platform.loadRemoteImage?.("https://example.com/a.png")).rejects.toMatchObject({ code: "unavailable" });
    expect(calls).toEqual([SHELL_COMMANDS.loadRemoteImage]);
    refuse = { code: "internal", message: "no TLS" };
    await expect(platform.loadRemoteImage?.("https://example.com/a.png")).rejects.toMatchObject({ code: "internal" });
    await vi.waitFor(() => {
      expect(calls).toEqual([SHELL_COMMANDS.loadRemoteImage, SHELL_COMMANDS.loadRemoteImage, SHELL_COMMANDS.reportError]);
    });
  });

  it("is absent on the web, which shows the address itself", () => {
    expect(createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("none")) }).loadRemoteImage).toBeUndefined();
  });
});

describe("the connect engine through the shell (R-3.6.75 to R-3.6.81)", () => {
  const request = { target: "cursor", vault: "/home/me/Personal" as VaultId, agent: "cursor", readOnly: false } as const;

  it("calls each command with the contract's arguments and decodes its reply", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    const replies: Record<string, unknown> = {
      [AGENT_COMMANDS.overview]: agentsFixture.overview,
      [AGENT_COMMANDS.plan]: agentsFixture.planFile,
      [AGENT_COMMANDS.sandbox]: agentsFixture.sandbox,
      [AGENT_COMMANDS.connect]: agentsFixture.connected,
      [AGENT_COMMANDS.connections]: agentsFixture.connections,
      [AGENT_COMMANDS.records]: agentsFixture.recordsLocked,
      [AGENT_COMMANDS.disconnect]: { outcome: "changed" },
      [AGENT_COMMANDS.undo]: { outcome: "restored" },
      [AGENT_COMMANDS.forget]: null,
      [AGENT_COMMANDS.presence]: { lastSeen: "2026-11-29T10:00:00Z" },
      [AGENT_COMMANDS.terminal]: agentsFixture.terminalAvailable,
      [AGENT_COMMANDS.terminalAdd]: agentsFixture.terminalAdded,
      [AGENT_COMMANDS.terminalUndo]: agentsFixture.terminalAvailable,
      [AGENT_COMMANDS.checkStart]: agentsFixture.checkStarted,
      [AGENT_COMMANDS.checkStatus]: agentsFixture.checkDone,
      [AGENT_COMMANDS.checkCancel]: null,
      [AGENT_COMMANDS.setChangeCheck]: null,
    };
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return replies[cmd];
    });
    const agents = createTauriPlatform().agents;
    if (agents === undefined) throw new Error("the desktop has the connect engine");
    expect(await agents.overview()).toEqual(agentsFixture.overview);
    expect(await agents.plan(request)).toEqual(agentsFixture.planFile);
    expect(await agents.sandbox(request)).toEqual(agentsFixture.sandbox);
    expect(await agents.connect(request, "t-1")).toEqual(agentsFixture.connected);
    expect(await agents.connections()).toEqual(agentsFixture.connections);
    expect(await agents.records()).toEqual({ movedAside: null, locked: { path: agentsFixture.recordsLocked.lockedPath, why: "newerVersion" } });
    expect(await agents.disconnect("c-1")).toEqual({ outcome: "changed" });
    expect(await agents.undo("c-2")).toBe("restored");
    await agents.forget("c-1");
    expect(await agents.presence("/home/me/Personal" as VaultId, "cursor")).toBe("2026-11-29T10:00:00Z");
    expect(await agents.terminal()).toEqual(agentsFixture.terminalAvailable);
    expect(await agents.terminalAdd()).toEqual(agentsFixture.terminalAdded);
    expect(await agents.terminalUndo()).toEqual(agentsFixture.terminalAvailable);
    expect(await agents.checkStart("/home/me/Personal" as VaultId)).toBe("K7Q2XM");
    expect(await agents.checkStatus("/home/me/Personal" as VaultId, "K7Q2XM")).toMatchObject({ state: "done" });
    await agents.checkCancel("/home/me/Personal" as VaultId, "K7Q2XM");
    await agents.setChangeCheck(5);
    const args = (cmd: string) => calls.find((c) => c.cmd === cmd)?.args;
    expect(args(AGENT_COMMANDS.plan)).toEqual({ request });
    expect(args(AGENT_COMMANDS.sandbox)).toEqual({ request });
    expect(args(AGENT_COMMANDS.connect)).toEqual({ request: { ...request, token: "t-1" } });
    expect(args(AGENT_COMMANDS.disconnect)).toEqual({ id: "c-1" });
    expect(args(AGENT_COMMANDS.undo)).toEqual({ id: "c-2" });
    expect(args(AGENT_COMMANDS.forget)).toEqual({ id: "c-1" });
    expect(args(AGENT_COMMANDS.presence)).toEqual({ vault: "/home/me/Personal", agent: "cursor" });
    expect(args(AGENT_COMMANDS.checkStart)).toEqual({ vault: "/home/me/Personal" });
    expect(args(AGENT_COMMANDS.checkStatus)).toEqual({ vault: "/home/me/Personal", code: "K7Q2XM" });
    expect(args(AGENT_COMMANDS.checkCancel)).toEqual({ vault: "/home/me/Personal", code: "K7Q2XM" });
    expect(args(AGENT_COMMANDS.setChangeCheck)).toEqual({ seconds: 5 });
    expect(calls.map((c) => c.cmd)).toEqual(Object.values(AGENT_COMMANDS));
  });

  it("rejects a refusal with the shell's code and field, unreported", async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd === AGENT_COMMANDS.plan) throw { code: "invalid", message: "not a valid agent name", field: "agent" };
      return null;
    });
    const refused = createTauriPlatform().agents?.plan({ ...request, agent: "my agent" });
    await expect(refused).rejects.toBeInstanceOf(CoreError);
    await expect(refused).rejects.toMatchObject({ code: "invalid", field: "agent" });
    expect(calls).toEqual([AGENT_COMMANDS.plan]);
  });

  it("rejects a malformed reply as an internal error, and reports it", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return cmd === AGENT_COMMANDS.connections ? [{ id: 1 }] : null;
    });
    await expect(createTauriPlatform().agents?.connections()).rejects.toMatchObject({ code: "internal" });
    await vi.waitFor(() => {
      expect(calls.map((c) => c.cmd)).toEqual([AGENT_COMMANDS.connections, SHELL_COMMANDS.reportError]);
    });
    expect(calls[1]?.args).toMatchObject({ code: "internal", operation: AGENT_COMMANDS.connections });
  });

  it("is absent on the web, which connects no agent", () => {
    expect(createWebPlatform(true, { can: () => false, pick: () => Promise.reject(new Error("none")) }).agents).toBeUndefined();
  });
});

describe("R-3.6.168: the app's updates through the shell", () => {
  const available = { kind: "available", version: "0.2.0", current: "0.1.0", notes: null, date: null, inPlace: true, page: "https://example.com/r" } as const;

  function updatesOf() {
    const updates = createTauriPlatform().updates;
    if (updates === undefined) throw new Error("the desktop has updates");
    return updates;
  }

  it("calls each command with the contract's arguments, decodes the check and forwards only real progress", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === UPDATE_COMMANDS.check) return available;
      if (cmd === UPDATE_COMMANDS.download) {
        const { progress } = args as { progress: Channel };
        progress.onmessage({ downloaded: 5, total: 10 });
        progress.onmessage({ downloaded: "5" });
        progress.onmessage({ downloaded: 10, total: null });
      }
      return null;
    });
    const updates = updatesOf();
    expect(await updates.check()).toEqual(available);
    const seen: UpdateProgress[] = [];
    await updates.download("0.2.0", (progress) => seen.push(progress));
    await updates.install("0.2.0");
    expect(seen).toEqual([
      { downloaded: 5, total: 10 },
      { downloaded: 10, total: null },
    ]);
    expect(calls.map((c) => c.cmd)).toEqual([UPDATE_COMMANDS.check, UPDATE_COMMANDS.download, UPDATE_COMMANDS.install]);
    expect(calls[0]?.args).toEqual({});
    // The names Tauri matches against update_download(version, progress).
    const { version, progress, ...rest } = calls[1]?.args as { version?: unknown; progress?: unknown };
    expect(version).toBe("0.2.0");
    expect(progress).toBeInstanceOf(Channel);
    expect(rest).toEqual({});
    expect(calls[2]?.args).toEqual({ version: "0.2.0" });
  });

  it.each(["conflict", "invalid", "unavailable", "io"] as const)("rejects a %s refusal with its code, unreported", async (code) => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      if (cmd !== SHELL_COMMANDS.reportError) throw { code, message: "stopped" };
      return null;
    });
    const updates = updatesOf();
    await expect(updates.check()).rejects.toMatchObject({ code });
    await expect(updates.download("0.2.0", () => undefined)).rejects.toMatchObject({ code });
    await expect(updates.install("0.2.0")).rejects.toMatchObject({ code });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(calls).toEqual([UPDATE_COMMANDS.check, UPDATE_COMMANDS.download, UPDATE_COMMANDS.install]);
  });

  it("rejects a malformed check as an internal error, and reports it once", async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return cmd === UPDATE_COMMANDS.check ? { kind: "available", version: 2 } : null;
    });
    await expect(updatesOf().check()).rejects.toMatchObject({ code: "internal" });
    await vi.waitFor(() => {
      expect(calls.map((c) => c.cmd)).toEqual([UPDATE_COMMANDS.check, SHELL_COMMANDS.reportError]);
    });
    expect(calls[1]?.args).toMatchObject({ code: "internal", operation: "updateCheck" });
  });
});
