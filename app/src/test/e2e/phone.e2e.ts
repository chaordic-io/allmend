// SPDX-License-Identifier: AGPL-3.0-or-later
// The phone on the web (app-sync §3.19, §5 "Phone"): the web build in a phone's and a tablet's
// profile, a touch screen without hover. Below 768 px the bottom bar, Today first, capture above
// the bar, swipes on task rows and the formatting toolbar sized for a finger (R-3.6.11, R-3.6.171,
// R-3.6.172, R-3.6.50); from 768 px (a tablet) the desktop layout (R-3.6.171). Web only: the
// desktop window's size is the driver's.
import type { TestInfo } from "@playwright/test";
import { type AppDriver, MORE } from "./app";
import { expect, test } from "./fixtures";

/** The desktop window's size and pointer are the driver's: these journeys are a browser's. */
const webOnly = (testInfo: TestInfo) => {
  test.skip(testInfo.project.name === "desktop", "web only: a phone's or a tablet's browser");
};

/** An iPhone's viewport in portrait (iPhone 13 to 15). */
const PHONE = { width: 390, height: 844 } as const;
/** An iPad's viewport in portrait (iPad Air): wider than 768 px, the desktop layout. */
const TABLET = { width: 820, height: 1180 } as const;

/** The bottom bar's box and the capture button's, as laid out. */
const BOXES = `
  const box = (el) => { const r = el.getBoundingClientRect(); return { top: r.top, bottom: r.bottom, left: r.left, right: r.right, width: r.width, height: r.height }; };
  const bar = document.querySelector(".phone-bar");
  return { bar: bar === null ? null : box(bar), fab: box(document.querySelector(".fab")), page: { width: document.documentElement.clientWidth, scroll: document.documentElement.scrollWidth, height: window.innerHeight } };
`;

interface Box {
  readonly top: number;
  readonly bottom: number;
  readonly left: number;
  readonly right: number;
  readonly width: number;
  readonly height: number;
}

/**
 * A finger put down on the task row titled `title`, moved across by `dx` in steps, and lifted:
 * the pointer events a touch screen sends (Playwright moves no finger itself).
 */
async function swipeRow(app: AppDriver, title: string, dx: number): Promise<void> {
  await app.evaluate<null>(`
    const row = [...document.querySelectorAll('.task-list [role=treeitem]')].find((r) => r.querySelector('.task__title-text')?.textContent.trim() === ${JSON.stringify(title)});
    const r = row.getBoundingClientRect();
    const x = r.left + r.width / 2, y = r.top + r.height / 2;
    const send = (type, at) => row.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 7, pointerType: "touch", isPrimary: true, clientX: at, clientY: y }));
    send("pointerdown", x);
    for (const step of [0.25, 0.5, 0.75, 1]) send("pointermove", x + ${String(dx)} * step);
    send("pointerup", x + ${String(dx)});
    return null;`);
}

test.describe("R-3.6.171: a phone", () => {
  test("opens on Today with the bottom bar, capture above its right end, nothing wider than the screen", async ({ launch }, testInfo) => {
    webOnly(testInfo);
    const { app } = await launch({ viewport: PHONE, touch: true });
    await app.waitFor({ role: "heading", name: "Today" });
    for (const name of ["Today", "Upcoming", "Inbox"]) expect(await app.exists({ role: "link", name, within: { role: "navigation", name: "Main places" } })).toBe(true);
    // More is read with its badge when the drawer holds something for you (R-3.6.171, task app-sync/31).
    for (const name of ["Notes", MORE]) expect(await app.exists({ role: "button", name, within: { role: "navigation", name: "Main places" } })).toBe(true);
    const { bar, fab, page } = await app.evaluate<{ bar: Box | null; fab: Box; page: { width: number; scroll: number; height: number } }>(BOXES);
    if (bar === null) throw new Error("no bottom bar at a phone's width");
    // At the screen's foot, the whole width; the targets a thumb's size.
    expect(bar.bottom).toBeCloseTo(page.height, 0);
    expect(bar.width).toBeCloseTo(page.width, 0);
    expect(bar.height).toBeGreaterThanOrEqual(56);
    // Capture above the bar, at its right end.
    expect(fab.bottom).toBeLessThanOrEqual(bar.top);
    expect(page.width - fab.right).toBeLessThanOrEqual(24);
    expect(fab.width).toBeGreaterThanOrEqual(44);
    expect(page.scroll).toBeLessThanOrEqual(page.width);
  });

  test("goes to a place in one tap; Notes opens the notes tree, More the other places", async ({ launch }, testInfo) => {
    webOnly(testInfo);
    const { app } = await launch({ viewport: PHONE, touch: true });
    await app.click({ role: "link", name: "Inbox", within: { role: "navigation", name: "Main places" } });
    await app.waitFor({ role: "heading", name: "Inbox" });
    expect(await app.hash()).toBe("#/inbox");
    await app.click({ role: "button", name: "Notes", within: { role: "navigation", name: "Main places" } });
    await app.waitFor({ role: "tree", name: "Notes" });
    await app.click({ role: "button", name: MORE, within: { role: "navigation", name: "Main places" } });
    await app.waitFor({ role: "link", name: "Settings" });
    await app.click({ role: "link", name: "Settings" });
    await app.waitFor({ role: "heading", name: "Settings" });
    // The drawer slid away as the place opened.
    await expect.poll(() => app.evaluate<number>('return document.querySelector("#sidebar").getBoundingClientRect().right;'), { timeout: 10_000 }).toBeLessThanOrEqual(0);
  });

  test("the open drawer leaves the whole bar in reach: Notes pressed again closes it", async ({ launch }, testInfo) => {
    webOnly(testInfo);
    // A narrow phone (360 px), where a drawer down to the screen's foot would cover Notes.
    const { app } = await launch({ viewport: { width: 360, height: 740 }, touch: true });
    await app.click({ role: "button", name: "Notes", within: { role: "navigation", name: "Main places" } });
    await app.waitFor({ role: "tree", name: "Notes" });
    await expect.poll(() => app.evaluate<boolean>('return document.querySelector("#sidebar").classList.contains("sidebar--open");')).toBe(true);
    // What a finger at each bar item's centre lands on is that item, not the drawer.
    const reached = await app.evaluate<boolean[]>(
      "return [...document.querySelectorAll('.phone-bar__item')].map((item) => { const r = item.getBoundingClientRect(); return item.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)); });",
    );
    expect(reached).toEqual([true, true, true, true, true]);
    await app.click({ role: "button", name: "Notes", within: { role: "navigation", name: "Main places" } });
    await expect.poll(() => app.evaluate<boolean>('return document.querySelector("#sidebar").classList.contains("sidebar--open");')).toBe(false);
  });

  test("R-3.6.172: a swipe right completes a task, a swipe left moves it to tomorrow", async ({ launch }, testInfo) => {
    webOnly(testInfo);
    const { app, vault } = await launch({ viewport: PHONE, touch: true });
    await app.click({ role: "link", name: "Inbox", within: { role: "navigation", name: "Main places" } });
    await app.waitFor({ role: "tree", name: "Inbox" });
    await app.waitForText("Buy a birthday present for Mia");
    await swipeRow(app, "Buy a birthday present for Mia", 160);
    await expect.poll(async () => (await vault.read("Inbox.md")).includes("- [x] Buy a birthday present for Mia"), { timeout: 10_000 }).toBe(true);
    await swipeRow(app, "Renew passport", -160);
    await app.waitFor({ role: "dialog", name: "Reschedule" });
    await app.click({ role: "button", name: /^Tomorrow/ });
    await app.waitForText(/^Moved to /);
    await expect.poll(async () => /Renew passport @due\(\d{4}-\d{2}-\d{2}\)/.test(await vault.read("Inbox.md")) && !(await vault.read("Inbox.md")).includes("@due(2027-01-15)"), { timeout: 10_000 }).toBe(true);
  });

  test("R-3.6.50: a note's formatting toolbar has finger-sized buttons that name no shortcut", async ({ launch }, testInfo) => {
    webOnly(testInfo);
    const { app } = await launch({ viewport: PHONE, touch: true });
    await app.evaluate<null>('location.hash = "#/notes/Meeting%20notes.md"; return null;');
    await app.waitFor({ role: "toolbar", name: "Formatting" });
    const buttons = await app.evaluate<{ height: number; title: string; keys: string | null }[]>(
      "return [...document.querySelectorAll('.format-toolbar__button')].map((b) => ({ height: b.getBoundingClientRect().height, title: b.title, keys: b.getAttribute('aria-keyshortcuts') }));",
    );
    expect(buttons.length).toBeGreaterThan(5);
    for (const button of buttons) {
      expect(button.height).toBeGreaterThanOrEqual(44);
      expect(button.keys).toBeNull();
      expect(button.title).not.toMatch(/Ctrl|⌘/);
    }
  });
});

test.describe("R-3.6.171: a tablet", () => {
  test("keeps the desktop layout: the sidebar beside the page, no bottom bar", async ({ launch }, testInfo) => {
    webOnly(testInfo);
    const { app } = await launch({ viewport: TABLET, touch: true });
    await app.waitFor({ role: "heading", name: "Today" });
    expect(await app.exists({ role: "navigation", name: "Main places" })).toBe(false);
    expect(await app.exists({ role: "navigation", name: "Sections" })).toBe(true);
    const sidebar = await app.evaluate<{ left: number; right: number }>('const r = document.querySelector("#sidebar").getBoundingClientRect(); return { left: r.left, right: r.right };');
    expect(sidebar.left).toBeGreaterThanOrEqual(0);
    expect(sidebar.right).toBeGreaterThan(150);
    // Turned on its side past 768 px a phone is laid out the same; back in portrait, the bar.
    await app.resize(PHONE.width, PHONE.height);
    await app.waitFor({ role: "navigation", name: "Main places" });
  });
});
