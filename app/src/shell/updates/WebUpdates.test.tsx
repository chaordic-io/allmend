// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.17: the web app's "A new version is ready" bar (no close button; Escape doesn't close it;
// Restart busy while it restarts; a note that couldn't be saved said in the bar) and Settings →
// Updates in the web app (the version and build; "Check for a new version": checking, the latest,
// a new one ready with Restart, couldn't check). Nothing of it on the desktop.
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "../../core/errors";
import en from "../../i18n/locales/en-US.json";
import { createWebUpdates, type RegistrationLike, type WebCheck, type WebUpdatesApi, type WebUpdateStatus, type WorkerLike } from "../../pwa/webUpdates";
import { createDemoCore } from "../../test/demoData";
import { createFakePlatform, ready, renderApp, type FakePlatform } from "../../test/render";
import { registerEditor, saveOpenEditors } from "../editor/openEditor";
import { cssMedia, cssRule } from "../../test/css";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const fill = (text: string, values: Record<string, string>) => text.replace(/\{(\w+)\}/g, (_, key: string) => values[key] ?? `{${key}}`);
const READY = fill(en["webUpdate.ready"], { product: "Allmend" });
const UNSAVED = fill(en["webUpdate.unsaved"], { product: "Allmend" });

/** Web updates whose status a test sets, recording the restarts and answering checks with `check`. */
function fakeWebUpdates(overrides: Partial<WebUpdatesApi> = {}) {
  let status: WebUpdateStatus = "none";
  const listeners = new Set<() => void>();
  const set = (next: WebUpdateStatus) => {
    status = next;
    for (const listener of listeners) listener();
  };
  const restart = vi.fn(() => {
    set("restarting");
    return Promise.resolve();
  });
  const api: WebUpdatesApi = {
    appVersion: "0.2.0",
    running: () => Promise.resolve({ build: "3f9a1c0" }),
    check: () => Promise.resolve("latest"),
    status: () => status,
    onStatus: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    restart,
    ...overrides,
  };
  return {
    api,
    restart,
    set: (next: WebUpdateStatus) => {
      act(() => {
        set(next);
      });
    },
  };
}

function webPlatform(webUpdates: WebUpdatesApi): FakePlatform {
  return { ...createFakePlatform("web"), webUpdates };
}

async function openApp(platform: FakePlatform) {
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  await ready();
}

async function openSettings(platform: FakePlatform) {
  await openApp(platform);
  await userEvent.click(await screen.findByRole("link", { name: en["settings.title"] }));
  return screen.getByRole("region", { name: en["update.heading"] });
}

const bar = () => screen.getByRole("status", { name: en["webUpdate.barLabel"] });

beforeEach(() => {
  window.localStorage.clear();
  window.location.hash = "#/inbox";
});

describe("R-3.12.17: the bar", () => {
  it("shows once a new version is ready, with Restart and no close button", async () => {
    const updates = fakeWebUpdates();
    await openApp(webPlatform(updates.api));
    // The region is there from the start, empty, so the bar is heard as it appears.
    expect(bar()).toBeEmptyDOMElement();
    updates.set("ready");
    expect(within(bar()).getByText(READY)).toBeInTheDocument();
    expect(within(bar()).getAllByRole("button").map((b) => b.textContent)).toEqual([en["webUpdate.restart"]]);
  });

  it("stays when Escape is pressed or the page is clicked", async () => {
    const updates = fakeWebUpdates();
    await openApp(webPlatform(updates.api));
    updates.set("ready");
    await userEvent.keyboard("{Escape}");
    await userEvent.click(document.body);
    expect(within(bar()).getByText(READY)).toBeInTheDocument();
  });

  it("restarts from Restart, its button busy meanwhile", async () => {
    const updates = fakeWebUpdates();
    await openApp(webPlatform(updates.api));
    updates.set("ready");
    await userEvent.click(within(bar()).getByRole("button", { name: en["webUpdate.restart"] }));
    expect(updates.restart).toHaveBeenCalledOnce();
    const busy = within(bar()).getByRole("button", { name: en["webUpdate.restarting"] });
    expect(busy).toBeDisabled();
    expect(busy).toHaveAttribute("aria-busy", "true");
  });

  it("says when a note held the restart back, and offers Restart again", async () => {
    const updates = fakeWebUpdates();
    await openApp(webPlatform(updates.api));
    updates.set("unsaved");
    expect(within(bar()).getByText(UNSAVED)).toBeInTheDocument();
    expect(within(bar()).getByRole("button", { name: en["webUpdate.restart"] })).toBeEnabled();
  });

  it("with the page's own updates: a note that can't be saved stops Restart, and the bar says so", async () => {
    const worker = (state: string): WorkerLike & { messages: unknown[] } => {
      const messages: unknown[] = [];
      return { state, messages, postMessage: (message) => messages.push(message), addEventListener: () => undefined, removeEventListener: () => undefined };
    };
    const waiting = worker("installed");
    const registration: RegistrationLike = { installing: null, waiting, active: worker("activated"), update: () => Promise.resolve(), addEventListener: () => undefined };
    const reload = vi.fn();
    const api = createWebUpdates({
      appVersion: "0.2.0",
      registration: Promise.resolve(registration),
      container: { controller: registration.active, addEventListener: () => undefined },
      page: { visibilityState: "visible", addEventListener: () => undefined },
      save: saveOpenEditors,
      reload,
      every: () => undefined,
      ask: () => Promise.resolve("3f9a1c0d"),
    });
    let fails = true;
    const unregister = registerEditor("v", "Plan.md", () => Promise.resolve(fails ? new CoreError("io", "disk full") : null));
    try {
      await openApp(webPlatform(api));
      expect(await within(bar()).findByText(READY)).toBeInTheDocument();
      await userEvent.click(within(bar()).getByRole("button", { name: en["webUpdate.restart"] }));
      expect(await within(bar()).findByText(UNSAVED)).toBeInTheDocument();
      expect(waiting.messages).toEqual([]);
      fails = false;
      await userEvent.click(within(bar()).getByRole("button", { name: en["webUpdate.restart"] }));
      expect(await within(bar()).findByRole("button", { name: en["webUpdate.restarting"] })).toBeDisabled();
      expect(waiting.messages).toEqual([{ type: "allmend:take-over" }]);
      expect(reload).not.toHaveBeenCalled();
    } finally {
      unregister();
    }
  });
});

describe("R-3.12.17: where the bar sits", () => {
  const css = readFileSync(join(import.meta.dirname, "webUpdates.css"), "utf8");

  it("sits at the bottom of the window, clear of the home indicator, below dialogs", () => {
    const rule = cssRule(".web-update-bar", css);
    expect(rule).toContain("position: fixed;");
    expect(rule).toContain("bottom: calc(24px + env(safe-area-inset-bottom));");
    // Below the dialogs' backdrop (z-index 40 in styles.css), which keeps the focus.
    expect(rule).toContain("z-index: 38;");
  });

  it("on a phone sits above the capture button and the bottom bar, covering neither", () => {
    expect(cssRule(".web-update-bar", cssMedia("(max-width: 767px)", ".web-update-bar", css))).toContain("bottom: calc(var(--phone-bar-height, 56px) + 88px + env(safe-area-inset-bottom));");
  });

  it("is never printed", () => {
    expect(cssRule(".web-update-bar", cssMedia("print", ".web-update-bar", css))).toContain("display: none;");
  });
});

describe("R-3.12.17: Settings → Updates in the web app", () => {
  it("shows the version and the build", async () => {
    const section = await openSettings(webPlatform(fakeWebUpdates().api));
    expect(await within(section).findByText(fill(en["webUpdate.version"], { version: "0.2.0", build: "3f9a1c0" }))).toBeInTheDocument();
    // The desktop's tick box and "Check now" are not the web app's.
    expect(within(section).queryByRole("checkbox")).toBeNull();
    expect(within(section).queryByRole("button", { name: en["update.checkNow"] })).toBeNull();
  });

  it("shows the version alone while the worker hasn't said its build", async () => {
    const section = await openSettings(webPlatform(fakeWebUpdates({ running: () => Promise.resolve({ build: null }) }).api));
    expect(await within(section).findByText(fill(en["webUpdate.versionOnly"], { version: "0.2.0" }))).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: en["webUpdate.check"] })).toBeEnabled();
  });

  it("offers no check where the browser keeps no worker", async () => {
    const section = await openSettings(webPlatform(fakeWebUpdates({ running: () => Promise.resolve(null) }).api));
    expect(await within(section).findByText(fill(en["webUpdate.versionOnly"], { version: "0.2.0" }))).toBeInTheDocument();
    expect(within(section).queryByRole("button", { name: en["webUpdate.check"] })).toBeNull();
  });

  it("checks: says it is checking, then that this is the latest version", async () => {
    let answer: (found: WebCheck) => void = () => undefined;
    const check = vi.fn(() => new Promise<WebCheck>((resolve) => (answer = resolve)));
    const section = await openSettings(webPlatform(fakeWebUpdates({ check }).api));
    const button = await within(section).findByRole("button", { name: en["webUpdate.check"] });
    await userEvent.click(button);
    expect(within(section).getByText(en["webUpdate.checking"])).toBeInTheDocument();
    expect(button).toBeDisabled();
    act(() => {
      answer("latest");
    });
    expect(await within(section).findByText(fill(en["webUpdate.latest"], { product: "Allmend" }))).toBeInTheDocument();
    expect(button).toBeEnabled();
    expect(check).toHaveBeenCalledOnce();
  });

  it.each([
    ["a failure", () => Promise.resolve<WebCheck>("failed")],
    ["a rejection", () => Promise.reject(new Error("offline"))],
  ])("says when it couldn't check: %s", async (_, check) => {
    const section = await openSettings(webPlatform(fakeWebUpdates({ check }).api));
    await userEvent.click(await within(section).findByRole("button", { name: en["webUpdate.check"] }));
    expect(await within(section).findByText(en["webUpdate.failed"])).toBeInTheDocument();
  });

  it("says a new version is ready, with Restart", async () => {
    const updates = fakeWebUpdates({ check: () => Promise.resolve("ready") });
    const section = await openSettings(webPlatform(updates.api));
    await userEvent.click(await within(section).findByRole("button", { name: en["webUpdate.check"] }));
    expect(await within(section).findByText(READY)).toBeInTheDocument();
    updates.set("unsaved");
    expect(within(section).getByText(UNSAVED)).toBeInTheDocument();
    await userEvent.click(within(section).getByRole("button", { name: en["webUpdate.restart"] }));
    expect(updates.restart).toHaveBeenCalledOnce();
  });
});

describe("R-3.12.17: web only", () => {
  it("shows no bar and no web version on the desktop, whose updater is its own (R-3.6.168)", async () => {
    window.location.hash = "#/settings";
    await openApp(createFakePlatform("desktop"));
    expect(screen.queryByRole("status", { name: en["webUpdate.barLabel"] })).toBeNull();
    expect(screen.queryByRole("button", { name: en["webUpdate.check"] })).toBeNull();
    expect(screen.queryByText(/\(build /)).toBeNull();
  });
});
