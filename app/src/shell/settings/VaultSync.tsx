// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Vaults on sync servers (R-3.6.170; app-sync §3.2, §3.4, §Q8): each vault's sync as
// the sidebar's popover shows it (a round past the vault owner's storage quota said as that limit,
// R-3.6.169), and the ways to connect one (R-3.4.34): Upload to a server,
// Link to a server vault (refused, with the files, when any differs), Open from server into an
// empty folder, and Disconnect, which keeps every file. Desktop only.
import { useId, useState } from "react";
import type { SyncProgress, SyncStatus, VaultId, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { toAccountsFailure, type AccountsApi, type AccountsFailure } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { useAppState } from "../AppState";
import { Dialog } from "../Dialog";
import { SyncDetails, SyncStateLine } from "../SyncDetails";
import { useLoad } from "../useLoad";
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

/** "Open from server…" beside "Open folder…": a server vault downloaded into an empty folder, then opened. */
export function OpenFromServerButton() {
  const t = useT();
  const api = usePlatform().accounts;
  const [open, setOpen] = useState(false);
  if (api === undefined) return null;
  return (
    <>
      <button
        type="button"
        className="button"
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("vaultSync.openFromServer")}
      </button>
      {open && (
        <ServerVaultDialog
          api={api}
          mode="open"
          vault={null}
          onMode={() => undefined}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

const TITLES = { upload: "vaultSync.uploadTitle", link: "vaultSync.linkTitle", open: "vaultSync.openTitle" } as const;
const ACTIONS = { upload: "vaultSync.uploadAction", link: "vaultSync.linkAction", open: "vaultSync.openAction" } as const;
const ROLES = { owner: "settings.people.role.owner", editor: "settings.people.role.editor", viewer: "settings.people.role.viewer" } as const;

/**
 * Upload, Link or Open from server: the server (one this computer is signed in to), then, to link
 * or open, the server vault; to upload, the server vault's name (the vault's by default). While an
 * Upload runs, "Uploading N of M files" from the progress the shell sends with the vault's sync.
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
  const { vaultOpened } = useAppState();
  const titleId = useId();
  const serverId = useId();
  const nameId = useId();
  const accounts = useLoad(() => api.list(), [api], toAccountsFailure);
  const servers = accounts.status === "ready" ? accounts.value.filter((a) => a.signedIn).map((a) => a.server) : [];
  const [picked, setPicked] = useState<string | null>(null);
  const server = picked ?? servers[0] ?? null;
  const [name, setName] = useState(vault?.name ?? "");
  const [chosen, setChosen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);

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
    if (mode === "upload" && vault !== null) {
      run(() => api.upload(vault.id, server, name.trim() === "" ? undefined : name.trim()));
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
  const ready = server !== null && (mode === "upload" || chosen !== null) && !busy;

  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <h2 id={titleId} className="dialog__title">
        {t(TITLES[mode], { vault: vault?.name ?? "" })}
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
      {mode === "upload" && server !== null && (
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
          <p className="field-hint">{t("vaultSync.uploadHelp")}</p>
        </div>
      )}
      {/* Keyed by the server: another server's list starts over, so the last one's vaults (or
          its error) are never offered while the new one loads. */}
      {mode !== "upload" && server !== null && (
        <ServerVaultChoices
          key={server}
          api={api}
          server={server}
          chosen={chosen}
          onChoose={(id) => {
            setChosen(id);
            setFailure(null);
          }}
        />
      )}
      {mode === "link" && <p className="field-hint">{t("vaultSync.linkHelp")}</p>}
      {mode === "open" && <p className="field-hint">{t(api.fixedServer === undefined ? "vaultSync.openHelp" : "vaultSync.openHelpBrowser")}</p>}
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
        <button type="button" className="button" onClick={onClose}>
          {t("accounts.cancel")}
        </button>
        <button type="button" className="button button--primary" disabled={!ready} onClick={go}>
          {busy ? t(mode === "upload" ? "vaultSync.uploading" : "vaultSync.working") : t(mode === "open" && api.fixedServer !== undefined ? "vaultSync.openActionBrowser" : ACTIONS[mode])}
        </button>
      </div>
    </Dialog>
  );
}

/** The account's vaults on `server`, to link or open one of. */
function ServerVaultChoices({ api, server, chosen, onChoose }: { readonly api: AccountsApi; readonly server: string; readonly chosen: string | null; readonly onChoose: (id: string) => void }) {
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
              onChoose(serverVault.id);
            }}
          />
          {serverVault.name}
          {serverVault.role in ROLES && <span className="field-hint">{t(ROLES[serverVault.role as keyof typeof ROLES])}</span>}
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
