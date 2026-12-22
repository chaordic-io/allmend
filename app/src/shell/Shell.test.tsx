// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CoreError } from "../core/errors";
import type { NotePath, VaultId } from "../core/types";
import de from "../i18n/locales/de-DE.json";
import en from "../i18n/locales/en-US.json";
import { media } from "../test/setup";
import { createDemoCore } from "../test/demoData";
import { createFakeCore, task, VAULT } from "../test/fakeCore";
import { createFakePlatform, ready, renderApp } from "../test/render";
import { onAttachRequest } from "./attachments/attach";
import { SIDEBAR_ITEMS, SIDEBAR_LABELS } from "./sidebarItems";

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("element not found");
  return value;
}

/** The sidebar's one field, "Search or type a command" (the top bar has its icon, for phones). */
const paletteButton = () =>
  present(screen.getAllByRole("button", { name: en["palette.title"] }).find((b) => b.hasAttribute("aria-keyshortcuts")));

const withVault = (extra: Parameters<typeof createFakeCore>[0] = {}) => createFakeCore({ vaults: [VAULT], ...extra });

describe("R-3.6.1: the sidebar", () => {
  // Notes moved to its own tab and Changes below both tabs (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
  // Agents joined the Tasks tab after Projects (R-3.6.82; docs/proposals/agents-in-the-app.md §3.3, step 4).
  it("lists Capture, Inbox, Today, Upcoming, Views, Projects and Agents in the Tasks tab, Changes and Settings below", async () => {
    renderApp({ core: withVault() });
    await ready();
    const nav = screen.getByRole("navigation", { name: en["nav.label"] });
    const items = within(nav).getAllByRole("listitem").map((li) => li.querySelector("span")?.textContent);
    expect(SIDEBAR_ITEMS).toEqual(["capture", "inbox", "today", "upcoming", "views", "projects", "agents"]);
    expect(items).toEqual(SIDEBAR_ITEMS.map((item) => en[SIDEBAR_LABELS[item]]));
    const footer = present(document.querySelector<HTMLElement>(".sidebar__footer"));
    expect(within(footer).getByRole("link", { name: en["nav.changes"] })).toHaveAttribute("href", "#/changes");
    expect(within(footer).getByRole("link", { name: en["settings.title"] })).toHaveAttribute("href", "#/settings");
  });

  // Regression: the Projects list was loaded once, before the remembered vault had opened (the
  // web build opens it in listVaults), and stayed empty until something in the vault changed.
  it("R-3.6.43: lists the projects of a vault that opens after the sidebar is shown, and drops a closed vault's", async () => {
    const core = createDemoCore({ conflicts: false });
    const remembered = core.data.vaults;
    core.data.vaults = [];
    // As the real core: only the mounted vaults' projects; the remembered vault opens on listVaults.
    const projects = core.data.projects;
    core.listProjects = () => Promise.resolve(projects.filter((p) => core.data.vaults.some((v) => v.id === p.vault)));
    core.listVaults = () => {
      core.data.vaults = remembered;
      return Promise.resolve(remembered);
    };
    renderApp({ core });
    const list = await screen.findByRole("list", { name: en["nav.projects"] });
    expect(within(list).getByRole("link", { name: "Website relaunch" })).toBeInTheDocument();
    // Closing the vault takes its projects out of the sidebar at once.
    window.location.hash = "#/settings";
    await userEvent.click(await screen.findByRole("button", { name: en["settings.closeVault"] }));
    await waitFor(() => {
      expect(screen.queryByRole("link", { name: "Website relaunch" })).toBeNull();
    });
  });

  it("marks the current place and navigates by hash", async () => {
    renderApp({ core: withVault() });
    await ready();
    expect(screen.getByRole("link", { name: en["nav.today"] })).toHaveAttribute("aria-current", "page");
    await userEvent.click(screen.getByRole("link", { name: en["nav.inbox"] }));
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.inbox"] })).toBeInTheDocument();
    expect(window.location.hash).toBe("#/inbox");
    expect(screen.getByRole("link", { name: en["nav.inbox"] })).toHaveAttribute("aria-current", "page");
  });

  it("R-3.6.2: opens on Today, also for an unknown address", async () => {
    window.location.hash = "#/nowhere";
    renderApp({ core: withVault() });
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.today"] })).toBeInTheDocument();
  });

  // R-3.6.11 changed (app-sync §3.19, §Q23): the drawer opens from the bottom bar's Notes and
  // More, no longer from a menu button in the top bar (R-3.6.171, PhoneBar.test.tsx).
  it("R-3.6.11: is a drawer opened from the bottom bar on narrow screens, with capture in thumb reach", async () => {
    media.width = 390;
    renderApp({ core: withVault() });
    await ready();
    const more = screen.getByRole("button", { name: en["nav.more"] });
    expect(more).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(more);
    expect(more).toHaveAttribute("aria-expanded", "true");
    expect(document.getElementById("sidebar")).toHaveClass("sidebar--open");
    // The same tabs in the drawer (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
    const sidebar = present(document.getElementById("sidebar"));
    expect(within(sidebar).getByRole("tablist")).toBeInTheDocument();
    await userEvent.click(within(sidebar).getByRole("link", { name: en["nav.inbox"] }));
    expect(document.getElementById("sidebar")).not.toHaveClass("sidebar--open");
    await userEvent.click(screen.getByRole("button", { name: en["nav.more"] }));
    const scrim = document.querySelector(".scrim");
    expect(scrim).not.toBeNull();
    if (scrim !== null) fireEvent.click(scrim);
    expect(document.getElementById("sidebar")).not.toHaveClass("sidebar--open");
    await userEvent.click(present(document.querySelector<HTMLElement>(".fab")));
    expect(screen.getByRole("dialog", { name: en["capture.title"] })).toBeInTheDocument();
  });

  it("R-3.6.11: the top bar's magnifying glass opens the one field, and closes the drawer", async () => {
    media.width = 390;
    renderApp({ core: withVault() });
    await ready();
    await userEvent.click(screen.getByRole("button", { name: en["nav.more"] }));
    // The top bar's button: the one without the sidebar's shortcut hint.
    const glass = present(screen.getAllByRole("button", { name: en["palette.title"] }).find((b) => b.closest(".topbar") !== null));
    expect(glass).toHaveAttribute("aria-haspopup", "dialog");
    await userEvent.click(glass);
    expect(screen.getByRole("dialog", { name: en["palette.title"] })).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: en["palette.title"] })).toHaveFocus();
    expect(document.getElementById("sidebar")).not.toHaveClass("sidebar--open");
    expect(screen.getByRole("combobox")).toHaveAttribute("placeholder", en["palette.placeholder"]);
  });
});

describe("R-3.6.23: the Changes item's count", () => {
  // Regression (R-3.6.154): the count read the newest 500 changes of every vault after each change
  // only to count the unreviewed ones; the core counts them, every one, not only the newest 500.
  it("is the core's count of every unreviewed change, never the feed read across", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.history = core.data.history.map((e, i) => (i < 2 ? { ...e, reviewed: false } : e));
    const feed = vi.spyOn(core, "history");
    const counted = vi.spyOn(core, "historyUnreviewedCount");
    renderApp({ core });
    await ready();
    expect(await screen.findByLabelText("2 unreviewed changes")).toHaveTextContent("2");
    expect(counted).toHaveBeenCalledWith({ kind: "all" });
    expect(feed).not.toHaveBeenCalled();
  });
});

describe("R-3.6.10: empty states", () => {
  it("explains what a vault is and offers to open a folder on desktop", async () => {
    const { core } = renderApp();
    expect(await screen.findByText(en["vault.none.title"])).toBeInTheDocument();
    expect(screen.getByText(en["vault.none.body"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["vault.open"] }));
    expect(await screen.findByText(en["empty.today.title"])).toBeInTheDocument();
    expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal"]);
    expect(screen.getByText("Personal")).toBeInTheDocument();
  });

  it("does nothing when the folder picker is cancelled", async () => {
    const platform = createFakePlatform();
    platform.picked = null;
    renderApp({ platform });
    await userEvent.click(await screen.findByRole("button", { name: en["vault.open"] }));
    expect(screen.getByText(en["vault.none.title"])).toBeInTheDocument();
  });

  // R-3.1.65 (docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md):
  // a folder the app makes a vault gets the statuses in the user's language.
  it("opens a folder with the catalogue's default statuses for a vault it creates, in the user's language", async () => {
    const { core } = renderApp({ languages: ["de-DE"] });
    await userEvent.click(await screen.findByRole("button", { name: de["vault.open"] }));
    await waitFor(() => {
      expect(core.opened).toEqual([{ folder: expect.any(String) as string, created: { statuses: ["In Arbeit", "Blockiert", "Wartet"], locale: "de-DE", starters: true } }]); // and the starter templates in its language (R-3.3.3)
    });
  });

  it("opens the browser vault with the English default statuses in en-US", async () => {
    const { core } = renderApp({ platform: createFakePlatform("web") });
    await userEvent.click(await screen.findByRole("button", { name: en["vault.useBrowser"] }));
    await waitFor(() => {
      // R-3.3.3: the starters' language; R-3.6.149: the browser's storage, asked nothing, gets them.
    expect(core.opened.map((o) => o.created)).toEqual([{ statuses: ["In progress", "Blocked", "Waiting"], locale: "en-US", starters: true }]);
    });
  });

  it("says why when a folder can't be opened", async () => {
    const core = createFakeCore();
    core.failNext("openVault", new CoreError("io"));
    renderApp({ core });
    await userEvent.click(await screen.findByRole("button", { name: en["vault.open"] }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.io"]);
  });

  it("says why in a toast when another folder can't be opened while a vault is open", async () => {
    const core = withVault();
    renderApp({ core });
    await ready();
    core.failNext("openVault", new CoreError("invalid"));
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), en["vault.open"]);
    await userEvent.keyboard("{Enter}");
    expect(await screen.findByText(en["error.invalid"])).toBeInTheDocument();
  });

  it("offers the browser's own storage on the web, and no folder picker where there is none", async () => {
    const { core } = renderApp({ platform: createFakePlatform("web") });
    // R-3.6.10 (offer to open one only where folders can be picked) and CLAUDE.md "claims match
    // the code": without a folder picker the copy no longer says "open one" (it did before).
    expect(await screen.findByText(en["vault.none.browserOnlyBody"])).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: en["vault.open"] })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: en["vault.useBrowser"] }));
    expect(await screen.findByText(en["empty.today.title"])).toBeInTheDocument();
    expect(core.data.vaults.map((v) => v.id)).toEqual(["v-browser"]);
  });

  it("says 'open one, or keep one in the browser' where the browser can do both", async () => {
    renderApp({ platform: { ...createFakePlatform("web"), canPickFolder: true } });
    expect(await screen.findByText(en["vault.none.browserBody"])).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["vault.open"] })).toBeInTheDocument();
  });

  it("R-3.12.7: warns that private windows aren't supported, and offers no browser storage", async () => {
    renderApp({ platform: { ...createFakePlatform("web"), browserStorage: false, privateWindow: true } });
    expect(await screen.findByRole("heading", { name: en["vault.private.title"] })).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(en["vault.private.body"]);
    expect(screen.queryByRole("button", { name: en["vault.useBrowser"] })).toBeNull();
    expect(screen.queryByRole("button", { name: en["vault.open"] })).toBeNull();
  });

  it("shows the vault list as empty when the core can't list vaults", async () => {
    const core = createFakeCore();
    core.failNext("listVaults", new CoreError("internal"));
    renderApp({ core });
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.internal"]);
  });

  it.each([
    ["inbox", "empty.inbox.title", "empty.inbox.body"],
    ["today", "empty.today.title", "empty.today.body"],
    ["upcoming", "empty.upcoming.title", "empty.upcoming.body"],
    ["views", "empty.views.title", "empty.views.body"],
    ["projects", "empty.projects.title", "empty.projects.body"],
    ["notes", "empty.notes.title", "empty.notes.body"],
    ["changes", "empty.changes.title", "empty.changes.body"],
  ] as const)("%s explains what would be listed there", async (section, title, body) => {
    window.location.hash = `#/${section}`;
    renderApp({ core: withVault() });
    expect(await screen.findByText(en[title])).toBeInTheDocument();
    expect(screen.getByText(en[body])).toBeInTheDocument();
  });
});

describe("sections list what the core returns", () => {
  it("shows today's tasks and reloads when the vault changes", async () => {
    const core = withVault({ tasks: { today: [task("Draft copy"), task("Call Bob")] } });
    renderApp({ core });
    expect(await screen.findByText("Draft copy")).toBeInTheDocument();
    expect(screen.getByText("Call Bob")).toBeInTheDocument();
    core.data.tasks["today"] = [task("Pick hosting")];
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Inbox.md" as NotePath] });
    });
    expect(await screen.findByText("Pick hosting")).toBeInTheDocument();
  });

  it("shows the core's error in words, not its code", async () => {
    const core = withVault();
    core.failNext("queryTasks", new CoreError("unavailable"));
    renderApp({ core });
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.unavailable"]);
  });
});

describe("R-3.6.3: shortcuts", () => {
  it("opens the one field with Ctrl-K, filters the commands, and runs one with Enter", async () => {
    renderApp({ core: withVault() });
    await ready();
    expect(paletteButton()).toHaveAttribute("aria-keyshortcuts", "Control+K");
    expect(paletteButton()).toHaveTextContent(en["palette.title"]);
    expect(paletteButton()).toHaveAttribute("title", "Ctrl+K");
    await userEvent.keyboard("{Control>}k{/Control}");
    const input = screen.getByRole("combobox", { name: en["palette.title"] });
    expect(input).toHaveFocus();
    await userEvent.type(input, "upcom");
    // No note or task matches: the matching command, then "Search everywhere" (R-3.6.54).
    await waitFor(() => {
      expect(within(screen.getByRole("listbox")).getAllByRole("option").map((o) => o.textContent)).toEqual([
        en["nav.upcoming"],
        en["palette.searchEverywhere"].replace("{text}", "upcom"),
      ]);
    });
    // Enter waits for the notes and tasks the text finds (none here), then runs the first row.
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.upcoming"] })).toBeInTheDocument();
  });

  it("uses Cmd-K on macOS", async () => {
    renderApp({ core: withVault(), keyboard: "mac" });
    await ready();
    expect(paletteButton()).toHaveAttribute("aria-keyshortcuts", "Meta+K");
    expect(paletteButton()).toHaveAttribute("title", "⌘K");
    await userEvent.keyboard("{Control>}k{/Control}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.keyboard("{Meta>}k{/Meta}");
    expect(screen.getByRole("dialog", { name: en["palette.title"] })).toBeInTheDocument();
  });

  it("moves through commands with the arrow keys, runs one by click, and closes on Escape", async () => {
    renderApp({ core: withVault() });
    await ready();
    await userEvent.keyboard("{Control>}k{/Control}");
    const options = () => within(screen.getByRole("listbox")).getAllByRole("option");
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowUp}");
    expect(options().at(-1)).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(options()[1]).toHaveAttribute("aria-selected", "true");
    // `>`: commands only, so no "Search everywhere" row either, and Enter runs nothing.
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), ">zzz");
    expect(screen.getByText(en["palette.empty"])).toBeInTheDocument();
    expect(within(screen.getByRole("listbox")).queryAllByRole("option")).toEqual([]);
    await userEvent.keyboard("{Enter}");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.click(paletteButton());
    fireEvent.mouseDown(screen.getByRole("option", { name: en["nav.changes"] }));
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.changes"] })).toBeInTheDocument();
  });

  it("R-3.6.38: offers Attach file… only while a note is open, and hands it to the note", async () => {
    renderApp({ core: withVault() });
    await ready();
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), `>${en["attach.button"]}`);
    expect(screen.getByText(en["palette.empty"])).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    act(() => {
      window.location.hash = "#/notes/Inbox.md";
    });
    const asked = vi.fn();
    const stop = onAttachRequest(asked);
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), `>${en["attach.button"]}`);
    expect(within(screen.getByRole("listbox")).getAllByRole("option").map((o) => o.textContent)).toEqual([en["attach.button"]]);
    await userEvent.keyboard("{Enter}");
    expect(asked).toHaveBeenCalledTimes(1);
    stop();
  });

  it("opens quick capture with q, not while typing in a field", async () => {
    renderApp({ core: withVault() });
    await ready();
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), "q");
    expect(screen.queryByRole("dialog", { name: en["capture.title"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.keyboard("q");
    expect(screen.getByRole("dialog", { name: en["capture.title"] })).toBeInTheDocument();
  });

  it("offers the actions in the palette: capture, print, open folder and the themes", async () => {
    renderApp({ core: withVault() });
    await ready();
    await userEvent.keyboard("{Control>}k{/Control}");
    const actions = within(screen.getByRole("group", { name: en["palette.group.actions"] })).getAllByRole("option");
    // Today's list can be printed, so Print and Save as PDF are offered (R-3.6.3, R-3.6.52;
    // docs/decisions/2026-11-27-print-and-save-as-pdf.md).
    // R-3.6.104 (docs/proposals/notes-round.md step 5): "New note from template" after capture.
    // R-3.6.107 (step 7): with one tab, "Duplicate tab" and "Split view" (Mod+\) after open folder.
    // R-3.6.118, R-3.6.119 (docs/proposals/procedures.md step 4): "Start procedure" and "New
    // procedure" after "New note from template".
    expect(actions.map((o) => o.textContent)).toEqual([
      en["capture.title"],
      en["template.newNoteCommand"],
      en["procedure.startCommand"],
      en["procedure.new"],
      `${en["print.print"]}Ctrl+P`,
      en["print.savePdf"],
      en["vault.open"],
      en["tabs.duplicate"],
      `${en["pane.split"]}Ctrl+\\`,
      en["command.themeSystem"],
      en["command.themeLight"],
      en["command.themeDark"],
    ]);
    fireEvent.mouseDown(screen.getByRole("option", { name: en["command.themeDark"] }));
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    await userEvent.keyboard("{Control>}k{/Control}");
    fireEvent.mouseDown(screen.getByRole("option", { name: en["capture.title"] }));
    expect(screen.getByRole("dialog", { name: en["capture.title"] })).toBeInTheDocument();
  });

  it("opens a folder from the palette", async () => {
    const { core } = renderApp();
    expect(await screen.findByText(en["vault.none.title"])).toBeInTheDocument();
    await userEvent.keyboard("{Control>}k{/Control}");
    fireEvent.mouseDown(screen.getByRole("option", { name: en["vault.open"] }));
    expect(await screen.findByText(en["empty.today.title"])).toBeInTheDocument();
    expect(core.data.vaults).toHaveLength(1);
  });

  it("keeps Tab inside an open dialog", async () => {
    renderApp({ core: withVault() });
    await ready();
    await userEvent.keyboard("q");
    const input = screen.getByRole("combobox", { name: en["capture.label"] });
    await userEvent.type(input, "x");
    const cancel = screen.getByRole("button", { name: en["capture.cancel"] });
    const submit = screen.getByRole("button", { name: en["capture.submit"] });
    expect(input).toHaveFocus();
    await userEvent.tab({ shift: true });
    expect(submit).toHaveFocus();
    await userEvent.tab();
    expect(input).toHaveFocus();
    // The status button beside the field is the next stop (R-3.6.57,
    // docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md), named
    // for no status at first (docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md).
    await userEvent.tab();
    expect(screen.getByRole("button", { name: en["capture.statusNone"] })).toHaveFocus();
    await userEvent.tab();
    expect(cancel).toHaveFocus();
  });
});

describe("R-3.6.4: quick capture", () => {
  it("opens from the global hotkey and saves the line to the Inbox through the core", async () => {
    const { core, platform } = renderApp({ core: withVault() });
    await ready();
    act(() => {
      platform.fireQuickCapture();
    });
    const dialog = screen.getByRole("dialog", { name: en["capture.title"] });
    const submit = within(dialog).getByRole("button", { name: en["capture.submit"] });
    expect(submit).toBeDisabled();
    await userEvent.type(within(dialog).getByRole("combobox", { name: en["capture.label"] }), "Call Bob tomorrow #work");
    await userEvent.click(submit);
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // With the date order the setting gives (null: follow the language; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    expect(core.captured).toEqual([{ vault: VAULT.id, text: "Call Bob tomorrow #work", ignored: [], locale: "en-US", date_order: null }]);
    expect(screen.getByText(en["capture.added"])).toBeInTheDocument();
  });

  it("asks for a vault first when none is open", async () => {
    renderApp();
    await ready();
    await userEvent.keyboard("q");
    expect(screen.getByText(en["capture.needsVault"])).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: en["capture.label"] })).toBeDisabled();
  });

  it("keeps the text and says why when saving fails", async () => {
    const core = withVault();
    core.failNext("capture", new CoreError("conflict"));
    renderApp({ core });
    await ready();
    await userEvent.keyboard("q");
    await userEvent.type(screen.getByRole("combobox", { name: en["capture.label"] }), "Call Bob{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(en["error.conflict"]);
    expect(screen.getByRole("combobox", { name: en["capture.label"] })).toHaveValue("Call Bob");
    await userEvent.click(screen.getByRole("button", { name: en["capture.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes when the backdrop is clicked", async () => {
    renderApp({ core: withVault() });
    await ready();
    await userEvent.click(within(screen.getByRole("navigation")).getByRole("button", { name: en["nav.capture"] }));
    const backdrop = document.querySelector(".dialog-backdrop");
    if (backdrop !== null) fireEvent.mouseDown(backdrop);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("R-3.6.8: theme", () => {
  it("follows the system and remembers a picked theme", async () => {
    media.dark = true;
    const first = renderApp({ core: withVault() });
    await ready();
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    await userEvent.click(screen.getByRole("link", { name: en["settings.title"] }));
    await userEvent.click(await screen.findByRole("radio", { name: en["theme.light"] }));
    expect(document.documentElement.dataset["theme"]).toBe("light");
    first.unmount();
    renderApp({ core: withVault() });
    expect(await screen.findByRole("radio", { name: en["theme.light"] })).toBeChecked();
    expect(document.documentElement.dataset["theme"]).toBe("light");
  });

  it("switches when the system does", async () => {
    renderApp({ core: withVault() });
    await ready();
    expect(document.documentElement.dataset["theme"]).toBe("light");
    act(() => {
      media.dark = true;
      for (const listener of media.listeners) listener();
    });
    expect(document.documentElement.dataset["theme"]).toBe("dark");
  });
});

describe("R-3.6.9: sync status", () => {
  it.each([
    [{ state: "local" }, en["sync.local"]],
    [{ state: "synced" }, en["sync.synced"]],
    [{ state: "syncing" }, en["sync.syncing"]],
    [{ state: "offline", pending: 0 }, "Offline · nothing waiting"],
    [{ state: "offline", pending: 1 }, "Offline · 1 change waiting"],
    [{ state: "offline", pending: 3 }, "Offline · 3 changes waiting"],
    [{ state: "error" }, en["sync.error"]],
  ] as const)("shows %o as %s", async (sync, label) => {
    renderApp({ core: withVault({ sync }) });
    expect(await screen.findByRole("status", { name: en["sync.label"] })).toHaveTextContent(label);
  });

  it("follows the core's updates, and shows an error when the core can't tell", async () => {
    const core = withVault();
    renderApp({ core });
    const status = await screen.findByRole("status", { name: en["sync.label"] });
    act(() => {
      core.emit({ kind: "syncStatus", status: { state: "syncing" } });
    });
    expect(status).toHaveTextContent(en["sync.syncing"]);
    act(() => {
      core.emit({ kind: "vaultChanged", vault: "v-other" as VaultId, paths: [] });
    });
    expect(status).toHaveTextContent(en["sync.syncing"]);

    const failing = withVault();
    failing.failNext("syncStatus", new CoreError("internal"));
    renderApp({ core: failing });
    await waitFor(() => {
      expect(screen.getAllByRole("status", { name: en["sync.label"] }).some((s) => s.textContent === en["sync.error"])).toBe(true);
    });
  });
});

describe("R-3.6.33: a remembered vault that can't be reached", () => {
  const USB = "/media/usb/Archive";

  it("is listed as unavailable in Settings and the sidebar, and opens on a retry once reachable", async () => {
    const core = withVault({ unavailable: [USB] });
    core.unreachable.add(USB);
    window.location.hash = "#/settings";
    renderApp({ core });
    const row = await screen.findByText("Can’t be reached: /media/usb/Archive");
    expect(within(present(row.closest("li"))).getByText("Archive")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "1 vault can’t be reached" })).toHaveAttribute("href", "#/settings");
    // Still out of reach: said so, and it stays listed.
    await userEvent.click(screen.getByRole("button", { name: en["settings.retryVault"] }));
    expect(await screen.findByText("/media/usb/Archive still can’t be reached.")).toBeInTheDocument();
    expect(screen.getByText("Can’t be reached: /media/usb/Archive")).toBeInTheDocument();
    // Plugged in: it opens and is no longer unavailable.
    core.unreachable.delete(USB);
    await userEvent.click(screen.getByRole("button", { name: en["settings.retryVault"] }));
    await waitFor(() => {
      expect(screen.queryByText("Can’t be reached: /media/usb/Archive")).toBeNull();
    });
    expect(core.data.vaults.map((v) => v.id)).toContain(`v-${USB}`);
    expect(screen.queryByRole("link", { name: "1 vault can’t be reached" })).toBeNull();
  });

  // Regression: opening it with "Open folder" instead of a retry left it listed as unreachable,
  // and its Retry and Close then failed.
  it("is no longer listed once Open folder opens it", async () => {
    const core = withVault({ unavailable: [USB] });
    const platform = createFakePlatform();
    platform.picked = USB;
    window.location.hash = "#/settings";
    renderApp({ core, platform });
    expect(await screen.findByText("Can’t be reached: /media/usb/Archive")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["vault.open"] }));
    await waitFor(() => {
      expect(screen.queryByText("Can’t be reached: /media/usb/Archive")).toBeNull();
    });
    expect(screen.queryByRole("link", { name: "1 vault can’t be reached" })).toBeNull();
    expect(core.data.vaults.map((v) => v.id)).toContain(`v-${USB}`);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("is forgotten only when the user closes it", async () => {
    const core = createFakeCore({ unavailable: [USB] });
    window.location.hash = "#/settings";
    renderApp({ core });
    const row = present((await screen.findByText("Can’t be reached: /media/usb/Archive")).closest("li"));
    // With nothing open but an unavailable vault, Settings doesn't say no vault is open.
    expect(screen.queryByText(en["vault.none.title"])).toBeNull();
    await userEvent.click(within(row).getByRole("button", { name: en["settings.closeVault"] }));
    await waitFor(() => {
      expect(screen.queryByText("Can’t be reached: /media/usb/Archive")).toBeNull();
    });
    expect(core.data.unavailable).toEqual([]);
  });
});
