// SPDX-License-Identifier: AGPL-3.0-or-later
// The phone layout (R-3.6.11, R-3.6.171, R-3.6.172; app-sync §3.19, §Q23, §Q26): below 768 px a
// bottom bar of Today, Upcoming, Inbox, Notes and More, Today first, capture above the bar, swipes
// on task rows, safe areas and touch-sized targets; from 768 px (tablets) the desktop layout.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createIntl } from "react-intl";
import { afterEach, describe, expect, it } from "vitest";
import type { TaskRow } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { cssMedia, cssRule } from "../../test/css";
import { demoConflict, demoSyncCopy, withAgents } from "../../test/demoData";
import { createFakeCore, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { present, ready, renderApp, rowOf } from "../../test/render";
import { media } from "../../test/setup";
import { settle } from "../../test/settle";
import { formatDayHeading } from "../format";
import { addDays, localDate } from "../tasks/dates";
import { SWIPE_COMMIT } from "../tasks/swipe";
import * as L from "./layout";
import { LAYOUT_KEY, startLayout } from "./useLayout";

const PHONE = 390;
const TABLET = 768;

afterEach(() => {
  window.location.hash = "";
  window.localStorage.clear();
});

const bar = () => screen.getByRole("navigation", { name: en["nav.bar"] });
const sidebar = () => present(document.getElementById("sidebar"));
const drawerOpen = () => sidebar().classList.contains("sidebar--open");

async function phone(tasks: Record<string, TaskRow[]> = {}, hash = "", setUp: (core: FakeCore) => void = () => undefined) {
  media.width = PHONE;
  window.location.hash = hash;
  const core = createFakeCore({ vaults: [VAULT], tasks });
  setUp(core);
  renderApp({ core });
  await ready();
  return core;
}

describe("R-3.6.171: the phone's bottom bar", () => {
  it("holds Today, Upcoming, Inbox, Notes and More, in that order, with Today current as the app opens", async () => {
    await phone();
    const items = within(bar()).getAllByRole("listitem").map((li) => li.textContent);
    expect(items).toEqual([en["nav.today"], en["nav.upcoming"], en["nav.inbox"], en["nav.notes"], en["nav.more"]]);
    expect(within(bar()).getByRole("link", { name: en["nav.today"] })).toHaveAttribute("aria-current", "page");
    expect(within(bar()).getByRole("link", { name: en["nav.upcoming"] })).toHaveAttribute("href", "#/upcoming");
    expect(within(bar()).getByRole("link", { name: en["nav.inbox"] })).toHaveAttribute("href", "#/inbox");
    expect(screen.getByRole("heading", { level: 1, name: en["nav.today"] })).toBeInTheDocument();
    // No menu button in the top bar: the drawer opens from the bar; search stays up there.
    const topbar = present(document.querySelector<HTMLElement>(".topbar"));
    expect(within(topbar).getAllByRole("button").map((b) => b.getAttribute("aria-label"))).toEqual([en["palette.title"]]);
    // Capture is the round button (above the bar's right end, styles.css).
    expect(present(document.querySelector(".fab"))).toHaveAccessibleName(en["nav.capture"]);
  });

  it("goes to a place in one tap and marks it current", async () => {
    await phone();
    await userEvent.click(within(bar()).getByRole("link", { name: en["nav.inbox"] }));
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.inbox"] })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inbox");
    expect(within(bar()).getByRole("link", { name: en["nav.inbox"] })).toHaveAttribute("aria-current", "page");
    expect(within(bar()).getByRole("link", { name: en["nav.today"] })).not.toHaveAttribute("aria-current");
  });

  it("opens the drawer on its Notes tab from Notes and on its Tasks tab from More; the same item again closes it", async () => {
    await phone();
    const notes = within(bar()).getByRole("button", { name: en["nav.notes"] });
    const more = within(bar()).getByRole("button", { name: en["nav.more"] });
    for (const button of [notes, more]) expect(button).toHaveAttribute("aria-controls", "sidebar");
    await userEvent.click(notes);
    expect(drawerOpen()).toBe(true);
    expect(notes).toHaveAttribute("aria-expanded", "true");
    expect(more).toHaveAttribute("aria-expanded", "false");
    expect(within(sidebar()).getByRole("tab", { name: en["nav.notes"] })).toHaveAttribute("aria-selected", "true");
    // More while the Notes tab shows: the drawer stays, on its Tasks tab (projects, views, Agents).
    await userEvent.click(more);
    expect(drawerOpen()).toBe(true);
    expect(more).toHaveAttribute("aria-expanded", "true");
    expect(within(sidebar()).getByRole("tab", { name: en["sidebar.tasks"] })).toHaveAttribute("aria-selected", "true");
    expect(within(sidebar()).getByRole("link", { name: en["nav.views"] })).toBeInTheDocument();
    // Below both tabs: Changes and Settings.
    expect(within(sidebar()).getByRole("link", { name: en["settings.title"] })).toBeInTheDocument();
    await userEvent.click(more);
    expect(drawerOpen()).toBe(false);
    expect(more).toHaveAttribute("aria-expanded", "false");
  });

  it("closes the drawer when a place is chosen in it, and marks Notes current while a note is shown", async () => {
    await phone();
    await userEvent.click(within(bar()).getByRole("button", { name: en["nav.more"] }));
    await userEvent.click(within(sidebar()).getByRole("link", { name: en["nav.upcoming"] }));
    expect(drawerOpen()).toBe(false);
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.upcoming"] })).toBeInTheDocument();
    act(() => {
      window.location.hash = "#/notes";
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    await waitFor(() => {
      expect(within(bar()).getByRole("button", { name: en["nav.notes"] })).toHaveAttribute("aria-current", "page");
    });
    expect(within(bar()).getByRole("link", { name: en["nav.upcoming"] })).not.toHaveAttribute("aria-current");
  });

  it("badges More with what in the drawer needs attention: the decisions waiting on you and the open conflicts (A70, A161)", async () => {
    await phone({}, "", (core) => {
      withAgents(core); // one decision waiting on you
      core.data.conflicts = [demoConflict()];
      core.data.syncConflicts = [demoSyncCopy()];
    });
    const intl = createIntl({ locale: "en-US", messages: en });
    const more = await within(bar()).findByRole("button", { name: `${en["nav.more"]} ${intl.formatMessage({ id: "nav.moreBadge" }, { count: 3 })}` });
    expect(within(more).getByText("3")).toHaveClass("badge");
    // Notes carries none: what needs attention is reached from More.
    expect(within(bar()).getByRole("button", { name: en["nav.notes"] }).querySelector(".badge")).toBeNull();
    // The same things the drawer shows: the Agents item's badge and the conflicts indicator.
    await userEvent.click(more);
    expect(within(sidebar()).getByLabelText(intl.formatMessage({ id: "agentsPage.waitingBadge" }, { count: 1 }))).toHaveTextContent("1");
    expect(within(sidebar()).getByRole("link", { name: intl.formatMessage({ id: "conflict.indicator" }, { count: 2 }) })).toHaveAttribute("href", "#/conflicts");
  });

  it("shows no badge on More while nothing needs attention", async () => {
    await phone();
    await settle();
    expect(within(bar()).getByRole("button", { name: en["nav.more"] }).querySelector(".badge")).toBeNull();
  });

  it("is not there on a tablet: from 768 px the desktop layout, the sidebar beside the page", async () => {
    media.width = TABLET;
    renderApp({ core: createFakeCore({ vaults: [VAULT] }) });
    await ready();
    expect(screen.queryByRole("navigation", { name: en["nav.bar"] })).toBeNull();
    // The sidebar's edge to drag, which only the desktop layout has (R-3.6.150).
    expect(screen.getByRole("separator", { name: en["pane.resizeSidebar"] })).toBeInTheDocument();
  });

  it("comes and goes as the window crosses 768 px (a phone turned on its side)", async () => {
    await phone();
    expect(bar()).toBeInTheDocument();
    act(() => {
      media.width = TABLET;
      for (const listener of media.listeners) listener();
    });
    expect(screen.queryByRole("navigation", { name: en["nav.bar"] })).toBeNull();
    act(() => {
      media.width = PHONE;
      for (const listener of media.listeners) listener();
    });
    expect(bar()).toBeInTheDocument();
  });

  it("closes a drawer left open as the window widens past 768 px, and keeps it closed on turning back", async () => {
    await phone();
    await userEvent.click(within(bar()).getByRole("button", { name: en["nav.more"] }));
    expect(drawerOpen()).toBe(true);
    act(() => {
      media.width = TABLET;
      for (const listener of media.listeners) listener();
    });
    // No scrim to take a column of the desktop grid.
    expect(document.querySelector(".scrim")).toBeNull();
    expect(drawerOpen()).toBe(false);
    act(() => {
      media.width = PHONE;
      for (const listener of media.listeners) listener();
    });
    expect(drawerOpen()).toBe(false);
    expect(document.querySelector(".scrim")).toBeNull();
    expect(within(bar()).getByRole("button", { name: en["nav.more"] })).toHaveAttribute("aria-expanded", "false");
  });
});

describe("R-3.6.2: a phone opens on Today", () => {
  /** Two tabs kept on the device, Inbox shown. */
  const kept = () => {
    const layout = L.openTab(L.initialLayout({ section: "upcoming" }), { section: "inbox" });
    window.localStorage.setItem(LAYOUT_KEY, L.serializeLayout(layout));
    return layout;
  };

  it("in the kept layout's shown tab when the address names no place, the other tabs kept", () => {
    const stored = L.serializeLayout(kept());
    const onPhone = startLayout(stored, "", null, true);
    expect(L.activeTab(onPhone.layout).route).toEqual({ section: "today" });
    expect(L.allTabs(onPhone.layout)).toHaveLength(2);
    // Wider, the kept layout as it was (R-3.6.108).
    expect(L.activeTab(startLayout(stored, "", null, false).layout).route).toEqual({ section: "inbox" });
    // An address that names a place is that place, on a phone too (a link, a reload).
    expect(L.activeTab(startLayout(stored, "#/upcoming", null, true).layout).route).toEqual({ section: "upcoming" });
    expect(L.activeTab(startLayout(null, "", null, true).layout).route).toEqual({ section: "today" });
  });

  it("when the app starts at a phone's width with Inbox kept as the shown tab", async () => {
    kept();
    await phone();
    expect(screen.getByRole("heading", { level: 1, name: en["nav.today"] })).toBeInTheDocument();
  });
});

/** A finger's pointer event on `element`, as a touch screen sends it. */
function touch(element: Element, type: string, x: number, y: number, pointerType = "touch"): void {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y });
  Object.defineProperty(event, "pointerType", { value: pointerType });
  Object.defineProperty(event, "pointerId", { value: 1 });
  act(() => {
    element.dispatchEvent(event);
  });
}

/** A finger put down on `element` and moved by (dx, dy) in steps, then lifted. */
function swipe(element: Element, dx: number, dy = 0, pointerType = "touch"): void {
  const x = 200;
  const y = 100;
  touch(element, "pointerdown", x, y, pointerType);
  for (const step of [0.25, 0.5, 1]) touch(element, "pointermove", x + dx * step, y + dy * step, pointerType);
  touch(element, "pointerup", x + dx, y + dy, pointerType);
}

describe("R-3.6.172: swiping a task row on a phone", () => {
  const inbox = () => ({ inbox: [task("Water the plants"), task("Call the plumber")] });

  async function inboxList(width = PHONE) {
    const core = await phone(inbox(), "#/inbox");
    act(() => {
      media.width = width;
      for (const listener of media.listeners) listener();
    });
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    return { core, list };
  }

  it("right completes the row", async () => {
    const { core, list } = await inboxList();
    swipe(rowOf(list, "Water the plants"), SWIPE_COMMIT + 20);
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops.map((op) => op.kind)).toEqual(["complete"]);
    });
  });

  it("left offers today, tomorrow, next week or a date, and moves the task to the one picked, with Undo", async () => {
    const { core, list } = await inboxList();
    swipe(rowOf(list, "Call the plumber"), -(SWIPE_COMMIT + 20));
    const dialog = await screen.findByRole("dialog", { name: en["task.reschedule"] });
    const options = within(dialog).getAllByRole("button").map((b) => b.firstElementChild?.textContent);
    expect(options).toEqual([en["tasks.group.today"], en["tasks.group.tomorrow"], en["task.rescheduleNextWeek"], en["date.choose"]]);
    const tomorrow = addDays(localDate(new Date()), 1);
    const intl = createIntl({ locale: "en-US" });
    expect(within(dialog).getByRole("button", { name: new RegExp(`^${en["tasks.group.tomorrow"]}`) })).toHaveTextContent(formatDayHeading(intl, tomorrow));
    await userEvent.click(within(dialog).getByRole("button", { name: new RegExp(`^${en["tasks.group.tomorrow"]}`) }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([expect.objectContaining({ kind: "set_due", due: tomorrow })]);
    });
    expect(await screen.findByText(en["task.rescheduled"].replace("{date}", formatDayHeading(intl, tomorrow)))).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["toast.undo"] })).toBeInTheDocument();
  });

  it("left, then Choose date, opens the due-date picker", async () => {
    const { list } = await inboxList();
    swipe(rowOf(list, "Call the plumber"), -(SWIPE_COMMIT + 20));
    const dialog = await screen.findByRole("dialog", { name: en["task.reschedule"] });
    await userEvent.click(within(dialog).getByRole("button", { name: en["date.choose"] }));
    expect(await screen.findByRole("dialog", { name: en["task.dueTitle"] })).toBeInTheDocument();
  });

  it("left, then a day from Choose date, moves the task there, said with Undo as the preset days are", async () => {
    const { core, list } = await inboxList();
    swipe(rowOf(list, "Call the plumber"), -(SWIPE_COMMIT + 20));
    await userEvent.click(within(await screen.findByRole("dialog", { name: en["task.reschedule"] })).getByRole("button", { name: en["date.choose"] }));
    const picker = await screen.findByRole("dialog", { name: en["task.dueTitle"] });
    const day = addDays(localDate(new Date()), 3);
    await userEvent.type(within(picker).getByRole("textbox", { name: en["task.due"] }), day);
    await userEvent.click(within(picker).getByRole("button", { name: en["task.dueSave"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)?.ops).toEqual([expect.objectContaining({ kind: "set_due", due: day })]);
    });
    const intl = createIntl({ locale: "en-US" });
    expect(await screen.findByText(en["task.rescheduled"].replace("{date}", formatDayHeading(intl, day)))).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["toast.undo"] })).toBeInTheDocument();
  });

  it("left, then the day the task already has, writes nothing", async () => {
    const today = localDate(new Date());
    const core = await phone({ inbox: [task("Call the plumber", { due: today })] }, "#/inbox");
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    const before = core.applied.length;
    swipe(rowOf(list, "Call the plumber"), -(SWIPE_COMMIT + 20));
    const dialog = await screen.findByRole("dialog", { name: en["task.reschedule"] });
    await userEvent.click(within(dialog).getByRole("button", { name: new RegExp(`^${en["tasks.group.today"]}`) }));
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.applied.length).toBe(before);
  });

  it("doesn't slide a done row right: a done task has nothing to complete, and a swipe never reopens it", async () => {
    // A ticked subtask of an open task, which the open list shows (R-3.2.41).
    const top = task("Do the taxes");
    const done = task("Filed the taxes", { status: "done", done: localDate(new Date()), depth: 1, parent: { line: top.line, id: top.id, title: top.title, status: "open" } });
    const core = await phone({ inbox: [top, done] }, "#/inbox");
    const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
    const row = rowOf(list, "Filed the taxes");
    const before = core.applied.length;
    touch(row, "pointerdown", 200, 100);
    touch(row, "pointermove", 200 + SWIPE_COMMIT + 20, 101);
    expect(row).not.toHaveAttribute("data-swipe");
    expect(row.style.getPropertyValue("--swipe-x")).toBe("0px");
    touch(row, "pointerup", 200 + SWIPE_COMMIT + 20, 101);
    await settle();
    expect(core.applied.length).toBe(before);
    expect(row.style.getPropertyValue("--swipe-x")).toBe("");
  });

  it("doesn't swipe a row while it is edited in place", async () => {
    const { core, list } = await inboxList();
    const row = rowOf(list, "Water the plants");
    await userEvent.click(within(row).getByText("Water the plants"));
    const field = await screen.findByRole("combobox", { name: en["task.editTitle"] });
    const before = core.applied.length;
    swipe(field, SWIPE_COMMIT + 20);
    expect(row).not.toHaveAttribute("data-swipe");
    swipe(field, -(SWIPE_COMMIT + 20));
    expect(row).not.toHaveAttribute("data-swipe");
    expect(row.style.getPropertyValue("--swipe-x")).toBe("");
    await settle();
    expect(screen.queryByRole("dialog", { name: en["task.reschedule"] })).toBeNull();
    expect(core.applied.length).toBe(before);
  });

  it("does nothing short of the commit distance, for a scroll down the list, or for a mouse", async () => {
    const { core, list } = await inboxList();
    const before = core.applied.length;
    swipe(rowOf(list, "Water the plants"), SWIPE_COMMIT - 20);
    swipe(rowOf(list, "Water the plants"), 30, 200);
    swipe(rowOf(list, "Water the plants"), SWIPE_COMMIT + 20, 0, "mouse");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.applied.length).toBe(before);
    // The row is back where it was, nothing said behind it.
    const row = rowOf(list, "Water the plants");
    expect(row).not.toHaveAttribute("data-swipe");
    expect(row.style.getPropertyValue("--swipe-x")).toBe("");
  });

  it("does nothing at a tablet's width", async () => {
    const { core, list } = await inboxList(TABLET);
    const before = core.applied.length;
    swipe(rowOf(list, "Water the plants"), SWIPE_COMMIT + 20);
    swipe(rowOf(list, "Call the plumber"), -(SWIPE_COMMIT + 20));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.applied.length).toBe(before);
  });

  it("follows the finger, saying what letting go does, and swallows the tap that ends the swipe", async () => {
    const { core, list } = await inboxList();
    const row = rowOf(list, "Water the plants");
    touch(row, "pointerdown", 200, 100);
    touch(row, "pointermove", 240, 102);
    expect(row.style.getPropertyValue("--swipe-x")).toBe("40px");
    expect(row).toHaveAttribute("data-swipe", "complete");
    expect(row).toHaveAttribute("data-swipe-label", en["task.swipeComplete"]);
    touch(row, "pointermove", 150, 102);
    expect(row).toHaveAttribute("data-swipe", "reschedule");
    expect(row).toHaveAttribute("data-swipe-label", en["task.reschedule"]);
    touch(row, "pointerup", 180, 102);
    expect(row).not.toHaveAttribute("data-swipe");
    // The click the browser sends after the finger lifts doesn't start editing the title.
    fireEvent.click(within(row).getByText("Water the plants"));
    await settle();
    expect(screen.queryByRole("combobox", { name: en["task.editTitle"] })).toBeNull();
    expect(core.applied).toEqual([]);
    // Only that one: the next tap edits the title, as it does without a swipe.
    fireEvent.click(within(row).getByText("Water the plants"));
    expect(await screen.findByRole("combobox", { name: en["task.editTitle"] })).toBeInTheDocument();
  });

  it("swallows only a click straight after the lift: a touch that moved sends none, and a later click still reaches the row", async () => {
    const { list } = await inboxList();
    const row = rowOf(list, "Water the plants");
    swipe(row, SWIPE_COMMIT - 20);
    // No click follows the lift; a later one without a pointerdown (assistive technology) edits the title.
    await settle();
    fireEvent.click(within(row).getByText("Water the plants"));
    expect(await screen.findByRole("combobox", { name: en["task.editTitle"] })).toBeInTheDocument();
  });
});

describe("R-3.6.171: safe areas and thumb-sized targets (styles.css)", () => {
  const phoneRule = (selector: string) => cssRule(selector, cssMedia("(max-width: 767px)", ".phone-bar"));

  it("puts the bar at the foot, clear of the home indicator, with 56 px items", () => {
    expect(cssRule(".phone-bar")).toContain("display: none;");
    expect(phoneRule(".app")).toContain("grid-template-rows: auto minmax(0, 1fr) auto;");
    expect(phoneRule(".phone-bar")).toContain("grid-row: 3;");
    expect(phoneRule(".phone-bar")).toContain("env(safe-area-inset-bottom)");
    expect(phoneRule(".phone-bar__item")).toContain("min-height: var(--phone-bar-height);");
    expect(phoneRule(".app")).toContain("--phone-bar-height: 56px;");
    // The top bar and the drawer keep clear of the notch.
    expect(phoneRule(".topbar")).toContain("env(safe-area-inset-top)");
    expect(phoneRule(".sidebar")).toContain("env(safe-area-inset-top)");
    // The drawer stops at the bar, so Notes and More stay in reach to close it (R-3.6.171).
    expect(phoneRule(".sidebar")).toContain("inset: 0 auto calc(var(--phone-bar-height) + 1px + env(safe-area-inset-bottom)) 0;");
  });

  it("puts capture above the bar's right end, and the toasts above capture", () => {
    expect(phoneRule(".fab")).toContain("bottom: calc(var(--phone-bar-height) + 16px + env(safe-area-inset-bottom));");
    expect(phoneRule(".fab")).toContain("width: 56px;");
    expect(cssRule(".toast-region", cssMedia("(max-width: 767px)", ".toast-region"))).toContain("var(--phone-bar-height, 56px) + 88px");
  });

  it("gives the formatting toolbar's buttons 44 px on a touch screen", () => {
    const touchRules = cssMedia("(hover: none), (pointer: coarse)", ".format-toolbar__button,\n.format-toolbar__menu-item");
    expect(touchRules).toContain("min-width: 44px;");
    expect(touchRules).toContain("height: 44px;");
  });

  it("keeps every field's text at least 16 px on a touch screen, so iOS doesn't zoom in on a tap (owner 2026-12-26)", () => {
    const fields = "input,\ntextarea,\nselect,\n.cm-content";
    const touch = cssRule(fields, cssMedia("(pointer: coarse)", fields));
    expect(touch).toContain("font-size: max(16px, 1em) !important;");
  });

  it("lets a finger across a row swipe it, and down the list scroll", () => {
    expect(cssRule('.task-list [role="treeitem"]', cssMedia("(max-width: 767px)", '.task-list [role="treeitem"]'))).toContain("touch-action: pan-y pinch-zoom;");
    expect(cssRule("[data-swipe] > .task")).toContain("transform: translateX(var(--swipe-x, 0));");
  });
});
