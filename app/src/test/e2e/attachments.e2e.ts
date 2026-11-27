// Attachments through the real core (R-3.6.36 to R-3.6.38): a pasted image shows inline and is
// still there after a reload; a dropped PDF shows its first page and opens in the viewer.
import { MOD, openNoteAtEnd } from "./app";
import { expect, test } from "./fixtures";
import { plainPdf } from "../fixtures/pdfs";

/** A 2 × 2 red PNG. */
const PNG_BASE64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR4nGP4z8AARAwQCgAf7gP9i18U1AAAAABJRU5ErkJggg==";

/**
 * A script that hands the editor a file the way the browser does on paste or drop: a real
 * DataTransfer with a File, dispatched on the editor's content (inside its shadow root).
 */
function deliver(kind: "paste" | "drop", base64: string, name: string, type: string): string {
  return `
    const bytes = Uint8Array.from(atob(${JSON.stringify(base64)}), (c) => c.charCodeAt(0));
    const transfer = new DataTransfer();
    transfer.items.add(new File([bytes], ${JSON.stringify(name)}, { type: ${JSON.stringify(type)} }));
    const content = document.querySelector(".note__editor").shadowRoot.querySelector(".cm-content");
    const box = content.getBoundingClientRect();
    const event = ${
      kind === "paste"
        ? `new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true, cancelable: true })`
        : `new DragEvent("drop", { dataTransfer: transfer, clientX: box.left + 4, clientY: box.top + 4, bubbles: true, cancelable: true })`
    };
    content.dispatchEvent(event);
    return true;
  `;
}

test("R-3.6.36, R-3.6.38: paste an image, see it inline, reload, still there", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Landing page");
  await app.press("Enter");
  // A pasted screenshot comes as `image.png`: it gets a dated name.
  await app.evaluate(deliver("paste", PNG_BASE64, "image.png", "image/png"));
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toMatch(/!\[\[attachments\/Pasted image [^\]]+\.png\]\]/);
  // Off the line, the embed is the image.
  await app.press(`${MOD}+Home`);
  await app.waitFor({ role: "img", name: /^Pasted image .+\.png$/ });
  await app.reload();
  await app.click({ role: "link", name: "Notes" });
  await app.click({ role: "treeitem", name: "Landing page" });
  await app.waitFor({ role: "img", name: /^Pasted image .+\.png$/ });
});

test("R-3.6.37, R-3.6.38: drop a PDF, see its first page, open the viewer", async ({ launch }) => {
  const { app, vault } = await launch();
  await openNoteAtEnd(app, "Meeting notes");
  await app.press(`${MOD}+Home`);
  await app.evaluate(deliver("drop", Buffer.from(plainPdf(2)).toString("base64"), "agenda.pdf", "application/pdf"));
  await expect.poll(() => vault.read("Meeting notes.md"), { timeout: 10_000 }).toContain("![[attachments/agenda.pdf]]");
  await app.press(`${MOD}+End`);
  await app.waitFor({ role: "img", name: "Page 1 of 2" });
  await app.waitForText("2 pages");
  await app.click({ role: "button", name: "Open agenda.pdf" });
  await app.waitFor({ role: "dialog", name: "agenda.pdf" });
  await app.waitFor({ role: "img", name: "Page 2 of 2" });
  expect(await app.exists({ role: "button", name: app.kind === "desktop" ? "Open in system viewer" : "Download" })).toBe(true);
  await app.click({ role: "button", name: "Close" });
  expect(await app.exists({ role: "dialog", name: "agenda.pdf" })).toBe(false);
});
