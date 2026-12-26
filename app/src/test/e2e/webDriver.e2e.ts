// SPDX-License-Identifier: AGPL-3.0-or-later
// The web journeys' driver (./drivers.ts `webApp`) against pages of its own, in a real browser.
// Regression (2026-12-26, the open-vaults batch): `waitForText` waited for the first match to
// show, and a hidden copy of the text earlier in the page (the print view prepared ahead when
// Ctrl or Cmd is pressed, R-3.6.52) never does, while the note editor's own text, in a shadow
// root, was on screen. It waits for some visible match, as its contract says (./app.ts).
import { webApp } from "./drivers";
import { expect, test } from "./fixtures";

test.describe("the web driver's waitForText", () => {
  test("finds a visible match in a shadow root past a hidden copy, and fails when only hidden ones are there", async ({ page }, testInfo) => {
    test.skip(!testInfo.project.name.startsWith("web-"), "the web driver; the desktop's has drivers.test.ts");
    await page.setContent(`
      <div style="display: none"><span>Priority: Medium</span></div>
      <div id="host"></div>
      <script>
        document.getElementById("host").attachShadow({ mode: "open" }).innerHTML = "<span>Priority: Medium</span><span hidden>Only hidden</span>";
      </script>`);
    const app = webApp(page);
    await app.waitForText("Priority: Medium", 2_000);
    await expect(app.waitForText("Only hidden", 500)).rejects.toThrow(/Timeout/);
  });
});
