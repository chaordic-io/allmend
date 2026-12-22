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
import { basename, dirname, join, relative } from "node:path";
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
  /** The vaults of `extraVaults`, in their order. */
  readonly extraVaults: readonly VaultFiles[];
  /** Web: how long each of `extraVaults` took to open through the vault menu (ms). */
  readonly vaultOpenMs?: readonly number[];
}

export interface LaunchOptions {
  /** A BCP 47 tag; the desktop app gets it as LANG, a browser as its locale. */
  readonly locale?: string;
  /**
   * Web only: a browser context without a profile, which is what a private window is; the
   * fixture vault isn't put in its storage (R-3.12.7).
   */
  readonly privateWindow?: boolean;
  /**
   * Web only: where the page is loaded from instead of the suite's own server (`vite preview`):
   * the address of an `allmend-server` that serves the web build (R-3.8.19), for the journeys
   * that sync with it (webSync.e2e.ts, R-3.12.8). Its certificate is the suite's own,
   * self-signed, so the browser takes it unchecked.
   */
  readonly origin?: string;
  /** Web only: the browser's viewport, for a journey at a phone's width (R-3.6.47). */
  readonly viewport?: { readonly width: number; readonly height: number };
  /**
   * Web only: a touch screen, as a phone's or a tablet's browser is (no hover, a coarse pointer;
   * Playwright's `hasTouch` and `isMobile`), for the phone and tablet journeys (R-3.6.171).
   */
  readonly touch?: boolean;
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
  /**
   * More vaults mounted beside the first (the folders whose files they are): several large vaults
   * open at once (perf.e2e.ts). Desktop: remembered in the app's `mounts.json` (R-3.6.33), so
   * the app opens them at start as it does a person's; web: each in a folder of the browser's
   * storage, opened through the vault menu's "Open folder…" (the folder picker answered with it).
   */
  readonly extraVaults?: readonly string[];
  /**
   * Desktop only: more environment for the app (and the driver): a journey against a sync server
   * keeps the app's sign-in out of the system keychain (`ALLMEND_KEYRING=off`, appSync.e2e.ts).
   */
  readonly env?: NodeJS.ProcessEnv;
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
async function browserVault(page: Page, source = fixtureDir, dir = OPFS_DIR): Promise<VaultFiles> {
  await page.evaluate(
    async ({ dir, files, remember }) => {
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
      if (remember) localStorage.setItem("web-vault", "browser");
    },
    { dir, files: fixtureFiles(source), remember: dir === OPFS_DIR },
  );
  /** Finds the folder of `path`; `create` makes the missing ones (a write), else they are NotFound. */
  const handle = (path: string, create = false) =>
    `const root = await navigator.storage.getDirectory(); let folder = await root.getDirectoryHandle(${JSON.stringify(dir)});` +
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
        `(async () => { const root = await navigator.storage.getDirectory(); let folder = await root.getDirectoryHandle(${JSON.stringify(dir)});` +
          `const parts = ${JSON.stringify(path)}.split("/"); const name = parts.pop(); for (const p of parts) folder = await folder.getDirectoryHandle(p, { create: true });` +
          `const bytes = Uint8Array.from(atob(${JSON.stringify(base64)}), (c) => c.charCodeAt(0));` +
          `const w = await (await folder.getFileHandle(name, { create: true })).createWritable(); await w.write(bytes); await w.close(); })()`,
      ),
  };
}

/** The app's identifier (tauri.conf.json): its config folder's name. */
const APP_IDENTIFIER = "app.allmend";

/** An extra vault's folder in the browser's storage: named as its source folder, so the vault is. */
const extraDir = (source: string, i: number) => basename(source) || `vault-${String(i + 2)}`;

/** Init script (web): the folder picker answers with the browser-storage folder `window.__e2ePick` names. */
const PICK_FROM_STORAGE = `window.showDirectoryPicker = async () => (await navigator.storage.getDirectory()).getDirectoryHandle(window.__e2ePick, { create: true });`;

/**
 * Opens the browser-storage folder `dir` through the vault menu's "Open folder…", and waits until
 * `count` vaults are open (web): the menu then lists them and "All vaults".
 */
async function openPicked(app: AppDriver, dir: string, count: number): Promise<void> {
  await app.evaluate(`window.__e2ePick = ${JSON.stringify(dir)}; return true;`);
  await app.click({ role: "button", name: /^(Vault: .*|Open a vault)$/ });
  await app.waitFor({ role: "menu", name: "Vaults" });
  await app.click({ role: "menuitem", name: "Open folder…" });
  // A folder without `.allmend/config.toml` is asked about first (R-3.6.149), as for a person.
  const make = { role: "button", name: "Make it a vault" } as const;
  await app.waitFor(make, 5_000).then(
    () => app.click(make),
    () => undefined,
  );
  await expect
    .poll(
      async () => {
        await app.click({ role: "button", name: /^Vault: / });
        const n = await app.evaluate<number>("return document.querySelectorAll('[role=menu] [role=menuitemradio]').length;");
        await app.press("Escape");
        return n;
      },
      { message: `vault ${dir} did not open`, timeout: 120_000, intervals: [1000] },
    )
    .toBeGreaterThanOrEqual(count + 1);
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

/** Below this width the sidebar is a drawer opened from the bottom bar (SPEC R-3.6.11, R-3.6.171, styles.css). */
const DRAWER_BELOW = 768;

/** The app's name for the bottom bar's More, which opens the drawer, in the language `locale` resolves to. */
function openMenuName(locale: string): string {
  const catalogue = JSON.parse(readFileSync(join(appRoot, "src", "i18n", "locales", `${resolveLocale([locale])}.json`), "utf8")) as Record<string, string>;
  const name = catalogue["nav.more"];
  if (name === undefined) throw new Error(`the ${locale} catalogue has no nav.more`);
  return name;
}

/**
 * Waits for the shell and, unless `vaultless` (a private window keeps none), for the fixture
 * vault to be mounted: the sidebar names it. Both targets have a real core, so a vault that
 * doesn't mount (R-3.6.28's command-line folder, the web build's OPFS vault) is a failure.
 * At a phone's width the sidebar's navigation is in the closed drawer, not shown (R-3.6.11), so
 * the shell is there when the bottom bar's More, which opens it, is (R-3.6.171).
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
      let extraVaults: VaultFiles[] = [];
      const consoleErrors: string[] = [];
      if (testInfo.project.name === "desktop") {
        const folder = folderVault(options.vaultDir);
        vault = folder;
        await putFiles(folder, options.files);
        cleanups.push(() => {
          rmSync(folder.root, { recursive: true, force: true });
          return Promise.resolve();
        });
        // More vaults: copied, and remembered in a config folder of the journey's own, as the
        // app remembers what a person had open (R-3.6.33).
        let mounts: NodeJS.ProcessEnv = {};
        if (options.extraVaults !== undefined && options.extraVaults.length > 0) {
          const extras = options.extraVaults.map((source) => folderVault(source));
          extraVaults = extras;
          const config = mkdtempSync(join(tmpdir(), "vault-e2e-config-"));
          mkdirSync(join(config, APP_IDENTIFIER), { recursive: true });
          writeFileSync(join(config, APP_IDENTIFIER, "mounts.json"), JSON.stringify({ folders: [folder.root, ...extras.map((e) => e.root)] }));
          mounts = { XDG_CONFIG_HOME: config };
          cleanups.push(() => {
            for (const extra of [...extras.map((e) => e.root), config]) rmSync(extra, { recursive: true, force: true });
            return Promise.resolve();
          });
        }
        // A driver per journey: its fresh profile is what a fresh browser profile is on the web,
        // so nothing the app keeps on the device carries over from another journey. The app takes
        // its language from the environment, which the driver passes on.
        const driver = await startTauriDriver(tauriDriverBinary, 4444 + testInfo.workerIndex * 2, {
          ...(options.locale === undefined ? {} : localeEnv(options.locale)),
          // HOME moves the home folder on Linux and macOS; on Windows only the app's own
          // variable does (the profile's known folder ignores HOME).
          ...(options.home === undefined ? {} : { HOME: options.home, ALLMEND_TEST_HOME: options.home }),
          ...(options.pickedFolder === undefined ? {} : { ALLMEND_TEST_PICKED_FOLDER: options.pickedFolder }),
          ...mounts,
          ...options.env,
        });
        cleanups.push(() => driver.stop());
        app = await desktopApp(driver, appBinary, [folder.root]);
      } else {
        // Launched only for the web projects, so a desktop run needs no browser installed.
        const contextOptions = {
          locale: options.locale ?? "en-US",
          ...(options.origin === undefined ? (baseURL === undefined ? {} : { baseURL }) : { baseURL: options.origin, ignoreHTTPSErrors: true }),
          ...(options.viewport === undefined ? {} : { viewport: { ...options.viewport } }),
          ...(options.touch === true ? { hasTouch: true, isMobile: true } : {}),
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
        // More vaults: the folder picker answers with the folder of the browser's storage that
        // `window.__e2ePick` names (each extra vault's), as a person picks one (R-3.12.6).
        if (options.extraVaults !== undefined && options.extraVaults.length > 0) await context.addInitScript(PICK_FROM_STORAGE);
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
          for (const [i, source] of (options.extraVaults ?? []).entries()) extraVaults.push(await browserVault(page, source, extraDir(source, i)));
          await page.reload();
        }
        app = webApp(page);
        webPage = page;
      }
      cleanups.push(() => app.close().catch(() => undefined));
      const narrow = options.viewport !== undefined && options.viewport.width < DRAWER_BELOW;
      await ready(app, options.privateWindow === true, narrow ? openMenuName(options.locale ?? "en-US") : null);
      const vaultOpenMs: number[] = [];
      if (app.kind === "web")
        for (const [i, source] of (options.extraVaults ?? []).entries()) {
          const started = Date.now();
          await openPicked(app, extraDir(source, i), i + 2);
          vaultOpenMs.push(Date.now() - started);
        }
      return { app, vault, consoleErrors, extraVaults, ...(vaultOpenMs.length === 0 ? {} : { vaultOpenMs }), ...(webPage === undefined ? {} : { page: webPage }) };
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
