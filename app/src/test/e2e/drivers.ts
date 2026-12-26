// SPDX-License-Identifier: AGPL-3.0-or-later
// The two AppDriver implementations: the desktop app through tauri-driver (WebDriver) and a
// browser page through Playwright.
import { spawn, type ChildProcess } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import type { ElementHandle, Page } from "@playwright/test";
import type { AppDriver, Target } from "./app";
import { LOCATE_SOURCE, locateArgs, targetArgs, TEXT_SOURCE } from "./locate";
import { isStale, isUnreadResult, WebDriverSession, type ElementRef } from "./webdriver";

const DEFAULT_TIMEOUT = 10_000;

/** Polls `probe` until it returns a value or the time is up. */
async function poll<T>(probe: () => Promise<T | null>, timeoutMs: number, what: string): Promise<T> {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const found = await probe();
    if (found !== null) return found;
    if (Date.now() > end) throw new Error(`timed out after ${String(timeoutMs)} ms waiting for ${what}`);
    await sleep(100);
  }
}

const describe = (target: Target): string =>
  `${target.role} "${String(target.name)}"${target.within === undefined ? "" : ` in ${describe(target.within)}`}`;

// ---- Desktop: tauri-driver ----

export interface DriverProcess {
  readonly url: string;
  stop(): Promise<void>;
}

/**
 * Starts tauri-driver, which starts WebKitWebDriver (Linux) for each session. The app inherits
 * this process's environment, so `env` sets its locale (`LANG`). Its config, data and cache
 * folders are fresh ones, removed on stop: the folders it remembers (R-3.6.33) and what the
 * webview keeps (localStorage: the language picked in Settings, the status chosen per list) are
 * this driver's journeys' only, never the developer's or another journey's.
 */
/** Signals the process group `pid` leads; false when no process of it is left. */
function signalGroup(pid: number, signal: NodeJS.Signals | 0): boolean {
  try {
    process.kill(-pid, signal);
    return true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ESRCH") return false;
    throw error;
  }
}

export async function startTauriDriver(binary: string, port: number, env: NodeJS.ProcessEnv = {}): Promise<DriverProcess> {
  const profile = mkdtempSync(join(tmpdir(), "vault-e2e-profile-"));
  const dirs = { XDG_CONFIG_HOME: join(profile, "config"), XDG_DATA_HOME: join(profile, "data"), XDG_CACHE_HOME: join(profile, "cache") };
  for (const dir of Object.values(dirs)) mkdirSync(dir);
  const child: ChildProcess = spawn(binary, ["--port", String(port), "--native-port", String(port + 1)], {
    env: { ...process.env, ...dirs, ...env },
    stdio: ["ignore", "ignore", "pipe"],
    // Its own process group, so stop() can end the driver with the app and the webview's
    // processes it started, which outlive tauri-driver's exit and write to the profile.
    detached: process.platform !== "win32",
  });
  let stderr = "";
  // E2E_DRIVER_LOG: the driver's stderr (and the app's and the webview's, which inherit it)
  // kept in that file too, for a crash a journey only sees as "page crash or hang".
  const logFile = process.env["E2E_DRIVER_LOG"];
  child.stderr?.on("data", (chunk: Buffer) => {
    stderr += chunk.toString();
    if (logFile !== undefined) appendFileSync(logFile, chunk);
  });
  const url = `http://127.0.0.1:${String(port)}`;
  await poll(
    async () => {
      if (child.exitCode !== null) throw new Error(`tauri-driver exited: ${stderr}`);
      try {
        const response = await fetch(`${url}/status`);
        return response.ok ? true : null;
      } catch {
        return null;
      }
    },
    15_000,
    "tauri-driver to listen",
  );
  return {
    url,
    stop: async () => {
      const pid = child.pid;
      if (process.platform === "win32" || pid === undefined) {
        if (child.exitCode === null) {
          child.kill();
          await new Promise((resolve) => child.once("exit", resolve));
        }
      } else {
        signalGroup(pid, "SIGTERM");
        // Until every process of the group is gone: the profile is removed after the last write.
        await poll(() => Promise.resolve(signalGroup(pid, 0) ? null : true), 10_000, "tauri-driver and the app to exit");
      }
      rmSync(profile, { recursive: true, force: true });
    },
  };
}

/** What a `withElement` action answers when it did nothing and the element should be found again. */
const LOOK_AGAIN: unique symbol = Symbol("look again");

/**
 * Scrolls `arguments[0]` into view where it isn't (to the nearest edge, as Playwright does, so a
 * tall element such as the editor stays where it is) and returns the element's place, its bounding
 * rect as "left,top,right,bottom" in window coordinates, when it can be clicked now: the centre of
 * the part of it inside the window (WebDriver's in-view centre point, which lies in the window
 * even for the editor, whose own centre is below it) hits the element, something inside it or one
 * of its labels. Anything else there (content drawn late that pushed it out, a header or a toast
 * over it) answers false, and the click looks again rather than being lost. click() compares two
 * of these rects in a row to know the element stands still before it clicks, so the script must
 * keep returning the rect string, never a bare true.
 * The hit-test runs in the element's own tree: the document's answer for an element inside a
 * shadow root (the note editor's) is the shadow host, which never lies inside the element.
 */
export const SCROLL_INTO_VIEW_SOURCE = `var e = arguments[0];
e.scrollIntoView({ block: 'nearest', inline: 'nearest' });
var r = e.getBoundingClientRect();
var left = Math.max(r.left, 0), right = Math.min(r.right, window.innerWidth);
var top = Math.max(r.top, 0), bottom = Math.min(r.bottom, window.innerHeight);
if (right <= left || bottom <= top) return false;
var root = e.getRootNode();
var hit = (root.elementFromPoint ? root : document).elementFromPoint((left + right) / 2, (top + bottom) / 2);
if (hit === null) return false;
var at = [r.left, r.top, r.right, r.bottom].join(',');
if (e.contains(hit)) return at;
var labels = e.labels || [];
for (var i = 0; i < labels.length; i++) if (labels[i].contains(hit)) return at;
return false;`;

export async function desktopApp(driver: DriverProcess, application: string, args: readonly string[]): Promise<AppDriver> {
  const session = await WebDriverSession.create(driver.url, { browserName: "wry", "tauri:options": { application, args } });
  // A stale element reference is "look again", never a failure, as Playwright's locators do: the
  // element the script found was re-rendered before the driver made its handle, or before a
  // click, a key or a read reached it. The driver checks for that before it acts, so nothing
  // happened and trying again with the element there now is safe.
  // A read whose result the driver could not parse is "look again" too (isUnreadResult): the
  // scripts these paths run only read the page, so asking again is safe.
  const again = (error: unknown) => isStale(error) || isUnreadResult(error);
  /** Runs a script that only reads the page, asking again while its result can't be read. */
  const read = <T>(script: string, args: readonly unknown[] = [], timeoutMs = DEFAULT_TIMEOUT): Promise<T> =>
    poll(
      async () => {
        try {
          return { value: await session.execute<T>(script, args) };
        } catch (error) {
          if (isUnreadResult(error)) return null;
          throw error;
        }
      },
      timeoutMs,
      "a script's result",
    ).then(({ value }) => value);
  const locate = (target: Target) =>
    session.execute<ElementRef | null>(`return (${LOCATE_SOURCE}).apply(null, arguments);`, targetArgs(target));
  /** The element, or null when it isn't there or went stale on the way: either way, look again. */
  const find = async (target: Target): Promise<ElementRef | null> => {
    try {
      return await locate(target);
    } catch (error) {
      if (again(error)) return null;
      throw error;
    }
  };
  /**
   * Finds `target` and runs `action` on it, finding it again while the element goes stale or the
   * action answers `LOOK_AGAIN` (it found the element not ready and did nothing).
   */
  const withElement = async <T>(
    target: Target,
    action: (element: ElementRef) => Promise<T | typeof LOOK_AGAIN>,
    timeoutMs = DEFAULT_TIMEOUT,
  ): Promise<T> => {
    const done = await poll(
      async () => {
        const element = await find(target);
        if (element === null) return null;
        try {
          const value = await action(element);
          return value === LOOK_AGAIN ? null : { value };
        } catch (error) {
          if (again(error)) return null;
          throw error;
        }
      },
      timeoutMs,
      describe(target),
    );
    return done.value;
  };
  const app: AppDriver = {
    kind: "desktop",
    // As Playwright does before a click, the element is first scrolled into view: WebKitGTK's
    // driver clicks at the element's place without scrolling, so a click on an element pushed
    // out of view by content drawn late was lost without an error (2026-12-09, Settings'
    // Appearance below the Git and search sections that load after the page draws). When the
    // element is out of the window again by the time the script checks, it scrolls again rather
    // than clicking.
    // It clicks only once the element stands still, at the same place on two checks in a row, as
    // Playwright waits for a stable element: a section drawn above it between the check and the
    // click moved it from under the click, which then landed elsewhere without an error
    // (2026-12-09, the colour scheme journey again, after the scroll fix).
    click: async (target) => {
      let last: string | null = null;
      await withElement(target, async (element) => {
        const at = await session.execute<string | false | null>(SCROLL_INTO_VIEW_SOURCE, [element]);
        if (typeof at !== "string") {
          last = null;
          return LOOK_AGAIN;
        }
        if (at !== last) {
          last = at;
          return LOOK_AGAIN;
        }
        await session.click(element);
        return undefined;
      });
    },
    clickAt: (x, y) => session.clickAt(x, y),
    moveAt: (x, y) => session.moveAt(x, y),
    drag: (points, stepMs) => session.drag(points, stepMs),
    hover: (target) => withElement(target, (element) => session.moveTo(element)),
    type: async (target, text) => {
      await withElement(target, (element) => session.sendKeys(element, text));
    },
    select: async (target, option) => {
      // WebDriver picks an option by clicking the `<option>` element itself.
      await withElement(target, async (element) => {
        const choice = await session.execute<ElementRef | null>(
          "for (var o of arguments[0].options) if (o.text.trim() === arguments[1]) return o; return null;",
          [element, option],
        );
        if (choice === null) throw new Error(`no option ${option} in ${describe(target)}`);
        await session.click(choice);
      });
    },
    press: (chord) => session.press(chord),
    waitFor: (target, timeoutMs) =>
      withElement(target, (element) => session.execute<string>("return (arguments[0].innerText || arguments[0].value || '').trim();", [element]), timeoutMs),
    waitForText: async (text, timeoutMs = DEFAULT_TIMEOUT) => {
      const [source, isRegex, flags] = locateArgs(text);
      // One poll, bounded by `timeoutMs` and named after the text: an unread result is "not yet".
      await poll(
        async () => {
          try {
            return (await session.execute<boolean>(`return (${TEXT_SOURCE}).apply(null, arguments);`, [source, isRegex, flags])) ? true : null;
          } catch (error) {
            if (isUnreadResult(error)) return null;
            throw error;
          }
        },
        timeoutMs,
        `text ${String(text)}`,
      );
    },
    // A stale element says neither "there" nor "gone": it looks again until it gets an answer.
    exists: (target) =>
      poll(
        async () => {
          try {
            return { found: (await locate(target)) !== null };
          } catch (error) {
            if (again(error)) return null;
            throw error;
          }
        },
        DEFAULT_TIMEOUT,
        describe(target),
      ).then(({ found }) => found),
    reload: () => session.refresh(),
    hash: () => read<string>("return location.hash;"),
    evaluate: (script) => session.execute(script),
    screenshot: () => session.screenshot(),
    resize: (width, height) => session.setWindowSize(width, height),
    close: () => session.delete(),
  };
  return app;
}

// ---- Web: Playwright ----

export function webApp(page: Page): AppDriver {
  const find = async (target: Target): Promise<ElementHandle | null> => {
    const args = JSON.stringify(targetArgs(target));
    try {
      const handle = await page.evaluateHandle(`(${LOCATE_SOURCE}).apply(null, ${args})`);
      return handle.asElement();
    } catch (error) {
      // A page that is navigating (a reload the journey asked for) has no document to search
      // yet: that is "not there yet", so the poll tries again, as tauri-driver's search does.
      if (error instanceof Error && /Execution context was destroyed|navigat/i.test(error.message)) return null;
      throw error;
    }
  };
  const waitFor = (target: Target, timeoutMs = DEFAULT_TIMEOUT) => poll(() => find(target), timeoutMs, describe(target));
  // Acts on the element, finding it again when the one found was replaced before the action
  // landed (a reload or a re-render between finding and acting): it goes to what is there now.
  // A detached handle still reads (its text), so only actions that need it on the page retry.
  const withElement = (target: Target, action: (element: ElementHandle) => Promise<void>) =>
    poll(
      async () => {
        const element = await find(target);
        if (element === null) return null;
        try {
          await action(element);
          return true;
        } catch (error) {
          if (error instanceof Error && /not attached to the DOM|Execution context was destroyed/i.test(error.message)) return null;
          throw error;
        }
      },
      DEFAULT_TIMEOUT,
      describe(target),
    );
  const clickTarget = (target: Target) => withElement(target, (element) => element.click({ timeout: 2_000 }));
  return {
    kind: "web",
    click: async (target) => {
      await clickTarget(target);
    },
    clickAt: (x, y) => page.mouse.click(x, y),
    moveAt: (x, y) => page.mouse.move(x, y),
    drag: async (points, stepMs) => {
      const [first, ...rest] = points;
      if (first === undefined) return;
      await page.mouse.move(first.x, first.y);
      await page.mouse.down();
      for (const p of rest) {
        await new Promise((resolve) => setTimeout(resolve, stepMs));
        await page.mouse.move(p.x, p.y);
      }
      await page.mouse.up();
    },
    hover: async (target) => {
      await withElement(target, (element) => element.hover({ timeout: 2_000 }));
    },
    type: async (target, text) => {
      // As WebDriver's Element Send Keys does: a field that already has the focus keeps its caret
      // and selection (a journey may have selected its text), any other is clicked into first.
      const element = await waitFor(target);
      // The focus is looked for inside shadow roots too (the note editor's text is in one):
      // `document.activeElement` is then only the shadow root's host.
      const focused = await element.evaluate((el) => {
        let active: Element | null = document.activeElement;
        while (active?.shadowRoot?.activeElement) active = active.shadowRoot.activeElement;
        return active !== null && (el === active || el.contains(active));
      });
      if (!focused) await clickTarget(target);
      await page.keyboard.type(text);
    },
    select: async (target, option) => {
      await withElement(target, async (element) => {
        await element.selectOption({ label: option }, { timeout: 2_000 });
      });
    },
    press: (chord) => page.keyboard.press(chord),
    waitFor: async (target, timeoutMs) => {
      const element = await waitFor(target, timeoutMs);
      return element.evaluate((el) => ((el as HTMLElement).innerText || (el as HTMLInputElement).value || "").trim());
    },
    waitForText: async (text, timeoutMs = DEFAULT_TIMEOUT) => {
      // Some visible match, as the contract says (./app.ts): the first match may be a hidden copy
      // (the print view prepared ahead, R-3.6.52) that never shows.
      await page.getByText(text).filter({ visible: true }).first().waitFor({ timeout: timeoutMs });
    },
    exists: async (target) => (await find(target)) !== null,
    reload: async () => {
      await page.reload();
    },
    hash: () => page.evaluate(() => location.hash),
    evaluate: (script) => page.evaluate(`(function () { ${script} })()`),
    screenshot: () => page.screenshot(),
    resize: (width, height) => page.setViewportSize({ width, height }),
    close: () => page.close(),
  };
}
