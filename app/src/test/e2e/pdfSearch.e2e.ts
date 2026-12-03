// SPDX-License-Identifier: AGPL-3.0-or-later
// PDF text in search through the real core (R-3.2.48, R-3.6.55, R-3.6.63, R-3.6.135;
// docs/proposals/pdf-search.md §5): a PDF written beside the notes is read in the background (the
// desktop app's helper process, the web build's worker), its page is found by search, the hit
// opens the PDF at that page, and Settings → Search says it was read.
import { expect, test } from "./fixtures";
import { textPdf } from "../fixtures/pdfs";

test("R-3.2.48: a word on page 3 of a PDF is found, and the hit opens the PDF at page 3", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.writeBytes("Docs/contract.pdf", Buffer.from(textPdf(["Page one of the contract", "Page two of the contract", "Page three: the zebra crossing clause"])).toString("base64"));
  await app.waitFor({ role: "heading", name: "Today" });
  // The search is opened once, at once: the PDF is read in the background, and the open page
  // takes in its pages as it is read (R-3.2.48 "searchable as each one is read", R-3.6.55).
  await app.evaluate<null>('location.hash = "#/search?q=zebra"; return null;');
  await app.waitFor({ role: "region", name: "Files" }, 60_000);
  await app.waitForText(/Page three: the zebra crossing clause/);
  await app.click({ role: "link", name: /contract\.pdf/ });
  await expect.poll(() => app.hash()).toBe("#/notes/Docs/contract.pdf?page=3");
  await app.waitFor({ role: "heading", name: "contract.pdf" });
  await app.waitFor({ role: "img", name: "Page 3 of 3" });
  // The view scrolled to page 3: its top is in the upper half of the window (pages 1 and 2 are
  // each taller than the window at this width, so it is not there unscrolled).
  await expect
    .poll(() =>
      app.evaluate<boolean>(
        `const page = document.querySelector('[data-page="3"]');
        if (!page) return false;
        const top = page.getBoundingClientRect().top;
        return top >= -2 && top < window.innerHeight / 2;`,
      ),
    )
    .toBe(true);
  // Settings → Search: the one PDF is read.
  await app.evaluate<null>('location.hash = "#/settings"; return null;');
  await app.waitFor({ role: "region", name: "Search" });
  await app.waitForText(/The one PDF is read\./);
});
