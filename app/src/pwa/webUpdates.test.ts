// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.17: the web app looks for a new version itself (at the start, on becoming visible again,
// hourly while visible; quietly), knows when one is ready, and restarts every page into it after
// saving every editor. A fake registration, container, page and clock stand for the browser's.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { askVersion, BUILD_LENGTH, CHECK_EVERY_MS, createWebUpdates, VERSION_ANSWER_MS, watchWebUpdates, type RegistrationLike, type WebUpdatesEnv, type WorkerLike } from "./webUpdates";
import { ASK_VERSION, messageKind, TAKE_OVER } from "./serviceWorker";
import { createRuntime } from "../runtime";
import type { OfflineUse } from "./register";

const VERSION = "3f9a1c0d5e6b7a81";

class FakeWorker extends EventTarget implements WorkerLike {
  readonly messages: unknown[] = [];
  state: string;
  private readonly answer: (message: unknown, ports: MessagePort[]) => void;
  constructor(state: string, answer: (message: unknown, ports: MessagePort[]) => void = () => undefined) {
    super();
    this.state = state;
    this.answer = answer;
  }
  postMessage(message: unknown, transfer: MessagePort[]): void {
    this.messages.push(message);
    this.answer(message, transfer);
  }
  to(state: string): void {
    this.state = state;
    this.dispatchEvent(new Event("statechange"));
  }
}

class FakeRegistration extends EventTarget implements RegistrationLike {
  installing: FakeWorker | null = null;
  waiting: FakeWorker | null = null;
  active: FakeWorker | null = new FakeWorker("activated");
  readonly update = vi.fn<() => Promise<unknown>>(() => Promise.resolve(this));
  /** A new worker found: it installs. */
  found(worker = new FakeWorker("installing")): FakeWorker {
    this.installing = worker;
    this.dispatchEvent(new Event("updatefound"));
    return worker;
  }
  /** The installing worker has its files: it waits. */
  installed(): void {
    const worker = this.installing;
    if (worker === null) throw new Error("nothing installing");
    this.installing = null;
    this.waiting = worker;
    worker.to("installed");
  }
}

class FakeContainer extends EventTarget {
  controller: unknown;
  constructor(controller: unknown) {
    super();
    this.controller = controller;
  }
  change(next: unknown): void {
    this.controller = next;
    this.dispatchEvent(new Event("controllerchange"));
  }
}

class FakePage extends EventTarget {
  visibilityState: DocumentVisibilityState = "visible";
  set(state: DocumentVisibilityState): void {
    this.visibilityState = state;
    this.dispatchEvent(new Event("visibilitychange"));
  }
}

/** The updates on fakes: a page a worker serves (`controlled`), saving as `save` says. */
function setup({ controlled = true, registration = new FakeRegistration(), save = () => Promise.resolve(true) }: { controlled?: boolean; registration?: FakeRegistration | null; save?: () => Promise<boolean> } = {}) {
  const container = new FakeContainer(controlled ? registration?.active : null);
  const page = new FakePage();
  const calls: string[] = [];
  const env: WebUpdatesEnv = {
    appVersion: "0.2.0",
    registration: Promise.resolve(registration),
    container,
    page,
    save: () => {
      calls.push("save");
      return save();
    },
    reload: () => {
      calls.push("reload");
    },
    every: (run, ms) => {
      setInterval(run, ms);
    },
    ask: (worker) => Promise.resolve(worker === registration?.active ? VERSION : "other"),
  };
  const updates = createWebUpdates(env);
  const changes = vi.fn();
  updates.onStatus(changes);
  return { updates, registration, container, page, calls, changes };
}

/** Lets the registration's promise and the saves settle. */
const settle = async () => {
  for (let i = 0; i < 5; i += 1) await Promise.resolve();
};

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("R-3.12.17: when the web app looks for a new version", () => {
  it("looks once the worker is registered (the start)", async () => {
    const { registration } = setup();
    expect(registration?.update).not.toHaveBeenCalled();
    await settle();
    expect(registration?.update).toHaveBeenCalledOnce();
  });

  it("looks each time the page becomes visible again, not when it is hidden", async () => {
    const { registration, page } = setup();
    await settle();
    page.set("hidden");
    expect(registration?.update).toHaveBeenCalledTimes(1);
    page.set("visible");
    expect(registration?.update).toHaveBeenCalledTimes(2);
  });

  it("looks every hour while the page is visible, and not while it is hidden", async () => {
    const { registration, page } = setup();
    await settle();
    vi.advanceTimersByTime(CHECK_EVERY_MS - 1);
    expect(registration?.update).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1);
    expect(registration?.update).toHaveBeenCalledTimes(2);
    page.visibilityState = "hidden";
    vi.advanceTimersByTime(3 * CHECK_EVERY_MS);
    expect(registration?.update).toHaveBeenCalledTimes(2);
    page.set("visible");
    vi.advanceTimersByTime(CHECK_EVERY_MS);
    expect(registration?.update).toHaveBeenCalledTimes(4);
  });

  it("says nothing when a look fails (offline, the server not answering)", async () => {
    const registration = new FakeRegistration();
    registration.update.mockImplementation(() => Promise.reject(new TypeError("Failed to update a ServiceWorker")));
    const { updates, page } = setup({ registration });
    await settle();
    page.set("visible");
    vi.advanceTimersByTime(CHECK_EVERY_MS);
    await settle();
    expect(registration.update).toHaveBeenCalledTimes(3);
    expect(updates.status()).toBe("none");
    // One that throws rather than rejects, as well.
    registration.update.mockImplementation(() => {
      throw new Error("no");
    });
    page.set("visible");
    await settle();
    expect(updates.status()).toBe("none");
  });

  it("looks for nothing where no worker is registered", async () => {
    const { updates, page } = setup({ registration: null });
    await settle();
    page.set("visible");
    vi.advanceTimersByTime(CHECK_EVERY_MS);
    expect(updates.status()).toBe("none");
    expect(await updates.check()).toBe("failed");
    expect(await updates.running()).toBeNull();
  });
});

describe("R-3.12.17: a new version ready", () => {
  it("is ready once a new worker has installed while an older one serves the page", async () => {
    const { updates, registration, changes } = setup();
    await settle();
    registration?.found();
    expect(updates.status()).toBe("none");
    registration?.installed();
    expect(updates.status()).toBe("ready");
    expect(changes).toHaveBeenCalledOnce();
  });

  it("is ready when a worker is waiting at the start already", async () => {
    const registration = new FakeRegistration();
    registration.waiting = new FakeWorker("installed");
    const { updates } = setup({ registration });
    await settle();
    expect(updates.status()).toBe("ready");
  });

  it("is ready when the page started while a worker was installing, once it has installed", async () => {
    const registration = new FakeRegistration();
    registration.installing = new FakeWorker("installing");
    const { updates } = setup({ registration });
    await settle();
    expect(updates.status()).toBe("none");
    registration.installed();
    expect(updates.status()).toBe("ready");
  });

  it("is no new version on a first install: no worker served the page, and its taking the page reloads nothing", async () => {
    const registration = new FakeRegistration();
    registration.active = null;
    const { updates, container, calls } = setup({ registration, controlled: false });
    await settle();
    const worker = registration.found();
    registration.installed();
    expect(updates.status()).toBe("none");
    // It activates at once and takes the page (`clients.claim()`).
    registration.waiting = null;
    registration.active = worker;
    worker.to("activated");
    container.change(worker);
    await settle();
    expect(updates.status()).toBe("none");
    expect(calls).toEqual([]);
  });
});

describe("R-3.12.17: Restart", () => {
  it("saves every editor first, then asks the waiting worker to take over", async () => {
    const { updates, registration, calls } = setup();
    await settle();
    registration?.found();
    registration?.installed();
    const waiting = registration?.waiting;
    const restarting = updates.restart();
    expect(updates.status()).toBe("restarting");
    await restarting;
    expect(calls).toEqual(["save"]);
    expect(waiting?.messages).toEqual([{ type: TAKE_OVER }]);
    expect(messageKind(waiting?.messages[0])).toBe(TAKE_OVER);
  });

  it("stops when a note can't be saved: no worker is asked, and it says so", async () => {
    for (const save of [() => Promise.resolve(false), () => Promise.reject(new Error("disk"))]) {
      const { updates, registration, calls } = setup({ save });
      await settle();
      registration?.found();
      registration?.installed();
      await updates.restart();
      expect(calls).toEqual(["save"]);
      expect(registration?.waiting?.messages).toEqual([]);
      expect(updates.status()).toBe("unsaved");
    }
  });

  it("does nothing more while it restarts already", async () => {
    let saved: (ok: boolean) => void = () => undefined;
    const { updates, registration, calls } = setup({ save: () => new Promise((resolve) => (saved = resolve)) });
    await settle();
    registration?.found();
    registration?.installed();
    const first = updates.restart();
    await updates.restart();
    saved(true);
    await first;
    expect(calls).toEqual(["save"]);
    expect(registration?.waiting?.messages).toHaveLength(1);
  });

  it("reloads at once when no worker waits any more (another page took it over)", async () => {
    const { updates, registration, calls } = setup();
    await settle();
    expect(registration?.waiting).toBeNull();
    await updates.restart();
    expect(calls).toEqual(["save", "reload"]);
  });

  it("every page saves its editors and reloads once the new version took over", async () => {
    const { registration, container, calls, updates } = setup();
    await settle();
    const worker = registration?.found();
    registration?.installed();
    container.change(worker);
    expect(updates.status()).toBe("restarting");
    await settle();
    expect(calls).toEqual(["save", "reload"]);
  });

  it("a page whose save fails keeps its text and stays; its Restart then reloads", async () => {
    let ok = false;
    const { registration, container, calls, updates } = setup({ save: () => Promise.resolve(ok) });
    await settle();
    const worker = registration?.found();
    registration?.installed();
    if (registration !== null) registration.waiting = null;
    container.change(worker);
    await settle();
    expect(calls).toEqual(["save"]);
    expect(updates.status()).toBe("unsaved");
    ok = true;
    await updates.restart();
    expect(calls).toEqual(["save", "save", "reload"]);
  });

  it("a page whose save rejects at the change stays too", async () => {
    const { registration, container, calls, updates } = setup({ save: () => Promise.reject(new Error("disk")) });
    await settle();
    container.change(registration?.found());
    await settle();
    expect(calls).toEqual(["save"]);
    expect(updates.status()).toBe("unsaved");
  });

  it("reloads the page that asked even when no worker served it before", async () => {
    const registration = new FakeRegistration();
    registration.waiting = new FakeWorker("installed");
    const { updates, container, calls } = setup({ registration, controlled: false });
    await settle();
    expect(updates.status()).toBe("ready");
    await updates.restart();
    container.change(registration.waiting);
    await settle();
    expect(calls).toEqual(["save", "save", "reload"]);
  });

  it("stops telling a listener that unsubscribed", async () => {
    const { updates, registration } = setup();
    const listener = vi.fn();
    updates.onStatus(listener)();
    await settle();
    registration?.found();
    registration?.installed();
    expect(listener).not.toHaveBeenCalled();
  });
});

describe("R-3.12.17: Check for a new version", () => {
  it("is the latest version when the browser finds no new worker", async () => {
    const { updates } = setup();
    expect(await updates.check()).toBe("latest");
  });

  it("is ready once the new worker it found has installed", async () => {
    const registration = new FakeRegistration();
    const { updates } = setup({ registration });
    await settle();
    registration.update.mockImplementation(() => {
      registration.found();
      return Promise.resolve(registration);
    });
    const checking = updates.check();
    await settle();
    registration.installed();
    expect(await checking).toBe("ready");
    expect(updates.status()).toBe("ready");
  });

  it("couldn't check when the look fails, or the new worker fails to install", async () => {
    const registration = new FakeRegistration();
    const { updates } = setup({ registration });
    await settle();
    registration.update.mockImplementation(() => Promise.reject(new TypeError("offline")));
    expect(await updates.check()).toBe("failed");
    registration.update.mockImplementation(() => {
      registration.found();
      return Promise.resolve(registration);
    });
    const checking = updates.check();
    await settle();
    registration.installing?.to("redundant");
    expect(await checking).toBe("failed");
    expect(updates.status()).toBe("none");
  });
});

describe("R-3.12.17: the running build", () => {
  it("is the first characters of the active worker's version, with the app's version", async () => {
    const { updates } = setup();
    expect(updates.appVersion).toBe("0.2.0");
    expect(await updates.running()).toEqual({ build: VERSION.slice(0, BUILD_LENGTH) });
    expect(VERSION.slice(0, BUILD_LENGTH)).toHaveLength(7);
  });

  it("has no build while no worker is active", async () => {
    const registration = new FakeRegistration();
    registration.active = null;
    expect(await setup({ registration }).updates.running()).toEqual({ build: null });
  });
});

describe("R-3.12.17: asking the worker its version", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("asks on a port of its own and takes the answer", async () => {
    vi.useRealTimers();
    const worker = new FakeWorker("activated", (message, [port]) => {
      expect(message).toEqual({ type: ASK_VERSION });
      port?.postMessage({ version: VERSION });
    });
    expect(await askVersion(worker)).toBe(VERSION);
  });

  it("goes without when the worker doesn't answer in time, answers something else, or can't be asked", async () => {
    const silent = askVersion(new FakeWorker("activated"));
    vi.advanceTimersByTime(VERSION_ANSWER_MS);
    expect(await silent).toBeNull();
    vi.useRealTimers();
    expect(await askVersion(new FakeWorker("activated", (_, [port]) => port?.postMessage({ version: 7 })))).toBeNull();
    expect(await askVersion(new FakeWorker("activated", (_, [port]) => port?.postMessage(null)))).toBeNull();
    const broken = new FakeWorker("redundant", () => {
      throw new DOMException("gone", "InvalidStateError");
    });
    expect(await askVersion(broken)).toBeNull();
  });
});

/** A window with the parts `watchWebUpdates` reads. */
function fakeWindow(serviceWorker?: { controller: unknown; getRegistration: (scope: string) => Promise<unknown>; addEventListener: (type: string, listener: () => void) => void }) {
  const reload = vi.fn();
  const win = {
    navigator: serviceWorker === undefined ? {} : { serviceWorker },
    document: new FakePage(),
    location: { reload },
    setInterval: (run: () => void, ms: number) => setInterval(run, ms),
  };
  return { win: win as unknown as Window, reload };
}

describe("R-3.12.17: the browser's parts", () => {
  it("takes the registration from the browser once the worker is kept, and reloads the page itself", async () => {
    const registration = new FakeRegistration();
    registration.waiting = new FakeWorker("installed");
    const container = new FakeContainer(registration.active);
    const getRegistration = vi.fn(() => Promise.resolve(registration as unknown));
    const { win, reload } = fakeWindow({ controller: container.controller, getRegistration, addEventListener: container.addEventListener.bind(container) });
    const updates = watchWebUpdates(win, Promise.resolve("kept"), () => Promise.resolve(true), "0.2.0");
    await settle();
    expect(getRegistration).toHaveBeenCalledWith("/");
    expect(registration.update).toHaveBeenCalledOnce();
    expect(updates.status()).toBe("ready");
    vi.advanceTimersByTime(CHECK_EVERY_MS);
    expect(registration.update).toHaveBeenCalledTimes(2);
    await updates.restart();
    expect(registration.waiting.messages).toEqual([{ type: TAKE_OVER }]);
    container.dispatchEvent(new Event("controllerchange"));
    await settle();
    expect(reload).toHaveBeenCalledOnce();
  });

  it("has nothing to watch where the browser keeps no worker, or answers no registration", async () => {
    const getRegistration = vi.fn(() => Promise.resolve(undefined as unknown));
    const kept = fakeWindow({ controller: null, getRegistration, addEventListener: () => undefined });
    const unavailable = watchWebUpdates(kept.win, Promise.resolve<OfflineUse>("unavailable"), () => Promise.resolve(true), "0.2.0");
    expect(await unavailable.running()).toBeNull();
    expect(getRegistration).not.toHaveBeenCalled();
    expect(await watchWebUpdates(kept.win, Promise.resolve("kept"), () => Promise.resolve(true), "0.2.0").running()).toBeNull();
    getRegistration.mockImplementation(() => Promise.reject(new DOMException("insecure", "SecurityError")));
    expect(await watchWebUpdates(kept.win, Promise.resolve("kept"), () => Promise.resolve(true), "0.2.0").running()).toBeNull();
    // Outside a secure context: no `navigator.serviceWorker` at all.
    expect(await watchWebUpdates(fakeWindow().win, Promise.resolve("kept"), () => Promise.resolve(true), "0.2.0").running()).toBeNull();
  });
});

describe("R-3.12.17: web only", () => {
  it("is the web platform's, given the offline start, and never the desktop shell's", async () => {
    vi.useRealTimers();
    const fake = setup({ registration: null }).updates;
    const offline = vi.fn(() => Promise.resolve<OfflineUse>("kept"));
    const given: Promise<OfflineUse>[] = [];
    const updates = vi.fn((use: Promise<OfflineUse>) => {
      given.push(use);
      return fake;
    });
    const web = await createRuntime(false, () => Promise.resolve(true), undefined, () => Promise.resolve(null), offline, updates);
    expect(updates).toHaveBeenCalledOnce();
    expect(await given[0]).toBe("kept");
    expect(web.platform.webUpdates).toBe(fake);
    const desktop = await createRuntime(true, () => Promise.resolve(true), undefined, () => Promise.resolve(null), offline, updates);
    expect(updates).toHaveBeenCalledOnce();
    expect(desktop.platform.webUpdates).toBeUndefined();
    expect(desktop.platform.updates).toBeDefined();
    // A development server (as under test) has no worker: nothing to look for.
    expect((await createRuntime(false, () => Promise.resolve(true), undefined, () => Promise.resolve(null), () => undefined, updates)).platform.webUpdates).toBeUndefined();
    expect(updates).toHaveBeenCalledOnce();
  });
});
