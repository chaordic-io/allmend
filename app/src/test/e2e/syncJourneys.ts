// SPDX-License-Identifier: AGPL-3.0-or-later
// App sync's end-to-end journeys 1–6 (docs/proposals/app-sync.md §5 "E2e"; R-3.4.30, R-3.6.23,
// R-3.6.70, R-3.12.8 to R-3.12.12), one set for both clients: the app against a real
// `allmend-server` on a real store (SeaweedFS in a container, E5), signed up and uploading its
// vault through Settings as a person does; another person's device is the CLI in a folder of its
// own, and an agent is a remote MCP session on the server's `/mcp` with an agent token. The app
// reaches the server through a proxy a journey can take offline or whose event streams it can
// hold. The desktop app (appSync.e2e.ts) is given the proxy's address at sign-in; the web app
// (webSync.e2e.ts) is the production build the server itself serves (`[web] dir`, R-3.8.19),
// loaded through the proxy, so it signs in by cookie to the server that serves it (R-3.12.8) and
// going offline takes the page's server away as it would a phone's.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openNoteAtEnd, type AppDriver } from "./app";
import type { TestInfo } from "@playwright/test";
import { cliBinary, expect, test, type Launched, type VaultFiles } from "./fixtures";
import { agentToken, mcpSession, PASSWORD, person, share, startServer, startStore, type McpSession, type Store, type SyncServer } from "./syncServer";

/** Which client the journeys drive: the desktop app or the web build, each a Playwright project of its own. */
export type SyncClient = "desktop" | "web";

export const BO = "bo@example.org";
const ANA = "ana@example.org";
/** The desktop app's sign-in stays out of the system's keychain: a file in the journey's own config folder. */
const APP_ENV = { ALLMEND_KEYRING: "off" };

/** The web build the server serves to the web journeys (`npm run build`; `make app-e2e-web` builds it first). */
export const WEB_DIR = join(import.meta.dirname, "..", "..", "..", "dist");

const fixtureInbox = readFileSync(join(import.meta.dirname, "vault", "Inbox.md"), "utf8");

/** The journeys' tasks, added to the fixture's Inbox: `@id`s the CLI and the agent name them by. */
const INBOX = `${fixtureInbox}- [ ] Renew the certificate @assign(agent:scout) @id(t-cert01)
- [ ] Which host should we use? @id(t-host01)
- [ ] Move the site to the new host @blocked-by(t-host01) @id(t-move01)
- [ ] Update the status page @assign(agent:scout) @id(t-stat01)
`;

const PLAN = "# Plan\n\n- [ ] Book the room for Friday\n";

/** Another person's computer: the CLI, signed in with its own config folder, syncing its own folder. */
interface Device {
  readonly dir: string;
  run(args: readonly string[]): string;
  /** `allmend sync` in its folder. */
  sync(): void;
  read(path: string): string;
  /** Writes a file in its folder, as an editor on that computer does. */
  write(path: string, text: string): void;
}

function cliDevice(server: SyncServer, email: string, name: string): Device & { stop(): void } {
  const home = mkdtempSync(join(tmpdir(), "vault-e2e-cli-"));
  const dir = join(home, "vault");
  const env = { ...process.env, HOME: home, XDG_CONFIG_HOME: join(home, "config"), ALLMEND_KEYRING: "off", ALLMEND_PASSWORD: PASSWORD };
  const run = (args: readonly string[]) => execFileSync(cliBinary, args, { encoding: "utf8", env, cwd: home });
  run(["login", server.url, "--email", email, "--device-name", name]);
  return {
    dir,
    run,
    sync: () => run(["sync", "--vault", dir]),
    read: (path) => readFileSync(join(dir, path), "utf8"),
    write: (path, text) => {
      writeFileSync(join(dir, path), text);
    },
    stop: () => {
      rmSync(home, { recursive: true, force: true });
    },
  };
}

/** Opens Settings. */
export async function settings(app: AppDriver): Promise<void> {
  await app.evaluate<null>('location.hash = "#/settings"; return null;');
  await app.waitFor({ role: "heading", name: "Accounts" }, 15_000);
}

/**
 * Opens the sign-in dialog. The desktop app signs in to any server from "Sign in to a server"
 * (R-3.6.169); the web app has its own server's row, with its own Sign in (R-3.12.8).
 */
export async function openSignIn(app: AppDriver, server: SyncServer): Promise<void> {
  if (app.kind === "desktop") await app.click({ role: "button", name: "Sign in to a server" });
  else await app.click({ role: "button", name: "Sign in", within: { role: "listitem", name: server.appUrl } });
}

/**
 * Fills the sign-in dialog with the person's address and password (and, on the desktop, the
 * server's address through the proxy; the web app asks for none), and presses `button`.
 */
export async function signInDialog(app: AppDriver, server: SyncServer, email: string, button: "Sign in" | "Create account"): Promise<void> {
  const dialog = { role: "dialog", name: "Sign in to a sync server" } as const;
  await app.waitFor(dialog);
  if (app.kind === "desktop") await app.type({ role: "textbox", name: "Server address", within: dialog }, server.appUrl);
  else expect(await app.exists({ role: "textbox", name: "Server address", within: dialog })).toBe(false);
  await app.type({ role: "textbox", name: "Email", within: dialog }, email);
  await app.type({ role: "textbox", name: "Password", within: dialog }, PASSWORD);
  await app.click({ role: "button", name: button, within: dialog });
  await expect.poll(() => app.exists(dialog), { timeout: 30_000 }).toBe(false);
}

/** Opens the signed-in account's one vault from the server (R-3.12.12) and waits until it is open. */
export async function openFromServer(app: AppDriver): Promise<void> {
  await app.click({ role: "button", name: "Open from server…" });
  const open = { role: "dialog", name: "Open a vault from a server" } as const;
  await app.click({ role: "radio", name: /.+/, within: open });
  await app.click({ role: "button", name: "Download and open", within: open });
  await expect.poll(() => app.exists(open), { timeout: 60_000 }).toBe(false);
  await app.waitFor({ role: "button", name: /^Vault: / }, 30_000);
}

/** The server vault the app's vault syncs with, from its `remote.json`. */
async function remoteOf(vault: VaultFiles): Promise<string> {
  const remote = JSON.parse(await vault.read(".allmend/local/remote.json")) as { vault_id: string };
  return remote.vault_id;
}

interface Team {
  readonly server: SyncServer;
  readonly vaultId: string;
  /** Ana's computer, a member of the vault. */
  readonly ana: Device;
  /** Bo's (the app's account's) device token, for what the journey asks the server as Bo. */
  readonly bo: string;
}

/** The app's person, Bo, creates an account and uploads the app's vault through Settings: the server vault's id. */
export async function signUpAndUpload({ app, vault }: Launched, server: SyncServer): Promise<string> {
  await settings(app);
  await openSignIn(app, server);
  await signInDialog(app, server, BO, "Create account");
  await app.waitForText(`Signed in as ${BO}`, 15_000);
  await app.click({ role: "button", name: "Upload to server…", within: { role: "group", name: /^Sync of / } });
  await app.click({ role: "button", name: "Upload", within: { role: "dialog", name: /^Upload .* to a server$/ } });
  await expect.poll(() => vault.readIfThere(".allmend/local/remote.json"), { timeout: 30_000 }).not.toBeNull();
  return remoteOf(vault);
}

/**
 * The app's person, Bo, creates an account and uploads the app's vault through Settings; Ana,
 * invited as an editor, clones it on her computer with the CLI.
 */
async function team(launched: Launched, server: SyncServer, cleanups: (() => Promise<void> | void)[]): Promise<Team> {
  const vaultId = await signUpAndUpload(launched, server);
  const bo = await person(server, BO, "e2e", false);
  const anaToken = await person(server, ANA, "e2e");
  await share(server, vaultId, bo, ANA, anaToken);
  const ana = cliDevice(server, ANA, "Ana's laptop");
  cleanups.push(() => {
    ana.stop();
  });
  ana.run(["clone", `${server.url}/${vaultId}`, ana.dir]);
  return { server, vaultId, ana, bo };
}

/**
 * What the app's person changes on the app's device. On the desktop another editor writes the
 * vault's folder, which the app takes in; on the web the app's own editor is the only writer of
 * the browser's vault, so the change is typed there.
 */
interface Edits {
  /** Gets ready to change the plan while still online. */
  openPlan(launched: Launched): Promise<void>;
  /** Changes the plan's one task line; the line's words as changed. */
  plan(launched: Launched): Promise<string>;
  /** Writes "Written while signed out." into a note; that note's path. */
  waiting(launched: Launched): Promise<string>;
}

const EDITS: Readonly<Record<SyncClient, Edits>> = {
  desktop: {
    openPlan: () => Promise.resolve(),
    plan: async ({ vault }) => {
      await vault.write("Plan.md", "# Plan\n\n- [ ] Book the big room for Friday\n");
      return "Book the big room for Friday";
    },
    waiting: async ({ vault }) => {
      await vault.write("Waiting.md", "# Waiting\n\nWritten while signed out.\n");
      return "Waiting.md";
    },
  },
  web: {
    // The editor's code is loaded from the server when a note is first opened, and offline there
    // is no server to load it from until the app's files are kept offline (app-sync step 18), so
    // the note is opened before the server goes away.
    openPlan: ({ app }) => openNoteAtEnd(app, "Plan"),
    plan: async ({ app }) => {
      // Before "room" in the task's line, the line above the note's last, empty one: where the
      // other device puts its word, so the two can't both be kept on one line.
      await app.press("ArrowUp");
      await app.press("End");
      const back = "room for Friday".length;
      for (let moved = 0; moved < back; moved += 1) await app.press("ArrowLeft");
      await app.type({ role: "textbox", name: "Text of Plan" }, "big ");
      return "Book the big room for Friday";
    },
    waiting: async ({ app }) => {
      await openNoteAtEnd(app, "Landing page");
      await app.press("Enter");
      await app.type({ role: "textbox", name: "Text of Landing page" }, "Written while signed out.");
      return "Landing page.md";
    },
  },
};

/** An agent named `name` on the server: a remote MCP session with an agent token Ana created. */
async function agent(t: Team, name: string): Promise<McpSession> {
  const ana = await person(t.server, ANA, `${name}'s maker`, false);
  return mcpSession(t.server, await agentToken(t.server, t.vaultId, ana, name));
}

/**
 * Defines journeys 1–6 for `client`, skipped in every other project. Each journey has a server of
 * its own on the file's one store, and checks the server logged no error (E9).
 */
export function syncJourneys(client: SyncClient): void {
  const project = client === "desktop" ? (name: string) => name === "desktop" : (name: string) => name.startsWith("web-");
  // One store for the file's journeys, started by the first that needs it.
  let store: Promise<Store> | null = null;
  const theStore = () => (store ??= startStore());
  test.afterAll(async () => {
    if (store !== null) (await store).stop();
  });

  const journey = (title: string, files: Readonly<Record<string, string>>, body: (launched: Launched, t: Team) => Promise<void>): void => {
    test(title, async ({ launch }, testInfo) => {
      test.skip(!project(testInfo.project.name), `the ${client} app's journey`);
      test.setTimeout(300_000);
      const cleanups: (() => Promise<void> | void)[] = [];
      try {
        // The server first: on the web it serves the app the journey opens.
        const server = await startServer(await theStore(), `e2e-${String(Date.now())}`, client === "web" ? { webDir: WEB_DIR, tls: true } : {});
        cleanups.push(() => server.stop());
        const inVault = { "Inbox.md": INBOX, ...files };
        const launched = await launch(client === "web" ? { files: inVault, origin: server.appUrl } : { files: inVault, env: APP_ENV });
        await body(launched, await team(launched, server, cleanups));
        expect(server.errorLines()).toEqual([]);
      } finally {
        for (const cleanup of cleanups.reverse()) await cleanup();
      }
    });
  };

  journey("app-sync journey 1: a task completed on another device shows within 5 s, and Changes names its person", {}, async ({ app, vault }, { ana }) => {
    expect(ana.read("projects/Website relaunch/index.md")).toContain("- [ ] Pick a CMS");
    ana.run(["done", "t-1a2b", "--vault", ana.dir]);
    ana.sync();
    const pushed = Date.now();
    await expect.poll(() => vault.read("projects/Website relaunch/index.md"), { timeout: 5_000, intervals: [100] }).toMatch(/^- \[x\] Pick a CMS/m);
    expect(Date.now() - pushed).toBeLessThanOrEqual(5_000);
    // The feed names Ana by her member handle, not her account's id (§3.7, R-3.6.23).
    await app.click({ role: "link", name: "Changes" });
    await app.waitFor({ role: "heading", name: /^ana\b/ }, 15_000);
    await app.waitForText(/^Completed “Pick a CMS/, 15_000);
  });

  journey("app-sync journey 2: both edit one note offline, the conflict card shows, and Keep both resolves it on both", { "Plan.md": PLAN }, async (launched, { server, ana }) => {
    const { app, vault } = launched;
    await expect.poll(() => ana.read("Plan.md")).toBe(PLAN);
    // The app's device goes offline, and both change the same line.
    await EDITS[client].openPlan(launched);
    server.setMode("offline");
    const ours = await EDITS[client].plan(launched);
    await expect.poll(() => vault.read("Plan.md"), { timeout: 15_000 }).toContain(ours);
    await app.waitForText("Offline · 1 change waiting", 30_000);
    ana.write("Plan.md", "# Plan\n\n- [ ] Book the small room for Friday\n");
    ana.sync();
    // Back online: the merge keeps both, as a conflict card.
    server.setMode("open");
    await app.waitForText("Synced", 60_000);
    await app.click({ role: "link", name: /^\d+ conflicts?$/ });
    const card = { role: "article", name: "Conflict in Plan" } as const;
    await app.waitFor(card, 30_000);
    await app.click({ role: "button", name: "Keep both", within: card });
    await expect.poll(() => vault.read("Plan.md"), { timeout: 15_000 }).not.toContain("[!conflict]");
    const resolved = await vault.read("Plan.md");
    expect(resolved).toContain(ours);
    expect(resolved).toContain("Book the small room for Friday");
    // Resolved on both: Ana's computer gets the same note.
    await expect
      .poll(
        () => {
          ana.sync();
          return ana.read("Plan.md");
        },
        { timeout: 30_000, intervals: [1_000] },
      )
      .toBe(resolved);
  });

  journey("app-sync journey 3: an agent on the server completes a task, and the app shows it done with the agent's name in Changes", {}, async ({ app, vault }, t) => {
    const scout = await agent(t, "scout");
    expect((await scout.call("claim_task", { id: "t-cert01" })).failed).toBe(false);
    expect((await scout.call("complete_task", { id: "t-cert01" })).failed).toBe(false);
    await expect.poll(() => vault.read("Inbox.md"), { timeout: 15_000 }).toMatch(/^- \[x\] Renew the certificate/m);
    await app.click({ role: "link", name: "Changes" });
    await app.waitFor({ role: "heading", name: /^scout \(agent\)/ }, 15_000);
    await app.waitForText("Completed “Renew the certificate”", 15_000);
  });

  journey("app-sync journey 4: a decision answered in the app is read by the agent", {}, async ({ app }, t) => {
    await app.click({ role: "link", name: "Inbox" });
    await app.waitForText("Which host should we use?", 15_000);
    await app.click({ role: "checkbox", name: "Complete “Which host should we use?”" });
    const ask = { role: "dialog", name: "What was decided?" } as const;
    await app.waitFor({ role: "combobox", name: "Outcome", within: ask });
    await app.type({ role: "combobox", name: "Outcome" }, "Hetzner in Falkenstein");
    await app.click({ role: "button", name: "Complete", within: ask });
    const scout = await agent(t, "scout");
    await expect
      .poll(async () => JSON.stringify((await scout.call("get_task", { id: "t-host01" })).content), { timeout: 30_000, intervals: [1_000] })
      .toContain("Hetzner in Falkenstein");
  });

  journey("app-sync journey 5: Take this while an agent on the server holds the task is refused with the holder's name", {}, async ({ app, vault }, t) => {
    await app.click({ role: "link", name: "Inbox" });
    await app.waitForText("Update the status page", 15_000);
    // No event reaches the app, so its list still shows the task free when the agent takes it.
    t.server.setMode("holdEvents");
    const scout = await agent(t, "scout");
    expect((await scout.call("claim_task", { id: "t-stat01" })).failed).toBe(false);
    await app.hover({ role: "treeitem", name: /Update the status page/ });
    await app.click({ role: "button", name: "More for “Update the status page”" });
    await app.click({ role: "menuitem", name: "Take this" });
    await app.waitForText("scout has already taken this task.", 30_000);
    // The claim reached the server first: the app's device now has the agent's version.
    await expect.poll(() => vault.read("Inbox.md"), { timeout: 15_000 }).toMatch(/^- \[ \] Update the status page.*@status\(/m);
    expect(await vault.read("Inbox.md")).not.toMatch(/Update the status page.*@assign\([^)]*\bbo\b/);
    t.server.setMode("open");
  });

  journey("app-sync journey 6: signing out keeps the files, and signing in again pushes the waiting edits", {}, async (launched, { server, ana }) => {
    const { app, vault } = launched;
    await settings(app);
    await app.click({ role: "button", name: "Sign out", within: { role: "listitem", name: server.appUrl } });
    // The account is gone from this device; the vault stays, with its files, and says so.
    await app.waitForText("Signed out · nothing waiting", 15_000);
    await app.waitForText(/^Sign in again under Settings → Accounts\. Your edits are kept/);
    const waiting = await EDITS[client].waiting(launched);
    await app.waitForText("Signed out · 1 change waiting", 30_000);
    expect(await vault.read("Inbox.md")).toBe(INBOX);
    expect(await vault.read(waiting)).toContain("Written while signed out.");
    // Signing in again connects the vault, and its round pushes what waited.
    await settings(app);
    await openSignIn(app, server);
    await signInDialog(app, server, BO, "Sign in");
    await expect
      .poll(
        () => {
          ana.sync();
          try {
            return ana.read(waiting);
          } catch {
            return null;
          }
        },
        { timeout: 30_000, intervals: [1_000] },
      )
      .toContain("Written while signed out.");
  });
}

/**
 * Inside a `test.describe`: one store for its web journeys, stopped after them, and the function
 * each journey starts its own server with: it skips the journey outside the web projects, gives
 * it `timeoutMs`, and starts a server that serves the production web build over TLS.
 */
export function webJourneyServers(): (testInfo: TestInfo, timeoutMs: number) => Promise<SyncServer> {
  let store: Promise<Store> | null = null;
  test.afterAll(async () => {
    if (store !== null) (await store).stop();
  });
  return async (testInfo, timeoutMs) => {
    test.skip(!testInfo.project.name.startsWith("web-"), "the web app's journey");
    test.setTimeout(timeoutMs);
    return startServer(await (store ??= startStore()), `e2e-${String(Date.now())}`, { webDir: WEB_DIR, tls: true });
  };
}
