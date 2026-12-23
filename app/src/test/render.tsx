// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "../App";
import type { NotePath, VaultId, VaultScope, VaultSummary } from "../core/types";
import type { PlatformApi, ShellMenu } from "../platform/api";
import type { OfflineUse } from "../pwa/register";
import type { Platform } from "../shortcuts/keymap";
import type { FakeAccounts } from "./fakeAccounts";
import { createFakeAgents, type FakeAgents } from "./fakeAgents";
import { createFakeCore, type FakeCore } from "./fakeCore";
import { settle } from "./settle";
import type { AppState } from "../shell/AppState";
import en from "../i18n/locales/en-US.json";

export interface FakePlatform extends Omit<PlatformApi, "openFile" | "loadRemoteImage" | "agents" | "accounts" | "offlineUse"> {
  picked: string | null;
  /** Desktop only: a test sets it to see which files were opened in the system app. */
  openFile?: (vault: VaultId, path: NotePath) => Promise<void>;
  /** Desktop only: a test sets it to answer remote image loads as the shell would. */
  loadRemoteImage?: (url: string) => Promise<Blob>;
  /** Desktop only: the connect engine, its fixture data and its calls (R-3.6.75 to R-3.6.81). */
  agents?: FakeAgents;
  /** Desktop only, set by a test: accounts on sync servers and the vaults' connections (R-3.4.32 to R-3.4.34). */
  accounts?: FakeAccounts;
  /** Web only, set by a test: whether the browser keeps the app's files for use offline (R-3.12.13). */
  offlineUse?: () => Promise<OfflineUse>;
  /** The web addresses `openWebLink` was asked to open, in order. */
  readonly openedLinks: string[];
  /** Desktop only: how often the third-party notices were opened (R-3.6.145). */
  openedNotices: number;
  /** The errors reported through `reportError`, with their operation. */
  readonly reported: { readonly code: string; readonly operation: string }[];
  fireQuickCapture(): void;
  /** Desktop only: the app menu (R-3.6.107); `closeWindow` and `setLabels` calls are recorded. */
  menu?: FakeMenu;
}

/** The desktop shell's app menu, its "Close Tab" fired by a test. */
export interface FakeMenu extends ShellMenu {
  fireCloseTab(): void;
  /** "Open Recent" chose the vault in `folder` (R-3.6.149). */
  fireOpenRecent(folder: string): void;
  readonly closedWindows: number;
  readonly labels: Readonly<Record<string, string>>[];
}

function createFakeMenu(): FakeMenu {
  const listeners = new Set<() => void>();
  const recentListeners = new Set<(folder: string) => void>();
  const menu = {
    closedWindows: 0,
    labels: [] as Readonly<Record<string, string>>[],
    onCloseTab: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    fireCloseTab: () => {
      for (const listener of listeners) listener();
    },
    onOpenRecent: (listener: (folder: string) => void) => {
      recentListeners.add(listener);
      return () => {
        recentListeners.delete(listener);
      };
    },
    fireOpenRecent: (folder: string) => {
      for (const listener of recentListeners) listener(folder);
    },
    closeWindow: () => {
      menu.closedWindows += 1;
      return Promise.resolve();
    },
    setLabels: (labels: Readonly<Record<string, string>>) => {
      menu.labels.push(labels);
      return Promise.resolve();
    },
  };
  return menu;
}

export function createFakePlatform(kind: "desktop" | "web" = "desktop"): FakePlatform {
  const listeners = new Set<() => void>();
  const platform: FakePlatform = {
    kind,
    canPickFolder: kind === "desktop",
    browserStorage: kind === "web",
    privateWindow: false,
    picked: "/home/me/Personal",
    appInfo: () => Promise.resolve(null),
    pickFolder: () => Promise.resolve(platform.picked),
    ...(kind === "desktop" ? { agents: createFakeAgents(), menu: createFakeMenu() } : {}),
    openedLinks: [],
    openedNotices: 0,
    ...(kind === "desktop"
      ? {
          openThirdPartyNotices: () => {
            platform.openedNotices += 1;
            return Promise.resolve();
          },
        }
      : {}),
    openWebLink: (url) => {
      platform.openedLinks.push(url);
      return Promise.resolve();
    },
    reported: [],
    reportError: (error, operation) => {
      platform.reported.push({ code: error.code, operation });
    },
    onQuickCapture: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    fireQuickCapture: () => {
      for (const listener of listeners) listener();
    },
  };
  return platform;
}

export function renderApp({
  core = createFakeCore(),
  platform = createFakePlatform(),
  keyboard = "other",
  languages = ["en-US"],
}: { core?: FakeCore; platform?: FakePlatform; keyboard?: Platform; languages?: string[] } = {}) {
  const view = render(<App core={core} platform={platform} keyboard={keyboard} languages={languages} />);
  return { ...view, core, platform };
}

/** Shows the Inbox of `core` and waits for the row titled `first`: the Inbox's task list. */
export async function showInbox(core: FakeCore, first: string): Promise<HTMLElement> {
  window.location.hash = "#/inbox";
  renderApp({ core });
  const list = await screen.findByRole("tree", { name: en["nav.inbox"] });
  await within(list).findByText(first);
  return list;
}

/** A task list's row (its tree item) holding the text `title`. */
export const rowOf = (list: HTMLElement, title: string): HTMLElement => present(within(list).getByText(title).closest<HTMLElement>("[role=treeitem]"));

/** Opens a row's details from its button and waits for the panel. */
export async function openDetails(list: HTMLElement, title: string): Promise<HTMLElement> {
  await userEvent.click(within(rowOf(list, title)).getByRole("button", { name: en["task.openDetails"].replace("{title}", title) }));
  return await screen.findByRole("complementary", { name: title });
}

/** Waits until the app has asked the core for its vaults and rendered the main area, then lets
 * the loads that rendering started (the sidebar's lists, the notes tree) finish inside act, so
 * none of them updates the app after a short test has ended (a flaky act warning otherwise). */
export async function ready(): Promise<void> {
  await screen.findByRole("heading", { level: 1 });
  await settle();
}

/** An element's text as it is read out: without what is hidden from assistive technology. */
export function spokenText(element: Element): string {
  const copy = element.cloneNode(true) as Element;
  for (const hidden of copy.querySelectorAll('[aria-hidden="true"]')) hidden.remove();
  return copy.textContent;
}

/** The app at the notes page with `core`, once ready; the sidebar notes tree's row named `name`. */
export async function notesTreeRow(core: FakeCore, name: string): Promise<HTMLElement> {
  window.location.hash = "#/notes";
  renderApp({ core });
  await ready();
  const sidebar = document.getElementById("sidebar");
  if (sidebar === null) throw new Error("no sidebar");
  const tree = await within(sidebar).findByRole("tree", { name: en["nav.notes"] });
  return await within(tree).findByRole("treeitem", { name });
}

/** The value, or a test failure when it is missing. */
export function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("expected a value");
  return value;
}

/** A notes-tree folder row's chevron, which opens and closes it (a click on the row opens its
 * index.md when it has one). */
export function toggleOf(row: HTMLElement): HTMLElement {
  return present(row.querySelector<HTMLElement>(".tree__toggle"));
}

/** The app state a component under test sees: `vault` mounted and chosen, in `scope` (that vault
 * by default), with no reload, folder or error. */
export function appStateOf(vault: VaultSummary, scope: VaultScope = { kind: "vault", vault: vault.id }): AppState {
  return {
    vaults: [vault],
    vault,
    target: vault,
    scope,
    chosen: null,
    shown: scope,
    choose: () => undefined,
    revision: 0,
    bump: () => undefined,
    vaultError: null,
    openFolder: () => Promise.resolve(),
    openBrowserVault: () => Promise.resolve(),
    closeVault: () => Promise.resolve(),
    unavailable: [],
    retryVault: () => Promise.resolve(),
    forgetVault: () => Promise.resolve(),
    recent: [],
    openRecent: () => Promise.resolve(),
    clearRecent: () => Promise.resolve(),
    refreshRecent: () => undefined,
    makeVault: null,
  };
}
