// SPDX-License-Identifier: AGPL-3.0-or-later
// The Server page of a server signed in to (R-3.6.175; docs/proposals/app-sync.md §3.16, §Q20 (a),
// §Q21 (a)), under its row in Settings → Accounts: what the server offers (R-3.8.20); for an
// operator, every account on it, who else runs it, who may sign up, and disabling and removing
// accounts (R-3.8.23); and the vaults this account owns there, each with
// Export with history, and Import a vault with history (R-3.8.24), which together move a vault
// between servers. Where the platform can ask its server: the web app downloads and uploads through
// the browser, the desktop app through the system's file dialogs, its shell streaming the file.
import { useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import type { ServerInfo } from "../../core/hosting";
import { useDateFormat } from "../../i18n/I18nProvider";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { AccountsFailure, toAccountsFailure, type AccountsApi, type ImportedVault, type ServerAccount, type ServerVault, type SignupChoice } from "../../platform/accounts";
import { downloadUrl } from "../attachments/Attachments";
import { formatSize } from "../attachments/files";
import { Dialog } from "../Dialog";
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

/** The refusals the page words itself (R-3.8.23): the last operator stepping down, an account removed while it owns vaults. */
const REFUSALS: Readonly<Record<string, MessageKey>> = {
  last_operator: "server.operator.last",
  account_owner: "server.account.ownsVaults",
};

/** A refused import, role change or removal in the UI's words: an archive the server can't read, one that lacks files, the last operator stepping down, or an account that still owns vaults. */
function PageError({ failure }: { readonly failure: AccountsFailure }) {
  const t = useT();
  const intl = useIntl();
  const refusal = REFUSALS[failure.serverCode ?? ""];
  if (refusal !== undefined) {
    return (
      <p className="section__status section__status--error" role="alert">
        {t(refusal)}
      </p>
    );
  }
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

/** What a confirmation on an account's row says: its title (naming the account), its body, and its button. */
interface AskWords {
  readonly title: MessageKey;
  readonly body: MessageKey;
  readonly confirm: MessageKey;
}

/**
 * Make operator asks first (R-3.8.23; assumed 2026-12-25, not confirmed): the grant is server-wide,
 * and only the new operator can give it up again, so a wrong row can't be undone.
 */
const MAKE_OPERATOR: AskWords = { title: "server.operator.confirmTitle", body: "server.operator.confirmBody", confirm: "server.operator.make" };

/**
 * Remove asks first (R-3.8.23): an account removed can't be brought back, and its deleted vaults
 * can no longer be restored.
 */
const REMOVE_ACCOUNT: AskWords = { title: "server.account.removeTitle", body: "server.account.removeBody", confirm: "server.account.removeConfirm" };

/** A change to an account that asks first, naming the account. */
function AskFirst({ account, words, onConfirm, onClose }: { readonly account: ServerAccount; readonly words: AskWords; readonly onConfirm: () => void; readonly onClose: () => void }) {
  const t = useT();
  const titleId = useId();
  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <h2 id={titleId} className="dialog__title">
        {t(words.title, { email: account.email })}
      </h2>
      <p>{t(words.body)}</p>
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onClose}>
          {t("accounts.cancel")}
        </button>
        <button type="button" className="button button--primary" onClick={onConfirm}>
          {t(words.confirm)}
        </button>
      </div>
    </Dialog>
  );
}

/**
 * Who may sign up, for an operator where the platform can set it (R-3.8.23): anyone, or only with
 * an invite. Shown as the server says it is now (`GET /info`).
 */
function SignupChooser({ current, busy, onSet }: { readonly current: ServerInfo["signup"]; readonly busy: boolean; readonly onSet: (mode: SignupChoice) => void }) {
  const t = useT();
  const id = useId();
  return (
    <div className="field-stack">
      <label htmlFor={id}>{t("server.signup.choose")}</label>
      <select
        id={id}
        value={current === "open" ? "open" : "invite"}
        disabled={busy}
        onChange={(event) => {
          onSet(event.currentTarget.value === "open" ? "open" : "invite");
        }}
      >
        <option value="open">{t("server.signup.chooseOpen")}</option>
        <option value="invite">{t("server.signup.chooseInvite")}</option>
      </select>
    </div>
  );
}

/**
 * Disable or Enable, and Remove, on another account's row for an operator (R-3.8.23), where the
 * platform can; never on the operator's own row (another operator does that).
 */
function ManageButtons({
  account,
  busy,
  onDisable,
  onRemove,
}: {
  readonly account: ServerAccount;
  readonly busy: boolean;
  readonly onDisable: ((userId: string, disabled: boolean) => void) | undefined;
  readonly onRemove: ((account: ServerAccount) => void) | undefined;
}) {
  const t = useT();
  const disabled = account.disabled === true;
  return (
    <>
      {onDisable !== undefined && (
        <button
          type="button"
          className="button"
          disabled={busy}
          aria-label={t(disabled ? "server.account.enableFor" : "server.account.disableFor", { email: account.email })}
          onClick={() => {
            onDisable(account.id, !disabled);
          }}
        >
          {t(disabled ? "server.account.enable" : "server.account.disable")}
        </button>
      )}
      {onRemove !== undefined && (
        <button
          type="button"
          className="button"
          disabled={busy}
          aria-label={t("server.account.removeFor", { email: account.email })}
          onClick={() => {
            onRemove(account);
          }}
        >
          {t("server.account.remove")}
        </button>
      )}
    </>
  );
}

/**
 * An account's role button for an operator (R-3.8.23): **Make operator** on someone who isn't one,
 * **Stop being operator** on the operator's own row, off with the reason when they are the last
 * one. None where the platform doesn't say who is one.
 */
function OperatorButton({
  account,
  own,
  last,
  busy,
  onSet,
}: {
  readonly account: ServerAccount;
  /** Whether it is this account's own row. */
  readonly own: boolean;
  /** Whether fewer than two accounts are operators. */
  readonly last: boolean;
  readonly busy: boolean;
  readonly onSet: (userId: string, operator: boolean) => void;
}) {
  const t = useT();
  if (account.operator === undefined) return null;
  if (!account.operator) {
    return (
      <button
        type="button"
        className="button"
        disabled={busy}
        aria-label={t("server.operator.makeFor", { email: account.email })}
        onClick={() => {
          onSet(account.id, true);
        }}
      >
        {t("server.operator.make")}
      </button>
    );
  }
  if (!own) return null;
  return (
    <>
      <button
        type="button"
        className="button"
        disabled={busy || last}
        aria-describedby={last ? `operator-last-${account.id}` : undefined}
        onClick={() => {
          onSet(account.id, false);
        }}
      >
        {t("server.operator.stop")}
      </button>
      {last && (
        <span className="list__detail" id={`operator-last-${account.id}`}>
          {t("server.operator.last")}
        </span>
      )}
    </>
  );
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
  const info = useLoad(() => (api.info === undefined ? Promise.resolve(null) : api.info(server)), [api, server, revision], toAccountsFailure);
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
  const canSetOperator = api.setOperator !== undefined;
  /** Where the platform can't, the button isn't there: never reached. */
  const unsupported = () => Promise.reject(new AccountsFailure("internal", "not on this platform"));
  const [asking, setAsking] = useState<ServerAccount | null>(null);
  const [removing, setRemoving] = useState<ServerAccount | null>(null);
  /** `failed` hears a refusal after it is shown, as `after` hears the outcome. */
  const run = <T,>(work: () => Promise<T>, after: (value: T) => void, failed?: () => void) => {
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
        failed?.();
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
  /**
   * An operator's change to the server (R-3.8.23), then the accounts and what the server offers
   * read again, after a refusal too: one refused because another operator stepped down, or the
   * account went, in the meantime means the list shown is out of date.
   */
  const change = (work: () => Promise<void>) => {
    const reload = () => {
      setRevision((n) => n + 1);
    };
    run(work, reload, reload);
  };
  /** Makes an account an operator too, or steps this one down (R-3.8.23). */
  const setOperator = (userId: string, operator: boolean) => {
    const set = api.setOperator?.bind(api);
    change(() => set?.(server, userId, operator) ?? unsupported());
  };
  const setSignup = api.setSignup?.bind(api);
  const setDisabled = api.setAccountDisabled?.bind(api);
  const remove = api.removeAccount?.bind(api);
  const onDisable =
    setDisabled === undefined
      ? undefined
      : (userId: string, disabled: boolean) => {
          change(() => setDisabled(server, userId, disabled));
        };
  const onRemove = remove === undefined ? undefined : setRemoving;
  const about = info.status === "ready" ? info.value : null;
  const shown = page.status === "ready" ? page.value : null;
  const me = shown?.userId;
  /** Only operators who can sign in count: a disabled one can't take over (R-3.6.175). */
  const operators = shown?.accounts.filter((a) => a.operator === true && a.disabled !== true).length ?? 0;
  /** Make operator asks first; Stop being operator acts at once. */
  const onSet = (userId: string, operator: boolean) => {
    const account = shown?.accounts.find((a) => a.id === userId);
    if (operator && account !== undefined) {
      setAsking(account);
      return;
    }
    setOperator(userId, operator);
  };
  return (
    <section className="account__server" aria-label={t("server.title")}>
      <h3>{t("server.title")}</h3>
      {about !== null && (
        <>
          <p className="list__detail">{t("server.about", { name: about.name, url: about.url })}</p>
          {shown?.operator === true && setSignup !== undefined ? (
            <SignupChooser
              current={about.signup}
              busy={busy}
              onSet={(mode) => {
                change(() => setSignup(server, mode));
              }}
            />
          ) : (
            <p className="list__detail">{t(SIGNUP[about.signup])}</p>
          )}
          {about.vaultsPerAccount !== null && <p className="list__detail">{t("server.limit.vaults", { count: about.vaultsPerAccount })}</p>}
          {about.membersPerVault !== null && <p className="list__detail">{t("server.limit.members", { count: about.membersPerVault })}</p>}
          {about.storagePerAccount !== null && <p className="list__detail">{t("server.limit.storage", { size: formatSize(intl, about.storagePerAccount) })}</p>}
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
                  <li key={account.id} className="list__row list__row--actions" aria-label={account.email}>
                    <span className="list__title">{account.email}</span>
                    <span className="list__detail">
                      {t("server.accountDetail", { vaults: account.vaultsOwned, devices: account.devices })}
                      {GLYPHS.separator}
                      {account.lastUsedAt === null ? t("accounts.neverUsed") : t("accounts.lastUsed", { time: formatInstant(intl, account.lastUsedAt, dateFormat) })}
                      {account.operator === true && (
                        <>
                          {GLYPHS.separator}
                          {t("server.operator.badge")}
                        </>
                      )}
                      {account.disabled === true && (
                        <>
                          {GLYPHS.separator}
                          {t("server.account.disabledBadge")}
                        </>
                      )}
                    </span>
                    {canSetOperator && <OperatorButton account={account} own={account.id === me} last={operators < 2} busy={busy} onSet={onSet} />}
                    {me !== undefined && account.id !== me && <ManageButtons account={account} busy={busy} onDisable={onDisable} onRemove={onRemove} />}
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
      {failure !== null && <PageError failure={failure} />}
      {removing !== null && remove !== undefined && (
        <AskFirst
          account={removing}
          words={REMOVE_ACCOUNT}
          onClose={() => {
            setRemoving(null);
          }}
          onConfirm={() => {
            setRemoving(null);
            change(() => remove(server, removing.id));
          }}
        />
      )}
      {asking !== null && (
        <AskFirst
          account={asking}
          words={MAKE_OPERATOR}
          onClose={() => {
            setAsking(null);
          }}
          onConfirm={() => {
            setAsking(null);
            setOperator(asking.id, true);
          }}
        />
      )}
    </section>
  );
}
