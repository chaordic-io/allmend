// SPDX-License-Identifier: AGPL-3.0-or-later
// Inviting from Settings → People on the web (R-3.8.8, R-3.8.22, R-3.6.174;
// docs/proposals/open-vaults-and-unknown-projects.md, task 06; the product owner, 2026-12-26:
// "How/where can I invite someone?"), in Chromium and WebKit, against the production web build
// served by a real `allmend-server` on a real store (SeaweedFS in a container, E5). Bo uploads his
// vault, invites Ana as an editor beside its members, copies the invite link from the dialog
// (the server sends no email), invites Kim as a viewer and revokes that invite after confirming.
// Ana opens the link in her own browser, creates her account from it, joins and opens the vault
// from the server. The server logs no error (E9).
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test invites --project=web-chromium --project=web-webkit`.
import type { Page } from "@playwright/test";
import { openNoteAtEnd } from "./app";
import { expect, test, type Launched } from "./fixtures";
import { BO, openFromServer, signInDialog, signUpAndUpload, webJourneyServers } from "./syncJourneys";
import { api, person } from "./syncServer";

const ANA = "ana@example.org";
const KIM = "kim@example.org";
const PLAN = "# Plan\n\n- [ ] Book the room for Friday\n";

function pageOf(launched: Launched): Page {
  if (launched.page === undefined) throw new Error("a web journey has a page");
  return launched.page;
}

test.describe("Settings → People: Invite… on the web", () => {
  const serverFor = webJourneyServers();

  test("the owner invites, copies the link and revokes an invite; the invited person joins from the link", async ({ launch }, testInfo) => {
    const server = await serverFor(testInfo, 300_000);
    try {
      const bo = await launch({ files: { "Plan.md": PLAN }, origin: server.appUrl });
      const vaultId = await signUpAndUpload(bo, server);
      const boPage = pageOf(bo);

      // Beside the vault's members: Invite…, an address and the role (Editor first).
      const invite = async (email: string, role: "Editor" | "Viewer"): Promise<string> => {
        await bo.app.click({ role: "button", name: /^Invite someone to / });
        const dialog = { role: "dialog", name: /^Invite to / } as const;
        await bo.app.waitFor(dialog);
        await bo.app.type({ role: "textbox", name: "Email address", within: dialog }, email);
        if (role === "Viewer") await bo.app.select({ role: "combobox", name: "Role", within: dialog }, "Viewer");
        await bo.app.click({ role: "button", name: "Create invite", within: dialog });
        await bo.app.waitForText("The server doesn’t send an email: pass the link on yourself.", 15_000);
        await bo.app.click({ role: "button", name: "Copy link", within: dialog });
        // A browser that refuses the clipboard says so; the link stays in the dialog to select.
        await bo.app.waitForText(/^(Copied|Couldn’t copy\. Select the link and copy it yourself\.)$/, 10_000);
        const link = await boPage.getByRole("textbox", { name: "Invite link" }).inputValue();
        await bo.app.click({ role: "button", name: "Done", within: dialog });
        await expect.poll(() => bo.app.exists(dialog), { timeout: 10_000 }).toBe(false);
        return link;
      };
      const forAna = await invite(ANA, "Editor");
      expect(forAna).toMatch(/\/#\/settings\?invite=vlt_inv_[0-9a-f]+$/);
      await invite(KIM, "Viewer");

      // The open invites: Kim's revoked after confirming, Ana's stays.
      const open = { role: "list", name: "Open invites" } as const;
      await bo.app.waitFor({ role: "listitem", name: new RegExp(KIM), within: open }, 15_000);
      await bo.app.click({ role: "button", name: `Revoke the invite for ${KIM}`, within: open });
      await bo.app.click({ role: "button", name: "Revoke", within: { role: "group", name: `Revoke the invite for ${KIM}` } });
      await expect.poll(() => bo.app.exists({ role: "button", name: `Revoke the invite for ${KIM}` }), { timeout: 15_000 }).toBe(false);
      expect(await bo.app.exists({ role: "button", name: `Revoke the invite for ${ANA}` })).toBe(true);
      const boToken = await person(server, BO, "e2e check", false);
      const listed = await api<{ invites: { email: string; role: string }[] }>(server, "GET", `/vaults/${vaultId}/invites`, boToken);
      expect(listed.invites.map((i) => [i.email, i.role])).toEqual([[ANA, "editor"]]);

      // Ana's own browser opens the link: she creates her account from it, joins, and opens the
      // vault from the server. The link names the server's public address; her browser reaches
      // the same server through the journey's proxy, so its route is opened there.
      const ana = await launch({ origin: server.appUrl });
      const route = forAna.slice(forAna.indexOf("#"));
      await ana.app.evaluate<null>(`location.hash = ${JSON.stringify(route)}; return null;`);
      const join = { role: "dialog", name: "Join a shared vault" } as const;
      await ana.app.waitFor(join, 15_000);
      await ana.app.click({ role: "button", name: "Sign in", within: join });
      await signInDialog(ana.app, server, ANA, "Create account");
      await ana.app.click({ role: "button", name: "Join vault", within: join });
      await ana.app.waitForText(/^You’ve joined /, 15_000);
      await ana.app.click({ role: "button", name: "Close", within: join });
      await openFromServer(ana.app);
      // Bo's note is in it.
      await openNoteAtEnd(ana.app, "Plan");
      expect(server.errorLines()).toEqual([]);
    } finally {
      await server.stop();
    }
  });
});
