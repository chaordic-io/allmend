// The journeys' fixture: `launch()` starts the app the project names on a fresh copy of the
// fixture vault (./vault) and waits until that vault is mounted; a vault that doesn't mount fails
// the journey (E5: a regression in opening vaults is never reported as pending).
//
// The CORE a journey runs against is chosen by the Playwright project:
// - `desktop`: the Tauri app (debug build with bundled assets) through tauri-driver; the vault is
//   a real folder, passed as the app's argument; external edits are real file writes.
// - `web-chromium`, `web-webkit`: the production web build (`vite preview`); its core is the WASM
//   build of vault-core (app/src/core/wasm.ts), the vault kept in the browser's storage (OPFS).
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { test as base, expect, type BrowserContext, type Page } from "@playwright/test";
import type { AppDriver } from "./app";
import { desktopApp, startTauriDriver, webApp } from "./drivers";

const here = import.meta.dirname;
const appRoot = join(here, "..", "..", "..");

/** The vault's files on disk, for the journeys that act like an outside editor (an agent). */
export interface VaultFiles {
  /** The file's text; fails when there is no such file. */
  read(path: string): Promise<string>;
  /**
   * The file's text, or null while there is no such file: for polling a file the app creates or
   * moves, which a poll may look for before the app has written it.
   */
  readIfThere(path: string): Promise<string | null>;
  write(path: string, text: string): Promise<void>;
  /** Writes a file's bytes (given as base64), making its folders: a file an agent or another program puts in the vault. */
  writeBytes(path: string, base64: string): Promise<void>;
}

export interface Launched {
  readonly app: AppDriver;
  readonly vault: VaultFiles;
  /** The errors the page logged to its console so far (web only: WebDriver doesn't read them). */
  readonly consoleErrors: readonly string[];
}

export interface LaunchOptions {
  /** A BCP 47 tag; the desktop app gets it as LANG, a browser as its locale. */
  readonly locale?: string;
  /**
   * Web only: a browser context without a profile, which is what a private window is; the
   * fixture vault isn't put in its storage (R-3.12.7).
   */
  readonly privateWindow?: boolean;
}

const tauriDriverBinary = process.env["TAURI_DRIVER"] ?? join(appRoot, "..", "target", "tools", "bin", "tauri-driver");
const appBinary = process.env["E2E_APP"] ?? join(process.env["CARGO_TARGET_DIR"] ?? join(appRoot, "..", "target"), "debug", "mimirbase-app");

const fixtureDir = join(here, "vault");

/** The fixture vault on disk, for the desktop app: a fresh folder per journey. */
function folderVault(): VaultFiles & { readonly root: string } {
  const root = mkdtempSync(join(tmpdir(), "vault-e2e-"));
  cpSync(fixtureDir, root, { recursive: true });
  return {
    root,
    read: (path) => Promise.resolve(readFileSync(join(root, path), "utf8")),
    readIfThere: (path) => Promise.resolve(existsSync(join(root, path)) ? readFileSync(join(root, path), "utf8") : null),
    write: (path, text) => {
      writeFileSync(join(root, path), text);
      return Promise.resolve();
    },
    writeBytes: (path, base64) => {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), Buffer.from(base64, "base64"));
      return Promise.resolve();
    },
  };
}

/** Every fixture file, as vault path and text. */
function fixtureFiles(): { path: string; text: string }[] {
  return readdirSync(fixtureDir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => {
      const full = join(e.parentPath, e.name);
      return { path: relative(fixtureDir, full).split("\\").join("/"), text: readFileSync(full, "utf8") };
    });
}

// In the page: the browser vault's folder in OPFS (crates/vault-wasm `openOpfs("browser")`).
const OPFS_DIR = "vault-browser";

/**
 * The fixture vault in the browser's own storage (OPFS), where the web build keeps a vault, and
 * remembered so the app opens it (`app/src/core/webStorage.ts`). Reads and writes go through the
 * page, like another tab or program changing the files.
 */
async function browserVault(page: Page): Promise<VaultFiles> {
  await page.evaluate(
    async ({ dir, files }) => {
      const root = await navigator.storage.getDirectory();
      await root.removeEntry(dir, { recursive: true }).catch(() => undefined);
      const vault = await root.getDirectoryHandle(dir, { create: true });
      for (const file of files) {
        const parts = file.path.split("/");
        const name = parts.pop() ?? "";
        let folder = vault;
        for (const part of parts) folder = await folder.getDirectoryHandle(part, { create: true });
        const writable = await (await folder.getFileHandle(name, { create: true })).createWritable();
        await writable.write(file.text);
        await writable.close();
      }
      localStorage.setItem("web-vault", "browser");
    },
    { dir: OPFS_DIR, files: fixtureFiles() },
  );
  const handle = (path: string) =>
    `const root = await navigator.storage.getDirectory(); let folder = await root.getDirectoryHandle(${JSON.stringify(OPFS_DIR)});` +
    `const parts = ${JSON.stringify(path)}.split("/"); const name = parts.pop(); for (const p of parts) folder = await folder.getDirectoryHandle(p);`;
  return {
    read: (path) => page.evaluate(`(async () => { ${handle(path)} return await (await (await folder.getFileHandle(name)).getFile()).text(); })()`),
    readIfThere: (path) =>
      page.evaluate(
        `(async () => { try { ${handle(path)} return await (await (await folder.getFileHandle(name)).getFile()).text(); } catch (e) { if (e.name === "NotFoundError") return null; throw e; } })()`,
      ),
    write: (path, text) =>
      page.evaluate(
        `(async () => { ${handle(path)} const w = await (await folder.getFileHandle(name, { create: true })).createWritable(); await w.write(${JSON.stringify(text)}); await w.close(); })()`,
      ),
    writeBytes: (path, base64) =>
      page.evaluate(
        `(async () => { const root = await navigator.storage.getDirectory(); let folder = await root.getDirectoryHandle(${JSON.stringify(OPFS_DIR)});` +
          `const parts = ${JSON.stringify(path)}.split("/"); const name = parts.pop(); for (const p of parts) folder = await folder.getDirectoryHandle(p, { create: true });` +
          `const bytes = Uint8Array.from(atob(${JSON.stringify(base64)}), (c) => c.charCodeAt(0));` +
          `const w = await (await folder.getFileHandle(name, { create: true })).createWritable(); await w.write(bytes); await w.close(); })()`,
      ),
  };
}

/** A private window keeps no vault files to read or write. */
const noVault: VaultFiles = {
  read: () => Promise.reject(new Error("a private window keeps no vault")),
  readIfThere: () => Promise.reject(new Error("a private window keeps no vault")),
  write: () => Promise.reject(new Error("a private window keeps no vault")),
  writeBytes: () => Promise.reject(new Error("a private window keeps no vault")),
};

const posixLocale = (tag: string) => `${tag.replace("-", "_")}.UTF-8`;

/**
 * Waits for the shell and, unless `vaultless` (a private window keeps none), for the fixture
 * vault to be mounted: the sidebar names it. Both targets have a real core, so a vault that
 * doesn't mount (R-3.6.28's command-line folder, the web build's OPFS vault) is a failure.
 */
async function ready(app: AppDriver, vaultless: boolean): Promise<void> {
  await app.waitFor({ role: "navigation", name: /.+/ }, 30_000);
  await app.waitFor({ role: "heading", name: /.+/ }, 30_000);
  if (vaultless) return;
  await expect
    .poll(() => app.evaluate<boolean>("return document.querySelector('.sidebar__vault') !== null;"), {
      message: "the fixture vault did not mount",
      timeout: 30_000,
    })
    .toBe(true);
}

export const test = base.extend<{ launch: (options?: LaunchOptions) => Promise<Launched> }>({
  launch: async ({ playwright, browserName, baseURL }, provide, testInfo) => {
    const cleanups: (() => Promise<void>)[] = [];
    await provide(async (options = {}) => {
      let app: AppDriver;
      let vault: VaultFiles;
      const consoleErrors: string[] = [];
      if (testInfo.project.name === "desktop") {
        const folder = folderVault();
        vault = folder;
        cleanups.push(() => {
          rmSync(folder.root, { recursive: true, force: true });
          return Promise.resolve();
        });
        // A driver per journey: its fresh profile is what a fresh browser profile is on the web,
        // so nothing the app keeps on the device carries over from another journey. The app takes
        // its language from the environment, which the driver passes on.
        const driver = await startTauriDriver(
          tauriDriverBinary,
          4444 + testInfo.workerIndex * 2,
          options.locale === undefined
            ? {}
            : { LANG: posixLocale(options.locale), LANGUAGE: options.locale.replace("-", "_"), LC_ALL: posixLocale(options.locale) },
        );
        cleanups.push(() => driver.stop());
        app = await desktopApp(driver, appBinary, [folder.root]);
      } else {
        // Launched only for the web projects, so a desktop run needs no browser installed.
        const contextOptions = { locale: options.locale ?? "en-US", ...(baseURL === undefined ? {} : { baseURL }) };
        let context: BrowserContext;
        if (options.privateWindow === true) {
          const browser = await playwright[browserName].launch();
          cleanups.push(() => browser.close());
          context = await browser.newContext(contextOptions);
        } else {
          // A profile on disk, as a normal window has: without one WebKit keeps no files in OPFS.
          const profile = mkdtempSync(join(tmpdir(), "vault-e2e-profile-"));
          const persistent = await playwright[browserName].launchPersistentContext(profile, contextOptions);
          cleanups.push(async () => {
            await persistent.close();
            rmSync(profile, { recursive: true, force: true });
          });
          context = persistent;
        }
        const page = await context.newPage();
        page.on("pageerror", (error) => {
          throw error;
        });
        page.on("console", (message) => {
          if (message.type() === "error") consoleErrors.push(message.text());
        });
        await page.goto("/");
        if (options.privateWindow === true) {
          vault = noVault;
        } else {
          vault = await browserVault(page);
          await page.reload();
        }
        app = webApp(page);
      }
      cleanups.push(() => app.close().catch(() => undefined));
      await ready(app, options.privateWindow === true);
      return { app, vault, consoleErrors };
    });
    for (const cleanup of cleanups.reverse()) await cleanup();
  },
});

/** Marks a journey whose core API doesn't exist yet (named), so it can't pass in any app. */
export function needsCoreApi(api: string): void {
  test.fixme(true, `pending-core: ${api}`);
}

export { expect };
