// Attachments through the real core (R-3.6.36 to R-3.6.38): a pasted image shows inline and is
// still there after a reload; a dropped PDF shows its first page and opens in the viewer.
import { MOD, openNoteAtEnd, showNotes } from "./app";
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
  // After the reload the open note's address shows the Notes tab (R-3.6.1).
  await app.click({ role: "treeitem", name: "Landing page" });
  await app.waitFor({ role: "img", name: /^Pasted image .+\.png$/ });
});

/**
 * A script that stands in for the system's file dialog: when the app opens the picker (a click on
 * its file input), the input gets the file through a DataTransfer and fires `change`, as the
 * dialog does once a file is chosen. The native dialog itself can't be driven by WebDriver or
 * Playwright alike; everything from the button to the core is the app's own path.
 */
function pickOnNextDialog(base64: string, name: string, type: string): string {
  return `
    const bytes = Uint8Array.from(atob(${JSON.stringify(base64)}), (c) => c.charCodeAt(0));
    const original = HTMLInputElement.prototype.click;
    HTMLInputElement.prototype.click = function () {
      if (this.type !== "file") return original.call(this);
      HTMLInputElement.prototype.click = original;
      const transfer = new DataTransfer();
      transfer.items.add(new File([bytes], ${JSON.stringify(name)}, { type: ${JSON.stringify(type)} }));
      this.files = transfer.files;
      this.dispatchEvent(new Event("change", { bubbles: true }));
    };
    return true;
  `;
}

test("R-3.6.36, R-3.6.38: Attach file… picks a PNG, the image shows inline", async ({ launch }) => {
  const { app, vault } = await launch();
  // The note is opened and nothing else: the cursor is where the editor put it, as for the
  // product owner, who picked the file right after opening the note.
  await showNotes(app);
  await app.click({ role: "treeitem", name: "Landing page" });
  await app.waitFor({ role: "textbox", name: "Text of Landing page" });
  await app.evaluate(pickOnNextDialog(PNG_BASE64, "route map.png", "image/png"));
  await app.click({ role: "button", name: "Attach file…" });
  await expect.poll(() => vault.read("Landing page.md"), { timeout: 10_000 }).toContain("![[attachments/route map.png]]");
  // The link is on a line of its own and the cursor after it, so the image shows at once.
  await app.waitFor({ role: "img", name: "route map.png" });
  expect(await vault.read("Landing page.md")).toBe("# Landing page\n![[attachments/route map.png]]\n\nDesign notes for the new landing page.\n");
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

test("R-3.6.36: images written by hand or by an agent show inline, in every link form", async ({ launch }) => {
  const { app, vault } = await launch();
  // The note first, linking to files that aren't there yet; then the files, as an agent adds them.
  const note = [
      "# Trip",
      "",
      "![[attachments/full.png]]",
      "",
      "![[byname.png]]",
      "",
      "![[byname.png|A map of the route]]",
      "",
      "![Relative](../images/relative.png)",
      "",
      "![Encoded](../attachments/my%20pic.png)",
      "",
      "![[my pic.png]]",
      "",
      "![Remote](https://example.com/remote.png)",
      "",
      "End",
      "",
    ].join("\n");
  await vault.writeBytes("trips/Trip.md", Buffer.from(note).toString("base64"));
  for (const path of ["attachments/full.png", "attachments/byname.png", "images/relative.png", "attachments/my pic.png"]) await vault.writeBytes(path, PNG_BASE64);
  await showNotes(app);
  await app.click({ role: "treeitem", name: "trips" });
  await app.click({ role: "treeitem", name: "Trip" });
  for (const name of ["full.png", "byname.png", "A map of the route", "Relative", "Encoded", "my pic.png"]) await app.waitFor({ role: "img", name }, 15_000);
  // A remote image is not loaded on its own (R-3.6.36): a link to it, and the button that loads it.
  await app.waitFor({ role: "link", name: /example\.com/ });
  await app.waitFor({ role: "button", name: "Load image from example.com" });
  expect(await app.exists({ role: "img", name: "Remote" })).toBe(false);
  // A file an agent adds while the note is open shows once it is on disk.
  await vault.writeBytes("trips/Trip.md", Buffer.from(`${note}\n![[later.png]]\n\nLast\n`).toString("base64"));
  await vault.writeBytes("attachments/later.png", PNG_BASE64);
  await app.waitFor({ role: "img", name: "later.png" }, 15_000);
});
