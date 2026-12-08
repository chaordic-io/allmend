// SPDX-License-Identifier: AGPL-3.0-or-later
// Reorganising notes by drag (R-3.6.42, docs/proposals/reorganising-notes.md): a folder dragged
// onto another folder in the notes tree moves into it through the real core, the links to its
// notes rewritten (R-3.10.16), and Undo takes it back; a folder dropped into a folder of its own
// moves nothing. The drag is dispatched in the page as the browser fires it (dragstart, dragover,
// drop, dragend with one DataTransfer): neither WebDriver nor WebKitGTK drives an HTML drag with
// the mouse, and the attachments journey delivers its drop the same way.
import { showNotes, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

/** The tree row named `name`, in a page script. */
const ROW = `const row = (name) => [...document.querySelectorAll('[role="tree"] [role="treeitem"]')].find((r) => r.querySelector(".tree__name")?.textContent === name);`;

/** A page script that fires `type` on the row named `name` with the drag's one DataTransfer; returns the event. */
const FIRE = `
  ${ROW}
  const fire = (name, type) => {
    const element = row(name);
    if (element === undefined) throw new Error("no row " + name);
    const box = element.getBoundingClientRect();
    const event = new DragEvent(type, { dataTransfer: window.__drag, clientX: box.left + 8, clientY: box.top + 4, bubbles: true, cancelable: true });
    element.dispatchEvent(event);
    return event;
  };
`;

/**
 * Drags the tree row named `from` onto the row named `onto` and drops it there, as the browser
 * does: the drag starts in one task and moves over the target in later ones, as a hand does (the
 * tree learns what is dragged when React has handled the drag's start). Resolves to whether the
 * target showed it takes the drop (its highlight, R-3.6.42) before the drop. (A DataTransfer made
 * by a script keeps the drop effect "none" whatever the page sets, so the highlight is what the
 * journey can see; the component tests pin the drop effect.)
 */
async function dragRow(app: AppDriver, from: string, onto: string): Promise<boolean> {
  await app.evaluate(`${FIRE} window.__drag = new DataTransfer(); fire(${JSON.stringify(from)}, "dragstart"); return true;`);
  await app.evaluate(`${FIRE} fire(${JSON.stringify(onto)}, "dragenter"); fire(${JSON.stringify(onto)}, "dragover"); return true;`);
  const highlighted = await app.evaluate<boolean>(`${ROW} return row(${JSON.stringify(onto)}).classList.contains("tree__row--drop");`);
  await app.evaluate(`${FIRE} fire(${JSON.stringify(onto)}, "drop"); fire(${JSON.stringify(from)}, "dragend"); window.__drag = undefined; return true;`);
  return highlighted;
}

test("R-3.6.42: a folder dragged onto another folder moves into it, its links follow, and Undo takes it back", async ({ launch }) => {
  const { app, vault } = await launch();
  await vault.write("Clients/Northwind.md", "# Northwind\n\nThe contract.\n");
  await vault.write("Archive/Old.md", "# Old\n");
  await vault.write("Plans.md", "# Plans\n\nSee [[Clients/Northwind]].\n");
  await showNotes(app);
  // The web client takes in outside changes every few seconds (R-3.12.2).
  await app.waitFor({ role: "treeitem", name: "Clients" }, 15_000);
  await app.waitFor({ role: "treeitem", name: "Archive" }, 15_000);

  // Into itself: nothing moves.
  expect(await dragRow(app, "Clients", "Clients")).toBe(false);
  expect(await vault.readIfThere("Clients/Northwind.md")).toBe("# Northwind\n\nThe contract.\n");

  expect(await dragRow(app, "Clients", "Archive")).toBe(true);
  await app.waitForText("Moved “Clients” to Archive");
  await expect.poll(() => vault.readIfThere("Archive/Clients/Northwind.md"), { timeout: 10_000 }).toBe("# Northwind\n\nThe contract.\n");
  expect(await vault.readIfThere("Clients/Northwind.md")).toBeNull();
  await expect.poll(() => vault.read("Plans.md"), { timeout: 10_000 }).toBe("# Plans\n\nSee [[Archive/Clients/Northwind]].\n");

  await app.click({ role: "button", name: "Undo" });
  await expect.poll(() => vault.readIfThere("Clients/Northwind.md"), { timeout: 10_000 }).toBe("# Northwind\n\nThe contract.\n");
  await expect.poll(() => vault.read("Plans.md"), { timeout: 10_000 }).toBe("# Plans\n\nSee [[Clients/Northwind]].\n");
  await app.waitFor({ role: "treeitem", name: "Clients" });
});
