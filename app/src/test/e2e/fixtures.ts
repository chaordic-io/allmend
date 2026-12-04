// SPDX-License-Identifier: AGPL-3.0-or-later
// The journeys' fixture: `launch()` starts the app the project names on a fresh copy of the
// fixture vault (./vault) and waits until that vault is mounted; a vault that doesn't mount fails
// the journey (E5: a regression in opening vaults is never reported as pending).
//
// The CORE a journey runs against is chosen by the Playwright project:
// - `desktop`: the Tauri app (debug build with bundled assets) through tauri-driver; the vault is
//   a real folder, passed as the app's argument; external edits are real file writes.
// - `web-chromium`, `web-webkit`: the production web build (`vite preview`); its core is the WASM
//   build of vault-core (app/src/core/wasm.ts), the vault kept in the browser's storage (OPFS).
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { test as base, expect, type BrowserContext, type Page } from "@playwright/test";
import { resolveLocale } from "../../i18n/locales";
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
  /** The vault's folder on disk: the desktop app's only (the web's is in the browser). */
  readonly root?: string;
}

export interface Launched {
  readonly app: AppDriver;
  readonly vault: VaultFiles;
  /** The errors the page logged to its console so far (web only: WebDriver doesn't read them). */
  readonly consoleErrors: readonly string[];
  /** Web only: the browser page, for what only a browser can do (perf.e2e.ts profiles the CPU through it). */
  readonly page?: Page;
}

export interface LaunchOptions {
  /** A BCP 47 tag; the desktop app gets it as LANG, a browser as its locale. */
  readonly locale?: string;
  /**
   * Web only: a browser context without a profile, which is what a private window is; the
   * fixture vault isn't put in its storage (R-3.12.7).
   */
  readonly privateWindow?: boolean;
  /** Web only: the browser's viewport, for a journey at a phone's width (R-3.6.47). */
  readonly viewport?: { readonly width: number; readonly height: number };
  /**
   * Desktop only: the app's home folder (HOME and ALLMEND_TEST_HOME), for a journey that lets Connect edit another
   * app's config file there (R-3.6.75), never the developer's own.
   */
  readonly home?: string;
  /**
   * Desktop only: the folder the app's folder dialog answers with (a debug build reads
   * ALLMEND_TEST_PICKED_FOLDER, R-3.6.149), since a journey can't drive the system's dialog.
   */
  readonly pickedFolder?: string;
  /**
   * Files put in the vault (path and text) before the app opens it: what a sync tool or another
   * computer left there (R-3.1.86, R-3.3.116). Desktop: written into the folder before the app
   * starts; web: into the browser's vault before the page loads it.
   */
  readonly files?: Readonly<Record<string, string>>;
  /**
   * The folder whose files are the vault, instead of the fixture vault (./vault): the large vault
   * of the performance pass (app/scripts/perfVault.ts, perf.e2e.ts).
   */
  readonly vaultDir?: string;
  /**
   * Web only: a script run in the page before the app's own (Playwright's init script), for a
   * probe that must be there before React loads (perf.e2e.ts counts React's commits through it).
   */
  readonly initScript?: string;
}

/** Writes `files` into the vault through `vault`. */
async function putFiles(vault: VaultFiles, files: Readonly<Record<string, string>> | undefined): Promise<void> {
  for (const [path, text] of Object.entries(files ?? {})) await vault.write(path, text);
}

const tauriDriverBinary = process.env["TAURI_DRIVER"] ?? join(appRoot, "..", "target", "tools", "bin", "tauri-driver");
const appBinary = process.env["E2E_APP"] ?? join(process.env["CARGO_TARGET_DIR"] ?? join(appRoot, "..", "target"), "debug", "allmend-app");

/** The `allmend` CLI a journey runs as an agent would (`cargo build -p vault-cli`), beside the app's program. */
export const cliBinary = process.env["E2E_CLI"] ?? join(process.env["CARGO_TARGET_DIR"] ?? join(appRoot, "..", "target"), "debug", process.platform === "win32" ? "allmend.exe" : "allmend");

const fixtureDir = join(here, "vault");

/** The fixture vault (or `source`) on disk, for the desktop app: a fresh folder per journey. */
function folderVault(source = fixtureDir): VaultFiles & { readonly root: string } {
  const root = mkdtempSync(join(tmpdir(), "vault-e2e-"));
  cpSync(source, root, { recursive: true });
  return {
    root,
    read: (path) => Promise.resolve(readFileSync(join(root, path), "utf8")),
    readIfThere: (path) => Promise.resolve(existsSync(join(root, path)) ? readFileSync(join(root, path), "utf8") : null),
    write: (path, text) => {
      // Into a folder that may not exist yet, as writeBytes does.
      mkdirSync(dirname(join(root, path)), { recursive: true });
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

/** Every fixture file (or every file of `source`), as vault path and text. */
function fixtureFiles(source = fixtureDir): { path: string; text: string }[] {
  return readdirSync(source, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => {
      const full = join(e.parentPath, e.name);
      return { path: relative(source, full).split("\\").join("/"), text: readFileSync(full, "utf8") };
    });
}

// In the page: the browser vault's folder in OPFS (crates/vault-wasm `openOpfs("browser")`).
const OPFS_DIR = "vault-browser";

/**
 * The fixture vault in the browser's own storage (OPFS), where the web build keeps a vault, and
 * remembered so the app opens it (`app/src/core/webStorage.ts`). Reads and writes go through the
 * page, like another tab or program changing the files.
 */
async function browserVault(page: Page, source = fixtureDir): Promise<VaultFiles> {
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
    { dir: OPFS_DIR, files: fixtureFiles(source) },
  );
  /** Finds the folder of `path`; `create` makes the missing ones (a write), else they are NotFound. */
  const handle = (path: string, create = false) =>
    `const root = await navigator.storage.getDirectory(); let folder = await root.getDirectoryHandle(${JSON.stringify(OPFS_DIR)});` +
    `const parts = ${JSON.stringify(path)}.split("/"); const name = parts.pop(); for (const p of parts) folder = await folder.getDirectoryHandle(p, { create: ${String(create)} });`;
  /**
   * Reads the file's text. A `File` from `getFile()` is a snapshot: when the app replaces the file
   * (createWritable's swap on close) before its text is read, reading it fails with
   * NotReadableError, or NotFoundError (WebKit, and Chromium at times) though the file is still
   * there, so the file is looked up and taken again, as a reader in another tab would (as the
   * app's own DirectoryStorage.read does). A file that is not there fails at getFileHandle.
   */
  const text = (path: string) =>
    `${handle(path)} for (let tries = 0; ; tries++) { const file = await (await folder.getFileHandle(name)).getFile();` +
    ` try { return await file.text(); } catch (e) { if ((e.name !== "NotReadableError" && e.name !== "NotFoundError") || tries >= 50) throw e; await new Promise((r) => setTimeout(r, 20)); } }`;
  return {
    read: (path) => page.evaluate(`(async () => { ${text(path)} })()`),
    readIfThere: (path) => page.evaluate(`(async () => { try { ${text(path)} } catch (e) { if (e.name === "NotFoundError") return null; throw e; } })()`),
    write: (path, text) =>
      page.evaluate(
        `(async () => { ${handle(path, true)} const w = await (await folder.getFileHandle(name, { create: true })).createWritable(); await w.write(${JSON.stringify(text)}); await w.close(); })()`,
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

/** A BCP 47 tag's glibc locale: "fr-FR" is fr_FR.UTF-8, "fi" (no region) its likely one, fi_FI.UTF-8. */
const posixLocale = (tag: string) => {
  const full = new Intl.Locale(tag).maximize();
  return `${full.language}_${full.region ?? ""}.UTF-8`;
};

/** Where the desktop journeys' locales are built (`target/`, ignored by git). */
const localeRoot = join(appRoot, "..", "target", "e2e-locales");

/**
 * The environment that gives the desktop app `tag`'s language. WebKitGTK takes it from
 * `setlocale`, which falls back to C (English) for a locale the system hasn't generated, so a
 * journey in fr-FR ran in English on a host with only de_DE and en_US. The locale is built here
 * with `localedef` from glibc's sources, no root needed, and found through LOCPATH; built once
 * (into a temporary folder, then renamed, so parallel workers never see half of one).
 */
function localeEnv(tag: string): NodeJS.ProcessEnv {
  const name = posixLocale(tag);
  const target = join(localeRoot, name);
  if (!existsSync(target)) {
    mkdirSync(localeRoot, { recursive: true });
    const temporary = mkdtempSync(join(localeRoot, ".build-"));
    execFileSync("localedef", ["-i", name.replace(".UTF-8", ""), "-f", "UTF-8", join(temporary, name)]);
    try {
      renameSync(join(temporary, name), target);
    } catch (error) {
      // Another worker built it first.
      if (!existsSync(target)) throw error;
    }
    rmSync(temporary, { recursive: true, force: true });
  }
  return { LOCPATH: localeRoot, LANG: name, LANGUAGE: tag.replace("-", "_"), LC_ALL: name };
}

/** Below this width the sidebar is a drawer behind the menu button (SPEC R-3.6.11, styles.css). */
const DRAWER_BELOW = 768;

/** The app's name for the menu button that opens the drawer, in the language `locale` resolves to. */
function openMenuName(locale: string): string {
  const catalogue = JSON.parse(readFileSync(join(appRoot, "src", "i18n", "locales", `${resolveLocale([locale])}.json`), "utf8")) as Record<string, string>;
  const name = catalogue["nav.openMenu"];
  if (name === undefined) throw new Error(`the ${locale} catalogue has no nav.openMenu`);
  return name;
}

/**
 * Waits for the shell and, unless `vaultless` (a private window keeps none), for the fixture
 * vault to be mounted: the sidebar names it. Both targets have a real core, so a vault that
 * doesn't mount (R-3.6.28's command-line folder, the web build's OPFS vault) is a failure.
 * At a phone's width the sidebar's navigation is in the closed drawer, not shown (R-3.6.11), so
 * the shell is there when the menu button that opens it is.
 */
async function ready(app: AppDriver, vaultless: boolean, drawerMenu: string | null): Promise<void> {
  await app.waitFor(drawerMenu === null ? { role: "navigation", name: /.+/ } : { role: "button", name: drawerMenu }, 30_000);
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
      let webPage: Page | undefined;
      let vault: VaultFiles;
      const consoleErrors: string[] = [];
      if (testInfo.project.name === "desktop") {
        const folder = folderVault(options.vaultDir);
        vault = folder;
        await putFiles(folder, options.files);
        cleanups.push(() => {
          rmSync(folder.root, { recursive: true, force: true });
          return Promise.resolve();
        });
        // A driver per journey: its fresh profile is what a fresh browser profile is on the web,
        // so nothing the app keeps on the device carries over from another journey. The app takes
        // its language from the environment, which the driver passes on.
        const driver = await startTauriDriver(tauriDriverBinary, 4444 + testInfo.workerIndex * 2, {
          ...(options.locale === undefined ? {} : localeEnv(options.locale)),
          // HOME moves the home folder on Linux and macOS; on Windows only the app's own
          // variable does (the profile's known folder ignores HOME).
          ...(options.home === undefined ? {} : { HOME: options.home, ALLMEND_TEST_HOME: options.home }),
          ...(options.pickedFolder === undefined ? {} : { ALLMEND_TEST_PICKED_FOLDER: options.pickedFolder }),
        });
        cleanups.push(() => driver.stop());
        app = await desktopApp(driver, appBinary, [folder.root]);
      } else {
        // Launched only for the web projects, so a desktop run needs no browser installed.
        const contextOptions = {
          locale: options.locale ?? "en-US",
          ...(baseURL === undefined ? {} : { baseURL }),
          ...(options.viewport === undefined ? {} : { viewport: { ...options.viewport } }),
        };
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
        if (options.initScript !== undefined) await context.addInitScript(options.initScript);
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
          vault = await browserVault(page, options.vaultDir);
          await putFiles(vault, options.files);
          await page.reload();
        }
        app = webApp(page);
        webPage = page;
      }
      cleanups.push(() => app.close().catch(() => undefined));
      const narrow = options.viewport !== undefined && options.viewport.width < DRAWER_BELOW;
      await ready(app, options.privateWindow === true, narrow ? openMenuName(options.locale ?? "en-US") : null);
      return { app, vault, consoleErrors, ...(webPage === undefined ? {} : { page: webPage }) };
    });
    for (const cleanup of cleanups.reverse()) await cleanup();
  },
});

/** Marks a journey whose core API doesn't exist yet (named), so it can't pass in any app. */
export function needsCoreApi(api: string): void {
  test.fixme(true, `pending-core: ${api}`);
}

export { expect };

/**
 * For a journey where an agent works through the real CLI: the desktop vault's folder, with
 * `task` (a task line, its `@assign` and `@id` included) added to the Inbox and shown there.
 * Desktop only: the web build's vault is in the browser, where no CLI reaches it.
 */
export async function inboxTaskForAgent(app: AppDriver, vault: VaultFiles, task: string, title: string): Promise<string> {
  const root = vault.root;
  if (root === undefined) throw new Error("the desktop vault has a folder");
  await app.click({ role: "link", name: "Inbox" });
  await vault.write("Inbox.md", `${await vault.read("Inbox.md")}${task}\n`);
  await app.waitForText(title, 15_000);
  return root;
}
