// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Vaults on sync servers (R-3.6.170; app-sync §3.2, §3.4, §Q8): each vault's sync as
// the sidebar's popover shows it (a round past the vault owner's storage quota said as that limit,
// R-3.6.169), and the ways to connect one (R-3.4.34): Upload to a server,
// Link to a server vault (refused, with the files, when any differs), Open from server into an
// empty folder (on the web, the browser's own storage) or a New vault made there
// (docs/proposals/open-vaults-and-unknown-projects.md §3), and Disconnect, which keeps every file.
import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { SyncProgress, SyncStatus, VaultId, VaultSummary } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { toAccountsFailure, type AccountsApi, type AccountsFailure } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { useAppState } from "../AppState";
import { Dialog } from "../Dialog";
import { SyncDetails, SyncStateLine } from "../SyncDetails";
import { useLoad } from "../useLoad";
import { NEW_VAULT_STATUSES } from "../useVaultState";
import { AccountsErrorMessage } from "./Accounts";

type Mode = "upload" | "link" | "open";

/**
 * One vault's sync and its connect actions, under its row in Settings → Vaults. Nothing while its
 * state isn't known (`status` null): a vault already on a server must not be offered Upload or
 * Link, nor one on this device only Disconnect.
 */
export function VaultSyncRow({ vault, status }: { readonly vault: VaultSummary; readonly status: SyncStatus | null }) {
  const t = useT();
  const api = usePlatform().accounts;
  const [mode, setMode] = useState<Mode | null>(null);
  const [disconnecting, setDisconnecting] = useState(false);
  if (api === undefined || status === null) return null;
  const local = status.state === "local";
  return (
    <div className="vault-sync" aria-label={t("vaultSync.label", { vault: vault.name })} role="group">
      <SyncStateLine status={status} />
      <SyncDetails status={status} />
      <div className="field-row">
        {local ? (
          <>
            <button
              type="button"
              className="button"
              onClick={() => {
                setMode("upload");
              }}
            >
              {t("vaultSync.upload")}
            </button>
            <button
              type="button"
              className="button"
              onClick={() => {
                setMode("link");
              }}
            >
              {t("vaultSync.link")}
            </button>
          </>
        ) : (
          <button
            type="button"
            className="button"
            onClick={() => {
              setDisconnecting(true);
            }}
          >
            {t("vaultSync.disconnect")}
          </button>
        )}
      </div>
      {mode !== null && (
        <ServerVaultDialog
          api={api}
          mode={mode}
          vault={vault}
          progress={status.progress}
          onMode={setMode}
          onClose={() => {
            setMode(null);
          }}
        />
      )}
      {disconnecting && (
        <DisconnectDialog
          api={api}
          vault={vault}
          onClose={() => {
            setDisconnecting(false);
          }}
        />
      )}
    </div>
  );
}

/**
 * Open from server (R-3.4.34): a server vault downloaded into an empty folder (on the web, the
 * browser's own storage), then opened; or a New vault made there (docs/proposals/
 * open-vaults-and-unknown-projects.md §3). Opened from every way in to a vault (`VaultOpeners`).
 */
export function OpenFromServerDialog({ api, onClose }: { readonly api: AccountsApi; readonly onClose: () => void }) {
  return <ServerVaultDialog api={api} mode="open" vault={null} onMode={() => undefined} onClose={onClose} />;
}

/** What the dialog shows: one of the modes, or Open from server's New vault. */
type Step = Mode | "new";

const TITLES = { upload: "vaultSync.uploadTitle", link: "vaultSync.linkTitle", open: "vaultSync.openTitle", new: "vaultSync.newTitle" } as const;
const ACTIONS = { upload: "vaultSync.uploadAction", link: "vaultSync.linkAction", open: "vaultSync.openAction" } as const;
const ROLES = { owner: "settings.people.role.owner", editor: "settings.people.role.editor", viewer: "settings.people.role.viewer" } as const;

/**
 * Upload, Link or Open from server: the server (one this computer is signed in to), then, to link
 * or open, the server vault; to upload, the server vault's name (the vault's by default). While an
 * Upload runs, "Uploading N of M files" from the progress the shell sends with the vault's sync.
 * Open from server also offers New vault (docs/proposals/open-vaults-and-unknown-projects.md §3):
 * a name, and an empty vault is made here and on the server, then open and syncing. On the
 * desktop the vault is made in an empty folder picked, as every new vault is, and uploaded under
 * that name; on the web the platform makes the server vault and opens it in the browser's own
 * storage, as Open from server does (`AccountsApi.createVault`).
 */
function ServerVaultDialog({
  api,
  mode,
  vault,
  progress,
  onMode,
  onClose,
}: {
  readonly api: AccountsApi;
  readonly mode: Mode;
  readonly vault: VaultSummary | null;
  readonly progress?: SyncProgress | undefined;
  readonly onMode: (mode: Mode) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const platform = usePlatform();
  const core = useCore();
  const intl = useIntl();
  const { vaultOpened, vaultUpdated } = useAppState();
  const titleId = useId();
  const serverId = useId();
  const nameId = useId();
  const accounts = useLoad(() => api.list(), [api], toAccountsFailure);
  const servers = accounts.status === "ready" ? accounts.value.filter((a) => a.signedIn).map((a) => a.server) : [];
  const [picked, setPicked] = useState<string | null>(null);
  const server = picked ?? servers[0] ?? null;
  const [name, setName] = useState(vault?.name ?? "");
  const [chosen, setChosen] = useState<string | null>(null);
  // The open vault here that syncs with the server vault chosen, if one does: Open from server
  // goes to it instead of downloading it again (R-3.6.170).
  const [chosenOpen, setChosenOpen] = useState<VaultId | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const [creating, setCreating] = useState(false);
  // A New vault made in its folder whose upload failed: trying again uploads it, no folder asked.
  const [made, setMade] = useState<VaultId | null>(null);
  const step: Step = mode === "open" && creating ? "new" : mode;

  const run = (work: () => Promise<unknown>) => {
    setBusy(true);
    setFailure(null);
    work().then(
      () => {
        setBusy(false);
        onClose();
      },
      (raw: unknown) => {
        setBusy(false);
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  const go = () => {
    if (server === null) return;
    const openInto = (folder: string) => {
      run(async () => {
        const opened = await api.open(server, chosen ?? "", folder);
        await vaultOpened?.(opened as VaultId);
      });
    };
    if (step === "new") {
      newVault(server, name.trim());
    } else if (mode === "open" && chosenOpen !== null) {
      run(() => vaultOpened?.(chosenOpen) ?? Promise.resolve());
    } else if (mode === "upload" && vault !== null) {
      // A name typed names the vault too, at once (the product owner, 2026-12-26): its name is read again.
      run(async () => {
        await api.upload(vault.id, server, name.trim() === "" ? undefined : name.trim());
        await vaultUpdated?.(vault.id);
      });
    } else if (mode === "link" && vault !== null && chosen !== null) {
      run(() => api.link(vault.id, server, chosen));
    } else if (mode === "open" && chosen !== null && api.fixedServer !== undefined) {
      // The web app downloads into the browser's own storage: no folder to pick (R-3.12.12).
      openInto("");
    } else if (mode === "open" && chosen !== null) {
      // The folder first: closing the picker leaves the dialog as it was.
      platform.pickFolder().then(
        (folder) => {
          if (folder !== null) openInto(folder);
        },
        (raw: unknown) => {
          setFailure(toAccountsFailure(raw));
        },
      );
    }
  };
  /** New vault named `named` on `server`: made and opened by the platform, or (desktop) in an empty folder picked, then uploaded. */
  const newVault = (server: string, named: string) => {
    // Made as every new vault is (R-3.6.149): the statuses and starter templates in the app's language.
    const created = { statuses: NEW_VAULT_STATUSES.map((key) => t(key)), locale: intl.locale, starters: true };
    if (api.createVault !== undefined) {
      run(async () => {
        const id = await api.createVault?.(server, named, created);
        if (id !== undefined) await vaultOpened?.(id as VaultId);
      });
      return;
    }
    // Listed with the open vaults once uploaded: the start page that offered New vault gives way
    // to the vault then, and an upload that failed is still said here, to try again.
    if (made !== null) {
      run(async () => {
        await api.upload(made, server, named);
        await vaultOpened?.(made);
      });
      return;
    }
    platform.pickFolder().then(
      (folder) => {
        if (folder === null) return;
        run(async () => {
          // An empty folder only, as Open from server takes: nothing of the user's goes to the server unasked.
          await api.checkNewFolder?.(folder);
          const opened = await core.openVault(folder, created);
          setMade(opened.id);
          await api.upload(opened.id, server, named);
          await vaultOpened?.(opened.id);
        });
      },
      (raw: unknown) => {
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  // Closed after a New vault's upload failed: the vault made stays, open and listed, to upload later.
  const close = () => {
    if (made !== null) void vaultOpened?.(made);
    onClose();
  };
  const ready = server !== null && (step === "new" ? name.trim() !== "" : mode === "upload" || chosen !== null) && !busy;

  return (
    <Dialog labelledBy={titleId} onClose={close}>
      <h2 id={titleId} className="dialog__title">
        {t(TITLES[step], { vault: vault?.name ?? "" })}
      </h2>
      {accounts.status === "error" && <AccountsErrorMessage failure={accounts.error} />}
      {accounts.status === "ready" && servers.length === 0 && <p className="dialog__note">{t("vaultSync.noServer")}</p>}
      {servers.length > 1 && (
        <div className="field-stack">
          <label htmlFor={serverId}>{t("vaultSync.server")}</label>
          <select
            id={serverId}
            className="settings__select"
            value={server ?? ""}
            onChange={(event) => {
              setPicked(event.target.value);
              setChosen(null);
              setChosenOpen(null);
              setFailure(null);
            }}
          >
            {servers.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
        </div>
      )}
      {servers.length === 1 && server !== null && <p className="dialog__note">{t("sync.server", { server })}</p>}
      {(step === "upload" || step === "new") && server !== null && (
        <div className="field-stack">
          <label htmlFor={nameId}>{t("vaultSync.name")}</label>
          <input
            id={nameId}
            className="settings__input"
            type="text"
            value={name}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
          <p className="field-hint">{t(step === "upload" ? "vaultSync.uploadHelp" : api.createVault === undefined ? "vaultSync.newHelp" : "vaultSync.newHelpBrowser")}</p>
        </div>
      )}
      {/* Keyed by the server: another server's list starts over, so the last one's vaults (or
          its error) are never offered while the new one loads. */}
      {(step === "link" || step === "open") && server !== null && (
        <ServerVaultChoices
          key={server}
          api={api}
          server={server}
          chosen={chosen}
          onChoose={(id, open) => {
            setChosen(id);
            setChosenOpen(open === undefined ? null : (open as VaultId));
            setFailure(null);
          }}
        />
      )}
      {step === "link" && <p className="field-hint">{t("vaultSync.linkHelp")}</p>}
      {step === "open" && <p className="field-hint">{t(api.fixedServer === undefined ? "vaultSync.openHelp" : "vaultSync.openHelpBrowser")}</p>}
      {step === "open" && server !== null && (
        <button
          type="button"
          className="button"
          onClick={() => {
            setCreating(true);
            setFailure(null);
          }}
        >
          {t("vaultSync.newVault")}
        </button>
      )}
      {busy && mode === "upload" && progress !== undefined && (
        <p className="dialog__note" role="status">
          {t("vaultSync.uploadProgress", { done: progress.done, total: progress.total })}
        </p>
      )}
      {failure !== null && failure.code !== "filesDiffer" && <AccountsErrorMessage failure={failure} />}
      {failure?.code === "filesDiffer" && (
        <div role="alert" className="vault-sync__differ">
          <p>{t("vaultSync.filesDiffer", { count: failure.paths.length })}</p>
          <ul className="sync-details__skipped">
            {failure.paths.map((path) => (
              <li key={path}>
                <code>{path}</code>
              </li>
            ))}
          </ul>
          <p className="field-hint">{t("vaultSync.filesDifferHelp")}</p>
          <button
            type="button"
            className="button"
            onClick={() => {
              setFailure(null);
              onMode("upload");
            }}
          >
            {t("vaultSync.uploadInstead")}
          </button>
        </div>
      )}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={close}>
          {t("accounts.cancel")}
        </button>
        <button type="button" className="button button--primary" disabled={!ready} onClick={go}>
          {busy ? t(mode === "upload" ? "vaultSync.uploading" : "vaultSync.working") : t(step === "open" && chosenOpen !== null ? "vaultSync.showVault" : actionOf(step, api, made !== null))}
        </button>
      </div>
    </Dialog>
  );
}

/**
 * The dialog's button: on the web nothing goes into a folder picked. A New vault is made in an
 * empty folder chosen next (desktop), unless it is made already (`folderChosen`: its upload failed
 * and is tried again), or where the platform needs no folder (the web).
 */
function actionOf(step: Step, api: AccountsApi, folderChosen: boolean): MessageKey {
  if (step === "new") return api.createVault !== undefined ? "vaultSync.newActionBrowser" : folderChosen ? "vaultSync.uploadAction" : "vaultSync.openAction";
  return step === "open" && api.fixedServer !== undefined ? "vaultSync.openActionBrowser" : ACTIONS[step];
}

/** The account's vaults on `server`, to link or open one of; each one open here said so (R-3.6.170). */
function ServerVaultChoices({ api, server, chosen, onChoose }: { readonly api: AccountsApi; readonly server: string; readonly chosen: string | null; readonly onChoose: (id: string, open: string | undefined) => void }) {
  const t = useT();
  const listed = useLoad(() => api.serverVaults(server), [api, server], toAccountsFailure);
  if (listed.status === "loading") return null;
  if (listed.status === "error") return <AccountsErrorMessage failure={listed.error} />;
  if (listed.value.length === 0) return <p className="dialog__note">{t("vaultSync.noServerVaults")}</p>;
  return (
    <fieldset className="field-stack vault-sync__choices">
      <legend>{t("vaultSync.serverVault")}</legend>
      {listed.value.map((serverVault) => (
        <label key={serverVault.id} className="field-check">
          <input
            type="radio"
            name="server-vault"
            checked={chosen === serverVault.id}
            onChange={() => {
              onChoose(serverVault.id, serverVault.open);
            }}
          />
          {serverVault.name}
          {serverVault.role in ROLES && <span className="field-hint">{t(ROLES[serverVault.role as keyof typeof ROLES])}</span>}
          {serverVault.open !== undefined && <span className="field-hint">{t(api.fixedServer === undefined ? "vaultSync.isOpen" : "vaultSync.isOpenBrowser")}</span>}
        </label>
      ))}
    </fieldset>
  );
}

/** Disconnect asks first: the vault stops syncing, every file stays, the server's copy is untouched. */
function DisconnectDialog({ api, vault, onClose }: { readonly api: AccountsApi; readonly vault: VaultSummary; readonly onClose: () => void }) {
  const t = useT();
  const titleId = useId();
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <h2 id={titleId} className="dialog__title">
        {t("vaultSync.disconnectTitle", { vault: vault.name })}
      </h2>
      <p>{t("vaultSync.disconnectBody")}</p>
      {failure !== null && <AccountsErrorMessage failure={failure} />}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onClose}>
          {t("accounts.cancel")}
        </button>
        <button
          type="button"
          className="button button--primary"
          onClick={() => {
            api.disconnect(vault.id).then(onClose, (raw: unknown) => {
              setFailure(toAccountsFailure(raw));
            });
          }}
        >
          {t("vaultSync.disconnect")}
        </button>
      </div>
    </Dialog>
  );
}
