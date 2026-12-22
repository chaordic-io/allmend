// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.168: the app's updates. Settings → Updates (the tick box kept on the device, "Check now",
// what the check found), the automatic check after the start, and the dialog: install after
// saving every editor, skip, later, the release page for a deb or rpm, and why an update stopped.
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { passTime } from "../../test/settle";
import { CoreError } from "../../core/errors";
import en from "../../i18n/locales/en-US.json";
import type { AppInfo } from "../../platform/api";
import { CHECK_EVERY_MS, decodeUpdateCheck, decodeUpdateProgress, FIRST_CHECK_MS, type UpdateCheck, type UpdateProgress, type UpdatesApi } from "../../platform/updates";
import { createDemoCore } from "../../test/demoData";
import { createFakePlatform, present, ready, renderApp, type FakePlatform } from "../../test/render";
import { registerEditor } from "../editor/openEditor";
import fc from "fast-check";
import { isWebAddress } from "../../platform/webAddress";
import { notesLink } from "./Updates";

const PAGE = "https://github.com/chaordic-io/allmend/releases/tag/v0.1.1";

const AVAILABLE: UpdateCheck = {
  kind: "available",
  version: "0.1.1",
  current: "0.1.0",
  notes: "## Fixes\n- Faster start",
  date: "2026-12-12T10:00:00Z",
  inPlace: true,
  page: PAGE,
};

const fill = (text: string, values: Record<string, string>) => text.replace(/\{(\w+)\}/g, (_, key: string) => values[key] ?? `{${key}}`);

interface FakeUpdates extends UpdatesApi {
  readonly calls: string[];
}

function fakeUpdates(answer: () => Promise<UpdateCheck>, overrides: Partial<UpdatesApi> = {}): FakeUpdates {
  const calls: string[] = [];
  return {
    calls,
    check: () => {
      calls.push("check");
      return answer();
    },
    download: (version, onProgress) => {
      calls.push(`download ${version}`);
      onProgress({ downloaded: 50, total: 100 });
      return Promise.resolve();
    },
    install: (version) => {
      calls.push(`install ${version}`);
      // The app restarts: the promise never settles.
      return new Promise<void>(() => undefined);
    },
    ...overrides,
  };
}

function platformWith(updates: UpdatesApi): FakePlatform {
  return { ...createFakePlatform(), updates };
}

async function openSettings(platform: FakePlatform) {
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  await ready();
  await userEvent.click(await screen.findByRole("link", { name: en["settings.title"] }));
  return screen.getByRole("region", { name: en["update.heading"] });
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("R-3.6.168: Settings → Updates", () => {
  it("has the tick box on by default and keeps it off on this device", async () => {
    const updates = fakeUpdates(() => Promise.resolve({ kind: "upToDate", version: "0.1.0" }));
    const section = await openSettings(platformWith(updates));
    const box = within(section).getByRole("checkbox", { name: en["update.auto"] });
    expect(box).toBeChecked();
    expect(within(section).getByText(fill(en["update.autoHint"], { product: "Allmend" }))).toBeInTheDocument();
    await userEvent.click(box);
    expect(box).not.toBeChecked();
    expect(window.localStorage.getItem("allmend.updates.auto")).toBe("off");
  });

  /** The shell's `app_info` for `appVersion`, a release or not. */
  const running = (appVersion: string, released: boolean): AppInfo => ({ appVersion, released, formatVersion: 1, quickCapture: { accelerator: "CommandOrControl+Shift+Space", registered: false } });

  it("says which version is running, before any check", async () => {
    // The owner, 2026-12-13: "can we get the version tag into the settings screen around the
    // auto-update, so we see which version we are running".
    const platform: FakePlatform = {
      ...platformWith(fakeUpdates(() => Promise.resolve({ kind: "upToDate", version: "0.1.3" }))),
      appInfo: () => Promise.resolve(running("0.1.3", true)),
    };
    const section = await openSettings(platform);
    expect(await within(section).findByText(fill(en["update.current"], { version: "0.1.3" }))).toBeInTheDocument();
  });

  it("marks a build that isn't the tagged release as a development build (assumed 2026-12-13, docs/assumptions/general.md#a6)", async () => {
    // The owner asked for the version "if it is a tagged version": an untagged or local build
    // says so, so it is never taken for the release.
    const platform: FakePlatform = {
      ...platformWith(fakeUpdates(() => Promise.resolve({ kind: "upToDate", version: "0.1.3" }))),
      appInfo: () => Promise.resolve(running("0.1.3", false)),
    };
    const section = await openSettings(platform);
    expect(await within(section).findByText(fill(en["update.currentDevelopment"], { version: "0.1.3" }))).toBeInTheDocument();
    expect(within(section).queryByText(fill(en["update.current"], { version: "0.1.3" }))).toBeNull();
  });

  it("checks now and says the app is up to date", async () => {
    const updates = fakeUpdates(() => Promise.resolve({ kind: "upToDate", version: "0.1.0" }));
    const section = await openSettings(platformWith(updates));
    await userEvent.click(within(section).getByRole("button", { name: en["update.checkNow"] }));
    expect(await within(section).findByText(fill(en["update.upToDate"], { product: "Allmend", version: "0.1.0" }))).toBeInTheDocument();
    expect(updates.calls).toEqual(["check"]);
  });

  it("says a build that isn't installed doesn't update itself", async () => {
    const section = await openSettings(platformWith(fakeUpdates(() => Promise.resolve({ kind: "notBundled" }))));
    await userEvent.click(within(section).getByRole("button", { name: en["update.checkNow"] }));
    expect(await within(section).findByText(fill(en["update.notBundled"], { product: "Allmend" }))).toBeInTheDocument();
  });

  it("says GitHub couldn't be reached, reporting nothing", async () => {
    const platform = platformWith(fakeUpdates(() => Promise.reject(new CoreError("unavailable", "offline"))));
    const section = await openSettings(platform);
    await userEvent.click(within(section).getByRole("button", { name: en["update.checkNow"] }));
    expect(await within(section).findByText(en["update.checkFailed"])).toBeInTheDocument();
    expect(platform.reported).toEqual([]);
  });

  it("says when a check last got an answer, kept on this device; a failed check leaves it as it was", async () => {
    // The owner, 2026-12-13: "we should maybe show \"last checked on..\" under the check for updates".
    const lastLine = (section: HTMLElement) => within(section).queryByText(/^Last checked /u);
    const answered = await openSettings(platformWith(fakeUpdates(() => Promise.resolve({ kind: "upToDate", version: "0.1.3" }))));
    expect(lastLine(answered)).toBeNull();
    await userEvent.click(within(answered).getByRole("button", { name: en["update.checkNow"] }));
    await waitFor(() => {
      expect(lastLine(answered)).not.toBeNull();
    });
    expect(window.localStorage.getItem("allmend.updates.lastChecked")).toMatch(/^\d{4}-\d{2}-\d{2}T/u);
    cleanup();
    window.localStorage.setItem("allmend.updates.lastChecked", "2026-12-01T09:30:00.000Z");
    const failed = await openSettings(platformWith(fakeUpdates(() => Promise.reject(new CoreError("unavailable", "offline")))));
    expect(lastLine(failed)).toHaveTextContent(/Dec 1, 2026/u);
    await userEvent.click(within(failed).getByRole("button", { name: en["update.checkNow"] }));
    expect(await within(failed).findByText(en["update.checkFailed"])).toBeInTheDocument();
    expect(lastLine(failed)).toHaveTextContent(/Dec 1, 2026/u);
    expect(window.localStorage.getItem("allmend.updates.lastChecked")).toBe("2026-12-01T09:30:00.000Z");
  });

  it("a build that isn't installed asks GitHub nothing, so it says no time", async () => {
    const section = await openSettings(platformWith(fakeUpdates(() => Promise.resolve({ kind: "notBundled" }))));
    await userEvent.click(within(section).getByRole("button", { name: en["update.checkNow"] }));
    await within(section).findByText(fill(en["update.notBundled"], { product: "Allmend" }));
    expect(within(section).queryByText(/^Last checked /u)).toBeNull();
  });

  it("isn't there on the web", async () => {
    renderApp({ core: createDemoCore({ conflicts: false }), platform: createFakePlatform("web") });
    await ready();
    await userEvent.click(await screen.findByRole("link", { name: en["settings.title"] }));
    expect(screen.queryByRole("region", { name: en["update.heading"] })).toBeNull();
  });
});

describe("R-3.6.168: the automatic check", () => {
  // The clock moves only through passTime (src/test/settle.ts, task app-sync/19). Once the offer
  // is open the test is on the real clock again (userEvent waits on a timer of its own), as every
  // test that needs no fake clock.

  /** The app started with fake timers, its updates answering `answer`. */
  async function started(answer: () => Promise<UpdateCheck>) {
    vi.useFakeTimers();
    const updates = fakeUpdates(answer);
    renderApp({ core: createDemoCore({ conflicts: false }), platform: platformWith(updates) });
    await passTime(500);
    expect(screen.getByRole("heading", { level: 1 })).toBeInTheDocument();
    return updates;
  }

  /** The offer of a version without notes, opened by the first automatic check. */
  async function offeredWithoutNotes() {
    await started(() => Promise.resolve({ ...AVAILABLE, notes: null }));
    await passTime(FIRST_CHECK_MS);
    const name = fill(en["update.title"], { product: "Allmend", version: "0.1.1" });
    const dialog = screen.getByRole("dialog", { name });
    vi.useRealTimers();
    return { name, dialog };
  }

  it("runs once the start is over, offering a newer version", async () => {
    const updates = await started(() => Promise.resolve(AVAILABLE));
    expect(updates.calls).toEqual([]);
    await passTime(FIRST_CHECK_MS);
    const dialog = screen.getByRole("dialog", { name: fill(en["update.title"], { product: "Allmend", version: "0.1.1" }) });
    // The notes drawn as a note reads, from the core's parse: a heading without its `##`, a bullet
    // (product owner, 2026-12-14, decision
    // 2026-12-14-the-update-offer-draws-its-release-notes-as-a-note-reads-not; they were plain text).
    const notes = within(dialog).getByLabelText(en["update.notes"]);
    await passTime(500);
    expect(within(notes).getByText("Fixes")).toHaveClass("cm-heading-2");
    expect(notes).not.toHaveTextContent("##");
    expect(notes.querySelector(".cm-bullet")).not.toBeNull();
    expect(notes).toHaveTextContent("Faster start");
    expect(within(dialog).getByText(fill(en["update.current"], { version: "0.1.0" }))).toBeInTheDocument();
  });

  it("the offer stays until a choice is made: Escape and a click beside it don't close it", async () => {
    // The owner, 2026-12-13: "It should show until accepted or dismissed." An offer that opened on
    // its own while the user was working was closed (as Later) by a click meant for the app.
    await started(() => Promise.resolve(AVAILABLE));
    await passTime(FIRST_CHECK_MS);
    const name = fill(en["update.title"], { product: "Allmend", version: "0.1.1" });
    const dialog = screen.getByRole("dialog", { name });
    vi.useRealTimers();
    fireEvent.mouseDown(present(dialog.parentElement ?? undefined));
    await userEvent.keyboard("{Escape}");
    expect(screen.getByRole("dialog", { name })).toBe(dialog);
    await userEvent.click(within(dialog).getByRole("button", { name: en["update.later"] }));
    expect(screen.queryByRole("dialog", { name })).toBeNull();
    expect(window.localStorage.getItem("allmend.updates.skip")).toBeNull();
  });

  it("the offer opens with focus on no button: Space or Enter typed for the app chooses nothing", async () => {
    // Without notes, the first focusable element was "Skip this version": a keystroke meant for
    // the note being written skipped the version the offer had opened for on its own.
    const { name, dialog } = await offeredWithoutNotes();
    expect(within(dialog).queryByLabelText(en["update.notes"])).toBeNull();
    expect(document.activeElement).toBe(within(dialog).getByRole("heading", { name }));
    await userEvent.keyboard(" {Enter}");
    expect(screen.getByRole("dialog", { name })).toBe(dialog);
    expect(window.localStorage.getItem("allmend.updates.skip")).toBeNull();
  });

  it("Shift+Tab from the title it opens on stays inside the offer, on its last button", async () => {
    // The title isn't in the Tab order: Shift+Tab from it went past the dialog to the app behind it.
    const { name, dialog } = await offeredWithoutNotes();
    expect(document.activeElement).toBe(within(dialog).getByRole("heading", { name }));
    await userEvent.tab({ shift: true });
    const buttons = within(dialog).getAllByRole("button");
    expect(document.activeElement).toBe(buttons.at(-1));
    await userEvent.tab();
    expect(document.activeElement).toBe(buttons[0]);
  });

  it("runs again every day while the app runs", async () => {
    const updates = await started(() => Promise.resolve({ kind: "upToDate", version: "0.1.0" }));
    await passTime(FIRST_CHECK_MS);
    expect(updates.calls).toEqual(["check"]);
    await passTime(CHECK_EVERY_MS);
    expect(updates.calls).toEqual(["check", "check"]);
  });

  it("doesn't run with the tick box off", async () => {
    window.localStorage.setItem("allmend.updates.auto", "off");
    const updates = await started(() => Promise.resolve(AVAILABLE));
    await passTime(FIRST_CHECK_MS * 2);
    expect(updates.calls).toEqual([]);
  });

  it("doesn't offer a skipped version, which Check now still shows", async () => {
    window.localStorage.setItem("allmend.updates.skip", "0.1.1");
    const updates = await started(() => Promise.resolve(AVAILABLE));
    await passTime(FIRST_CHECK_MS);
    expect(updates.calls).toEqual(["check"]);
    expect(screen.queryByRole("dialog")).toBeNull();
    vi.useRealTimers();
    await userEvent.click(await screen.findByRole("link", { name: en["settings.title"] }));
    const section = screen.getByRole("region", { name: en["update.heading"] });
    await userEvent.click(within(section).getByRole("button", { name: en["update.checkNow"] }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });
});

describe("R-3.6.168: the offer", () => {
  async function offer(updates: FakeUpdates, platform = platformWith(updates)) {
    const section = await openSettings(platform);
    await userEvent.click(within(section).getByRole("button", { name: en["update.checkNow"] }));
    return screen.findByRole("dialog");
  }

  /** The offer, with "Install and restart" clicked. */
  async function installFrom(updates: FakeUpdates) {
    const dialog = await offer(updates);
    await userEvent.click(within(dialog).getByRole("button", { name: en["update.install"] }));
    return dialog;
  }

  it("installs and restarts: saved, downloaded, saved again, then installed", async () => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE));
    // E13: the open editor is saved before the download and again before the restart.
    const unregister = registerEditor("v", "Plan.md", () => {
      updates.calls.push("save");
      return Promise.resolve(null);
    });
    try {
      const dialog = await installFrom(updates);
      expect(await within(dialog).findByText(en["update.installing"])).toBeInTheDocument();
      expect(updates.calls).toEqual(["check", "save", "download 0.1.1", "save", "install 0.1.1"]);
      // While it installs, nothing in the dialog starts something else.
      expect(within(dialog).getByRole("button", { name: en["update.later"] })).toBeDisabled();
    } finally {
      unregister();
    }
  });

  it("waits when a note can't be saved after the download, installing nothing", async () => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE));
    let flushes = 0;
    const unregister = registerEditor("v", "Plan.md", () => {
      flushes += 1;
      return Promise.resolve(flushes === 1 ? null : new CoreError("io", "disk full"));
    });
    try {
      const dialog = await installFrom(updates);
      expect(await within(dialog).findByText(en["update.unsaved"])).toBeInTheDocument();
      expect(updates.calls).toEqual(["check", "download 0.1.1"]);
      expect(flushes).toBe(2);
    } finally {
      unregister();
    }
  });

  it("starts the update once, and can't be closed while the first save runs", async () => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE));
    // The first save waits until `saved` is called; the one after the download doesn't.
    let saved: (() => void) | undefined;
    const unregister = registerEditor("v", "Plan.md", () =>
      saved === undefined
        ? new Promise<CoreError | null>((resolve) => {
            saved = () => {
              resolve(null);
            };
          })
        : Promise.resolve(null),
    );
    try {
      const dialog = await offer(updates);
      const install = within(dialog).getByRole("button", { name: en["update.install"] });
      await userEvent.click(install);
      // A second click, Later, Skip and Escape do nothing while the save runs.
      expect(install).toBeDisabled();
      expect(within(dialog).getByRole("button", { name: en["update.later"] })).toBeDisabled();
      expect(within(dialog).getByRole("button", { name: en["update.skip"] })).toBeDisabled();
      install.click();
      await userEvent.keyboard("{Escape}");
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(updates.calls).toEqual(["check"]);
      await act(async () => {
        saved?.();
        await Promise.resolve();
      });
      expect(await within(dialog).findByText(en["update.installing"])).toBeInTheDocument();
      expect(updates.calls).toEqual(["check", "download 0.1.1", "install 0.1.1"]);
    } finally {
      unregister();
    }
  });

  it.each([
    [{ downloaded: 50, total: 100 }, fill(en["update.downloadingPercent"], { percent: "50%" })],
    [{ downloaded: 150, total: 100 }, fill(en["update.downloadingPercent"], { percent: "100%" })],
    [{ downloaded: 50, total: null }, en["update.downloading"]],
    [{ downloaded: 50, total: 0 }, en["update.downloading"]],
  ] as const)("shows the download's progress: %j", async (progress: UpdateProgress, text) => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE), {
      download: (_version, onProgress) => {
        onProgress(progress);
        return new Promise<void>(() => undefined);
      },
    });
    const dialog = await installFrom(updates);
    expect(await within(dialog).findByText(text)).toBeInTheDocument();
  });

  it("waits when a note can't be saved, downloading nothing", async () => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE));
    const unregister = registerEditor("v", "Plan.md", () => Promise.resolve(new CoreError("io", "disk full")));
    try {
      const dialog = await installFrom(updates);
      expect(await within(dialog).findByText(en["update.unsaved"])).toBeInTheDocument();
      expect(updates.calls).toEqual(["check"]);
    } finally {
      unregister();
    }
  });

  it.each([
    ["invalid", "update.failedSignature"],
    ["unavailable", "update.failedDownload"],
    ["conflict", "update.failedAgain"],
  ] as const)("says why it stopped: %s", async (code, key) => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE), { download: () => Promise.reject(new CoreError(code, "stopped")) });
    const dialog = await installFrom(updates);
    expect(await within(dialog).findByText(en[key])).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: en["update.later"] })).toBeEnabled();
  });

  it("says when the install failed", async () => {
    const updates = fakeUpdates(() => Promise.resolve(AVAILABLE), { install: () => Promise.reject(new CoreError("io", "read-only")) });
    const dialog = await installFrom(updates);
    expect(await within(dialog).findByText(en["update.failedInstall"])).toBeInTheDocument();
  });

  it("skips the version, kept on this device", async () => {
    const dialog = await offer(fakeUpdates(() => Promise.resolve(AVAILABLE)));
    await userEvent.click(within(dialog).getByRole("button", { name: en["update.skip"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(window.localStorage.getItem("allmend.updates.skip")).toBe("0.1.1");
  });

  it("closes on Later and shows again from Settings", async () => {
    const dialog = await offer(fakeUpdates(() => Promise.resolve(AVAILABLE)));
    await userEvent.click(within(dialog).getByRole("button", { name: en["update.later"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    const section = screen.getByRole("region", { name: en["update.heading"] });
    expect(within(section).getByText(fill(en["update.availableStatus"], { product: "Allmend", version: "0.1.1" }), { exact: false })).toBeInTheDocument();
    await userEvent.click(within(section).getByRole("button", { name: en["update.show"] }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  it("offers a deb or rpm the download page instead of installing", async () => {
    const updates = fakeUpdates(() => Promise.resolve({ ...AVAILABLE, inPlace: false }));
    const platform = platformWith(updates);
    const dialog = await offer(updates, platform);
    expect(within(dialog).queryByRole("button", { name: en["update.install"] })).toBeNull();
    expect(within(dialog).getByText(fill(en["update.packageHint"], { product: "Allmend" }))).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: en["update.openDownload"] }));
    expect(platform.openedLinks).toEqual([PAGE]);
    expect(updates.calls).toEqual(["check"]);
  });
});

describe("R-3.6.168: the shell's answers are checked", () => {
  it("takes each kind the shell sends", () => {
    expect(decodeUpdateCheck({ kind: "notBundled" })).toEqual({ kind: "notBundled" });
    expect(decodeUpdateCheck({ kind: "upToDate", version: "0.1.0" })).toEqual({ kind: "upToDate", version: "0.1.0" });
    expect(decodeUpdateCheck({ ...AVAILABLE, notes: null, date: null })).toEqual({ ...AVAILABLE, notes: null, date: null });
  });

  it.each([null, "x", { kind: "other" }, { kind: "upToDate" }, { ...AVAILABLE, inPlace: "yes" }, { ...AVAILABLE, notes: 3 }, { ...AVAILABLE, page: null }])("refuses %j", (raw) => {
    expect(() => decodeUpdateCheck(raw)).toThrow(TypeError);
  });

  it("drops a progress message that isn't one", () => {
    expect(decodeUpdateProgress({ downloaded: 5, total: null })).toEqual({ downloaded: 5, total: null });
    expect(decodeUpdateProgress({ downloaded: 5, total: 10 })).toEqual({ downloaded: 5, total: 10 });
    expect(decodeUpdateProgress({ downloaded: "5" })).toBeNull();
    expect(decodeUpdateProgress({ downloaded: 5, total: "10" })).toBeNull();
  });
});

describe("R-3.6.168: the offer's release notes, drawn as a note reads", () => {
  // Product owner, 2026-12-14: "Can we make it render markdown?" (decision
  // 2026-12-14-the-update-offer-draws-its-release-notes-as-a-note-reads-not).
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    window.localStorage.clear();
  });

  it("draws bold and code, and opens links in the browser, relative ones from the notes as tagged", async () => {
    // The clock moves only through passTime, as in "the automatic check" above (task
    // app-sync/19), and the real one runs again once the offer is drawn.
    vi.useFakeTimers();
    const notes = "# Allmend 0.1.1\n\nSee [0.1.0](0.1.0.md), [`LICENSE`](../../LICENSE) and [the site](https://allmend.app).\n\n- **Faster** start, `code` kept\n- [odd](javascript:alert(1))\n";
    const platform = platformWith(fakeUpdates(() => Promise.resolve({ ...AVAILABLE, notes })));
    renderApp({ core: createDemoCore({ conflicts: false }), platform });
    await passTime(FIRST_CHECK_MS);
    const dialog = screen.getByRole("dialog", { name: fill(en["update.title"], { product: "Allmend", version: "0.1.1" }) });
    const box = within(dialog).getByLabelText(en["update.notes"]);
    await passTime(500);
    expect(within(box).getByText("Faster")).toHaveClass("cm-strong");
    vi.useRealTimers();
    expect(box).not.toHaveTextContent("**");
    const link = (name: string) => within(box).getByRole("link", { name: new RegExp(name) });
    await userEvent.click(link("0\\.1\\.0"));
    await userEvent.click(link("LICENSE"));
    await userEvent.click(link("the site"));
    await userEvent.click(link("odd"));
    expect(platform.openedLinks).toEqual([
      "https://github.com/chaordic-io/allmend/blob/v0.1.1/docs/release-notes/0.1.0.md",
      "https://github.com/chaordic-io/allmend/blob/v0.1.1/LICENSE",
      "https://allmend.app/",
    ]);
  });

  it("opens only web addresses, whatever a link says", () => {
    fc.assert(
      fc.property(fc.string(), (target) => {
        const url = notesLink(target, PAGE);
        expect(url === null || isWebAddress(url)).toBe(true);
      }),
    );
    expect(notesLink("file:///etc/passwd", PAGE)).toBeNull();
    expect(notesLink("../help/if-allmend-doesnt-start.md", PAGE)).toBe("https://github.com/chaordic-io/allmend/blob/v0.1.1/docs/help/if-allmend-doesnt-start.md");
  });
});
