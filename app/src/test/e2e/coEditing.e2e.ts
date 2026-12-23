// SPDX-License-Identifier: AGPL-3.0-or-later
// Live co-editing on the web (docs/proposals/app-sync.md §3.15 and §5 "E2e", journey 14 of step
// 14; R-3.6.176 to R-3.6.178, R-3.9.15 to R-3.9.18), in Chromium and WebKit: two browsers, Bo's
// and Ana's, each the production web build served by a real `allmend-server` on a real store
// (SeaweedFS in a container, E5) and signed in as its person. Both open the same note: each sees
// the other has it open and that they edit it live, what each types shows in the other's editor,
// an agent's change on the server comes into both as they type, and the file on the server ends
// with all of it. The server logs no error (E9).
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test coEditing --project=web-chromium --project=web-webkit`.
import type { Page } from "@playwright/test";
import { openNoteAtEnd, type AppDriver } from "./app";
import { expect, test, type Launched } from "./fixtures";
import { BO, openFromServer, openSignIn, settings, signInDialog, signUpAndUpload, WEB_DIR } from "./syncJourneys";
import { agentToken, mcpSession, person, serverFile, share, startServer, startStore, type Store } from "./syncServer";

const ANA = "ana@example.org";
const PLAN = "# Plan\n\n- [ ] Book the room for Friday\n";

function pageOf(launched: Launched): Page {
  if (launched.page === undefined) throw new Error("a web journey has a page");
  return launched.page;
}

/**
 * The text in the page's note editor, its lines without the others' cursors and names (the
 * editor's content is in a shadow root, which locators enter).
 */
function editorText(page: Page): Promise<string> {
  return page
    .locator(".cm-content")
    .first()
    .evaluate((content) => {
      const copy = content.cloneNode(true) as HTMLElement;
      for (const caret of copy.querySelectorAll(".cm-liveCaret")) caret.remove();
      return Array.from(copy.querySelectorAll(".cm-line"), (line) => line.textContent).join("\n");
    });
}

/** The line under the note's title that says who else has it open (R-3.6.178). */
function liveLine(page: Page): Promise<string | null> {
  return page.evaluate(() => document.querySelector(".note__live")?.textContent ?? null);
}

/** Ana, a member, signs in in her own browser and opens the vault from the server (R-3.12.12). */
async function anaOpens(app: AppDriver, server: Parameters<typeof openSignIn>[1]): Promise<void> {
  await settings(app);
  await openSignIn(app, server);
  await signInDialog(app, server, ANA, "Sign in");
  await app.waitForText(`Signed in as ${ANA}`, 15_000);
  await openFromServer(app);
}

test.describe("app-sync step 14: live co-editing in two browsers", () => {
  let store: Promise<Store> | null = null;
  test.afterAll(async () => {
    if (store !== null) (await store).stop();
  });

  test("two people edit one note live, an agent's change comes in, and the server's file has everything", async ({ launch }, testInfo) => {
    test.skip(!testInfo.project.name.startsWith("web-"), "the web app's journey");
    test.setTimeout(300_000);
    const server = await startServer(await (store ??= startStore()), `e2e-${String(Date.now())}`, { webDir: WEB_DIR, tls: true });
    try {
      // Bo uploads his vault and invites Ana as an editor.
      const bo = await launch({ files: { "Plan.md": PLAN }, origin: server.appUrl });
      const vaultId = await signUpAndUpload(bo, server);
      const boToken = await person(server, BO, "e2e", false);
      const anaToken = await person(server, ANA, "e2e");
      await share(server, vaultId, boToken, ANA, anaToken);
      // Ana's own browser: she signs in and opens the vault from the server.
      const ana = await launch({ origin: server.appUrl });
      await anaOpens(ana.app, server);
      const boPage = pageOf(bo);
      const anaPage = pageOf(ana);

      // Both open the plan: each sees the other, and that they edit it live.
      await openNoteAtEnd(bo.app, "Plan");
      await openNoteAtEnd(ana.app, "Plan");
      await expect.poll(() => liveLine(boPage), { timeout: 30_000 }).toBe("Editing live with ana");
      await expect.poll(() => liveLine(anaPage), { timeout: 30_000 }).toBe("Editing live with bo");

      // What each types shows in the other's editor: Ana at the end of the task's line, Bo on the
      // note's last, empty line.
      await ana.app.press("ArrowUp");
      await ana.app.press("End");
      await ana.app.type({ role: "textbox", name: "Text of Plan" }, " in the morning");
      await expect.poll(() => editorText(boPage), { timeout: 10_000 }).toContain("Friday in the morning");
      await bo.app.type({ role: "textbox", name: "Text of Plan" }, "- [ ] Order lunch");
      await expect.poll(() => editorText(anaPage), { timeout: 10_000 }).toContain("Order lunch");

      // An agent adds a task to the note on the server while both have it open: it comes into both.
      const scout = await mcpSession(server, await agentToken(server, vaultId, anaToken, "scout"));
      expect((await scout.call("create_task", { text: "Send the invites", note: "Plan.md" })).failed).toBe(false);
      await expect.poll(() => editorText(boPage), { timeout: 30_000 }).toContain("Send the invites");
      await expect.poll(() => editorText(anaPage), { timeout: 30_000 }).toContain("Send the invites");

      // The server's file ends with all of it, each line whole: the agent's task never runs on
      // after what Bo typed at the same place (the bridge puts the file's lines first).
      const all = (text: string | null) => [/Friday in the morning$/m, /^- \[ \] Order lunch$/m, /^- \[ \] Send the invites\b/m].every((line) => text !== null && line.test(text));
      await expect.poll(async () => all(await serverFile(server, boToken, vaultId, "Plan.md")), { timeout: 30_000, intervals: [500] }).toBe(true);

      // Ana leaves the note: Bo's line says nobody else has it open.
      await ana.app.evaluate<null>('location.hash = "#/today"; return null;');
      await expect.poll(() => liveLine(boPage), { timeout: 30_000 }).toBeNull();
      expect(server.errorLines()).toEqual([]);
    } finally {
      await server.stop();
    }
  });
});
