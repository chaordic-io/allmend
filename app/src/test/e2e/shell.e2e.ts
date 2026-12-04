// SPDX-License-Identifier: AGPL-3.0-or-later
// Journeys that need only the shell: launch, navigation, the palette, shortcuts and the UI
// language. They run against every target.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { LOCALES } from "../../i18n/locales";
import { MOD, showNotes, type AppDriver } from "./app";
import { expect, test } from "./fixtures";

// The Tasks tab's places, the two tabs, and Changes below them (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
test("R-3.6.1: the app launches with the sidebar's Tasks tab", async ({ launch }) => {
  const { app } = await launch();
  for (const name of ["Capture", "Inbox", "Today", "Upcoming", "Views", "Projects", "Changes"]) {
    expect(await app.exists({ role: name === "Capture" ? "button" : "link", name: new RegExp(`^${name}`) })).toBe(true);
  }
  expect(await app.exists({ role: "tab", name: "Tasks" })).toBe(true);
  expect(await app.exists({ role: "tab", name: "Notes" })).toBe(true);
  expect(await app.waitFor({ role: "heading", name: "Today" })).toBe("Today");
});

test("R-3.6.1, R-3.6.3: Mod+2 shows the notes tree, Mod+1 the task places", async ({ launch }) => {
  const { app } = await launch();
  await app.waitFor({ role: "heading", name: "Today" });
  await app.press(`${MOD}+2`);
  await app.waitFor({ role: "tree", name: "Notes" });
  expect(await app.exists({ role: "link", name: "Inbox" })).toBe(false);
  await app.press(`${MOD}+1`);
  await app.waitFor({ role: "link", name: "Inbox" });
});

test("R-3.6.1: the sidebar navigates by address", async ({ launch }) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Inbox" });
  await app.waitFor({ role: "heading", name: "Inbox" });
  expect(await app.hash()).toBe("#/inbox");
  await app.click({ role: "link", name: /^Changes/ });
  await app.waitFor({ role: "heading", name: "Changes" });
  await app.click({ role: "link", name: "Settings" });
  await app.waitFor({ role: "heading", name: "Settings" });
  expect(await app.hash()).toBe("#/settings");
});

/**
 * Right-clicks the first element `selector` finds whose text is `text` (in the page, as the mouse's
 * `contextmenu` arrives); true when something prevented the web view's own menu.
 */
async function rightClick(app: AppDriver, selector: string, text: string | null): Promise<boolean> {
  return app.evaluate<boolean>(
    `var text = ${JSON.stringify(text)};
     var el = Array.prototype.find.call(document.querySelectorAll(${JSON.stringify(selector)}), function (e) { return text === null || e.textContent.trim() === text; });
     var r = el.getBoundingClientRect();
     var event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, button: 2, clientX: r.left + 4, clientY: r.top + 4 });
     el.dispatchEvent(event);
     return event.defaultPrevented;`,
  );
}

// docs/decisions/2026-12-03-right-click-opens-the-app-s-own-menus-never-the-web-view-s.md
test("R-3.6.148: right-click on a sidebar place opens the app's menu, never the web view's", async ({ launch }) => {
  const { app } = await launch();
  await app.waitFor({ role: "heading", name: "Today" });
  expect(await rightClick(app, "#sidebar a", "Upcoming")).toBe(true);
  await app.waitFor({ role: "menu", name: "Actions for Upcoming" });
  for (const item of ["Open", "Open in new tab", "Open to the side"]) expect(await app.exists({ role: "menuitem", name: item })).toBe(true);
  await app.click({ role: "menuitem", name: "Open in new tab" });
  await app.waitFor({ role: "tab", name: "Upcoming" });
  // A heading: nothing of ours, and the web view's menu held back too.
  expect(await rightClick(app, "main h1", null)).toBe(true);
  expect(await app.exists({ role: "menu", name: /^Actions for/ })).toBe(false);
  // Text being edited keeps the system's menu (spelling, paste).
  await app.press(`${MOD}+k`);
  await app.waitFor({ role: "dialog", name: "Search or type a command" });
  expect(await rightClick(app, "[role=dialog] input", null)).toBe(false);
});

// The one field, "Search or type a command" (docs/decisions/2026-11-29-one-search-field-for-search-quick-open-and-commands-the-note.md).
test("R-3.6.3: the one field opens with Mod-K; a leading > lists commands only and Enter runs one", async ({ launch }) => {
  const { app } = await launch();
  await app.press(`${MOD}+k`);
  await app.waitFor({ role: "dialog", name: "Search or type a command" });
  await app.type({ role: "combobox", name: "Search or type a command" }, ">upcom");
  await app.waitFor({ role: "option", name: "Upcoming" });
  expect(await app.exists({ role: "option", name: /^Search everywhere/ })).toBe(false);
  await app.press("Enter");
  await app.waitFor({ role: "heading", name: "Upcoming" });
  expect(await app.exists({ role: "dialog", name: "Search or type a command" })).toBe(false);
});

test("R-3.6.41: the notes tree filters by typing on a row, and from the filter icon", async ({ launch }) => {
  const { app } = await launch();
  await showNotes(app);
  await app.waitFor({ role: "treeitem", name: "Inbox" });
  expect(await app.exists({ role: "searchbox", name: "Filter notes" })).toBe(false);
  // Task lists are trees too (R-3.6.67), so every query names the sidebar's notes tree.
  await app.evaluate<null>("document.querySelector('#sidebar [role=tree] [role=treeitem][tabindex=\"0\"]').focus(); return null;");
  await app.press("l");
  await app.press("a");
  await app.press("n");
  // The "Filtering: …" chip, its field holding what was typed.
  await app.waitFor({ role: "searchbox", name: "Filter notes" });
  await expect.poll(() => app.evaluate<string>("return document.querySelector('.filter-chip input').value;")).toBe("lan");
  await expect.poll(() => app.evaluate<number>("return document.querySelectorAll('#sidebar [role=tree] [role=treeitem]').length;")).toBe(1);
  await app.waitFor({ role: "treeitem", name: "Landing page" });
  await app.press("Escape");
  await app.waitFor({ role: "treeitem", name: "Inbox" });
  expect(await app.exists({ role: "searchbox", name: "Filter notes" })).toBe(false);
  // The icon beside the heading, for pointer users; the chip's clear button ends it.
  await app.click({ role: "button", name: "Filter notes" });
  await app.type({ role: "searchbox", name: "Filter notes" }, "meeting");
  await app.waitFor({ role: "treeitem", name: "Meeting notes" });
  expect(await app.exists({ role: "treeitem", name: "Inbox" })).toBe(false);
  await app.click({ role: "button", name: "Clear filter" });
  await app.waitFor({ role: "treeitem", name: "Inbox" });
});

test("R-3.6.3: q opens quick capture and Escape closes it", async ({ launch }) => {
  const { app } = await launch();
  await app.press("q");
  await app.waitFor({ role: "dialog", name: "Quick capture" });
  await app.press("Escape");
  await expect.poll(() => app.exists({ role: "dialog", name: "Quick capture" })).toBe(false);
});

test("R-3.6.5: the UI follows the system's language (German)", async ({ launch }) => {
  const { app } = await launch({ locale: "de-DE" });
  await app.waitFor({ role: "link", name: "Eingang" });
  // The shortcut is the one field's tooltip (R-3.6.1), not text on the page.
  expect(await app.evaluate<string>("return document.querySelector('.sidebar__palette').title;")).toBe("Strg+K");
  expect(await app.evaluate<string>("return document.documentElement.lang;")).toBe("de-DE");
});

test("R-3.6.5, R-3.6.25: German picked in Settings applies at once and is kept after a reload", async ({ launch }) => {
  const { app } = await launch();
  await app.click({ role: "link", name: "Settings" });
  await app.select({ role: "combobox", name: "Language" }, "Deutsch");
  await app.waitFor({ role: "link", name: "Eingang" });
  await app.waitFor({ role: "heading", name: "Sprache" });
  await app.reload();
  await app.waitFor({ role: "link", name: "Eingang" });
  await app.waitFor({ role: "link", name: "Heute" });
  expect(await app.evaluate<string>("return document.documentElement.lang;")).toBe("de-DE");
});

// docs/decisions/2026-12-04-colour-schemes-as-token-sets-meadow-the-default-and-a-refres.md (the schemes)
// docs/decisions/2026-12-04-lake-is-the-default-colour-scheme.md (Lake the default)
test("R-3.6.155, R-3.6.156: a colour scheme picked in Settings applies at once, follows the mode and is kept after a reload", async ({ launch }) => {
  const { app } = await launch();
  const css = (name: string) => `return getComputedStyle(document.documentElement).getPropertyValue("--${name}").trim();`;
  const looks = async () => ({
    scheme: await app.evaluate<string>("return document.documentElement.dataset.scheme;"),
    bg: await app.evaluate<string>(css("bg")),
    accent: await app.evaluate<string>(css("accent")),
    sidebar: await app.evaluate<string>('return getComputedStyle(document.querySelector("#sidebar")).backgroundColor;'),
    page: await app.evaluate<string>("return getComputedStyle(document.body).backgroundColor;"),
  });
  await app.waitFor({ role: "heading", name: "Today" });
  // The default: Lake (product owner 2026-12-04), with the sidebar on its own surface.
  const lake = await looks();
  expect(lake).toMatchObject({ scheme: "lake", accent: "#2152c4" });
  expect(lake.sidebar).not.toBe(lake.page);
  await app.click({ role: "link", name: "Settings" });
  // Appearance is below the fold of the Settings page, which scrolls inside the main pane; the
  // desktop's WebDriver clicks there without scrolling it into view, so the journey scrolls, as a user does.
  await app.waitFor({ role: "radio", name: "Heather" });
  await app.evaluate('document.querySelector(".schemes").scrollIntoView({ block: "center" }); return true;');
  await app.click({ role: "radio", name: "Heather" });
  await expect.poll(looks).toMatchObject({ scheme: "heather", bg: "#faf9fc", accent: "#6a3aa2" });
  await app.click({ role: "radio", name: "Dark" });
  await expect.poll(looks).toMatchObject({ scheme: "heather", bg: "#18151f", accent: "#c9a9f5" });
  await app.reload();
  await app.waitFor({ role: "heading", name: "Settings" });
  await expect.poll(looks).toMatchObject({ scheme: "heather", bg: "#18151f" });
});

test("R-3.6.5: Swiss Standard German names the key Ctrl", async ({ launch }) => {
  const { app } = await launch({ locale: "de-CH" });
  await app.waitFor({ role: "link", name: "Eingang" });
  // The shortcut is the one field's tooltip (R-3.6.1), not text on the page.
  expect(await app.evaluate<string>("return document.querySelector('.sidebar__palette').title;")).toBe("Ctrl+K");
  expect(await app.evaluate<string>("return document.documentElement.lang;")).toBe("de-CH");
});

// Regression (2026-11-29): below 768 px a click on the row below the selected one, or after the
// due-date dialog closed, was lost, as the rows moved between mousedown and mouseup
// (src/shell/tasks/pressHold.ts). Clicked with the mouse at a point, as a user does.
test("R-3.6.47: at 390 px a click on the next row lands on the first try, also after the due-date dialog closes", async ({ launch }, testInfo) => {
  // The desktop window's size is the driver's; the narrow rule is the same CSS in both.
  test.skip(testInfo.project.name === "desktop", "web only: a browser viewport at a phone's width");
  const { app } = await launch({ viewport: { width: 390, height: 844 } });
  await app.evaluate<null>('location.hash = "#/inbox"; return null;');
  await app.waitFor({ role: "tree", name: "Inbox" });
  await expect.poll(() => app.evaluate<number>("return document.querySelectorAll('.task-list [role=treeitem]').length;")).toBeGreaterThanOrEqual(3);
  /** The centre of row `i`'s title, and the row's title. */
  const titleAt = (i: number) =>
    app.evaluate<{ x: number; y: number; title: string }>(
      `const el = document.querySelectorAll('.task-list [role=treeitem]')[${String(i)}].querySelector('.task__title-text'); const r = el.getBoundingClientRect(); return { x: r.left + Math.min(20, r.width / 2), y: r.top + r.height / 2, title: el.textContent.trim() };`,
    );
  const selected = () => app.evaluate<number>("return [...document.querySelectorAll('.task-list [role=treeitem]')].findIndex((r) => r.getAttribute('aria-selected') === 'true');");
  // Row 0 selected, its actions on their own line.
  await app.evaluate<null>("document.querySelector('.task-list').focus(); return null;");
  expect(await selected()).toBe(0);
  // One click on row 1's title selects it and edits its title.
  const second = await titleAt(1);
  await app.clickAt(second.x, second.y);
  await app.waitFor({ role: "combobox", name: "Task title" });
  expect(await selected()).toBe(1);
  await app.press("Escape");
  await expect.poll(() => app.exists({ role: "combobox", name: "Task title" })).toBe(false);
  // Row 1's due-date dialog, opened from its button and closed: focus returns to the button.
  await app.click({ role: "button", name: `Due date of “${second.title}”` });
  await app.waitFor({ role: "dialog", name: /.+/ });
  await app.press("Escape");
  await expect.poll(() => app.exists({ role: "dialog", name: /.+/ })).toBe(false);
  // One click on row 2's title selects it and edits its title.
  const third = await titleAt(2);
  await app.clickAt(third.x, third.y);
  await app.waitFor({ role: "combobox", name: "Task title" });
  expect(await selected()).toBe(2);
});

// Regression (2026-11-30): at 390 px a note's title was squeezed beside its Attach and Source
// buttons to a few letters per line. Measured as laid out: the title keeps a width that fits whole
// words, and "Website relaunch" takes at most two lines.
test("R-3.6.1: at 390 px a note's title keeps whole words, with its buttons below it", async ({ launch }, testInfo) => {
  test.skip(testInfo.project.name === "desktop", "web only: a browser viewport at a phone's width");
  const { app } = await launch({ viewport: { width: 390, height: 844 } });
  await app.evaluate<null>('location.hash = "#/notes/projects/Website%20relaunch/index.md"; return null;');
  await app.waitFor({ role: "heading", name: "Website relaunch" });
  const title = await app.evaluate<{ width: number; lines: number }>(
    "const el = document.querySelector('.note__title'); const r = el.getBoundingClientRect(); return { width: r.width, lines: Math.round(r.height / parseFloat(getComputedStyle(el).lineHeight)) };",
  );
  expect(title.width).toBeGreaterThanOrEqual(180);
  expect(title.lines).toBeLessThanOrEqual(2);
});

test("R-3.12.7: a private window that keeps no files says private browsing isn't supported", async ({ launch }, testInfo) => {
  // Only WebKit refuses its own storage in a private window; Chromium's keeps files until it
  // closes, and the desktop app has no private windows.
  test.skip(testInfo.project.name !== "web-webkit", "WebKit only");
  const { app } = await launch({ privateWindow: true });
  await app.waitFor({ role: "heading", name: "Private windows aren’t supported" });
  expect(await app.exists({ role: "alert", name: /Open the app in a normal window/ })).toBe(true);
  expect(await app.exists({ role: "button", name: "Keep a vault in this browser" })).toBe(false);
});

// The fit the product owner's test build 1 broke (fi "Muistiinpanot" cut inside the word),
// measured as laid out: every locale at the narrowest sidebar, 220px. The sidebar's Projects
// filter it also measured is gone
// (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md). The
// CSS unit tests pin the declarations; this pins what a user sees.

/**
 * In the page: what of the sidebar's one field and tabs doesn't fit, as descriptions; none when
 * everything fits. A tab's label fits when it is shown whole (no ellipsis) on one line; the one
 * field's when it is shown whole on at most two.
 */
const OVERFLOWS = `
  const problems = [];
  const sidebar = document.getElementById("sidebar");
  // An element's content box, inside its border and padding: where its children must stay.
  const content = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return { left: r.left + parseFloat(s.borderLeftWidth) + parseFloat(s.paddingLeft), right: r.right - parseFloat(s.borderRightWidth) - parseFloat(s.paddingRight) };
  };
  const inside = (el, box, what, where) => {
    const r = el.getBoundingClientRect();
    if (r.left < box.left - 0.5 || r.right > box.right + 0.5) problems.push(what + " passes " + where + "'s edge: " + [r.left, r.right] + " outside " + [box.left, box.right]);
  };
  const whole = (el, what) => {
    if (el.scrollWidth > el.clientWidth) problems.push(what + " is cut: " + el.scrollWidth + " > " + el.clientWidth);
  };
  const lines = (el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return new Set(Array.from(range.getClientRects(), (r) => Math.round(r.top))).size;
  };
  const label = (button, what, box, where) => {
    inside(button, box, what, where);
    whole(button, what);
    const text = button.firstElementChild;
    whole(text, what + "'s label");
    // Within the button's outline: a tab squeezed into the narrowest sidebar gives up some of its
    // padding first (flex-shrink), which hides nothing.
    inside(text, button.getBoundingClientRect(), what + "'s label", what);
    if (lines(text) !== 1) problems.push(what + "'s label takes " + lines(text) + " lines");
  };
  // The one field's label: shown whole inside its button, wrapping between words to at most two
  // lines rather than cut (review app-ui#2).
  const field = sidebar.querySelector(".sidebar__palette");
  inside(field, content(sidebar), "the one field", "the sidebar");
  whole(field, "the one field");
  const fieldText = field.querySelector(".sidebar__palette-text");
  whole(fieldText, "the one field's label");
  inside(fieldText, content(field), "the one field's label", "the one field");
  if (lines(fieldText) > 2) problems.push("the one field's label takes " + lines(fieldText) + " lines");
  const tablist = sidebar.querySelector('[role="tablist"]');
  inside(tablist, content(sidebar), "the tabs", "the sidebar");
  for (const tab of tablist.querySelectorAll(".sidebar__tab")) label(tab, "tab " + tab.firstElementChild.textContent, content(tablist), "the tabs");
  return problems;
`;

for (const locale of LOCALES) {
  test(`R-3.6.1: the one field and the tabs fit the 220px sidebar in ${locale}`, async ({ launch }) => {
    const messages = JSON.parse(readFileSync(join(import.meta.dirname, "..", "..", "i18n", "locales", `${locale}.json`), "utf8")) as Record<string, string>;
    const { app } = await launch({ locale });
    await app.waitFor({ role: "tab", name: messages["sidebar.tasks"] ?? "" });
    // The tablet's width (styles.css, below 1100px of window), whatever the window here is.
    const width = await app.evaluate<number>(
      'document.documentElement.style.setProperty("--sidebar-width", "220px"); return document.getElementById("sidebar").getBoundingClientRect().width;',
    );
    expect(width).toBe(220);
    expect(await app.evaluate<string[]>(OVERFLOWS)).toEqual([]);
    // The chosen tab's label is bold: Notes chosen, as Tasks was.
    await app.click({ role: "tab", name: messages["nav.notes"] ?? "" });
    await expect.poll(() => app.evaluate<string>('return document.querySelector(\'.sidebar__tab[aria-selected="true"]\').firstElementChild.textContent;')).toBe(messages["nav.notes"]);
    expect(await app.evaluate<string[]>(OVERFLOWS)).toEqual([]);
  });
}
