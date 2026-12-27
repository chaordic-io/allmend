// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCallback, useEffect, useMemo, useRef, useState, type SetStateAction } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../core/CoreProvider";
import { saveKeptVault } from "./editor/unsaved";
import { toCoreError, type CoreError } from "../core/errors";
import type { NewVault, RecentVault, VaultId, VaultScope, VaultSummary } from "../core/types";
import { BROWSER_VAULT } from "../core/webStorage";
import { readDeviceSetting, removeDeviceSetting, writeDeviceSetting } from "../platform/deviceSettings";
import { usePlatform } from "../platform/PlatformProvider";
import { afterChange, ALL_VAULTS, NO_CHANGES, type AppState, type Changes, type MakeVault, type VaultChange } from "./AppState";
import { useReportError } from "./CoreErrorMessage";
import type { MessageKey } from "../i18n/messages";
import { useT } from "../i18n/useT";
import { useToast } from "./Toast";
import { coalescer } from "./coalesce";

/**
 * The vault chosen in the vault menu, kept on this device (R-3.6.149;
 * docs/decisions/2026-12-07-the-vault-chosen-in-the-vault-menu-applies-to-every-view-and.md): none
 * kept means "All vaults".
 */
export const VAULT_CHOICE_KEY = "vault-choice";

/**
 * The chosen vault (R-3.6.149, assumed 2026-12-07): the one chosen while it is one of several
 * open; else none ("All vaults"; with one open, that one is all there is).
 */
export function chosenVault(choice: string | null, vaults: readonly VaultSummary[] | null): VaultSummary | null {
  if (choice === null || vaults === null || vaults.length < 2) return null;
  return vaults.find((v) => v.id === choice) ?? null;
}

/**
 * The name a picked folder goes by in the question before it becomes a vault (R-3.6.149): a
 * path's last folder (`/`, or `\\` on Windows), or the web's picked folder's own name (its key is
 * `folder:<name>#<n>`, ../core/webStorage.ts).
 */
export function folderName(key: string): string {
  if (key.startsWith("folder:")) {
    const end = key.lastIndexOf("#");
    return key.slice("folder:".length, end < 0 ? undefined : end);
  }
  const parts = key.split(/[\\/]/).filter((part) => part !== "");
  return parts.at(-1) ?? key;
}

/**
 * The catalogue's default status names, in order, that a vault this app creates gets in the
 * user's language (R-3.1.65; docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md).
 */
export const NEW_VAULT_STATUSES: readonly MessageKey[] = ["status.default.inProgress", "status.default.blocked", "status.default.waiting"];

/**
 * How every new vault is made, the one place for it (New vault from a server included, R-3.6.149).
 * A folder that is not a vault yet becomes one with the statuses in the user's language; from
 * then on they are file data, never translated on screen (R-3.1.65). Its starter templates are
 * written in the app's language, too (R-3.3.3, R-3.6.146). Whether it gets them is the user's
 * answer in the question before it becomes one (R-3.6.149), which the caller passes over this;
 * the browser's own storage, made a vault without that question, gets them.
 */
export function useNewVault(): NewVault {
  const t = useT();
  const intl = useIntl();
  return useMemo((): NewVault => ({ statuses: NEW_VAULT_STATUSES.map((key) => t(key)), locale: intl.locale, starters: true }), [t, intl.locale]);
}

/**
 * What an outside change event says changed: its vault, and its paths; whether a file came, went
 * or moved the event doesn't say, so it is taken to have. With no paths (folders made or removed,
 * the whole vault read again), anything in that vault may have changed.
 */
export function outsideChange(vault: VaultId, paths: readonly string[]): VaultChange {
  return paths.length === 0 ? { vault } : { vault, paths, files: true };
}

/** The shared app state: mounted vaults, and a revision bumped by every change. */
export function useVaultState(): AppState {
  const core = useCore();
  const platform = usePlatform();
  const [vaults, setVaultList] = useState<readonly VaultSummary[] | null>(null);
  const [unavailable, setUnavailable] = useState<readonly string[]>([]);
  const [recent, setRecent] = useState<readonly RecentVault[]>([]);
  // A picked plain folder the user is asked about before it becomes a vault (R-3.6.149).
  const [asking, setAsking] = useState<string | null>(null);
  // The vault menu's choice (R-3.6.149, assumed 2026-12-07): it stays from place to place and
  // across restarts, until the user chooses again or the vault closes.
  const [choice, setChoice] = useState<string | null>(() => readDeviceSetting(VAULT_CHOICE_KEY));
  const choose = useCallback((id: VaultId | null) => {
    setChoice(id);
  }, []);
  useEffect(() => {
    if (choice === null) removeDeviceSetting(VAULT_CHOICE_KEY);
    else writeDeviceSetting(VAULT_CHOICE_KEY, choice);
  }, [choice]);
  const chosen = chosenVault(choice, vaults);
  // Read by the openers below without making them new callbacks with every choice.
  const chosenNow = useRef(chosen);
  useEffect(() => {
    chosenNow.current = chosen;
  }, [chosen]);
  // A chosen vault that is no longer open (closed, or not reachable at start) falls back to "All
  // vaults", once the open vaults are known (adjusted while rendering, so no frame shows it chosen).
  if (vaults !== null && choice !== null && !vaults.some((v) => v.id === choice)) setChoice(null);
  /**
   * A vault opened: while one of several is chosen, the new one is (it comes into view); else
   * "All vaults", and every list spans it (Q1 (a)).
   */
  const follow = useCallback(
    (vault: VaultSummary) => {
      choose(chosenNow.current === null ? null : vault.id);
    },
    [choose],
  );
  const [vaultError, setError] = useState<CoreError | null>(null);
  // The app-wide revision and each topic's own (R-3.6.154): a change names what it touched, and
  // only the loads that read that load again.
  // Each vault's own too, so a list of one vault reloads only for a change of that vault.
  const [changes, setChanges] = useState<Changes>(NO_CHANGES);
  const revision = changes.revision;
  const topics = changes.topics;
  const report = useReportError();
  const t = useT();
  const toast = useToast();
  // Whether a vault is mounted: then a failed open is said where it happened, as a toast; the
  // no-vault screen and Settings show `vaultError` (R-3.6.26: failures are said in words).
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = (vaults?.length ?? 0) > 0;
  }, [vaults]);
  const bump = useCallback((change?: VaultChange) => {
    setChanges((c) => afterChange(c, change));
  }, []);
  // A vault mounted or closed changes what every list over the mounted vaults holds: the
  // revision moves with it, in the same render, so a list loaded before (the sidebar's Projects,
  // shown before the first vault opens) is loaded again, and one mounted with it loads once.
  const setVaults = useCallback((update: SetStateAction<readonly VaultSummary[] | null>) => {
    setVaultList(update);
    bump();
  }, [bump]);

  useEffect(() => {
    let current = true;
    core.listVaults().then(
      (list) => {
        if (current) setVaults(list);
      },
      (raw: unknown) => {
        if (current) {
          setVaults([]);
          setError(toCoreError(raw));
        }
      },
    );
    // Remembered folders that couldn't be reached stay listed as unavailable (R-3.6.33). Not
    // knowing them leaves the list empty: the vaults themselves are what matters.
    core.listUnavailableVaults().then(
      (list) => {
        if (current) setUnavailable(list);
      },
      () => undefined,
    );
    // "Open recent" (R-3.6.149): not knowing it leaves it empty, as the unavailable list.
    core.listRecentVaults().then(
      (list) => {
        if (current) setRecent(list);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [core, setVaults]);

  useEffect(() => {
    // A burst of changes (an agent writing many files, a sync) is taken in together, at most one
    // reload of each list per 100 ms (./coalesce.ts, R-3.6.154).
    const taken = coalescer<VaultChange | undefined>((items) => {
      setChanges((c) => items.reduce(afterChange, c));
    }, 100);
    const unsubscribe = core.subscribe((event) => {
      // A new time zone moves today and overdue (R-3.6.32): the lists are loaded again.
      if (event.kind === "timeZoneChanged") taken.push(undefined);
      if (event.kind === "vaultChanged") taken.push(outsideChange(event.vault, event.paths));
    });
    return () => {
      unsubscribe();
      taken.stop();
    };
  }, [core]);

  const created = useNewVault();
  const loadRecent = useCallback(() => {
    core.listRecentVaults().then(setRecent, () => undefined);
  }, [core]);
  /**
   * Mounts the vault `key` names (a folder becomes one with `created`, the starter templates only
   * with `starters`), saying what failed.
   */
  const mount = useCallback(
    async (key: string, starters = true) => {
      try {
        const vault = await core.openVault(key, { ...created, starters });
        setError(null);
        setVaults((list) => [...(list ?? []).filter((v) => v.id !== vault.id), vault]);
        follow(vault);
        // An unavailable remembered folder that opened this way is no longer unavailable in the
        // core (R-3.6.33): the list is read again, or the folder at least leaves it here.
        const opened = vault.location.kind === "folder" ? vault.location.path : null;
        setUnavailable((list) => list.filter((f) => f !== opened));
        core.listUnavailableVaults().then(setUnavailable, () => undefined);
        // An opened vault is no longer a recent one (R-3.6.149).
        loadRecent();
      } catch (raw: unknown) {
        const error = toCoreError(raw);
        setError(error);
        if (mounted.current) report(error);
      }
    },
    [core, report, created, setVaults, loadRecent, follow],
  );
  const openWith = useCallback(
    async (folder: () => Promise<string | null>) => {
      let key: string | null;
      try {
        key = await folder();
        if (key === null) return;
        // A plain folder becomes a vault only once the user says so, wherever it was picked
        // (R-3.6.149, assumed 2026-12-03); the browser's own storage is a vault's by choice.
        if (key !== BROWSER_VAULT && (await core.folderKind(key)) === "new") {
          setAsking(key);
          return;
        }
      } catch (raw: unknown) {
        const error = toCoreError(raw);
        setError(error);
        if (mounted.current) report(error);
        return;
      }
      await mount(key);
    },
    [core, report, mount],
  );
  const openFolder = useCallback(() => openWith(() => platform.pickFolder()), [openWith, platform]);
  const openBrowserVault = useCallback(() => openWith(() => Promise.resolve(BROWSER_VAULT)), [openWith]);

  const makeVault = useMemo(
    (): MakeVault | null =>
      asking === null
        ? null
        : {
            name: folderName(asking),
            confirm: (starters) => {
              setAsking(null);
              void mount(asking, starters);
            },
            cancel: () => {
              setAsking(null);
            },
          },
    [asking, mount],
  );

  /** A vault opened: listed with the others, and no error said any longer. */
  const added = useCallback(
    (vault: VaultSummary) => {
      setError(null);
      setVaults((list) => [...(list ?? []).filter((v) => v.id !== vault.id), vault]);
      follow(vault);
    },
    [setVaults, follow],
  );
  const openRecent = useCallback(
    async (folder: string) => {
      try {
        added(await core.openRecentVault(folder));
      } catch (raw: unknown) {
        const error = toCoreError(raw);
        // Out of reach (a drive unplugged): expected, said in words; it stays in the list.
        if (error.code !== "notFound") {
          setError(error);
          if (mounted.current) report(error);
        } else toast({ text: t("vaultMenu.unreachableToast", { path: folder }) });
      }
      loadRecent();
    },
    [core, t, toast, report, added, loadRecent],
  );
  const clearRecent = useCallback(async () => {
    try {
      await core.clearRecentVaults();
      setRecent([]);
    } catch (raw: unknown) {
      // Said where it happened while a vault is open, as the other vault actions do (R-3.6.26).
      const error = toCoreError(raw);
      setError(error);
      if (mounted.current) report(error);
    }
  }, [core, report]);
  // The macOS menu's "Open Recent" opens a vault the same way (R-3.6.149).
  const menu = platform.menu;
  useEffect(() => menu?.onOpenRecent((folder) => void openRecent(folder)), [menu, openRecent]);

  const closeVault = useCallback(
    async (vault: VaultSummary) => {
      // Text a closed editor of the vault's notes could not save is saved first, so none is left
      // for a vault that is gone (E13); when it can't be, the vault stays open and the toast its
      // failed save shows says why (R-3.6.20).
      if ((await saveKeptVault(vault.id)) !== null) return;
      try {
        await core.closeVault(vault.id);
        setVaults((list) => (list ?? []).filter((v) => v.id !== vault.id));
        // A closed vault heads "Open recent" (R-3.6.149).
        loadRecent();
      } catch (raw: unknown) {
        setError(toCoreError(raw));
      }
    },
    [core, setVaults, loadRecent],
  );

  const retryVault = useCallback(
    async (folder: string) => {
      try {
        const vault = await core.retryVault(folder);
        setError(null);
        setUnavailable((list) => list.filter((f) => f !== folder));
        setVaults((list) => [...(list ?? []).filter((v) => v.id !== vault.id), vault]);
        // Opened again, it comes into view as any vault opened does (R-3.6.149).
        follow(vault);
      } catch (raw: unknown) {
        const error = toCoreError(raw);
        // Still out of reach: expected, said in words; it stays listed to try again.
        if (error.code === "notFound") toast({ text: t("vault.stillUnavailable", { path: folder }) });
        else setError(error);
      }
    },
    [core, t, toast, setVaults, follow],
  );
  const forgetVault = useCallback(
    async (folder: string) => {
      try {
        await core.forgetVault(folder);
        setUnavailable((list) => list.filter((f) => f !== folder));
      } catch (raw: unknown) {
        setError(toCoreError(raw));
      }
    },
    [core],
  );

  const vaultOpened = useCallback(
    async (id: VaultId) => {
      const vault = (await core.listVaults()).find((v) => v.id === id);
      if (vault !== undefined) added(vault);
    },
    [core, added],
  );

  const vaultUpdated = useCallback(
    async (id: VaultId) => {
      const vault = (await core.listVaults()).find((v) => v.id === id);
      if (vault !== undefined) setVaults((list) => (list ?? []).map((v) => (v.id === id ? vault : v)));
    },
    [core, setVaults],
  );

  const shown = useMemo((): VaultScope => (chosen === null ? ALL_VAULTS : { kind: "vault", vault: chosen.id }), [chosen]);
  return useMemo(
    () => ({ vaults, vault: vaults?.[0] ?? null, target: chosen ?? vaults?.[0] ?? null, scope: ALL_VAULTS, chosen, shown, choose, revision, topics, changes, bump, vaultError, openFolder, openBrowserVault, closeVault, unavailable, retryVault, forgetVault, recent, openRecent, clearRecent, refreshRecent: loadRecent, makeVault, vaultOpened, vaultUpdated }),
    [vaults, chosen, shown, choose, revision, topics, changes, bump, vaultError, openFolder, openBrowserVault, closeVault, unavailable, retryVault, forgetVault, recent, openRecent, clearRecent, loadRecent, makeVault, vaultOpened, vaultUpdated],
  );
}
