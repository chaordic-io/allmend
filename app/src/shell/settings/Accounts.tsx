// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Accounts (R-3.6.169; app-sync §3.1, §3.11): the servers this computer has a sign-in
// or an accepted certificate for, signing in, up and out, the account's devices with Revoke, the
// self-signed certificate warning and the accepted fingerprint with Forget. Every request runs in
// the desktop shell (R-3.4.32, R-3.4.33); the password crosses to it once per sign-in.
import { useCallback, useId, useState, type SyntheticEvent } from "react";
import { useIntl } from "react-intl";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { acceptable, toAccountsFailure, type AccountDevice, type AccountsApi, type AccountsFailure, type AccountView, type CertificateProblem } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { Dialog } from "../Dialog";
import { formatInstant, GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { accountsErrorKey } from "./accountErrors";

/** A refusal in the UI's words, as an alert. */
export function AccountsErrorMessage({ failure }: { readonly failure: AccountsFailure }) {
  const t = useT();
  return (
    <p className="section__status section__status--error" role="alert">
      {t(accountsErrorKey(failure))}
    </p>
  );
}

/** Settings → Accounts, where the platform has accounts (the desktop app); nothing elsewhere. */
export function AccountsSection() {
  const platform = usePlatform();
  if (platform.accounts === undefined) return null;
  return <Accounts api={platform.accounts} />;
}

function Accounts({ api }: { readonly api: AccountsApi }) {
  const t = useT();
  const headingId = useId();
  const [revision, setRevision] = useState(0);
  const reload = useCallback(() => {
    setRevision((n) => n + 1);
  }, []);
  const accounts = useLoad(() => api.list(), [api, revision], toAccountsFailure);
  // The server the sign-in dialog is for: "" for a new one, null while it is closed.
  const [signingIn, setSigningIn] = useState<string | null>(null);
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("accounts.title")}</h2>
      {accounts.status === "error" && <AccountsErrorMessage failure={accounts.error} />}
      {accounts.status === "ready" && accounts.value.length === 0 && <p className="detail__empty">{t("accounts.none")}</p>}
      {accounts.status === "ready" && accounts.value.length > 0 && (
        <ul className="list accounts">
          {accounts.value.map((account) => (
            <AccountRow
              key={account.server}
              api={api}
              account={account}
              onChanged={reload}
              onSignIn={() => {
                setSigningIn(account.server);
              }}
            />
          ))}
        </ul>
      )}
      {/* The web app's one server has its own row, with its own Sign in (R-3.12.8): a second
          way in would sign in again as another device. */}
      {(api.fixedServer === undefined || (accounts.status === "ready" && !accounts.value.some((a) => a.server === api.fixedServer))) && (
        <button
          type="button"
          className="button button--primary"
          onClick={() => {
            setSigningIn("");
          }}
        >
          {t("accounts.signInToServer")}
        </button>
      )}
      {signingIn !== null && (
        <SignInDialog
          api={api}
          server={signingIn}
          onClose={() => {
            setSigningIn(null);
          }}
          onSignedIn={() => {
            setSigningIn(null);
            reload();
          }}
        />
      )}
    </section>
  );
}

/** One server: who is signed in as which device, where the token is kept, the accepted certificate, and what can be done. */
function AccountRow({ api, account, onChanged, onSignIn }: { readonly api: AccountsApi; readonly account: AccountView; readonly onChanged: () => void; readonly onSignIn: () => void }) {
  const t = useT();
  const [devicesShown, setDevicesShown] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const [notTold, setNotTold] = useState(false);
  const [busy, setBusy] = useState(false);
  const run = (work: () => Promise<unknown>, after?: (value: unknown) => void) => {
    setBusy(true);
    setFailure(null);
    work().then(
      (value) => {
        setBusy(false);
        after?.(value);
        onChanged();
      },
      (raw: unknown) => {
        setBusy(false);
        setFailure(toAccountsFailure(raw));
        // A sign-in the server refused is gone here too (R-3.4.32): the row shows it signed out.
        onChanged();
      },
    );
  };
  const signOut = () => {
    run(
      () => api.signOut(account.server),
      (value) => {
        setDevicesShown(false);
        setNotTold(!(value as { serverTold: boolean }).serverTold);
      },
    );
  };
  return (
    <li className="account" aria-label={account.server}>
      <div className="list__row list__row--actions">
        <span className="list__title">{account.server}</span>
        <span className="list__detail">
          {account.signedIn ? t("accounts.signedInAs", { email: account.email ?? "", device: account.deviceName ?? "" }) : t("accounts.signedOut")}
        </span>
        {account.signedIn ? (
          <>
            <button
              type="button"
              className="button"
              aria-expanded={devicesShown}
              onClick={() => {
                setDevicesShown((now) => !now);
              }}
            >
              {t("accounts.devices")}
            </button>
            <button type="button" className="button" disabled={busy} onClick={signOut}>
              {t("accounts.signOut")}
            </button>
          </>
        ) : (
          <button type="button" className="button" onClick={onSignIn}>
            {t("accounts.signIn")}
          </button>
        )}
      </div>
      {account.storedIn === "file" && <p className="dialog__note dialog__note--error">{t("accounts.inFile")}</p>}
      {account.certificate !== null && (
        <div className="account__certificate">
          <p className="dialog__note">
            {t("accounts.pinned")} <code className="account__fingerprint">{account.certificate}</code>
          </p>
          <button
            type="button"
            className="button"
            disabled={busy}
            onClick={() => {
              run(() => api.forgetCertificate(account.server));
            }}
          >
            {t("accounts.forgetCertificate")}
          </button>
        </div>
      )}
      {notTold && <p className="dialog__note">{t(api.fixedServer === undefined ? "accounts.signedOutNotTold" : "accounts.signedOutNotToldBrowser")}</p>}
      {failure !== null && <AccountsErrorMessage failure={failure} />}
      {devicesShown && account.signedIn && <Devices api={api} server={account.server} onSignedOut={onChanged} />}
    </li>
  );
}

/** The account's devices (R-3.8.6): this one marked, with Sign out; every other with Revoke. */
function Devices({ api, server, onSignedOut }: { readonly api: AccountsApi; readonly server: string; readonly onSignedOut: () => void }) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const [revision, setRevision] = useState(0);
  const devices = useLoad(() => api.devices(server), [api, server, revision], toAccountsFailure);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const revoke = (device: AccountDevice) => {
    setFailure(null);
    api.revokeDevice(server, device.id).then(
      (own) => {
        if (own) onSignedOut();
        else setRevision((n) => n + 1);
      },
      (raw: unknown) => {
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  if (devices.status === "loading") return <p className="section__status">{t("list.loading")}</p>;
  if (devices.status === "error") return <AccountsErrorMessage failure={devices.error} />;
  return (
    <>
      <ul className="list account__devices" aria-label={t("accounts.devicesOf", { server })}>
        {devices.value.map((device) => (
          <li key={device.id} className="list__row list__row--actions" aria-label={device.name}>
            <span className="list__title">
              {device.name}
              {device.current && GLYPHS.separator}
              {device.current && t("accounts.thisDevice")}
            </span>
            <span className="list__detail">
              {t("accounts.deviceSince", { time: formatInstant(intl, device.createdAt, dateFormat) })}
              {GLYPHS.separator}
              {device.lastUsedAt === null ? t("accounts.neverUsed") : t("accounts.lastUsed", { time: formatInstant(intl, device.lastUsedAt, dateFormat) })}
            </span>
            <button
              type="button"
              className="button"
              aria-label={device.current ? t("accounts.signOut") : t("accounts.revokeDevice", { device: device.name })}
              onClick={() => {
                revoke(device);
              }}
            >
              {device.current ? t("accounts.signOut") : t("accounts.revoke")}
            </button>
          </li>
        ))}
      </ul>
      {failure !== null && <AccountsErrorMessage failure={failure} />}
    </>
  );
}

/** The certificate the user is asked to accept, for which server. */
interface Asked {
  readonly server: string;
  readonly problem: CertificateProblem;
  readonly fingerprint: string;
  /** Whether the user asked to create an account, which goes on once the certificate is accepted. */
  readonly signUp: boolean;
}

/**
 * Signing in (or creating an account) on a server: its address, the email, the password and this
 * device's name (the computer's name when left empty). A self-signed or changed certificate is
 * shown with its fingerprint to compare, and nothing is sent until the user accepts it (R-3.4.33).
 */
export function SignInDialog({ api, server: given, onClose, onSignedIn }: { readonly api: AccountsApi; readonly server: string; readonly onClose: () => void; readonly onSignedIn: (account: AccountView) => void }) {
  const t = useT();
  const titleId = useId();
  const serverId = useId();
  const emailId = useId();
  const passwordId = useId();
  const deviceId = useId();
  const [server, setServer] = useState(api.fixedServer ?? given);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [deviceName, setDeviceName] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const [signupClosed, setSignupClosed] = useState(false);
  const [asked, setAsked] = useState<Asked | null>(null);

  const attempt = (signUp: boolean) => {
    setBusy(true);
    setFailure(null);
    const request = { server: server.trim(), email: email.trim(), password, deviceName };
    (signUp ? api.signUp(request) : api.signIn(request)).then(
      (account) => {
        setBusy(false);
        onSignedIn(account);
      },
      (raw: unknown) => {
        setBusy(false);
        const refused = toAccountsFailure(raw);
        const fingerprint = refused.certificate === undefined ? null : acceptable(refused.certificate);
        if (refused.certificate !== undefined && fingerprint !== null) {
          setAsked({ server: request.server, problem: refused.certificate, fingerprint, signUp });
          return;
        }
        if (refused.code === "signupClosed") setSignupClosed(true);
        setFailure(refused);
      },
    );
  };
  const accept = (choice: Asked) => {
    setBusy(true);
    setFailure(null);
    api.acceptCertificate(choice.server, choice.fingerprint).then(
      () => {
        setAsked(null);
        attempt(choice.signUp);
      },
      (raw: unknown) => {
        setBusy(false);
        setAsked(null);
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    attempt(false);
  };
  const ready = server.trim() !== "" && email.trim() !== "" && password !== "";

  if (asked !== null) {
    return (
      <Dialog labelledBy={titleId} onClose={onClose}>
        <h2 id={titleId} className="dialog__title">
          {t("accounts.certificate.title")}
        </h2>
        <p>{t(asked.problem.kind === "changed" ? "accounts.certificate.askChanged" : "accounts.certificate.askSelfSigned", { server: asked.server })}</p>
        {asked.problem.kind === "changed" && (
          <p className="dialog__note">
            {t("accounts.certificate.before")} <code className="account__fingerprint">{asked.problem.pinned}</code>
          </p>
        )}
        <p className="dialog__note">
          {t("accounts.certificate.fingerprint")} <code className="account__fingerprint">{asked.fingerprint}</code>
        </p>
        <p className="dialog__note">{t("accounts.certificate.compare")}</p>
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("accounts.cancel")}
          </button>
          <button
            type="button"
            className="button button--primary"
            disabled={busy}
            onClick={() => {
              accept(asked);
            }}
          >
            {t("accounts.certificate.accept")}
          </button>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      {/* The webview's own validation would refuse a bad address in its words and language; every
          refusal comes from the shell's code instead, worded by the app (R-3.6.10). */}
      <form noValidate onSubmit={submit}>
        <h2 id={titleId} className="dialog__title">
          {t("accounts.signInTitle")}
        </h2>
        <div className="field-stack">
          {/* The web app signs in only to the server that serves it (R-3.12.8): no address to give. */}
          {api.fixedServer === undefined && (
            <>
              <label htmlFor={serverId}>{t("accounts.server")}</label>
              <input
                id={serverId}
                className="settings__input"
                type="url"
                inputMode="url"
                autoComplete="url"
                spellCheck={false}
                value={server}
                aria-invalid={failure?.field === "server"}
                onChange={(event) => {
                  setServer(event.target.value);
                  setFailure(null);
                  setSignupClosed(false);
                }}
              />
            </>
          )}
          <label htmlFor={emailId}>{t("accounts.email")}</label>
          <input
            id={emailId}
            className="settings__input"
            type="email"
            autoComplete="username"
            value={email}
            aria-invalid={failure?.field === "email"}
            onChange={(event) => {
              setEmail(event.target.value);
              setFailure(null);
            }}
          />
          <label htmlFor={passwordId}>{t("accounts.password")}</label>
          <input
            id={passwordId}
            className="settings__input"
            type="password"
            autoComplete="current-password"
            value={password}
            aria-invalid={failure?.field === "password"}
            onChange={(event) => {
              setPassword(event.target.value);
              setFailure(null);
            }}
          />
          <label htmlFor={deviceId}>{t("accounts.deviceName")}</label>
          <input
            id={deviceId}
            className="settings__input"
            type="text"
            autoComplete="off"
            placeholder={t(api.fixedServer === undefined ? "accounts.deviceNameDefault" : "accounts.deviceNameDefaultBrowser")}
            value={deviceName}
            aria-invalid={failure?.field === "deviceName"}
            onChange={(event) => {
              setDeviceName(event.target.value);
              setFailure(null);
            }}
          />
        </div>
        {failure !== null && <AccountsErrorMessage failure={failure} />}
        <div className="dialog__actions">
          <button type="button" className="button" onClick={onClose}>
            {t("accounts.cancel")}
          </button>
          {/* A server that takes no more accounts offers only signing in (R-3.4.32). */}
          {!signupClosed && (
            <button
              type="button"
              className="button"
              disabled={!ready || busy}
              onClick={() => {
                attempt(true);
              }}
            >
              {t("accounts.createAccount")}
            </button>
          )}
          <button type="submit" className="button button--primary" disabled={!ready || busy}>
            {t("accounts.signIn")}
          </button>
        </div>
      </form>
    </Dialog>
  );
}
