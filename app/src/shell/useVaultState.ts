// SPDX-License-Identifier: AGPL-3.0-or-later
import { useCallback, useEffect, useMemo, useRef, useState, type SetStateAction } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../core/CoreProvider";
import { saveKeptVault } from "./editor/unsaved";
import { toCoreError, type CoreError } from "../core/errors";
import type { NewVault, VaultScope, VaultSummary } from "../core/types";
import { BROWSER_VAULT } from "../core/webStorage";
import { usePlatform } from "../platform/PlatformProvider";
import type { AppState } from "./AppState";
import { useReportError } from "./CoreErrorMessage";
import type { MessageKey } from "../i18n/messages";
import { useT } from "../i18n/useT";
import { useToast } from "./Toast";

const ALL_VAULTS: VaultScope = { kind: "all" };

/**
 * The catalogue's default status names, in order, that a vault this app creates gets in the
 * user's language (R-3.1.65; docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md).
 */
export const NEW_VAULT_STATUSES: readonly MessageKey[] = ["status.default.inProgress", "status.default.blocked", "status.default.waiting"];

/** The shared app state: mounted vaults, and a revision bumped by every change. */
export function useVaultState(): AppState {
  const core = useCore();
  const platform = usePlatform();
  const [vaults, setVaultList] = useState<readonly VaultSummary[] | null>(null);
  const [unavailable, setUnavailable] = useState<readonly string[]>([]);
  const [vaultError, setError] = useState<CoreError | null>(null);
  const [revision, setRevision] = useState(0);
  const report = useReportError();
  const t = useT();
  const intl = useIntl();
  const toast = useToast();
  // Whether a vault is mounted: then a failed open is said where it happened, as a toast; the
  // no-vault screen and Settings show `vaultError` (R-3.6.26: failures are said in words).
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = (vaults?.length ?? 0) > 0;
  }, [vaults]);
  const bump = useCallback(() => {
    setRevision((n) => n + 1);
  }, []);
  // A vault mounted or closed changes what every list over the mounted vaults holds: the
  // revision moves with it, in the same render, so a list loaded before (the sidebar's Projects,
  // shown before the first vault opens) is loaded again, and one mounted with it loads once.
  const setVaults = useCallback((update: SetStateAction<readonly VaultSummary[] | null>) => {
    setVaultList(update);
    setRevision((n) => n + 1);
  }, []);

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
    return () => {
      current = false;
    };
  }, [core, setVaults]);

  useEffect(
    () =>
      core.subscribe((event) => {
        // A new time zone moves today and overdue (R-3.6.32): the lists are loaded again.
        if (event.kind === "vaultChanged" || event.kind === "timeZoneChanged") bump();
      }),
    [core, bump],
  );

  // A folder that is not a vault yet becomes one with the statuses in the user's language; from
  // then on they are file data, never translated on screen (R-3.1.65).
  // Its starter templates are written in the app's language, too (R-3.3.3, R-3.6.146).
  const created = useMemo((): NewVault => ({ statuses: NEW_VAULT_STATUSES.map((key) => t(key)), locale: intl.locale }), [t, intl.locale]);
  const openWith = useCallback(
    async (folder: () => Promise<string | null>) => {
      try {
        const key = await folder();
        if (key === null) return;
        const vault = await core.openVault(key, created);
        setError(null);
        setVaults((list) => [...(list ?? []).filter((v) => v.id !== vault.id), vault]);
        // An unavailable remembered folder that opened this way is no longer unavailable in the
        // core (R-3.6.33): the list is read again, or the folder at least leaves it here.
        const opened = vault.location.kind === "folder" ? vault.location.path : null;
        setUnavailable((list) => list.filter((f) => f !== opened));
        core.listUnavailableVaults().then(setUnavailable, () => undefined);
      } catch (raw: unknown) {
        const error = toCoreError(raw);
        setError(error);
        if (mounted.current) report(error);
      }
    },
    [core, report, created, setVaults],
  );
  const openFolder = useCallback(() => openWith(() => platform.pickFolder()), [openWith, platform]);
  const openBrowserVault = useCallback(() => openWith(() => Promise.resolve(BROWSER_VAULT)), [openWith]);

  const closeVault = useCallback(
    async (vault: VaultSummary) => {
      // Text a closed editor of the vault's notes could not save is saved first, so none is left
      // for a vault that is gone (E13); when it can't be, the vault stays open and the toast its
      // failed save shows says why (R-3.6.20).
      if ((await saveKeptVault(vault.id)) !== null) return;
      try {
        await core.closeVault(vault.id);
        setVaults((list) => (list ?? []).filter((v) => v.id !== vault.id));
      } catch (raw: unknown) {
        setError(toCoreError(raw));
      }
    },
    [core, setVaults],
  );

  const retryVault = useCallback(
    async (folder: string) => {
      try {
        const vault = await core.retryVault(folder);
        setError(null);
        setUnavailable((list) => list.filter((f) => f !== folder));
        setVaults((list) => [...(list ?? []).filter((v) => v.id !== vault.id), vault]);
      } catch (raw: unknown) {
        const error = toCoreError(raw);
        // Still out of reach: expected, said in words; it stays listed to try again.
        if (error.code === "notFound") toast({ text: t("vault.stillUnavailable", { path: folder }) });
        else setError(error);
      }
    },
    [core, t, toast, setVaults],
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

  return useMemo(
    () => ({ vaults, vault: vaults?.[0] ?? null, scope: ALL_VAULTS, revision, bump, vaultError, openFolder, openBrowserVault, closeVault, unavailable, retryVault, forgetVault }),
    [vaults, revision, bump, vaultError, openFolder, openBrowserVault, closeVault, unavailable, retryVault, forgetVault],
  );
}
