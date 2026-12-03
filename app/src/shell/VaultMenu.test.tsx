// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.149 (docs/proposals/vault-menu.md): the vault menu at the sidebar's top, "Open recent",
// "Open folder…" asking before a plain folder becomes a vault (Q2 (a), assumed 2026-12-03), Close,
// Mod+Shift+O, the one field's commands and the macOS menu's "Open Recent".
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../core/errors";
import type { RecentVault, VaultId, VaultSummary } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { createFakeCore, VAULT } from "../test/fakeCore";
import { createFakePlatform, present, ready, renderApp } from "../test/render";
import { settle } from "../test/settle";
import { media } from "../test/setup";
import { vaultInView } from "./VaultMenu";
import { folderName as keyName } from "./useVaultState";

const say = (message: string, values: Record<string, string>) => Object.entries(values).reduce((text, [key, value]) => text.replace(`{${key}}`, value), message);
const sidebar = () => present(document.getElementById("sidebar"));
const menuButton = (name: string) => within(sidebar()).getByRole("button", { name: say(en["vaultMenu.button"], { name }) });
const menu = () => screen.getByRole("menu", { name: en["vaultMenu.label"] });
const labels = () => [...menu().querySelectorAll('[role^="menuitem"]')].map((i) => i.textContent);
const TEAM: VaultSummary = { ...VAULT, id: "v-team" as VaultId, name: "Team", location: { kind: "folder", path: "/home/me/Team" } };
const recent = (name: string, reachable = true): RecentVault => ({ path: `/home/me/${name}`, name, closed: 1, reachable });

afterEach(() => {
  window.location.hash = "";
  window.localStorage.clear();
});

async function start(init: Parameters<typeof createFakeCore>[0] = {}, kind: "desktop" | "web" = "desktop") {
  const core = createFakeCore({ vaults: [VAULT], ...init });
  const platform = createFakePlatform(kind);
  window.location.hash = "#/today";
  renderApp({ core, platform });
  await ready();
  await settle();
  return { core, platform };
}

describe("R-3.6.149: the vault menu", () => {
  it("is the vault's name, a menu button with the open vaults, Open recent, Open folder… and Close", async () => {
    await start({ recent: [recent("Archive"), recent("Old", false)] });
    const button = menuButton("Personal");
    expect(button).toHaveAttribute("aria-haspopup", "menu");
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(button).toHaveTextContent("Personal");
    await userEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(labels()).toEqual(["Personal", "Archive/home/me/Archive", `Old${say(en["settings.unavailable"], { path: "/home/me/Old" })}`, en["vaultMenu.clearRecent"], en["vault.open"], say(en["vaultMenu.close"], { name: "Personal" })]);
    // The open vault is the one in view, checked; the headings name the groups.
    expect(within(menu()).getByRole("menuitemradio", { name: "Personal" })).toHaveAttribute("aria-checked", "true");
    expect(within(menu()).getByText(en["vaultMenu.open"])).toBeInTheDocument();
    expect(within(menu()).getByText(en["vaultMenu.recent"])).toBeInTheDocument();
    // One out of reach is dimmed and can't be chosen.
    expect(within(menu()).getByRole("menuitem", { name: /^Old/ })).toHaveAttribute("aria-disabled", "true");
    expect(within(menu()).getByRole("menuitemradio", { name: "Personal" })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(button).toHaveFocus();
  });

  it("opens a recent vault alongside the open ones, which then leaves the list; one out of reach opens nothing", async () => {
    const { core } = await start({ recent: [recent("Archive"), recent("Old", false)] });
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: /^Old/ }));
    expect(screen.getByRole("menu")).toBeInTheDocument();
    expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal"]);
    await userEvent.click(within(menu()).getByRole("menuitem", { name: /^Archive/ }));
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal", "Archive"]);
    });
    // Two open: the button says "All vaults" (no vault in view), and Archive is no longer recent.
    await userEvent.click(await within(sidebar()).findByRole("button", { name: say(en["vaultMenu.button"], { name: en["search.allVaults"] }) }));
    expect(labels().filter((l) => l.startsWith("Archive/"))).toEqual([]);
    expect(within(menu()).getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual(["Personal", "Archive"]);
    expect(within(menu()).queryByRole("menuitem", { name: /^Close/ })).toBeNull();
  });

  it("shows an open vault's notes when it is chosen", async () => {
    await start({ vaults: [VAULT, TEAM] });
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    // The chosen vault comes into view: named on the route, so the button names it and its item
    // is checked (R-3.6.149; review question app-ui#8, assumed 2026-12-03).
    expect(window.location.hash).toBe("#/notes?vault=v-team");
    await waitFor(() => {
      expect(within(sidebar()).getByRole("tab", { name: en["nav.notes"] })).toHaveAttribute("aria-selected", "true");
    });
    await userEvent.click(menuButton("Team"));
    expect(within(menu()).getByRole("menuitemradio", { name: "Team" })).toHaveAttribute("aria-checked", "true");
    expect(within(menu()).getByRole("menuitem", { name: say(en["vaultMenu.close"], { name: "Team" }) })).toBeInTheDocument();
  });

  it("closes the vault in view, which then heads Open recent", async () => {
    const { core } = await start({ vaults: [VAULT, TEAM] });
    window.location.hash = `#/notes/Inbox.md?vault=${TEAM.id}`;
    await settle();
    await userEvent.click(menuButton("Team"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: say(en["vaultMenu.close"], { name: "Team" }) }));
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal"]);
    });
    await userEvent.click(menuButton("Personal"));
    await waitFor(() => {
      expect(within(menu()).getByRole("menuitem", { name: /^Team/ })).toBeInTheDocument();
    });
    // Clear recent empties it.
    await userEvent.click(within(menu()).getByRole("menuitem", { name: en["vaultMenu.clearRecent"] }));
    await waitFor(() => {
      expect(core.data.recent).toEqual([]);
    });
    await userEvent.click(menuButton("Personal"));
    expect(within(menu()).queryByText(en["vaultMenu.recent"])).toBeNull();
  });

  // Regression (desktop e2e, 2026-12-03): the list read when the vault closed was shown, so a
  // folder gone since still looked reachable.
  it("reads whether each recent vault can be reached again as it opens", async () => {
    const { core } = await start({ recent: [recent("Archive")] });
    core.data.recent = [recent("Archive", false)];
    await userEvent.click(menuButton("Personal"));
    await waitFor(() => {
      expect(within(menu()).getByRole("menuitem", { name: /^Archive/ })).toHaveAttribute("aria-disabled", "true");
    });
  });

  it("stays when the last vault is closed, to open it again from Open recent", async () => {
    const { core } = await start();
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: say(en["vaultMenu.close"], { name: "Personal" }) }));
    await userEvent.click(await within(sidebar()).findByRole("button", { name: en["vaultMenu.none"] }));
    // No line above the first item, no open vault to list.
    expect(menu().firstElementChild?.getAttribute("role")).not.toBe("separator");
    await userEvent.click(within(menu()).getByRole("menuitem", { name: /^Personal/ }));
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal"]);
    });
    expect(await within(sidebar()).findByRole("button", { name: say(en["vaultMenu.button"], { name: "Personal" }) })).toBeInTheDocument();
  });

  it("asks before Open folder… makes a plain folder a vault: Cancel leaves it, the answer makes it one", async () => {
    const { core, platform } = await start({ plainFolders: ["/home/me/Plain"] });
    platform.picked = "/home/me/Plain";
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: en["vault.open"] }));
    const dialog = await screen.findByRole("dialog", { name: say(en["vaultMenu.makeTitle"], { name: "Plain" }) });
    expect(within(dialog).getByText(en["vaultMenu.makeBody"])).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.opened).toEqual([]);
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: en["vault.open"] }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: en["vaultMenu.makeConfirm"] }));
    await waitFor(() => {
      expect(core.opened.map((o) => o.folder)).toEqual(["/home/me/Plain"]);
    });
    // The new vault gets the statuses in the user's language (R-3.1.65), as before.
    expect(core.opened[0]?.created?.statuses).toEqual([en["status.default.inProgress"], en["status.default.blocked"], en["status.default.waiting"]]);
  });

  it("opens a folder that is in a vault without asking, from the one field too", async () => {
    const { core, platform } = await start();
    platform.picked = "/home/me/Team";
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), en["vault.open"]);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(core.opened.map((o) => o.folder)).toEqual(["/home/me/Team"]);
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("asks in Settings too", async () => {
    const { core, platform } = await start({ plainFolders: ["/home/me/Plain"] });
    platform.picked = "/home/me/Plain";
    window.location.hash = "#/settings";
    await settle();
    await userEvent.click(await screen.findByRole("button", { name: en["vault.open"] }));
    expect(await screen.findByRole("dialog", { name: say(en["vaultMenu.makeTitle"], { name: "Plain" }) })).toBeInTheDocument();
    expect(core.opened).toEqual([]);
  });

  it("offers each recent vault that can be reached, and Clear recent, in the one field", async () => {
    const { core } = await start({ recent: [recent("Archive"), recent("Old", false)] });
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), "recent");
    const options = screen.getAllByRole("option").map((o) => o.textContent);
    expect(options.some((o) => o.includes(say(en["command.openRecent"], { name: "Archive" })))).toBe(true);
    expect(options.some((o) => o.includes(say(en["command.openRecent"], { name: "Old" })))).toBe(false);
    expect(options.some((o) => o.includes(en["command.clearRecent"]))).toBe(true);
    await userEvent.click(screen.getByRole("option", { name: new RegExp(say(en["command.openRecent"], { name: "Archive" })) }));
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal", "Archive"]);
    });
  });

  it("opens with Mod+Shift+O, and a vault chosen in the macOS menu's Open Recent opens the same way", async () => {
    const { core, platform } = await start({ recent: [recent("Archive")] });
    await userEvent.keyboard("{Control>}{Shift>}o{/Shift}{/Control}");
    expect(menu()).toBeInTheDocument();
    expect(menuButton("Personal")).toHaveAttribute("aria-keyshortcuts", "Control+Shift+O");
    await userEvent.keyboard("{Escape}");
    act(() => {
      present(platform.menu).fireOpenRecent("/home/me/Archive");
    });
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal", "Archive"]);
    });
  });

  // Regression (review, 2026-12-03): Mod+Shift+O set the phone's drawer open on a desktop too,
  // and its scrim took a column of the layout's grid, pushing the main area under the sidebar.
  it("opens the drawer with Mod+Shift+O only on a phone", async () => {
    await start();
    const drawerButton = screen.getByRole("button", { name: en["nav.openMenu"] });
    await userEvent.keyboard("{Control>}{Shift>}o{/Shift}{/Control}");
    expect(menu()).toBeInTheDocument();
    expect(document.querySelector(".scrim")).toBeNull();
    expect(drawerButton).toHaveAttribute("aria-expanded", "false");
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector(".scrim")).toBeNull();
  });

  it("opens the drawer with Mod+Shift+O on a phone, with the menu in it", async () => {
    media.width = 500;
    await start();
    await userEvent.keyboard("{Control>}{Shift>}o{/Shift}{/Control}");
    expect(menu()).toBeInTheDocument();
    expect(document.querySelector(".scrim")).not.toBeNull();
    expect(screen.getByRole("button", { name: en["nav.closeMenu"] })).toHaveAttribute("aria-expanded", "true");
  });

  // Regression (review, 2026-12-03): a failed Clear recent was only kept for Settings, said nowhere.
  it("says when Clear recent fails while a vault is open, and keeps the list", async () => {
    const { core } = await start({ recent: [recent("Archive")] });
    core.failNext("clearRecentVaults", new CoreError("unavailable"));
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: en["vaultMenu.clearRecent"] }));
    expect(await screen.findByText(en["error.unavailable"], { exact: false })).toBeInTheDocument();
    expect(core.data.recent.map((r) => r.name)).toEqual(["Archive"]);
  });

  // R-3.6.149: opening a vault, by any way, takes it off Open recent.
  it("takes a recent vault off Open recent when its folder is opened with Open folder…", async () => {
    const { platform } = await start({ recent: [recent("Archive")] });
    platform.picked = "/home/me/Archive";
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: en["vault.open"] }));
    await userEvent.click(await within(sidebar()).findByRole("button", { name: say(en["vaultMenu.button"], { name: en["search.allVaults"] }) }));
    await waitFor(() => {
      expect(labels().filter((l) => l.startsWith("Archive/"))).toEqual([]);
    });
    expect(within(menu()).getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual(["Personal", "Archive"]);
  });

  it("says when a recent vault can't be reached after all", async () => {
    const { core, platform } = await start({ recent: [recent("Archive", false)] });
    act(() => {
      present(platform.menu).fireOpenRecent("/home/me/Archive");
    });
    expect(await screen.findByText(say(en["vaultMenu.unreachableToast"], { path: "/home/me/Archive" }))).toBeInTheDocument();
    expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal"]);
  });

  it("on the web: the browser's storage and the folder picker, no Open recent", async () => {
    await start({ recent: [] }, "web");
    await userEvent.click(menuButton("Personal"));
    expect(within(menu()).queryByText(en["vaultMenu.recent"])).toBeNull();
    expect(labels()).toContain(en["vault.useBrowser"]);
  });
});

describe("R-3.6.149: names", () => {
  it("names a picked folder by its last folder, or the web's picked folder by its own name", () => {
    expect(keyName("/home/me/Plain")).toBe("Plain");
    expect(keyName("/home/me/Plain/")).toBe("Plain");
    expect(keyName("C:\\Users\\me\\Notizen für 2026")).toBe("Notizen für 2026");
    expect(keyName("folder:Notes#2#3")).toBe("Notes#2");
    expect(keyName("folder:Notes#1")).toBe("Notes");
  });

  it("knows the vault in view: the only one, or the one the route names", () => {
    const both = [VAULT, TEAM];
    expect(vaultInView({ section: "today" }, [VAULT])).toBe(VAULT);
    expect(vaultInView({ section: "today" }, both)).toBeUndefined();
    expect(vaultInView({ section: "notes", vault: TEAM.id }, both)).toBe(TEAM);
    expect(vaultInView({ section: "projects", vault: "gone" }, both)).toBeUndefined();
  });
});
