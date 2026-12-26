// SPDX-License-Identifier: AGPL-3.0-or-later
// A new `#Name` captured in a vault that syncs (R-3.6.18, R-3.7.15; the product owner's report of
// 2026-12-26 from an iPhone, docs/proposals/open-vaults-and-unknown-projects.md): in the web app
// served by a real `allmend-server` on a real store (SeaweedFS in a container, E5), at a phone's
// width, a vault kept in the browser is uploaded, then a task captured with `#projectname` asks
// "Create project “projectname”?", makes it, and files the task there; the server's files say the
// same, and the Inbox keeps nothing. A task captured with a new `#Name` answered Don't add a
// project goes to the Inbox without it, and editing that task's title to add a new `#Name`
// answered Create project makes it and files the task there (owner, 2026-12-26: "I tried both";
// docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md).
// The server logs no error (E9).
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test captureNewProject --project=web-chromium --project=web-webkit`.
import { expect, test } from "./fixtures";
import { BO, signUpAndUpload, webJourneyServers } from "./syncJourneys";
import { person, serverFile } from "./syncServer";

test.describe("capture: a new #project in a vault that syncs", () => {
  const serverFor = webJourneyServers();

  test("captured at a phone's width, the project is made and the task filed in it, also on the server; No and a title edit ask too", async ({ launch }, testInfo) => {
    const server = await serverFor(testInfo, 240_000);
    try {
      const launched = await launch({ files: {}, origin: server.appUrl });
      const vaultId = await signUpAndUpload(launched, server);
      const { app } = launched;
      // An iPhone 16 Pro Max's width, in the phone layout (R-3.6.171).
      await app.resize(440, 956);
      await app.evaluate<null>('location.hash = "#/inbox"; return null;');
      // The phone bar is there and the sidebar has slid away (its own Capture with it).
      await app.waitFor({ role: "navigation", name: "Main places" });
      await expect.poll(() => app.evaluate<string>('return getComputedStyle(document.getElementById("sidebar")).visibility;'), { timeout: 5_000 }).toBe("hidden");
      await app.click({ role: "button", name: "Capture" });
      await app.type({ role: "combobox", name: "Task" }, "Buy milk #projectname");
      await app.waitForText("New project: projectname");
      await app.press("Enter");
      // Its name and where it goes: as typed, at the top level, as offered first.
      await app.waitForText("Create project “projectname”?");
      await app.click({ role: "button", name: "Create project" });
      await app.waitForText("Project “projectname” created.");

      // On the server: the project's note holds the task, the Inbox doesn't.
      const token = await person(server, BO, "e2e", false);
      await expect
        .poll(async () => serverFile(server, token, vaultId, "projectname/index.md"), { timeout: 30_000, intervals: [500] })
        .toMatch(/^- \[ \] Buy milk\b/m);
      expect((await serverFile(server, token, vaultId, "Inbox.md")) ?? "").not.toContain("Buy milk");

      // No: the task is saved without the project, in the Inbox, and no project is made.
      await app.click({ role: "button", name: "Capture" });
      await app.type({ role: "combobox", name: "Task" }, "Buy bread #nothere");
      await app.waitForText("New project: nothere");
      await app.press("Enter");
      await app.waitForText("Create project “nothere”?");
      await app.click({ role: "button", name: "Don’t add a project" });
      await app.waitForText("Added to Inbox.");
      await expect
        .poll(async () => (await serverFile(server, token, vaultId, "Inbox.md")) ?? "", { timeout: 30_000, intervals: [500] })
        .toMatch(/^- \[ \] Buy bread\b/m);
      expect(await serverFile(server, token, vaultId, "Inbox.md")).not.toContain("nothere");
      expect(await serverFile(server, token, vaultId, "nothere/index.md")).toBeNull();

      // A title edited in place with a new #Name asks too; Yes makes it and files the task there.
      // A tap on the title's words edits it, as on a phone (R-3.6.13); the row's actions lie over
      // the rest of it at this width.
      const at = await app.evaluate<{ x: number; y: number }>(
        'const t = [...document.querySelectorAll("[role=treeitem] .task__title-text")].find((e) => e.textContent === "Buy bread"); const r = t.getBoundingClientRect(); return { x: r.left + 8, y: r.top + r.height / 2 };',
      );
      await app.clickAt(at.x, at.y);
      await app.waitFor({ role: "combobox", name: "Task title" });
      await app.press("End");
      await app.type({ role: "combobox", name: "Task title" }, " #Groceries");
      await app.press("Enter");
      await app.waitForText("Create project “Groceries”?");
      await app.click({ role: "button", name: "Create project" });
      await expect
        .poll(async () => (await serverFile(server, token, vaultId, "Groceries/index.md")) ?? "", { timeout: 30_000, intervals: [500] })
        .toMatch(/^- \[ \] Buy bread\b/m);
      expect(await serverFile(server, token, vaultId, "Groceries/index.md")).not.toContain("#Groceries");
      await expect.poll(async () => (await serverFile(server, token, vaultId, "Inbox.md")) ?? "", { timeout: 30_000, intervals: [500] }).not.toContain("Buy bread");
      expect(server.errorLines()).toEqual([]);
    } finally {
      await server.stop();
    }
  });
});
