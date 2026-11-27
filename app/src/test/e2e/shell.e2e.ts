// Journeys that need only the shell: launch, navigation, the palette, shortcuts and the UI
// language. They run against every target.
import { MOD } from "./app";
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

test("R-3.6.3: the command palette opens with Mod-K, filters and runs a command", async ({ launch }) => {
  const { app } = await launch();
  await app.press(`${MOD}+k`);
  await app.waitFor({ role: "dialog", name: "Commands" });
  await app.type({ role: "combobox", name: "Commands" }, "upcom");
  await app.waitFor({ role: "option", name: "Upcoming" });
  await app.press("Enter");
  await app.waitFor({ role: "heading", name: "Upcoming" });
  expect(await app.exists({ role: "dialog", name: "Commands" })).toBe(false);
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
  await app.waitForText("Strg+K");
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

test("R-3.6.5: Swiss Standard German names the key Ctrl", async ({ launch }) => {
  const { app } = await launch({ locale: "de-CH" });
  await app.waitFor({ role: "link", name: "Eingang" });
  await app.waitForText("Ctrl+K");
  expect(await app.evaluate<string>("return document.documentElement.lang;")).toBe("de-CH");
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
