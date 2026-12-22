// SPDX-License-Identifier: AGPL-3.0-or-later
// The Server page of a server signed in to (R-3.6.175; docs/proposals/app-sync.md §3.16, §Q20 (a),
// §Q21 (a)), under its row in Settings → Accounts: what the server offers (R-3.8.20); for its
// operator, every account on it (R-3.8.23); and the vaults this account owns there, each with
// Export with history, and Import a vault with history (R-3.8.24), which together move a vault
// between servers. Where the platform can ask its server: the web app downloads and uploads through
// the browser, the desktop app through the system's file dialogs, its shell streaming the file.
import { useEffect, useRef, useState } from "react";
import { useIntl } from "react-intl";
import type { ServerInfo } from "../../core/hosting";
import { useDateFormat } from "../../i18n/I18nProvider";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { AccountsFailure, toAccountsFailure, type AccountsApi, type ImportedVault, type ServerVault } from "../../platform/accounts";
import { downloadUrl } from "../attachments/Attachments";
import { formatInstant, GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { AccountsErrorMessage } from "./Accounts";

/** The file name an export is saved as: the vault's name without characters file systems refuse. */
export function archiveFileName(vault: string): string {
  // eslint-disable-next-line no-control-regex -- control characters are what is taken out
  const stem = vault.replace(/[\u0000-\u001f\\/:*?"<>|]/g, "-").trim();
  return `${stem === "" ? "vault" : stem}.allmend-history.jsonl`;
}

const SIGNUP: Readonly<Record<ServerInfo["signup"], MessageKey>> = {
  open: "server.signup.open",
  "first-user": "server.signup.firstUser",
  invite: "server.signup.invite",
};

/** How many of the files an archive lacks are named; the rest are counted. */
export const NAMED_FILES = 5;

/** A refused import in the UI's words: an archive the server can't read, or one that lacks files. */
function ImportError({ failure }: { readonly failure: AccountsFailure }) {
  const t = useT();
  const intl = useIntl();
  if (failure.serverCode === "archive_incomplete") {
    const { paths } = failure;
    const named = paths.length > NAMED_FILES + 1 ? [...paths.slice(0, NAMED_FILES), t("server.error.incompleteMore", { count: paths.length - NAMED_FILES })] : paths;
    return (
      <p className="section__status section__status--error" role="alert">
        {t("server.error.incomplete", { count: paths.length, files: intl.formatList(named, { type: "conjunction" }) })}
      </p>
    );
  }
  if (failure.serverCode === "invalid_archive") {
    return (
      <p className="section__status section__status--error" role="alert">
        {t("server.error.invalidArchive")}
      </p>
    );
  }
  return <AccountsErrorMessage failure={failure} />;
}

/**
 * The panel. `onBusy` hears whether an export or import is under way, so whoever shows the panel
 * keeps it open until it ends: an import's outcome is said here only, and one asked again would
 * make a second vault (R-3.8.24).
 */
export function ServerPanel({ api, server, onBusy }: { readonly api: AccountsApi; readonly server: string; readonly onBusy?: (busy: boolean) => void }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const [revision, setRevision] = useState(0);
  const page = useLoad(() => (api.serverPage === undefined ? Promise.resolve(null) : api.serverPage(server)), [api, server, revision], toAccountsFailure);
  const info = useLoad(() => (api.info === undefined ? Promise.resolve(null) : api.info(server)), [api, server], toAccountsFailure);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const [imported, setImported] = useState<ImportedVault | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  // Told in the same update as the panel's own state, never from an effect after it: the account's
  // buttons (sign out, close) then never lag the panel by a render (a gate run saw them still
  // disabled with the import's outcome shown, 2026-12-22). Unmounting mid-work frees them.
  const working = (value: boolean) => {
    setBusy(value);
    onBusy?.(value);
  };
  const told = useRef(onBusy);
  useEffect(() => {
    told.current = onBusy;
  }, [onBusy]);
  useEffect(
    () => () => {
      told.current?.(false);
    },
    [],
  );
  const canExport = api.exportVault !== undefined || api.exportVaultFile !== undefined;
  const canImport = api.importVault !== undefined || api.importVaultFile !== undefined;
  /** Where the platform can't, the button isn't there: never reached. */
  const unsupported = () => Promise.reject(new AccountsFailure("internal", "not on this platform"));
  const run = <T,>(work: () => Promise<T>, after: (value: T) => void) => {
    working(true);
    setFailure(null);
    setImported(null);
    work().then(
      (value) => {
        working(false);
        after(value);
      },
      (raw: unknown) => {
        working(false);
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  const exportOne = (vault: ServerVault) => {
    const name = archiveFileName(vault.name);
    // The desktop app saves where the user picks (nothing to say once saved, as for a download).
    if (api.exportVaultFile !== undefined) {
      const save = api.exportVaultFile.bind(api);
      run(() => save(server, vault.id, name), () => undefined);
      return;
    }
    run(
      () => api.exportVault?.(server, vault.id) ?? unsupported(),
      (url) => {
        downloadUrl(url, name);
      },
    );
  };
  const done = (vault: ImportedVault | null) => {
    if (vault === null) return; // Cancelled in the dialog: nothing asked.
    setImported(vault);
    setRevision((n) => n + 1);
  };
  const importOne = (file: File) => {
    run(() => api.importVault?.(server, file) ?? unsupported(), done);
  };
  /** The desktop app's dialog picks the archive; the web app's file input. */
  const importPicked = () => {
    if (api.importVaultFile !== undefined) {
      const pick = api.importVaultFile.bind(api);
      run(() => pick(server), done);
      return;
    }
    picker.current?.click();
  };
  const about = info.status === "ready" ? info.value : null;
  return (
    <section className="account__server" aria-label={t("server.title")}>
      <h3>{t("server.title")}</h3>
      {about !== null && (
        <>
          <p className="list__detail">{t("server.about", { name: about.name, url: about.url })}</p>
          <p className="list__detail">{t(SIGNUP[about.signup])}</p>
          {about.vaultsPerAccount !== null && <p className="list__detail">{t("server.limit.vaults", { count: about.vaultsPerAccount })}</p>}
          {about.membersPerVault !== null && <p className="list__detail">{t("server.limit.members", { count: about.membersPerVault })}</p>}
        </>
      )}
      {page.status === "loading" && <p className="section__status">{t("list.loading")}</p>}
      {page.status === "error" && <AccountsErrorMessage failure={page.error} />}
      {page.status === "ready" && page.value !== null && (
        <>
          {page.value.operator && (
            <>
              <h4>{t("server.accounts")}</h4>
              <ul className="list" aria-label={t("server.accounts")}>
                {page.value.accounts.map((account) => (
                  <li key={account.id} className="list__row" aria-label={account.email}>
                    <span className="list__title">{account.email}</span>
                    <span className="list__detail">
                      {t("server.accountDetail", { vaults: account.vaultsOwned, devices: account.devices })}
                      {GLYPHS.separator}
                      {account.lastUsedAt === null ? t("accounts.neverUsed") : t("accounts.lastUsed", { time: formatInstant(intl, account.lastUsedAt, dateFormat) })}
                    </span>
                  </li>
                ))}
              </ul>
            </>
          )}
          <h4>{t("server.yourVaults")}</h4>
          <p className="dialog__note">{t("server.moveHint")}</p>
          {page.value.ownVaults.length === 0 ? (
            <p className="detail__empty">{t("server.noVaults")}</p>
          ) : (
            <ul className="list" aria-label={t("server.yourVaults")}>
              {page.value.ownVaults.map((vault) => (
                <li key={vault.id} className="list__row list__row--actions">
                  <span className="list__title">{vault.name}</span>
                  {canExport && (
                    <button
                      type="button"
                      className="button"
                      disabled={busy}
                      aria-label={t("server.exportVault", { vault: vault.name })}
                      onClick={() => {
                        exportOne(vault);
                      }}
                    >
                      {t("server.export")}
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
          {canImport && (
            <>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={importPicked}
              >
                {t("server.import")}
              </button>
              {api.importVaultFile === undefined && (
                <input
                  ref={picker}
                  type="file"
                  hidden
                  accept=".jsonl,application/x-ndjson"
                  data-testid="server-import-input"
                  onChange={(event) => {
                    const file = event.currentTarget.files?.[0];
                    event.currentTarget.value = "";
                    if (file !== undefined) importOne(file);
                  }}
                />
              )}
            </>
          )}
        </>
      )}
      {busy && <p className="section__status">{t("server.working")}</p>}
      {imported !== null && (
        <p className="section__status" role="status">
          {t(imported.squashed === 0 ? "server.imported" : "server.importedFolded", { vault: imported.vault.name })}
        </p>
      )}
      {failure !== null && <ImportError failure={failure} />}
    </section>
  );
}
