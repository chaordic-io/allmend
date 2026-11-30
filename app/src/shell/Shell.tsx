import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useCore } from "../core/CoreProvider";
import { useT } from "../i18n/useT";
import { applyChangeCheck, readChangeCheck } from "../platform/changeCheck";
import { usePlatform } from "../platform/PlatformProvider";
import { SECTIONS } from "../routing/routes";
import { requestAttach } from "./attachments/attach";
import { isNotePath } from "./attachments/files";
import { useRoute } from "../routing/useRoute";
import { ariaChord, formatChord, SHORTCUTS, type Chord, type Platform } from "../shortcuts/keymap";
import { useShortcuts } from "../shortcuts/useShortcuts";
import { THEME_PREFERENCES } from "../theme/theme";
import { useTheme } from "../theme/ThemeProvider";
import { AppStateProvider } from "./AppState";
import { CaptureDialog, type CaptureDraft } from "./CaptureDialog";
import { SearchOrCommand } from "./search/SearchOrCommand";
import { SEARCH_FIELD_ID } from "./search/SearchPage";
import type { Command } from "./commands";
import { EmptyState } from "./EmptyState";
import { CoreErrorMessage } from "./CoreErrorMessage";

import { writeDeviceSetting } from "../platform/deviceSettings";
import { formatHash } from "../routing/routes";
import { rememberNote } from "./notes/recent";
import { initialTab, SIDEBAR_LABELS, SIDEBAR_TAB_KEY, tabOfRoute, type SidebarTab } from "./sidebar";
import { Sidebar } from "./Sidebar";
import { waitingDecisions } from "./agents/agents";
import { AgentsProvider, useAgentsSource } from "./agents/SharedAgents";
import { ToastProvider, useToast } from "./Toast";
import { OutcomeProvider } from "./tasks/Outcome";
import { useLoad } from "./useLoad";
import { useVaultState } from "./useVaultState";
import { Main, SectionHeading } from "./views/Main";
import { useCanPrint } from "./print/printing";
import { PrintRoot } from "./print/PrintRoot";
import { usePrint } from "./print/usePrint";
import { KeyboardPlatform } from "../shortcuts/KeyboardPlatform";

const THEME_COMMANDS = { system: "command.themeSystem", light: "command.themeLight", dark: "command.themeDark" } as const;

type Overlay = "none" | "palette" | "capture";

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
  const toast = useToast();
  const { route, navigate } = useRoute();
  const { setPreference } = useTheme();
  const state = useVaultState();
  const { vaults, vault, vaultError, openFolder, openBrowserVault, scope, revision, bump } = state;
  const [overlay, setOverlay] = useState<Overlay>("none");
  const [drawer, setDrawer] = useState(false);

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
  // The desktop shell starts at the default interval; this device's choice applies from the start
  // (R-3.6.87). A refusal is reported by the platform adapter.
  const agentsApi = platform.agents;
  useEffect(() => {
    if (agentsApi !== undefined) applyChangeCheck(agentsApi, readChangeCheck(), false).catch(() => undefined);
  }, [agentsApi]);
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
  // Search (R-3.6.55): the page, its field focused; already on it, the field takes focus again.
  const onSearchPage = route.section === "search";
  const openSearch = useCallback(
    (text?: string) => {
      setDrawer(false);
      if (shown.current !== "none") show("none");
      if (onSearchPage && text === undefined) document.getElementById(SEARCH_FIELD_ID)?.focus();
      else navigate(text === undefined || text === "" ? { section: "search" } : { section: "search", q: text });
    },
    [show, navigate, onSearchPage],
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
  // Mod+P prints the note or list shown; with nothing to print it is left to the browser.
  useShortcuts(keyboardPlatform, {
    commandPalette: openPalette,
    quickCapture: openCapture,
    tasksTab: showTasks,
    notesTab: showNotes,
    // With no vault open there is nothing to find: the keys are left to the browser.
    ...(vault === null ? {} : { quickOpen: openPalette, search: openSearchPage }),
    ...(canPrint ? { print } : {}),
  });
  useEffect(() => platform.onQuickCapture(openCapture), [platform, openCapture]);

  // The sidebar's counts: unreviewed agent changes and open conflicts.
  const history = useLoad(() => (vault === null ? Promise.resolve([]) : core.history(scope, { limit: 500 })), [core, vault, scope, revision]);
  const conflicts = useLoad(() => (vault === null ? Promise.resolve([]) : core.listConflicts(scope)), [core, vault, scope, revision]);
  const unreviewed = history.status === "ready" ? history.value.filter((e) => !e.reviewed).length : 0;
  // The Agents item's badge (R-3.6.82): the decisions agents' tasks wait on you for, each once.
  // One load for the whole app: the Agents page, the Changes feed and a note's "edited by" read it too.
  const sharedAgents = useAgentsSource(vault, scope, revision);
  const agents = sharedAgents.agents;
  const waiting = agents.status === "ready" ? waitingDecisions(agents.value) : 0;
  const conflictCount = conflicts.status === "ready" ? conflicts.value.length : 0;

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
      { id: "capture", group: "actions", label: t("capture.title"), run: openCapture },
      // The open note's editor takes it (R-3.6.38); offered only while a note is open.
      ...(noteOpen ? [{ id: "attach", group: "actions" as const, label: t("attach.button"), run: requestAttach }] : []),
      ...(canPrint
        ? [
            { id: "print", group: "actions" as const, label: t("print.print"), shortcut: formatChord(SHORTCUTS.print, keyboardPlatform, modLabel), run: print },
            { id: "save-pdf", group: "actions" as const, label: t("print.savePdf"), run: print },
          ]
        : []),
      ...(platform.canPickFolder ? [{ id: "open-folder", group: "actions" as const, label: t("vault.open"), run: () => void openFolder() }] : []),
      ...THEME_PREFERENCES.map((preference) => ({
        id: `theme-${preference}`,
        group: "actions" as const,
        label: t(THEME_COMMANDS[preference]),
        run: () => {
          setPreference(preference);
        },
      })),
    ],
    [t, navigate, openCapture, openFolder, platform.canPickFolder, setPreference, noteOpen, showTasks, showNotes, keyboardPlatform, modLabel, shiftLabel, hasVault, openSearchPage, canPrint, print],
  );

  const shortcut = (chord: Chord) => ({ label: formatChord(chord, keyboardPlatform, modLabel, shiftLabel), aria: ariaChord(chord, keyboardPlatform) });
  const title =
    route.section === "settings" ? t("settings.title") : route.section === "conflicts" ? t("conflict.title") : route.section === "search" ? t("search.title") : t(SIDEBAR_LABELS[route.section]);

  return (
    <AppStateProvider value={state}>
      <AgentsProvider value={sharedAgents}>
        <div className="app">
          <a className="skip-link" href="#main">
            {t("app.skipToContent")}
          </a>
          <header className="topbar">
            <button
              type="button"
              className="icon-button"
              aria-expanded={drawer}
              aria-controls="sidebar"
              aria-label={t(drawer ? "nav.closeMenu" : "nav.openMenu")}
              onClick={() => {
                setDrawer((open) => !open);
              }}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M4 7h16M4 12h16M4 17h16" />
              </svg>
            </button>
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
            onNavigate={() => {
              setDrawer(false);
            }}
            unreviewed={unreviewed}
            waiting={waiting}
            conflicts={conflictCount}
            unavailable={state.unavailable.length}
          />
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
                        ? // Say "open one" only where a folder can be picked (Firefox and Safari can't).
                          platform.canPickFolder
                          ? "vault.none.browserBody"
                          : "vault.none.browserOnlyBody"
                        : platform.canPickFolder
                          ? "vault.none.body"
                          : "vault.none.unsupported",
                  )}
                  alert={platform.privateWindow}
                >
                  <div className="empty-state__actions">
                    {platform.canPickFolder && (
                      <button type="button" className="button button--primary" onClick={() => void openFolder()}>
                        {t("vault.open")}
                      </button>
                    )}
                    {platform.browserStorage && (
                      <button type="button" className={`button${platform.canPickFolder ? "" : " button--primary"}`} onClick={() => void openBrowserVault()}>
                        {t("vault.useBrowser")}
                      </button>
                    )}
                  </div>
                  {vaultError !== null && vaultError.code !== "unavailable" && (
                    <CoreErrorMessage error={vaultError} />
                  )}
                </EmptyState>
              </section>
            ) : (
              <Main key={`${route.section}:${"path" in route ? (route.path ?? "") : ""}:${"key" in route ? (route.key ?? "") : ""}`} route={route} />
            )}
          </main>
          <button type="button" className="fab" aria-label={t("nav.capture")} onClick={openCapture}>
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M12 5v14M5 12h14" />
            </svg>
          </button>
          {overlay === "palette" && (
            <SearchOrCommand
              commands={commands}
              onClose={close}
              onOpen={(noteVault, path, line) => {
                navigate({ section: "notes", path, ...(line === undefined ? {} : { line }), ...((vaults?.length ?? 0) > 1 ? { vault: noteVault } : {}) });
              }}
              onSearch={(text) => {
                openSearch(text);
              }}
            />
          )}
          <PrintRoot />
          {overlay === "capture" && (
            <CaptureDialog
              vault={vault}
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
      </AgentsProvider>
    </AppStateProvider>
  );
}
