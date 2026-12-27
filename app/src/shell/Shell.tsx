// SPDX-License-Identifier: AGPL-3.0-or-later
import { type ComponentProps, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useCore } from "../core/CoreProvider";
import { useT } from "../i18n/useT";
import { applyChangeCheck, readChangeCheck } from "../platform/changeCheck";
import { usePlatform } from "../platform/PlatformProvider";
import { SECTIONS } from "../routing/routes";
import { requestAttach } from "./attachments/attach";
import { requestGoToHeading } from "./editor/outlineTree";
import { isNotePath } from "./attachments/files";
import { useRoute } from "../routing/useRoute";
import { ariaChord, formatChord, SHORTCUTS, type Chord, type Platform } from "../shortcuts/keymap";
import { useShortcuts } from "../shortcuts/useShortcuts";
import { THEME_PREFERENCES } from "../theme/theme";
import { useTheme } from "../theme/ThemeProvider";
import { AppStateProvider, revisionOf } from "./AppState";
import { CaptureDialog, type CaptureDraft } from "./CaptureDialog";
import { SearchOrCommand } from "./search/SearchOrCommand";
import type { Command } from "./commands";
import { EmptyState } from "./EmptyState";
import { CoreErrorMessage } from "./CoreErrorMessage";

import { writeDeviceSetting } from "../platform/deviceSettings";
import { formatHash } from "../routing/routes";
import { rememberNote } from "./notes/recent";
import { useOpenDailyNote } from "./notes/daily";
import { useBookmarkItem } from "./notes/bookmarks";
import type { NotePath, VaultId } from "../core/types";
import { CommandNewNoteFromTemplate } from "./notes/templates";
import { CommandNewProcedure, CommandStartProcedure } from "./notes/procedures";
import { initialTab, SIDEBAR_LABELS, SIDEBAR_TAB_KEY, tabOfRoute, type SidebarTab } from "./sidebarItems";
import { Sidebar } from "./Sidebar";
import { waitingDecisions } from "./agents/agents";
import { AgentsProvider, useAgentsSource } from "./agents/SharedAgents";
import { ConflictsProvider, useConflictsSource } from "./SharedConflicts";
import { SyncPeopleProvider } from "./syncPeople";
import { SyncNotice } from "./SyncNotice";
import { ToastProvider, useToast } from "./Toast";
import { UpdatesProvider } from "./updates/Updates";
import { WebUpdateBar } from "./updates/WebUpdates";
import { OutcomeProvider } from "./tasks/Outcome";
import { useLoad } from "./useLoad";
import { useVaultState } from "./useVaultState";
import { SectionHeading, TITLES } from "./views/Main";
import { LayoutActionsProvider, useLayoutModel, useRegionKeys } from "./layout/useLayout";
import { Workspace } from "./layout/Workspace";
import { SidebarHandle } from "./layout/PanelHandles";
import { PhoneBar } from "./layout/PhoneBar";
import { restoreWidths } from "./layout/panelWidths";
import type { Route } from "../routing/routes";
import { useCanPrint } from "./print/printing";
import { PrintRoot } from "./print/PrintRoot";
import { usePrint } from "./print/usePrint";
import { KeyboardPlatform } from "../shortcuts/KeyboardPlatform";
import { menuOwningCloseKey, useAppMenu } from "./appMenu";
import { useContextCommands } from "./contextCommands";
import { installContextMenuRule } from "./ui/contextMenu";
import { MakeVaultDialog, vaultToChoose } from "./VaultMenu";
import { serverChoiceOf, VaultOpeners } from "./VaultOpeners";

const THEME_COMMANDS = { system: "command.themeSystem", light: "command.themeLight", dark: "command.themeDark" } as const;

type Overlay = "none" | "palette" | "capture";

/**
 * The one field (R-3.6.54) with the app's commands and, after them in Actions, what the focused or
 * selected thing offers (a table's actions while a cell is, R-3.6.65). Only the open field follows
 * those: a table publishes them on every parse, which must not re-render the shell.
 */
function Palette({ commands, ...props }: ComponentProps<typeof SearchOrCommand>) {
  const contextual = useContextCommands();
  const all = useMemo(() => [...commands, ...contextual], [commands, contextual]);
  return <SearchOrCommand commands={all} {...props} />;
}

export function Shell({ platform: keyboardPlatform }: { readonly platform: Platform }) {
  return (
    <KeyboardPlatform.Provider value={keyboardPlatform}>
      <ToastProvider>
        <OutcomeProvider>
          <ShellBody platform={keyboardPlatform} />
        </OutcomeProvider>
      </ToastProvider>
    </KeyboardPlatform.Provider>
  );
}

function ShellBody({ platform: keyboardPlatform }: { readonly platform: Platform }) {
  const t = useT();
  const core = useCore();
  const platform = usePlatform();
  // Open from server or Sign in to a server among the start page's ways in: its text names it.
  const serverChoice = serverChoiceOf(platform) !== undefined;
  const toast = useToast();
  const { navigate } = useRoute();
  const { setPreference } = useTheme();
  const state = useVaultState();
  const { vaults, vault, target, vaultError, openFolder, scope, bump, recent, openRecent, clearRecent, makeVault } = state;
  // The open vaults whose people the shell is asked for (app-sync §3.6, §3.7).
  const vaultIds = useMemo(() => (vaults ?? []).map((v) => v.id), [vaults]);
  // The main area's panes and tabs (R-3.6.107); the address is the active tab's route (R-3.6.110).
  const layoutModel = useLayoutModel({ core, vaults, platform: keyboardPlatform });
  const { route, narrow, room, tabCount, paneTabs, split, openTabs, actions: layoutActions, closeActive: closeTab, moveActive, cycle, toggleSplit, activate: activateTab } = layoutModel;
  const [overlay, setOverlay] = useState<Overlay>("none");
  const [drawer, setDrawer] = useState(false);
  // Only a phone's sidebar is a drawer: one left open as the window widens past 768 px (a phone
  // turned on its side, R-3.6.171) closes, so its scrim never takes a column of the desktop grid
  // and turning back shows the page, not a drawer nothing opened. Set while rendering, as React
  // adjusts state to a changed value, so no frame shows the scrim in the grid.
  const [wasNarrow, setWasNarrow] = useState(narrow);
  if (wasNarrow !== narrow) {
    setWasNarrow(narrow);
    if (!narrow) setDrawer(false);
  }
  // The vault menu (R-3.6.149): its button, or Mod+Shift+O, which opens the drawer on a phone.
  const [vaultMenu, setVaultMenu] = useState(false);
  const openVaultMenu = useCallback(() => {
    // Only a phone's sidebar is a drawer; on a wider window it is always shown, and the drawer's
    // scrim would take a column of the layout's grid.
    if (narrow) setDrawer(true);
    setVaultMenu(true);
  }, [narrow]);
  // "New note from template" (R-3.6.104): its picker and name dialog, open from the one field.
  const [fromTemplate, setFromTemplate] = useState(false);
  const newFromTemplate = useCallback(() => {
    setFromTemplate(true);
  }, []);
  // "Start procedure" and "New procedure" (R-3.6.118, R-3.6.119): open from the one field.
  const [procedureCommand, setProcedureCommand] = useState<"start" | "new" | null>(null);
  const startProcedure = useCallback(() => {
    setProcedureCommand("start");
  }, []);
  const newProcedure = useCallback(() => {
    setProcedureCommand("new");
  }, []);

  // The sidebar's tab (R-3.6.1): remembered on the device; going to a note shows Notes, going to a
  // task place shows Tasks (adjusted while rendering, as the route changes, so no frame shows the
  // other tab).
  const hash = formatHash(route);
  const [tab, setTab] = useState<SidebarTab>(() => initialTab(window.location.hash));
  const [routed, setRouted] = useState(hash);
  if (routed !== hash) {
    setRouted(hash);
    const follows = tabOfRoute(route);
    if (follows !== null && follows !== tab) setTab(follows);
  }
  useEffect(() => {
    writeDeviceSetting(SIDEBAR_TAB_KEY, tab);
  }, [tab]);
  // An item of another open vault than the chosen one (a link, a search hit, another tab) makes
  // its vault the chosen one, so the vault menu never contradicts what is shown (R-3.6.149,
  // assumed 2026-12-07). Only as the route changes (and once the vaults are known): choosing a
  // vault in the menu while such an item is shown goes to the Notes place first.
  // Adjusted while rendering, as the sidebar's tab is.
  const [chosenFor, setChosenFor] = useState<string | null>(null);
  if (vaults !== null && chosenFor !== hash) {
    setChosenFor(hash);
    const next = vaultToChoose(route, vaults, state.chosen);
    if (next !== undefined) state.choose(next);
  }
  // The sidebar and the note's side panel come back at the widths kept on this device (R-3.6.150,
  // R-3.6.151), before the first paint (./layout/panelWidths.ts also draws them as it loads).
  useLayoutEffect(() => {
    restoreWidths();
  }, []);
  // The desktop shell starts at the default interval; this device's choice applies from the start
  // (R-3.6.87). A refusal is reported by the platform adapter.
  const agentsApi = platform.agents;
  useEffect(() => {
    if (agentsApi !== undefined) applyChangeCheck(agentsApi, readChangeCheck(), false).catch(() => undefined);
  }, [agentsApi]);
  // Right-click opens the app's own menus, never the web view's, except in text being edited (R-3.6.148).
  useEffect(() => installContextMenuRule(document), []);
  // The bottom bar's Notes and More (R-3.6.171): the drawer on that tab; pressed again while it
  // shows that tab, the drawer closes.
  const toggleDrawer = useCallback(
    (next: SidebarTab) => {
      if (drawer && tab === next) setDrawer(false);
      else {
        setTab(next);
        setDrawer(true);
      }
    },
    [drawer, tab],
  );
  const closeDrawer = useCallback(() => {
    setDrawer(false);
  }, []);
  const showTasks = useCallback(() => {
    setTab("tasks");
  }, []);
  const showNotes = useCallback(() => {
    setTab("notes");
  }, []);
  // The Notes tab's "Recent": every note opened, in the vault the route names (or the first); a
  // file's page is not a note and is not remembered (R-3.6.63, assumed 2026-11-28).
  const openNote = route.section === "notes" && route.path !== undefined && isNotePath(route.path) ? { vault: route.vault ?? vault?.id, path: route.path } : null;
  const recentVault = openNote?.vault;
  const recentPath = openNote?.path;
  useEffect(() => {
    if (recentVault !== undefined && recentPath !== undefined) rememberNote(recentVault, recentPath);
  }, [recentVault, recentPath]);
  // "Bookmark this note" in the one field while a note is open (R-3.6.105); "Remove bookmark" once it is.
  const bookmarkTarget = useMemo(() => (recentPath === undefined ? null : { kind: "note" as const, path: recentPath as NotePath }), [recentPath]);
  const noteBookmark = useBookmarkItem(state, (recentVault ?? null) as VaultId | null, bookmarkTarget);

  // Mod-K works inside quick capture too (R-3.6.3); the one field then takes the dialog's place,
  // and what was typed waits for the next time capture opens, so it is never lost.
  const draft = useRef<CaptureDraft | null>(null);
  const [resume, setResume] = useState<CaptureDraft | undefined>(undefined);
  const keepDraft = useCallback((d: CaptureDraft) => {
    draft.current = d;
  }, []);
  const shown = useRef<Overlay>("none");
  const show = useCallback((next: Overlay) => {
    shown.current = next;
    setOverlay(next);
  }, []);
  const openCapture = useCallback(() => {
    setDrawer(false);
    show("capture");
  }, [show]);
  // The one field, "Search or type a command" (R-3.6.3, R-3.6.54): Mod+K, Mod+O, the sidebar's
  // field and the narrow layout's magnifying glass all open it.
  const openPalette = useCallback(() => {
    setDrawer(false);
    if (shown.current === "capture" && draft.current !== null && draft.current.text !== "") setResume(draft.current);
    show("palette");
  }, [show]);
  // Search (R-3.6.55): the page, its field focused; already on it, the field takes focus again:
  // the active pane's field, two panes each showing the search (R-3.6.107).
  const onSearchPage = route.section === "search";
  const activePaneId = layoutModel.layout.focus;
  const openSearch = useCallback(
    (text?: string) => {
      setDrawer(false);
      if (shown.current !== "none") show("none");
      if (onSearchPage && text === undefined) {
        const pane = document.querySelector(`[data-pane="${activePaneId}"]`) ?? document;
        pane.querySelector<HTMLElement>("[data-search-field]")?.focus();
      }
      else navigate(text === undefined || text === "" ? { section: "search" } : { section: "search", q: text });
    },
    [show, navigate, onSearchPage, activePaneId],
  );
  const openSearchPage = useCallback(() => {
    openSearch();
  }, [openSearch]);
  const close = useCallback(() => {
    // Closing capture itself, or capturing, starts the next one empty.
    if (shown.current === "capture") setResume(undefined);
    draft.current = null;
    show("none");
  }, [show]);

  const canPrint = useCanPrint();
  const print = usePrint();
  // Today's note (R-3.6.103), in the vault new things go to.
  const openDaily = useOpenDailyNote(state);
  // The tab shortcuts (R-3.6.107): web browsers keep Mod+W and Ctrl+Tab for their own tabs.
  const desktop = platform.kind === "desktop";
  useRegionKeys();
  const nextTab = useCallback(() => {
    cycle(1);
  }, [cycle]);
  const previousTab = useCallback(() => {
    cycle(-1);
  }, [cycle]);
  // On macOS the shell's menu takes Cmd+W first: its "Close Tab" closes the tab, or the window
  // with one tab left (docs/decisions/2026-12-01-on-macos-cmd-w-…), so the page doesn't bind it too.
  const appMenu = menuOwningCloseKey(platform.menu, keyboardPlatform);
  useAppMenu(appMenu, tabCount, closeTab);
  const tabKeys = {
    ...(desktop ? { ...(appMenu === null ? { closeTab } : {}), nextTab, previousTab } : {}),
    ...(narrow ? {} : { split: toggleSplit }),
  };
  // Mod+P prints the note or list shown; with nothing to print it is left to the browser.
  useShortcuts(keyboardPlatform, {
    ...tabKeys,
    commandPalette: openPalette,
    quickCapture: openCapture,
    tasksTab: showTasks,
    notesTab: showNotes,
    // With no vault open there is nothing to find: the keys are left to the browser.
    ...(vault === null ? {} : { quickOpen: openPalette, search: openSearchPage }),
    ...(openDaily === null ? {} : { dailyNote: openDaily }),
    ...(canPrint ? { print } : {}),
    vaultMenu: openVaultMenu,
  });
  useEffect(() => platform.onQuickCapture(openCapture), [platform, openCapture]);

  // The sidebar's counts: unreviewed agent changes and open conflicts.
  // The app state is made here (it is provided below), so each load's topics are read from it
  // directly (R-3.6.154): the history for the changes count, the notes and settings for conflicts.
  const historyRev = revisionOf(state, "history");
  // Counted by the core, every unreviewed change of every open vault (R-3.6.23): never the feed's
  // entries read across only to count them.
  const unreviewedCount = useLoad(() => (vault === null ? Promise.resolve(0) : core.historyUnreviewedCount(scope)), [core, vault, scope, historyRev]);
  // Conflict callouts, and what sync tools and git left (R-3.6.142), counted together. One load
  // for the whole app: the Conflicts page and an open note's cards read it too.
  const sharedConflicts = useConflictsSource(vault, scope, revisionOf(state, "notes", "files", "settings"));
  const unreviewed = unreviewedCount.status === "ready" ? unreviewedCount.value : 0;
  // The Agents item's badge (R-3.6.82): the decisions agents' tasks wait on you for, each once.
  // One load for the whole app: the Agents page, the Changes feed and a note's "edited by" read it too.
  const sharedAgents = useAgentsSource(vault, scope, revisionOf(state, "history", "settings"));
  const agents = sharedAgents.agents;
  const waiting = agents.status === "ready" ? waitingDecisions(agents.value) : 0;
  const { callouts, synced } = sharedConflicts;
  const conflictCount = callouts.status === "ready" && synced.status === "ready" ? callouts.value.length + synced.value.length : 0;

  // A boolean, not the route: the route is a new object on every render, and would rebuild the
  // commands each time.
  const noteOpen = route.section === "notes" && route.path !== undefined && isNotePath(route.path);
  const modLabel = t("shortcut.mod");
  const shiftLabel = t("shortcut.shift");
  const hasVault = vault !== null;
  const commands = useMemo<readonly Command[]>(
    () => [
      ...SECTIONS.map((section) => ({
        id: `go-${section}`,
        group: "navigate" as const,
        label: t(SIDEBAR_LABELS[section]),
        run: () => {
          navigate({ section });
        },
      })),
      {
        id: "go-settings",
        group: "navigate",
        label: t("settings.title"),
        run: () => {
          navigate({ section: "settings" });
        },
      },
      {
        id: "show-tasks",
        group: "navigate",
        label: t("command.showTasks"),
        shortcut: formatChord(SHORTCUTS.tasksTab, keyboardPlatform, modLabel),
        run: showTasks,
      },
      {
        id: "show-notes",
        group: "navigate",
        label: t("command.showNotes"),
        shortcut: formatChord(SHORTCUTS.notesTab, keyboardPlatform, modLabel),
        run: showNotes,
      },
      // The field finds notes itself (quick open is the field, R-3.6.54); the search page keeps
      // its command, with its shortcut (R-3.6.55).
      ...(hasVault
        ? [{ id: "search", group: "navigate" as const, label: t("search.title"), shortcut: formatChord(SHORTCUTS.search, keyboardPlatform, modLabel, shiftLabel), run: openSearchPage }]
        : []),
      ...(openDaily === null
        ? []
        : [{ id: "daily-note", group: "navigate" as const, label: t("daily.title"), shortcut: formatChord(SHORTCUTS.dailyNote, keyboardPlatform, modLabel, shiftLabel), run: openDaily }]),
      { id: "capture", group: "actions", label: t("capture.title"), run: openCapture },
      ...(hasVault ? [{ id: "new-note-from-template", group: "actions" as const, label: t("template.newNoteCommand"), run: newFromTemplate }] : []),
      ...(hasVault
        ? [
            { id: "start-procedure", group: "actions" as const, label: t("procedure.startCommand"), run: startProcedure },
            { id: "new-procedure", group: "actions" as const, label: t("procedure.new"), run: newProcedure },
          ]
        : []),
      ...(noteBookmark === null
        ? []
        : [{ id: "bookmark-note", group: "actions" as const, label: noteBookmark.key === "bookmark" ? t("bookmarks.thisNote") : noteBookmark.label, run: noteBookmark.onSelect }]),
      // The open note's editor takes it (R-3.6.38); offered only while a note is open.
      ...(noteOpen ? [{ id: "attach", group: "actions" as const, label: t("attach.button"), run: requestAttach }] : []),
      // "Go to heading…" (R-3.6.101): the open note's outline, as a popover.
      ...(noteOpen ? [{ id: "go-to-heading", group: "navigate" as const, label: t("outline.goTo"), run: requestGoToHeading }] : []),
      ...(canPrint
        ? [
            { id: "print", group: "actions" as const, label: t("print.print"), shortcut: formatChord(SHORTCUTS.print, keyboardPlatform, modLabel), run: print },
            { id: "save-pdf", group: "actions" as const, label: t("print.savePdf"), run: print },
          ]
        : []),
      ...(platform.canPickFolder ? [{ id: "open-folder", group: "actions" as const, label: t("vault.open"), run: () => void openFolder() }] : []),
      // The vault menu's choices (R-3.6.149): each recent vault that can be reached, and Clear recent.
      ...recent
        .filter((r) => r.reachable)
        .map((r) => ({ id: `open-recent:${r.path}`, group: "actions" as const, label: t("command.openRecent", { name: r.name }), run: () => void openRecent(r.path) })),
      ...(recent.length > 0 ? [{ id: "clear-recent", group: "actions" as const, label: t("command.clearRecent"), run: () => void clearRecent() }] : []),
      // Tabs and split view (R-3.6.107): on the web these are the way to the tab keys the browser keeps.
      ...(narrow ? [] : [{ id: "tab-new", group: "actions" as const, label: t("tabs.duplicate"), run: () => { layoutActions.openTab(route); } }]),
      ...(tabCount > 1 ? [{ id: "tab-close", group: "actions" as const, label: t("tabs.closeCommand"), ...(desktop ? { shortcut: formatChord(SHORTCUTS.closeTab, keyboardPlatform, modLabel) } : {}), run: closeTab }] : []),
      ...(paneTabs > 1
        ? [
            { id: "tab-next", group: "actions" as const, label: t("tabs.next"), ...(desktop ? { shortcut: formatChord(SHORTCUTS.nextTab, keyboardPlatform, modLabel, shiftLabel) } : {}), run: nextTab },
            { id: "tab-previous", group: "actions" as const, label: t("tabs.previous"), ...(desktop ? { shortcut: formatChord(SHORTCUTS.previousTab, keyboardPlatform, modLabel, shiftLabel) } : {}), run: previousTab },
          ]
        : []),
      ...(narrow || (!split && !room)
        ? []
        : [{ id: "split", group: "actions" as const, label: t(split ? "pane.join" : "pane.split"), shortcut: formatChord(SHORTCUTS.split, keyboardPlatform, modLabel), run: toggleSplit }]),
      ...(narrow || (!split && (!room || paneTabs < 2))
        ? []
        : [{ id: "tab-move", group: "actions" as const, label: t("tabs.moveToOther"), run: moveActive }]),
      ...THEME_PREFERENCES.map((preference) => ({
        id: `theme-${preference}`,
        group: "actions" as const,
        label: t(THEME_COMMANDS[preference]),
        run: () => {
          setPreference(preference);
        },
      })),
    ],
    [t, navigate, openCapture, openFolder, recent, openRecent, clearRecent, platform.canPickFolder, setPreference, noteOpen, showTasks, showNotes, keyboardPlatform, modLabel, shiftLabel, hasVault, openSearchPage, openDaily, canPrint, print, newFromTemplate, startProcedure, newProcedure, noteBookmark, narrow, layoutActions, route, tabCount, desktop, closeTab, paneTabs, nextTab, previousTab, split, room, toggleSplit, moveActive],
  );

  const noteRoute = (noteVault: string, path: string, line: number | undefined, page?: number): Route => ({
    section: "notes",
    path,
    ...(line === undefined ? {} : { line }),
    ...(page === undefined ? {} : { page }),
    ...((vaults?.length ?? 0) > 1 ? { vault: noteVault } : {}),
  });
  const shortcut = (chord: Chord) => ({ label: formatChord(chord, keyboardPlatform, modLabel, shiftLabel), aria: ariaChord(chord, keyboardPlatform) });
  const title = t(TITLES[route.section]);

  return (
    <AppStateProvider value={state}>
      <LayoutActionsProvider value={layoutActions}>
      <AgentsProvider value={sharedAgents}>
      <ConflictsProvider value={sharedConflicts}>
      <SyncPeopleProvider vaults={vaultIds}>
      <UpdatesProvider>
        <div className="app">
          <a className="skip-link" href="#main">
            {t("app.skipToContent")}
          </a>
          {/* A phone's top bar (R-3.6.11): the place's name and search; the drawer opens from
              the bottom bar's Notes and More (R-3.6.171). */}
          <header className="topbar">
            <span className="topbar__title">{title}</span>
            <button type="button" className="icon-button" aria-label={t("palette.title")} aria-haspopup="dialog" onClick={openPalette}>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4" />
              </svg>
            </button>
          </header>
          <Sidebar
            route={route}
            vault={vault}
            open={drawer}
            tab={tab}
            onTab={setTab}
            tabShortcuts={{ tasks: shortcut(SHORTCUTS.tasksTab), notes: shortcut(SHORTCUTS.notesTab) }}
            paletteShortcut={shortcut(SHORTCUTS.commandPalette)}
            captureShortcut={shortcut(SHORTCUTS.quickCapture)}
            onCapture={openCapture}
            onPalette={openPalette}
            onNavigate={closeDrawer}
            unreviewed={unreviewed}
            waiting={waiting}
            conflicts={conflictCount}
            unavailable={state.unavailable.length}
            vaultMenu={vaultMenu}
            onVaultMenu={setVaultMenu}
            vaultMenuShortcut={shortcut(SHORTCUTS.vaultMenu)}
          />
          {makeVault !== null && <MakeVaultDialog ask={makeVault} />}
          {!layoutModel.narrow && <SidebarHandle />}
          {drawer && (
            <div
              className="scrim"
              aria-hidden="true"
              onClick={() => {
                setDrawer(false);
              }}
            />
          )}
          <main id="main" className="main" tabIndex={-1}>
            {vaults === null ? null : vault === null && route.section !== "settings" ? (
              <section className="section" aria-labelledby="section-title">
                <SectionHeading route={route} />
                <EmptyState
                  title={t(platform.privateWindow ? "vault.private.title" : "vault.none.title")}
                  body={t(
                    platform.privateWindow
                      ? "vault.private.body"
                      : platform.browserStorage
                        ? // Say "open one" only where a folder can be picked (Firefox and Safari can't),
                          // and name the server where its choice shows (VaultOpeners; owner 2026-12-26).
                          platform.canPickFolder
                          ? serverChoice
                            ? "vault.none.browserServerBody"
                            : "vault.none.browserBody"
                          : serverChoice
                            ? "vault.none.browserOnlyServerBody"
                            : "vault.none.browserOnlyBody"
                        : platform.canPickFolder
                          ? serverChoice
                            ? "vault.none.serverBody"
                            : "vault.none.body"
                          : "vault.none.unsupported",
                  )}
                  alert={platform.privateWindow}
                >
                  {/* The ways in, as the vault menu and Settings → Vaults offer them (VaultOpeners). */}
                  <VaultOpeners className="empty-state__actions" />
                  {vaultError !== null && vaultError.code !== "unavailable" && (
                    <CoreErrorMessage error={vaultError} />
                  )}
                </EmptyState>
              </section>
            ) : (
              <>
                {/* Each open vault's sync-tool notice, once per device (R-3.6.141). */}
                {vaults.map((v) => (
                  <SyncNotice key={v.id} vault={v} />
                ))}
                <Workspace model={layoutModel} />
              </>
            )}
          </main>
          {narrow && <PhoneBar route={route} drawer={drawer} tab={tab} attention={waiting + conflictCount} onDrawer={toggleDrawer} onNavigate={closeDrawer} />}
          <button type="button" className="fab" aria-label={t("nav.capture")} onClick={openCapture}>
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M12 5v14M5 12h14" />
            </svg>
          </button>
          {overlay === "palette" && (
            <Palette
              commands={commands}
              onClose={close}
              onOpen={(noteVault, path, line, page) => {
                navigate(noteRoute(noteVault, path, line, page));
              }}
              // Mod+Enter opens it in the other pane (R-3.6.54, R-3.6.107).
              onOpenBeside={(noteVault, path, line, page) => {
                layoutActions.openBeside(noteRoute(noteVault, path, line, page));
              }}
              // On a phone the open tabs are listed while the field is empty (R-3.6.111).
              {...(narrow && tabCount > 1 ? { openTabs, onTab: activateTab } : {})}
              onSearch={(text) => {
                openSearch(text);
              }}
            />
          )}
          {/* The web app's "A new version is ready" bar (R-3.12.17); nothing on the desktop. */}
          <WebUpdateBar />
          <PrintRoot />
          {procedureCommand === "start" && target !== null && (
            <CommandStartProcedure
              vault={target.id}
              onClose={() => {
                setProcedureCommand(null);
              }}
            />
          )}
          {procedureCommand === "new" && target !== null && (
            <CommandNewProcedure
              vault={target.id}
              onClose={() => {
                setProcedureCommand(null);
              }}
            />
          )}
          {fromTemplate && target !== null && (
            <CommandNewNoteFromTemplate
              vault={target.id}
              onClose={() => {
                setFromTemplate(false);
              }}
            />
          )}
          {overlay === "capture" && (
            <CaptureDialog
              vault={target}
              initial={resume}
              onDraft={keepDraft}
              onClose={close}
              onCaptured={({ inbox, createdProject }) => {
                // R-3.6.18: saving a new `#Name` says the project was made.
                toast({ text: createdProject === null ? t(inbox ? "capture.added" : "capture.addedTask") : t("addTask.projectCreated", { name: createdProject }) });
                bump();
              }}
            />
          )}
        </div>
      </UpdatesProvider>
      </SyncPeopleProvider>
      </ConflictsProvider>
      </AgentsProvider>
      </LayoutActionsProvider>
    </AppStateProvider>
  );
}
