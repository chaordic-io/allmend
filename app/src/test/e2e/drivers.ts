// The two AppDriver implementations: the desktop app through tauri-driver (WebDriver) and a
// browser page through Playwright.
import { spawn, type ChildProcess } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import type { ElementHandle, Page } from "@playwright/test";
import type { AppDriver, Target } from "./app";
import { LOCATE_SOURCE, locateArgs } from "./locate";
import { WebDriverSession, type ElementRef } from "./webdriver";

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

const describe = (target: Target) => `${target.role} "${String(target.name)}"`;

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
  child.stderr?.on("data", (chunk: Buffer) => {
    stderr += chunk.toString();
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

export async function desktopApp(driver: DriverProcess, application: string, args: readonly string[]): Promise<AppDriver> {
  const session = await WebDriverSession.create(driver.url, { browserName: "wry", "tauri:options": { application, args } });
  const find = (target: Target) => session.execute<ElementRef | null>(`return (${LOCATE_SOURCE}).apply(null, arguments);`, [target.role, ...locateArgs(target.name)]);
  const waitFor = (target: Target, timeoutMs = DEFAULT_TIMEOUT) => poll(() => find(target), timeoutMs, describe(target));
  const app: AppDriver = {
    kind: "desktop",
    click: async (target) => {
      await session.click(await waitFor(target));
    },
    hover: async (target) => {
      await session.moveTo(await waitFor(target));
    },
    type: async (target, text) => {
      await session.sendKeys(await waitFor(target), text);
    },
    select: async (target, option) => {
      // WebDriver picks an option by clicking the `<option>` element itself.
      const element = await waitFor(target);
      const choice = await session.execute<ElementRef | null>(
        "for (var o of arguments[0].options) if (o.text.trim() === arguments[1]) return o; return null;",
        [element, option],
      );
      if (choice === null) throw new Error(`no option ${option} in ${describe(target)}`);
      await session.click(choice);
    },
    press: (chord) => session.press(chord),
    waitFor: async (target, timeoutMs) => {
      const element = await waitFor(target, timeoutMs);
      return session.execute<string>("return (arguments[0].innerText || arguments[0].value || '').trim();", [element]);
    },
    waitForText: async (text, timeoutMs = DEFAULT_TIMEOUT) => {
      const [source, isRegex, flags] = locateArgs(text);
      await poll(
        async () =>
          (await session.execute<boolean>(
            // innerText leaves out shadow roots (the editor lives in one, R-3.6.27); Playwright's
            // text search on the web looks inside them, so this does too.
            "function text(root) { var t = ''; for (var c of root.children) t += (c.innerText || '') + '\\n'; for (var e of root.querySelectorAll('*')) if (e.shadowRoot) t += text(e.shadowRoot); return t; }" +
              "var t = text(document.body); return arguments[1] ? new RegExp(arguments[0], arguments[2]).test(t) : t.indexOf(arguments[0]) >= 0;",
            [source, isRegex, flags],
          ))
            ? true
            : null,
        timeoutMs,
        `text ${String(text)}`,
      );
    },
    exists: async (target) => (await find(target)) !== null,
    reload: () => session.refresh(),
    hash: () => session.execute<string>("return location.hash;"),
    evaluate: (script) => session.execute(script),
    close: () => session.delete(),
  };
  return app;
}

// ---- Web: Playwright ----

export function webApp(page: Page): AppDriver {
  const find = async (target: Target): Promise<ElementHandle | null> => {
    const args = JSON.stringify([target.role, ...locateArgs(target.name)]);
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
  // Clicks the element, finding it again when the one found was replaced before the click landed
  // (a reload or a re-render between finding and clicking): the click goes to what is there now.
  const clickTarget = (target: Target) =>
    poll(
      async () => {
        const element = await find(target);
        if (element === null) return null;
        try {
          await element.click({ timeout: 2_000 });
          return true;
        } catch (error) {
          if (error instanceof Error && /not attached to the DOM|Execution context was destroyed/i.test(error.message)) return null;
          throw error;
        }
      },
      DEFAULT_TIMEOUT,
      describe(target),
    );
  return {
    kind: "web",
    click: async (target) => {
      await clickTarget(target);
    },
    hover: async (target) => {
      await (await waitFor(target)).hover();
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
      await (await waitFor(target)).selectOption({ label: option });
    },
    press: (chord) => page.keyboard.press(chord),
    waitFor: async (target, timeoutMs) => {
      const element = await waitFor(target, timeoutMs);
      return element.evaluate((el) => ((el as HTMLElement).innerText || (el as HTMLInputElement).value || "").trim());
    },
    waitForText: async (text, timeoutMs = DEFAULT_TIMEOUT) => {
      await page.getByText(text).first().waitFor({ timeout: timeoutMs });
    },
    exists: async (target) => (await find(target)) !== null,
    reload: async () => {
      await page.reload();
    },
    hash: () => page.evaluate(() => location.hash),
    evaluate: (script) => page.evaluate(`(function () { ${script} })()`),
    close: () => page.close(),
  };
}
