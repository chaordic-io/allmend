// SPDX-License-Identifier: AGPL-3.0-or-later
// The ways in to a vault on the web (docs/proposals/open-vaults-and-unknown-projects.md §3 "Ways
// in" and "New vault", owner 2026-12-26; R-3.12.12): the web app served by a real
// `allmend-server` on a real store (SeaweedFS in a container, E5), its start page with no vault
// open. Signed out, the start page offers Sign in to a server in place of Open from server; once
// signed in (a new account), Open from server opens at once, and its New vault makes a vault named
// so on the server, set up as every new vault is, in the browser's own storage, syncing: a task
// captured there reaches the server, and the vault opens again on the next visit. A vault opened
// from the server shows the server's name, and Open from server knows it is open (the product
// owner, 2026-12-26). The server logs no error (E9).
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test openVaults --project=web-chromium --project=web-webkit`.
import { MOD } from "./app";
import { expect, test } from "./fixtures";
import { BO, openSignIn, settings, signInDialog, webJourneyServers } from "./syncJourneys";
import { api, person, serverFile } from "./syncServer";

test.describe("the ways in to a vault on the web", () => {
  const serverFor = webJourneyServers();

  test("start page: Sign in to a server, then Open from server → New vault, and a task captured reaches the server", async ({ launch }, testInfo) => {
    const server = await serverFor(testInfo, 240_000);
    try {
      const { app } = await launch({ files: {}, origin: server.appUrl });
      // The start page: the vault the fixture keeps in the browser closed, none open.
      await app.click({ role: "button", name: /^Vault: / });
      await app.click({ role: "menuitem", name: /^Close “/ });
      await app.waitForText("No vault open", 15_000);

      // Signed out: Sign in to a server in Open from server's place, the server the app's own.
      expect(await app.exists({ role: "button", name: "Open from server…" })).toBe(false);
      await app.click({ role: "button", name: "Sign in to a server" });
      await signInDialog(app, server, BO, "Create account");

      // Signed in: Open from server opens at once (the product owner, 2026-12-26), and in it New vault.
      const open = { role: "dialog", name: "Open a vault from a server" } as const;
      await app.waitFor(open, 15_000);
      await app.click({ role: "button", name: "New vault…", within: open });
      const making = { role: "dialog", name: "New vault on a server" } as const;
      await app.type({ role: "textbox", name: "Name on the server", within: making }, "Garden");
      await app.click({ role: "button", name: "Create vault", within: making });
      await expect.poll(() => app.exists(making), { timeout: 60_000 }).toBe(false);
      await app.waitFor({ role: "button", name: "Vault: Garden" }, 30_000);

      // A task captured in it.
      await app.evaluate<null>('location.hash = "#/inbox"; return null;');
      await app.click({ role: "button", name: "Capture" });
      await app.type({ role: "combobox", name: "Task" }, "Plant the tulips");
      await app.press("Enter");
      await app.waitForText("Plant the tulips", 15_000);

      // On the server: the vault, named so, with the task in its Inbox.
      const token = await person(server, BO, "e2e", false);
      const listed = await api<{ vaults: { id: string; name: string }[] }>(server, "GET", "/vaults", token);
      const garden = listed.vaults.find((v) => v.name === "Garden");
      expect(garden).toBeDefined();
      await expect
        .poll(async () => serverFile(server, token, garden?.id ?? "", "Inbox.md"), { timeout: 30_000, intervals: [500] })
        .toMatch(/^- \[ \] Plant the tulips\b/m);
      // Kept in the browser's own storage: open again on the next visit, with its task.
      await app.reload();
      await app.waitFor({ role: "button", name: "Vault: Garden" }, 30_000);
      await app.evaluate<null>('location.hash = "#/inbox"; return null;');
      await app.waitForText("Plant the tulips", 15_000);
      // Set up as every new vault is (the product owner, 2026-12-26: "same as desktop"): its
      // starter templates and views reached the server with its first round.
      const manifest = await api<{ files: Record<string, string> }>(server, "GET", `/vaults/${garden?.id ?? ""}/manifest`, token);
      const paths = Object.keys(manifest.files);
      expect(paths).toEqual(expect.arrayContaining(["AGENTS.md", "Inbox.md", ".allmend/config.toml"]));
      expect(paths.some((path) => path.startsWith("templates/"))).toBe(true);
      expect(await serverFile(server, token, garden?.id ?? "", ".allmend/config.toml")).toMatch(/^name = "Garden"/m);
      expect(server.errorLines()).toEqual([]);
    } finally {
      await server.stop();
    }
  });

  // The product owner, 2026-12-26: "opening a synced vault shows the name, but when it is open, it
  // merely shows as "Vault", then when I open from server again, it does not recognize that it is
  // already open." (R-3.12.12, R-3.6.170)
  test("a vault opened from the server shows its server name, and Open from server knows it is open", async ({ launch }, testInfo) => {
    const server = await serverFor(testInfo, 240_000);
    try {
      const { app, vault } = await launch({ files: {}, origin: server.appUrl });
      // The browser's own vault, named "Vault", uploaded under another name.
      await settings(app);
      await openSignIn(app, server);
      await signInDialog(app, server, BO, "Create account");
      await app.click({ role: "button", name: "Upload to server…", within: { role: "group", name: /^Sync of / } });
      const upload = { role: "dialog", name: /^Upload .* to a server$/ } as const;
      const named = { role: "textbox", name: "Name on the server", within: upload } as const;
      await app.click(named);
      await app.press(`${MOD}+a`);
      await app.press("Backspace");
      await app.type(named, "Notes");
      await app.click({ role: "button", name: "Upload", within: upload });
      await expect.poll(() => vault.readIfThere(".allmend/local/remote.json"), { timeout: 30_000 }).not.toBeNull();
      // Named so at once, before any Open from server (the product owner, 2026-12-26).
      await app.waitFor({ role: "button", name: "Vault: Notes" }, 15_000);
      await app.click({ role: "button", name: "Vault: Notes" });
      await app.click({ role: "menuitem", name: /^Close “/ });
      await app.waitForText("No vault open", 15_000);

      // Opened from the server: named as the server lists it, in the vault menu too.
      await app.click({ role: "button", name: "Open from server…" });
      const open = { role: "dialog", name: "Open a vault from a server" } as const;
      await app.click({ role: "radio", name: /^Notes/, within: open });
      await app.click({ role: "button", name: "Download and open", within: open });
      await expect.poll(() => app.exists(open), { timeout: 60_000 }).toBe(false);
      await app.waitFor({ role: "button", name: "Vault: Notes" }, 30_000);
      // The name reaches the server's copy, so every device shows it.
      const token = await person(server, BO, "e2e", false);
      const listed = await api<{ vaults: { id: string; name: string }[] }>(server, "GET", "/vaults", token);
      const notes = listed.vaults.find((v) => v.name === "Notes");
      await expect
        .poll(async () => serverFile(server, token, notes?.id ?? "", ".allmend/config.toml"), { timeout: 30_000, intervals: [500] })
        .toMatch(/^name = "Notes"/m);

      // Open from server again: the vault is said open in this browser, and Go to vault goes to it.
      await app.click({ role: "button", name: "Vault: Notes" });
      await app.click({ role: "menuitem", name: "Open from server…" });
      await app.waitFor(open, 15_000);
      await app.waitForText("Already open in this browser", 15_000);
      await app.click({ role: "radio", name: /^Notes/, within: open });
      expect(await app.exists({ role: "button", name: "Download and open", within: open })).toBe(false);
      await app.click({ role: "button", name: "Go to vault", within: open });
      await expect.poll(() => app.exists(open), { timeout: 15_000 }).toBe(false);
      await app.waitFor({ role: "button", name: "Vault: Notes" }, 15_000);
      expect(server.errorLines()).toEqual([]);
    } finally {
      await server.stop();
    }
  });
});
