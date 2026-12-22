// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.149 (docs/proposals/vault-menu.md): the vault menu at the sidebar's top, "Open recent",
// "Open folder…" asking before a plain folder becomes a vault (Q2 (a), assumed 2026-12-03), Close,
// Mod+Shift+O, the one field's commands and the macOS menu's "Open Recent".
import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../core/errors";
import type { Bookmark, NotePath, NoteSummary, ProcedureSummary, RecentVault, VaultId, VaultSummary } from "../core/types";
import en from "../i18n/locales/en-US.json";
import { project } from "../test/demoData";
import { createFakeCore, okResult, task, VAULT } from "../test/fakeCore";
import { createFakePlatform, present, ready, renderApp } from "../test/render";
import { settle } from "../test/settle";
import { media } from "../test/setup";
import { rememberNote } from "./notes/recent";
import { vaultToChoose } from "./VaultMenu";
import { chosenVault, folderName as keyName, VAULT_CHOICE_KEY } from "./useVaultState";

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

async function start(init: Parameters<typeof createFakeCore>[0] = {}, kind: "desktop" | "web" = "desktop", hash = "#/today") {
  const core = createFakeCore({ vaults: [VAULT], ...init });
  const platform = createFakePlatform(kind);
  window.location.hash = hash;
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
    // Two open: the button says "All vaults", and Archive is no longer recent.
    await userEvent.click(await within(sidebar()).findByRole("button", { name: say(en["vaultMenu.button"], { name: en["search.allVaults"] }) }));
    expect(labels().filter((l) => l.startsWith("Archive/"))).toEqual([]);
    // "All vaults" is one of the choices, and with it chosen each open vault can be closed
    // (R-3.6.149, assumed 2026-12-07; docs/decisions/2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and.md).
    expect(within(menu()).getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual([en["search.allVaults"], "Personal", "Archive"]);
    expect(within(menu()).getAllByRole("menuitem", { name: /^Close/ }).map((i) => i.textContent)).toEqual([say(en["vaultMenu.close"], { name: "Personal" }), say(en["vaultMenu.close"], { name: "Archive" })]);
  });

  // The choice is the app's, not the Notes place's (owner, 2026-12-07; decision
  // 2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and, replacing the
  // `#/notes?vault=` route of review question app-ui#8 as what names the vault in view).
  it("keeps the chosen vault in view from place to place, and shows only its tasks and projects", async () => {
    await start({
      vaults: [VAULT, TEAM],
      tasks: { today: [task("Personal errand"), task("Team review", { vault: TEAM.id })], inbox: [task("Personal idea"), task("Team idea", { vault: TEAM.id })] },
      projects: [project("website", "Website", "active"), { ...project("launch", "Launch", "active"), vault: TEAM.id }],
    });
    expect(await screen.findByText("Personal errand")).toBeInTheDocument();
    await userEvent.click(menuButton(en["search.allVaults"]));
    expect(within(menu()).getByRole("menuitemradio", { name: en["search.allVaults"] })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    // The place stays; its list shows the chosen vault's tasks only.
    expect(window.location.hash).toBe("#/today");
    await waitFor(() => {
      expect(screen.queryByText("Personal errand")).toBeNull();
    });
    expect(screen.getByText("Team review")).toBeInTheDocument();
    // The sidebar's projects are the chosen vault's.
    expect(within(sidebar()).getByRole("link", { name: /Launch/ })).toBeInTheDocument();
    expect(within(sidebar()).queryByRole("link", { name: /Website/ })).toBeNull();
    // Another place (the task bar's Inbox) keeps the choice.
    await userEvent.click(within(sidebar()).getByRole("link", { name: en["nav.inbox"] }));
    expect(await screen.findByText("Team idea")).toBeInTheDocument();
    expect(screen.queryByText("Personal idea")).toBeNull();
    expect(menuButton("Team")).toBeInTheDocument();
    await userEvent.click(menuButton("Team"));
    expect(within(menu()).getByRole("menuitemradio", { name: "Team" })).toHaveAttribute("aria-checked", "true");
    // Chosen, the vault is the one Close is offered for.
    expect(within(menu()).getAllByRole("menuitem", { name: /^Close/ }).map((i) => i.textContent)).toEqual([say(en["vaultMenu.close"], { name: "Team" })]);
    // "All vaults" brings every vault's tasks back (R-3.6.30).
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: en["search.allVaults"] }));
    expect(await screen.findByText("Personal idea")).toBeInTheDocument();
    expect(screen.getByText("Team idea")).toBeInTheDocument();
    expect(window.localStorage.getItem(VAULT_CHOICE_KEY)).toBeNull();
  });

  it("captures into the chosen vault, and with All vaults into the first", async () => {
    const { core, platform } = await start({ vaults: [VAULT, TEAM] });
    const capture = async (text: string) => {
      act(() => {
        platform.fireQuickCapture();
      });
      const dialog = await screen.findByRole("dialog", { name: en["capture.title"] });
      await userEvent.type(within(dialog).getByRole("combobox", { name: en["capture.label"] }), text);
      await userEvent.click(within(dialog).getByRole("button", { name: en["capture.submit"] }));
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
    };
    await capture("Both");
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    await capture("Team only");
    expect(core.captured.map((c) => [c.vault, c.text])).toEqual([
      [VAULT.id, "Both"],
      [TEAM.id, "Team only"],
    ]);
  });

  // Review question app-ui#3 (assumed 2026-12-07): every new thing goes to the chosen vault, so
  // New project neither lands in another vault nor switches the choice to it.
  it("makes a new project in the chosen vault, which stays chosen", async () => {
    const { core } = await start({ vaults: [VAULT, TEAM] });
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    await userEvent.click(within(sidebar()).getByRole("button", { name: en["project.new"] }));
    await userEvent.type(within(screen.getByRole("dialog")).getByRole("textbox", { name: en["notes.name"] }), "Kitchen{Enter}");
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: TEAM.id, ops: [{ kind: "create_project", name: "Kitchen", folder: "" }] });
    });
    await settle();
    expect(menuButton("Team")).toBeInTheDocument();
  });

  // Owner, 2026-12-07: "On the notes view, it doesn't really obey the choice either, you can
  // select, but both vaults are still visible."
  it("shows only the chosen vault's notes tree in the Notes tab", async () => {
    await start({ vaults: [VAULT, TEAM] });
    await userEvent.click(within(sidebar()).getByRole("tab", { name: en["nav.notes"] }));
    expect(await within(sidebar()).findByRole("heading", { name: "Personal" })).toBeInTheDocument();
    expect(within(sidebar()).getByRole("heading", { name: "Team" })).toBeInTheDocument();
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    await waitFor(() => {
      expect(within(sidebar()).queryByRole("heading", { name: "Personal" })).toBeNull();
    });
    expect(within(sidebar()).getByRole("heading", { name: "Team" })).toBeInTheDocument();
    await userEvent.click(menuButton("Team"));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: en["search.allVaults"] }));
    expect(await within(sidebar()).findByRole("heading", { name: "Personal" })).toBeInTheDocument();
  });

  it("remembers the chosen vault on this device, across a restart", async () => {
    await start({ vaults: [VAULT, TEAM] });
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    expect(window.localStorage.getItem(VAULT_CHOICE_KEY)).toBe(TEAM.id);
    cleanup();
    await start({ vaults: [VAULT, TEAM] }, "desktop", "#/inbox");
    expect(menuButton("Team")).toBeInTheDocument();
  });

  it("falls back to All vaults when the remembered vault is not open", async () => {
    window.localStorage.setItem(VAULT_CHOICE_KEY, "v-gone");
    await start({ vaults: [VAULT, TEAM] });
    expect(menuButton(en["search.allVaults"])).toBeInTheDocument();
    expect(window.localStorage.getItem(VAULT_CHOICE_KEY)).toBeNull();
  });

  it("makes an opened item's vault the chosen one, so the menu names what is shown", async () => {
    window.localStorage.setItem(VAULT_CHOICE_KEY, VAULT.id);
    await start({ vaults: [VAULT, TEAM] });
    expect(menuButton("Personal")).toBeInTheDocument();
    window.location.hash = `#/notes/Inbox.md?vault=${TEAM.id}`;
    await waitFor(() => {
      expect(menuButton("Team")).toBeInTheDocument();
    });
    // Choosing another vault while an item of this one is shown gives way to the Notes place.
    await userEvent.click(menuButton("Team"));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Personal" }));
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes");
    });
    expect(menuButton("Personal")).toBeInTheDocument();
  });

  it("chooses a vault opened while one is chosen; with All vaults chosen, All vaults stays", async () => {
    const { core } = await start({ vaults: [VAULT, TEAM], recent: [recent("Archive"), recent("Old")] });
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: /^Archive/ }));
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal", "Team", "Archive"]);
    });
    expect(menuButton(en["search.allVaults"])).toBeInTheDocument();
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
    await userEvent.click(menuButton("Team"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: /^Old/ }));
    expect(await within(sidebar()).findByRole("button", { name: say(en["vaultMenu.button"], { name: "Old" }) })).toBeInTheDocument();
  });

  it("closes the chosen vault, which then heads Open recent; the remaining vault is in view", async () => {
    const { core } = await start({ vaults: [VAULT, TEAM] });
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: "Team" }));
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

  /** Picks `folder` with Open folder… from the vault menu; resolves to the question it asks. */
  async function pickPlain(platform: ReturnType<typeof createFakePlatform>, folder: string): Promise<HTMLElement> {
    platform.picked = `/home/me/${folder}`;
    await userEvent.click(menuButton("Personal"));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: en["vault.open"] }));
    return screen.findByRole("dialog", { name: say(en["vaultMenu.makeTitle"], { name: folder }) });
  }

  /** Answers the question "Make it a vault"; resolves to what the core was asked to create. */
  async function makeIt(core: ReturnType<typeof createFakeCore>, dialog: HTMLElement) {
    await userEvent.click(within(dialog).getByRole("button", { name: en["vaultMenu.makeConfirm"] }));
    await waitFor(() => {
      expect(core.opened.map((o) => o.folder)).toEqual(["/home/me/Plain"]);
    });
    // The new vault gets the statuses in the user's language (R-3.1.65), whatever the answer.
    expect(core.opened[0]?.created?.statuses).toEqual([en["status.default.inProgress"], en["status.default.blocked"], en["status.default.waiting"]]);
    return core.opened[0]?.created;
  }

  const startersBox = (dialog: HTMLElement) => within(dialog).getByRole("checkbox", { name: en["template.addStarters"] });

  it("asks before Open folder… makes a plain folder a vault: Cancel leaves it, the answer makes it one", async () => {
    const { core, platform } = await start({ plainFolders: ["/home/me/Plain"] });
    const dialog = await pickPlain(platform, "Plain");
    expect(within(dialog).getByText(en["vaultMenu.makeBody"])).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.opened).toEqual([]);
    // Left ticked, as it starts, "Add starter templates" gives it the starters (R-3.6.149).
    expect((await makeIt(core, await pickPlain(platform, "Plain")))?.starters).toBe(true);
  });

  // R-3.6.149 (owner 2026-12-10; decision 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md):
  // the question asks whether the new vault gets the starter templates, ticked at first.
  it("asks whether the new vault gets the starter templates, ticked at first; unticked, it gets none", async () => {
    const { core, platform } = await start({ plainFolders: ["/home/me/Plain"] });
    const dialog = await pickPlain(platform, "Plain");
    const box = startersBox(dialog);
    expect(box).toBeChecked();
    expect(box).toHaveAccessibleDescription(en["vaultMenu.makeStartersHint"]);
    await userEvent.click(box);
    expect(box).not.toBeChecked();
    expect((await makeIt(core, dialog))?.starters).toBe(false);
  });

  it("asks afresh each time: unticked once, the next question starts ticked again", async () => {
    const { core, platform } = await start({ plainFolders: ["/home/me/Plain", "/home/me/Other"] });
    const first = await pickPlain(platform, "Plain");
    await userEvent.click(startersBox(first));
    await userEvent.click(within(first).getByRole("button", { name: en["capture.cancel"] }));
    expect(startersBox(await pickPlain(platform, "Other"))).toBeChecked();
    expect(core.opened).toEqual([]);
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
    await userEvent.keyboard("{Control>}{Shift>}o{/Shift}{/Control}");
    expect(menu()).toBeInTheDocument();
    expect(document.querySelector(".scrim")).toBeNull();
    // A desktop has no bottom bar to open a drawer from (R-3.6.171).
    expect(screen.queryByRole("navigation", { name: en["nav.bar"] })).toBeNull();
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector(".scrim")).toBeNull();
  });

  it("opens the drawer with Mod+Shift+O on a phone, with the menu in it", async () => {
    media.width = 500;
    await start();
    await userEvent.keyboard("{Control>}{Shift>}o{/Shift}{/Control}");
    expect(menu()).toBeInTheDocument();
    expect(document.querySelector(".scrim")).not.toBeNull();
    // The drawer is open, as the bottom bar's More shows (R-3.6.171).
    expect(document.getElementById("sidebar")).toHaveClass("sidebar--open");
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
    // "All vaults" is a choice of its own (R-3.6.149, assumed 2026-12-07).
    expect(within(menu()).getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual([en["search.allVaults"], "Personal", "Archive"]);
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

describe("R-3.6.149: closing with All vaults chosen", () => {
  it("closes any open vault, and All vaults stays chosen", async () => {
    const ARCHIVE = { ...TEAM, id: "v-archive" as VaultId, name: "Archive" };
    const { core } = await start({ vaults: [VAULT, TEAM, ARCHIVE] });
    await userEvent.click(menuButton(en["search.allVaults"]));
    await userEvent.click(within(menu()).getByRole("menuitem", { name: say(en["vaultMenu.close"], { name: "Team" }) }));
    await waitFor(() => {
      expect(core.data.vaults.map((v) => v.name)).toEqual(["Personal", "Archive"]);
    });
    expect(menuButton(en["search.allVaults"])).toBeInTheDocument();
  });
});

// R-3.6.149 (assumed 2026-12-07; decision 2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and):
// each place the chosen vault narrows, and what new things in them go to.
describe("R-3.6.149: what the chosen vault narrows", () => {
  const chooseTeam = () => {
    window.localStorage.setItem(VAULT_CHOICE_KEY, TEAM.id);
  };
  const choose = async (from: string, to: string) => {
    await userEvent.click(menuButton(from));
    await userEvent.click(within(menu()).getByRole("menuitemradio", { name: to }));
  };
  const titled = (vault: VaultId, path: string, title: string): NoteSummary => ({ vault, path: path as NotePath, title });
  const procedure = (vault: VaultId, title: string): ProcedureSummary => ({ vault, path: `procedures/${title}.md` as NotePath, title, project: null, inputs: [] });
  const bookmark = (path: string, title: string): Bookmark => ({
    line: 3,
    link: { kind: "note", syntax: "wiki", target: title, heading: null },
    text: null,
    state: { kind: "note", path: path as NotePath, title, heading_found: null },
  });
  const linkNames = (region: HTMLElement) => within(region).getAllByRole("link").map((l) => l.textContent);

  it("adds tasks from a template in the Inbox to the chosen vault's inbox, from its own templates", async () => {
    chooseTeam();
    const { core } = await start({ vaults: [VAULT, TEAM], templates: [titled(VAULT.id, "templates/Home.md", "Home chores"), titled(TEAM.id, "templates/Sprint.md", "Sprint start")] }, "desktop", "#/inbox");
    await userEvent.click(await screen.findByRole("button", { name: en["print.listMenu"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["template.addTasks"] }));
    await userEvent.click(await screen.findByRole("option", { name: /Sprint start/u }));
    await waitFor(() => {
      expect(core.applied.flatMap((a) => a.ops.filter((op) => op.kind === "add_tasks_from_template").map((op) => ({ vault: a.vault, op })))).toEqual([
        { vault: TEAM.id, op: { kind: "add_tasks_from_template", template: "templates/Sprint.md", target: { kind: "inbox" } } },
      ]);
    });
    await settle();
  });

  it("lists only the chosen vault's projects on the Projects page and its views on the Views page; All vaults brings both back", async () => {
    chooseTeam();
    await start(
      {
        vaults: [VAULT, TEAM],
        projects: [project("website", "Website", "active"), { ...project("launch", "Launch", "active"), vault: TEAM.id }],
        views: [titled(VAULT.id, "views/Errands.md", "Errands"), titled(TEAM.id, "views/Sprint.md", "Sprint board")],
      },
      "desktop",
      "#/projects",
    );
    const main = () => present(document.querySelector("main"));
    expect(await within(main()).findByRole("link", { name: /Launch/ })).toBeInTheDocument();
    expect(within(main()).queryByRole("link", { name: /Website/ })).toBeNull();
    window.location.hash = "#/views";
    expect(await within(main()).findByRole("link", { name: "Sprint board" })).toBeInTheDocument();
    expect(within(main()).queryByRole("link", { name: "Errands" })).toBeNull();
    await choose("Team", en["search.allVaults"]);
    expect(await within(main()).findByRole("link", { name: "Errands" })).toBeInTheDocument();
    expect(within(main()).getByRole("link", { name: "Sprint board" })).toBeInTheDocument();
    window.location.hash = "#/projects";
    expect(await within(main()).findByRole("link", { name: /Website/ })).toBeInTheDocument();
    expect(within(main()).getByRole("link", { name: /Launch/ })).toBeInTheDocument();
  });

  it("opens the chosen vault's Today's note", async () => {
    chooseTeam();
    const { core } = await start({ vaults: [VAULT, TEAM] }, "desktop", "#/notes");
    core.result = () => okResult();
    await userEvent.click(await screen.findByRole("button", { name: en["daily.title"] }));
    await waitFor(() => {
      expect(core.applied.filter((a) => a.ops.some((op) => op.kind === "open_daily_note")).map((a) => a.vault)).toEqual([TEAM.id]);
    });
  });

  it("lists only the chosen vault's procedures, bookmarks and recent notes in the Notes tab", async () => {
    chooseTeam();
    rememberNote(VAULT.id, "Groceries.md");
    rememberNote(TEAM.id, "Standup.md");
    await start(
      {
        vaults: [VAULT, TEAM],
        procedures: [procedure(VAULT.id, "Move house"), procedure(TEAM.id, "Onboarding")],
        bookmarks: { [VAULT.id]: [bookmark("Garden.md", "Garden")], [TEAM.id]: [bookmark("Roadmap.md", "Roadmap")] },
        noteList: [titled(VAULT.id, "Groceries.md", "Groceries"), titled(TEAM.id, "Standup.md", "Standup")],
      },
      "desktop",
      "#/notes",
    );
    const procedures = await within(sidebar()).findByRole("region", { name: en["procedure.list"] });
    expect(linkNames(procedures)).toEqual(["Onboarding"]);
    const bookmarks = await within(sidebar()).findByRole("navigation", { name: en["bookmarks.title"] });
    expect(linkNames(bookmarks)).toEqual(["Roadmap"]);
    const recentList = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    await waitFor(() => {
      expect(linkNames(recentList)).toEqual(["Standup"]);
    });
    await choose("Team", en["search.allVaults"]);
    await waitFor(() => {
      expect(linkNames(within(sidebar()).getByRole("navigation", { name: en["bookmarks.title"] }))).toEqual(["Garden", "Roadmap"]);
    });
    await waitFor(() => {
      expect(linkNames(within(sidebar()).getByRole("list", { name: en["notes.recent"] }))).toEqual(["Standup", "Groceries"]);
    });
  });

  // Review finding app-ui#3: the one field's Start procedure, New procedure and New note from
  // template make their note in the chosen vault (decision 2026-12-07, amended), not the first.
  describe("the one field's commands make their note in the chosen vault", () => {
    const run = async (command: string) => {
      chooseTeam();
      const started = await start(
        {
          vaults: [VAULT, TEAM],
          procedures: [procedure(VAULT.id, "Move house"), procedure(TEAM.id, "Onboarding")],
          templates: [titled(VAULT.id, "templates/Home.md", "Home chores"), titled(TEAM.id, "templates/Sprint.md", "Sprint start")],
        },
        "desktop",
        "#/inbox",
      );
      await userEvent.keyboard("{Control>}k{/Control}");
      await userEvent.type(await screen.findByRole("combobox", { name: en["palette.title"] }), command);
      await userEvent.click(await screen.findByRole("option", { name: command }));
      return started;
    };
    const pick = async (title: string, name: string) => {
      const picker = await screen.findByRole("dialog", { name: title });
      const options = await within(picker).findAllByRole("option");
      expect(options.map((o) => o.querySelector(".palette__hit-title")?.textContent)).toEqual([name]);
      await userEvent.click(present(options[0]));
    };
    const madeIn = (core: Awaited<ReturnType<typeof start>>["core"], kind: string) => core.applied.filter((a) => a.ops.some((op) => op.kind === kind)).map((a) => a.vault);

    it("Start procedure", async () => {
      const { core } = await run(en["procedure.startCommand"]);
      await pick(en["procedure.startCommand"], "Onboarding");
      const dialog = await screen.findByRole("dialog", { name: say(en["procedure.startTitle"], { title: "Onboarding" }) });
      await userEvent.click(within(dialog).getByRole("button", { name: en["procedure.startButton"] }));
      await waitFor(() => {
        expect(madeIn(core, "start_procedure")).toEqual([TEAM.id]);
      });
      await settle();
    });

    it("New procedure", async () => {
      const { core } = await run(en["procedure.new"]);
      await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Hand-over{Enter}");
      // One create_procedure since decision 2026-12-09-procedures-explain-themselves (R-3.1.90).
      await waitFor(() => {
        expect(madeIn(core, "create_procedure")).toEqual([TEAM.id]);
      });
      await settle();
    });

    it("New note from template", async () => {
      const { core } = await run(en["template.newNoteCommand"]);
      await pick(en["template.newNoteCommand"], "Sprint start");
      await userEvent.type(await screen.findByRole("textbox", { name: en["notes.name"] }), "Retro{Enter}");
      await waitFor(() => {
        expect(madeIn(core, "create_note")).toEqual([TEAM.id]);
      });
      await settle();
    });
  });

  // Review finding app-ui#1: the Agents page's starter tasks make their project in the chosen vault.
  it("adds the starter tasks' project to the chosen vault", async () => {
    chooseTeam();
    const { core } = await start({ vaults: [VAULT, TEAM] }, "desktop", "#/agents");
    const offer = await screen.findByRole("region", { name: en["agentsPage.starter.title"] });
    await userEvent.click(within(offer).getByRole("button", { name: en["agentsPage.starter.add"] }));
    await waitFor(() => {
      expect(core.applied.map((a) => a.vault)).toEqual([TEAM.id, TEAM.id]);
    });
    expect(core.applied[0]?.ops[0]?.kind).toBe("create_project");
    await settle();
  });

  // Review finding app-ui#2: a view saved with the Vault field on All vaults has no vault of its
  // own, so it goes to the chosen vault, where the Views page shows it.
  it("saves a search over All vaults as a view in the chosen vault", async () => {
    chooseTeam();
    const { core } = await start({ vaults: [VAULT, TEAM] }, "desktop", "#/search");
    const field = await screen.findByRole("combobox", { name: en["search.vault"] });
    await userEvent.selectOptions(field, en["search.allVaults"]);
    await userEvent.type(screen.getByRole("searchbox", { name: en["search.field"] }), "errand");
    await userEvent.click(screen.getByRole("button", { name: en["search.saveView"] }));
    const dialog = await screen.findByRole("dialog", { name: en["search.saveViewTitle"] });
    await userEvent.type(within(dialog).getByRole("textbox", { name: en["notes.name"] }), "Errands");
    await userEvent.click(within(dialog).getByRole("button", { name: en["notes.save"] }));
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: TEAM.id, ops: [{ kind: "create_view", name: "Errands", query: "errand" }] });
    });
    await settle();
  });

  it("starts the search page's Vault field at the chosen vault", async () => {
    chooseTeam();
    await start({ vaults: [VAULT, TEAM] }, "desktop", "#/search");
    expect(await screen.findByRole("combobox", { name: en["search.vault"] })).toHaveValue(TEAM.id);
  });

  // Regression: choosing the vault of the note shown closed it for the Notes place.
  it("keeps a note open when its own vault is chosen", async () => {
    await start({ vaults: [VAULT, TEAM] }, "desktop", `#/notes/Inbox.md?vault=${TEAM.id}`);
    await choose(en["search.allVaults"], "Team");
    await settle();
    expect(window.location.hash).toBe(`#/notes/Inbox.md?vault=${TEAM.id}`);
    expect(menuButton("Team")).toBeInTheDocument();
  });

  // Regression: a vault opened again with Try again stayed out of view while another was chosen.
  it("chooses a vault opened again with Try again while one is chosen", async () => {
    const USB = "/media/usb/Archive";
    chooseTeam();
    await start({ vaults: [VAULT, TEAM], unavailable: [USB] }, "desktop", "#/settings");
    expect(menuButton("Team")).toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: en["settings.retryVault"] }));
    expect(await within(sidebar()).findByRole("button", { name: say(en["vaultMenu.button"], { name: "Archive" }) })).toBeInTheDocument();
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

  it("knows the chosen vault: one of several open, else none", () => {
    expect(chosenVault(TEAM.id, [VAULT, TEAM])).toBe(TEAM);
    expect(chosenVault(TEAM.id, [TEAM])).toBeNull();
    expect(chosenVault("gone", [VAULT, TEAM])).toBeNull();
    expect(chosenVault(null, [VAULT, TEAM])).toBeNull();
    expect(chosenVault(TEAM.id, null)).toBeNull();
  });

  it("knows which vault a route makes the chosen one", () => {
    const both = [VAULT, TEAM];
    // Places never change the choice.
    expect(vaultToChoose({ section: "today" }, both, TEAM)).toBeUndefined();
    expect(vaultToChoose({ section: "projects" }, both, TEAM)).toBeUndefined();
    // An item of another vault does, its vault named or the first one's.
    expect(vaultToChoose({ section: "notes", path: "Inbox.md", vault: TEAM.id }, both, VAULT)).toBe(TEAM.id);
    expect(vaultToChoose({ section: "projects", key: "Launch" }, both, TEAM)).toBe(VAULT.id);
    expect(vaultToChoose({ section: "views", path: "views/Mine.md", vault: TEAM.id }, both, VAULT)).toBe(TEAM.id);
    // Not with All vaults chosen, the item's own vault, one vault open or a vault not open.
    expect(vaultToChoose({ section: "notes", path: "Inbox.md", vault: TEAM.id }, both, null)).toBeUndefined();
    expect(vaultToChoose({ section: "notes", path: "Inbox.md", vault: TEAM.id }, both, TEAM)).toBeUndefined();
    expect(vaultToChoose({ section: "notes", path: "Inbox.md" }, [VAULT], null)).toBeUndefined();
    expect(vaultToChoose({ section: "notes", path: "Inbox.md", vault: "gone" }, both, VAULT)).toBeUndefined();
    // The Notes place naming a vault (an older link, review question app-ui#8) chooses it.
    expect(vaultToChoose({ section: "notes", vault: TEAM.id }, both, null)).toBe(TEAM.id);
  });
});
