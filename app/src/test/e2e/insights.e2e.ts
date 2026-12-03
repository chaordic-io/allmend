// SPDX-License-Identifier: AGPL-3.0-or-later
// Insights through the real core (docs/proposals/insights.md steps 2 and 3): the local graph
// beside a note, laid out in its worker under the content security policy (R-3.6.125,
// R-3.6.126); the Insights page's global graph, note health, task stats and people and agents
// (R-3.6.127 to R-3.6.130); and a `stats` block drawn in a note (R-3.1.85, R-3.6.131).
import { openNote, shot, showTasks } from "./app";
import { expect, test } from "./fixtures";

const PROJECT = "Website relaunch";

/** How many of the local graph's nodes the layout has placed. */
const PLACED = "return document.querySelectorAll('.graph-svg .graph-node[transform]').length;";

/** Whether the global graph's canvas has anything drawn on it. */
const CANVAS_DRAWN = `
  const canvas = document.querySelector(".graph-canvas__drawing");
  const context = canvas && canvas.getContext("2d");
  if (!context) return false;
  const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
  for (let i = 3; i < pixels.length; i += 4) if (pixels[i] !== 0) return true;
  return false;
`;

/** The focused element's accessible name, as the local graph's nodes carry it. */
const FOCUSED = "return document.activeElement ? document.activeElement.getAttribute('aria-label') || '' : '';";

/** Opens the details summary under `selector` (a summary has no role a journey can name). */
const openDetails = (selector: string) => `document.querySelector(${JSON.stringify(`${selector} summary`)}).click(); return true;`;


test("R-3.6.125, R-3.6.126: the local graph draws a note's links, laid out in its worker, and opens a neighbour", async ({ launch }, testInfo) => {
  const { app, consoleErrors } = await launch();
  await openNote(app, "Landing page");
  // The project links here from one of its tasks.
  const here = { role: "group", name: "Links of Landing page" } as const;
  await app.waitFor({ role: "link", name: /^Landing page, 1 link in$/, within: here }, 15_000);
  // By keyboard (R-3.6.125): the drawing's one tab stop is the note; an arrow moves to the
  // project's node (the only other one, in some direction), and Enter opens it.
  await app.evaluate<boolean>("document.querySelector('.graph-svg .graph-node[tabindex=\"0\"]').focus(); return true;");
  for (const key of ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"]) {
    if ((await app.evaluate<string>(FOCUSED)).startsWith(PROJECT)) break;
    await app.press(key);
  }
  expect(await app.evaluate<string>(FOCUSED)).toMatch(/^Website relaunch, /);
  await app.press("Enter");
  await app.waitFor({ role: "textbox", name: `Text of ${PROJECT}` }, 15_000);
  const graph = { role: "group", name: `Links of ${PROJECT}` } as const;
  await app.waitFor({ role: "link", name: /^Landing page, /, within: graph }, 15_000);
  // Its tasks are small nodes; a done one is named so.
  await app.waitFor({ role: "link", name: "Done task: Book photographer", within: graph });
  // Every node placed by the layout (the worker answered).
  await expect.poll(() => app.evaluate<number>(PLACED), { timeout: 15_000 }).toBeGreaterThanOrEqual(4);
  await app.evaluate<boolean>(openDetails(".local-graph__list"));
  await app.waitForText("Linked from this note");
  // The worker loaded from the app's own files: nothing refused (read before the screenshot,
  // whose WebKit style the policy refuses).
  expect(consoleErrors).toEqual([]);
  await shot(app, testInfo, "local graph");
});

test("R-3.6.127, R-3.6.128: the Insights page draws the vault's graph and lists its broken links", async ({ launch }, testInfo) => {
  const { app, consoleErrors } = await launch();
  await app.click({ role: "link", name: "Insights" });
  await app.waitFor({ role: "heading", name: "Insights" });
  await app.waitFor({ role: "img", name: /^Link graph\. \d+ notes?/ }, 15_000);
  await expect.poll(() => app.evaluate<boolean>(CANVAS_DRAWN), { timeout: 15_000 }).toBe(true);
  await app.evaluate<boolean>(openDetails(".insights__list"));
  await app.waitFor({ role: "link", name: "Landing page" });
  expect(consoleErrors).toEqual([]);
  await shot(app, testInfo, "global graph");
  // The project's link to a note that doesn't exist is broken; it opens at its line.
  const tabs = { role: "navigation", name: "Insights" } as const;
  await app.click({ role: "link", name: "Notes", within: tabs });
  const broken = { role: "region", name: /^Broken links/ } as const;
  await app.waitFor({ role: "link", name: PROJECT, within: broken }, 15_000);
  await app.waitForText("Q1 review on line 7");
  await shot(app, testInfo, "note health");
  await app.click({ role: "link", name: PROJECT, within: broken });
  await expect.poll(() => app.hash()).toMatch(/^#\/notes\/projects\/Website%20relaunch\/index\.md\?line=7/);
});

test("R-3.6.129, R-3.6.130: task stats and what the app did, by day", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  // One change through the app, so the people and agents tab has a row.
  await showTasks(app);
  await app.click({ role: "link", name: "Inbox" });
  await app.click({ role: "checkbox", name: "Complete “Buy a birthday present for Mia”" });
  await expect.poll(() => vault.read("Inbox.md")).toMatch(/^- \[x\] Buy a birthday present for Mia/m);
  await app.click({ role: "link", name: "Insights" });
  const tabs = { role: "navigation", name: "Insights" } as const;
  await app.click({ role: "link", name: "Tasks", within: tabs });
  await app.waitForText("Done in the last 28 days", 15_000);
  await app.waitFor({ role: "img", name: /^Tasks done per day: [1-9]\d* in total/ }, 15_000);
  await shot(app, testInfo, "task stats");
  await app.click({ role: "link", name: "People and agents", within: tabs });
  await app.waitFor({ role: "img", name: /^Changes per day: [1-9]\d* in total/ }, 15_000);
  await app.waitFor({ role: "combobox", name: "Who" });
  await shot(app, testInfo, "people and agents");
});

test("R-3.1.85, R-3.6.131: a stats block draws its numbers in the note, and says what it can't read", async ({ launch }, testInfo) => {
  const { app, vault } = await launch();
  await vault.write("Dashboard.md", "# Dashboard\n\n```stats\nshow: notes\n```\n\n```stats\nshow: tasks\ndays: 7\n```\n\n```stats\ncolour: red\n```\n");
  await openNote(app, "Dashboard");
  await app.waitForText("Broken links", 15_000);
  await app.waitFor({ role: "img", name: /^Tasks done per day: \d+ in total/ }, 15_000);
  await app.waitForText("This stats block can’t be shown: “colour” on line 13 isn’t a setting it knows.");
  await shot(app, testInfo, "stats blocks");
  // Read-only: the file is as written.
  expect(await vault.read("Dashboard.md")).toContain("```stats\nshow: notes\n```");
});
