// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.13, R-3.12.15: the page registers the service worker once it has loaded, and asks the
// browser to keep its storage; neither is ever an error.
import { describe, expect, it, vi } from "vitest";
import { askPersistentStorage, keepForOffline, pageLoaded, registerWorker, SERVICE_WORKER_URL, type OfflineNavigator } from "./register";

const worker = (register: (url: string, options: RegistrationOptions) => Promise<unknown>) => ({ serviceWorker: { register } });

describe("R-3.12.13: registering the service worker", () => {
  it("registers the worker for the whole app, past the HTTP cache", async () => {
    const register = vi.fn(() => Promise.resolve({}));
    expect(await registerWorker(worker(register), true)).toBe("kept");
    expect(register).toHaveBeenCalledWith(SERVICE_WORKER_URL, { scope: "/", updateViaCache: "none" });
  });

  it("is unavailable outside a secure context, without service workers, and where the browser refuses it", async () => {
    const register = vi.fn(() => Promise.resolve({}));
    expect(await registerWorker(worker(register), false)).toBe("unavailable");
    expect(register).not.toHaveBeenCalled();
    expect(await registerWorker({}, true)).toBe("unavailable");
    // As Chromium refuses it on a page whose certificate it doesn't trust.
    expect(await registerWorker(worker(() => Promise.reject(new DOMException("SSL certificate error", "SecurityError"))), true)).toBe("unavailable");
  });
});

describe("R-3.12.15: persistent storage", () => {
  it("asks once the storage isn't persistent yet, and answers what the browser decided", async () => {
    const persist = vi.fn(() => Promise.resolve(true));
    expect(await askPersistentStorage({ storage: { persisted: () => Promise.resolve(false), persist } })).toBe(true);
    expect(persist).toHaveBeenCalledOnce();
    expect(await askPersistentStorage({ storage: { persisted: () => Promise.resolve(false), persist: () => Promise.resolve(false) } })).toBe(false);
  });

  it("doesn't ask again where the storage is persistent already", async () => {
    const persist = vi.fn(() => Promise.resolve(true));
    expect(await askPersistentStorage({ storage: { persisted: () => Promise.resolve(true), persist } })).toBe(true);
    expect(persist).not.toHaveBeenCalled();
  });

  it("is false, never an error, in a browser without it or that fails it", async () => {
    expect(await askPersistentStorage({})).toBe(false);
    expect(await askPersistentStorage({ storage: {} })).toBe(false);
    expect(await askPersistentStorage({ storage: { persist: () => Promise.reject(new Error("no")) } })).toBe(false);
    // No `persisted` to ask first: it asks.
    expect(await askPersistentStorage({ storage: { persist: () => Promise.resolve(true) } })).toBe(true);
  });
});

/** A window whose page has or hasn't loaded yet; `load()` fires its load event. */
function fakeWindow(readyState: DocumentReadyState, nav: OfflineNavigator, secure = true) {
  const target = new EventTarget();
  const win = {
    document: { readyState },
    navigator: nav,
    isSecureContext: secure,
    addEventListener: target.addEventListener.bind(target),
  };
  return { win, load: () => target.dispatchEvent(new Event("load")) };
}

describe("R-3.12.13, R-3.12.15: the web app's start", () => {
  it("waits for the page's load before it registers or asks anything", async () => {
    const register = vi.fn(() => Promise.resolve({}));
    const persist = vi.fn(() => Promise.resolve(true));
    const { win, load } = fakeWindow("loading", { ...worker(register), storage: { persist } });
    const started = keepForOffline(win as unknown as Window, true);
    await Promise.resolve();
    expect(register).not.toHaveBeenCalled();
    expect(persist).not.toHaveBeenCalled();
    load();
    expect(await started).toBe("kept");
    expect(persist).toHaveBeenCalledOnce();
  });

  it("asks for persistent storage only where the browser keeps the vaults (not a private window)", async () => {
    const persist = vi.fn(() => Promise.resolve(true));
    const { win } = fakeWindow("complete", { ...worker(() => Promise.resolve({})), storage: { persist } });
    expect(await keepForOffline(win as unknown as Window, false)).toBe("kept");
    expect(persist).not.toHaveBeenCalled();
  });

  it("goes on at once on a page that has loaded already", async () => {
    const { win } = fakeWindow("complete", {});
    await expect(pageLoaded(win)).resolves.toBeUndefined();
    expect(await keepForOffline(win as unknown as Window, true)).toBe("unavailable");
  });
});
