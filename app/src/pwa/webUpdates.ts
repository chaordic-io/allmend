// SPDX-License-Identifier: AGPL-3.0-or-later
// The web app's own updates (R-3.12.17; docs/proposals/web-app-updates.md §3; decision
// 2026-12-26-the-web-app-looks-for-a-new-version-itself-and-restarts-into): the page's side of
// its service worker (./serviceWorker.ts). Once the worker is registered (./register.ts), the page
// asks the browser to look for a new worker at the start, each time the page becomes visible again
// and every hour while it is visible; a failed look is quiet. A new worker that has installed (its
// files downloaded whole) while an older one serves the page is a new version ready; Restart saves
// every editor, asks the waiting worker to take over, and every open page of the app saves its
// editors and reloads into it as its controller changes. Web only: the desktop shell and a
// development server register no worker, and the platform there has no `webUpdates`.
import type { PageMessage, VersionAnswer } from "./serviceWorker";
import type { OfflineUse } from "./register";

/** How often the page looks for a new version while it is visible (ms). */
export const CHECK_EVERY_MS = 60 * 60 * 1000;

/** How long the page waits for its worker to say its version before it goes without (ms). */
export const VERSION_ANSWER_MS = 3000;

/** How many characters of the build's version Settings shows. */
export const BUILD_LENGTH = 7;

/** The messages to the worker, as ./serviceWorker.ts reads them (only their types are shared). */
const TAKE_OVER: PageMessage = { type: "allmend:take-over" };
const ASK_VERSION: PageMessage = { type: "allmend:version" };

/** The parts of a `ServiceWorker` this module uses. */
export interface WorkerLike {
  readonly state: string;
  postMessage(message: unknown, transfer: MessagePort[]): void;
  addEventListener(type: "statechange", listener: () => void): void;
  removeEventListener(type: "statechange", listener: () => void): void;
}

/** The parts of a `ServiceWorkerRegistration` this module uses. */
export interface RegistrationLike {
  readonly installing: WorkerLike | null;
  readonly waiting: WorkerLike | null;
  readonly active: WorkerLike | null;
  update(): Promise<unknown>;
  addEventListener(type: "updatefound", listener: () => void): void;
}

/** The parts of `navigator.serviceWorker` this module uses. */
export interface ContainerLike {
  readonly controller: unknown;
  addEventListener(type: "controllerchange", listener: () => void): void;
}

/** The parts of the page's `document` this module uses. */
export interface PageLike {
  readonly visibilityState: DocumentVisibilityState;
  addEventListener(type: "visibilitychange", listener: () => void): void;
}

/**
 * Where the page is with a new version: none found; one ready (the bar shows); restarting into it
 * (Restart was chosen, or another page restarted); or held back, a note not saved (its editor
 * says why), the page staying with its text.
 */
export type WebUpdateStatus = "none" | "ready" | "restarting" | "unsaved";

/** What "Check for a new version" found. */
export type WebCheck = "latest" | "ready" | "failed";

/** The web app's updates, as the UI sees them (Settings → Updates, the bar). */
export interface WebUpdatesApi {
  /** The app's version (package.json). */
  readonly appVersion: string;
  /**
   * The running build: the first {@link BUILD_LENGTH} characters of the active worker's version,
   * null while it hasn't said; the whole answer null where no worker is registered (nothing to
   * check).
   */
  running(): Promise<{ readonly build: string | null } | null>;
  /** Looks for a new version now and waits for one found to install. */
  check(): Promise<WebCheck>;
  status(): WebUpdateStatus;
  /** Called when {@link status} changes; returns the unsubscribing. */
  onStatus(listener: () => void): () => void;
  /** Saves every editor, then restarts every open page of the app into the new version. */
  restart(): Promise<void>;
}

/** What {@link createWebUpdates} runs on: the browser's parts, or fakes in a test. */
export interface WebUpdatesEnv {
  readonly appVersion: string;
  /** The worker's registration, once registered; null where there is none. */
  readonly registration: Promise<RegistrationLike | null>;
  readonly container: ContainerLike;
  readonly page: PageLike;
  /** Saves every open editor (shell/editor/openEditor.ts `saveOpenEditors`): whether all of it was saved. */
  readonly save: () => Promise<boolean>;
  readonly reload: () => void;
  /** Runs `run` every `ms` while the page lives. */
  readonly every: (run: () => void, ms: number) => void;
  /** Asks `worker` the version of the files it serves (see {@link askVersion}). */
  readonly ask: (worker: WorkerLike) => Promise<string | null>;
}

/** Resolves once `worker` has installed (true) or failed to (false, `redundant`). */
function installed(worker: WorkerLike): Promise<boolean> {
  return new Promise((resolve) => {
    const settle = () => {
      if (worker.state === "installing") return;
      worker.removeEventListener("statechange", settle);
      resolve(worker.state !== "redundant");
    };
    worker.addEventListener("statechange", settle);
    settle();
  });
}

/** The web app's updates on `env` (see the module's comment). */
export function createWebUpdates(env: WebUpdatesEnv): WebUpdatesApi {
  let status: WebUpdateStatus = "none";
  const listeners = new Set<() => void>();
  const set = (next: WebUpdateStatus) => {
    if (status === next) return;
    status = next;
    for (const listener of [...listeners]) listener();
  };
  // A new version found is ready only from "none": restarting or held back already says more.
  const markReady = () => {
    if (status === "none") set("ready");
  };
  // Whether a worker served the page before its controller changed, and whether this page asked
  // the waiting worker to take over: a first install's worker taking the page (`clients.claim()`)
  // is no new version, and the page stays.
  let controlled = env.container.controller !== null;
  let asked = false;
  let switched = false;

  // The new version took over (this page's Restart, or another page's): this page saves its
  // editors and reloads into it; a note that can't be saved keeps the page as it is.
  env.container.addEventListener("controllerchange", () => {
    const was = controlled;
    controlled = env.container.controller !== null;
    if (!was && !asked) return;
    switched = true;
    set("restarting");
    void env.save().then(
      (saved) => {
        if (saved) env.reload();
        else set("unsaved");
      },
      () => {
        set("unsaved");
      },
    );
  });

  // A worker that installs while an older one serves the page is a new version ready.
  const watch = (worker: WorkerLike | null) => {
    if (worker === null) return;
    const settle = () => {
      if (worker.state === "installed" && env.container.controller !== null) markReady();
    };
    worker.addEventListener("statechange", settle);
    settle();
  };

  // Asks the browser to look for a new worker; a failure (offline, the server not answering) says nothing.
  const look = (registration: RegistrationLike) => {
    try {
      registration.update().catch(() => undefined);
    } catch {
      // As quiet as a rejection.
    }
  };

  void env.registration.then((registration) => {
    if (registration === null) return;
    if (registration.waiting !== null) markReady();
    watch(registration.installing);
    registration.addEventListener("updatefound", () => {
      watch(registration.installing);
    });
    look(registration);
    env.page.addEventListener("visibilitychange", () => {
      if (env.page.visibilityState === "visible") look(registration);
    });
    env.every(() => {
      if (env.page.visibilityState === "visible") look(registration);
    }, CHECK_EVERY_MS);
  });

  return {
    appVersion: env.appVersion,
    running: async () => {
      const registration = await env.registration;
      if (registration === null) return null;
      const active = registration.active;
      const version = active === null ? null : await env.ask(active);
      return { build: version === null ? null : version.slice(0, BUILD_LENGTH) };
    },
    check: async () => {
      const registration = await env.registration;
      if (registration === null) return "failed";
      try {
        await registration.update();
      } catch {
        return "failed";
      }
      const installing = registration.installing;
      if (installing !== null && !(await installed(installing))) return "failed";
      if (registration.waiting === null) return "latest";
      markReady();
      return "ready";
    },
    status: () => status,
    onStatus: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    restart: async () => {
      if (status === "restarting") return;
      set("restarting");
      // Nothing typed is lost (E13): a note that can't be saved stops the restart, its editor saying why.
      if (!(await env.save().catch(() => false))) {
        set("unsaved");
        return;
      }
      const waiting = (await env.registration)?.waiting ?? null;
      // Taken over already (another page's Restart, or this page's own whose save failed): the
      // page reloads into the version that serves it now.
      if (waiting === null || switched) {
        env.reload();
        return;
      }
      asked = true;
      waiting.postMessage(TAKE_OVER, []);
    },
  };
}

/**
 * Asks `worker` the version of the files it serves, answered on a port of its own; null when it
 * doesn't answer within `waitMs` (a worker of a build before R-3.12.17 doesn't) or answers
 * something else.
 */
export function askVersion(worker: WorkerLike, waitMs: number = VERSION_ANSWER_MS): Promise<string | null> {
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    const done = (version: string | null) => {
      clearTimeout(timer);
      channel.port1.close();
      resolve(version);
    };
    const timer = setTimeout(() => {
      done(null);
    }, waitMs);
    channel.port1.onmessage = (event: MessageEvent<unknown>) => {
      const answer = event.data as Partial<VersionAnswer> | null;
      done(typeof answer?.version === "string" ? answer.version : null);
    };
    try {
      worker.postMessage(ASK_VERSION, [channel.port2]);
    } catch {
      done(null);
    }
  });
}

/** Whether `value` has the parts of a registration this module uses (checked at the boundary, not cast). */
function isRegistration(value: unknown): value is RegistrationLike {
  if (typeof value !== "object" || value === null) return false;
  const { update, addEventListener } = value as { update?: unknown; addEventListener?: unknown };
  return typeof update === "function" && typeof addEventListener === "function";
}

/** No worker container (outside a secure context): no controller ever changes. */
const NO_CONTAINER: ContainerLike = { controller: null, addEventListener: () => undefined };

/**
 * The web app's updates in `win`, once `use` says the worker is registered (R-3.12.13): its
 * registration from the browser; none where the browser keeps no worker.
 */
export function watchWebUpdates(win: Window, use: Promise<OfflineUse>, save: () => Promise<boolean>, appVersion: string): WebUpdatesApi {
  const container = (win.navigator as Partial<Navigator>).serviceWorker;
  const registration = use
    .then((kept) => (kept === "kept" && container !== undefined ? container.getRegistration("/") : undefined))
    .then(
      (found) => (isRegistration(found) ? found : null),
      () => null,
    );
  return createWebUpdates({
    appVersion,
    registration,
    container: container ?? NO_CONTAINER,
    page: win.document,
    save,
    reload: () => {
      win.location.reload();
    },
    every: (run, ms) => {
      win.setInterval(run, ms);
    },
    ask: (worker) => askVersion(worker),
  });
}
