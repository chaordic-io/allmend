// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Accounts (R-3.6.169; app-sync §3.1, §3.11): the servers this computer has a sign-in
// or an accepted certificate for, signing in, up and out, the account's devices with Revoke, the
// self-signed certificate warning and the accepted fingerprint with Forget. Every request runs in
// the desktop shell (R-3.4.32, R-3.4.33); the password crosses to it once per sign-in. The sign-in
// offers a hosted server and "Your own server" as two doors, takes an invite link, an email address
// or a domain for an address (R-3.6.173, R-3.8.22), and an invite link opens a dialog that joins its
// vault: on the web from the link itself, on the desktop once signed in with it (R-3.6.174).
import { useCallback, useId, useState, type SyntheticEvent } from "react";
import { useIntl } from "react-intl";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { parseInviteLink, takesAccounts, type InviteLink } from "../../core/hosting";
import type { MessageKey } from "../../i18n/messages";
import { acceptable, toAccountsFailure, type AccountDevice, type AccountsApi, type AccountsFailure, type AccountView, type CertificateProblem, type InviteOutcome, type InviteRefusal } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { CLOUD, type HostedServer } from "../../product";
import { replaceRoute, useRoute } from "../../routing/useRoute";
import { Dialog } from "../Dialog";
import { formatInstant, GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { accountsErrorKey } from "./accountErrors";
import { accountsChanged, useAccountsRevision } from "./accountsRevision";
import { ServerPanel } from "./ServerPanel";
import { LiveSharing } from "./LiveSharing";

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
  // Shared with Settings → Agents' server tokens, which follow every sign-in and sign-out here.
  const revision = useAccountsRevision();
  const reload = useCallback(() => {
    accountsChanged();
  }, []);
  const accounts = useLoad(() => api.list(), [api, revision], toAccountsFailure);
  // The server the sign-in dialog is for: "" for a new one, null while it is closed.
  const [signingIn, setSigningIn] = useState<string | null>(null);
  // An invite link opened the app here (R-3.8.22): its token, joined where the platform can.
  const { route } = useRoute();
  const invite = route.section === "settings" && api.acceptInvite !== undefined && api.fixedServer !== undefined ? route.invite : undefined;
  // An invite link given for an address on the desktop, whose server is now signed in to: joined
  // from here (R-3.6.174).
  const [pasted, setPasted] = useState<InviteLink | null>(null);
  const joining = invite !== undefined && api.fixedServer !== undefined ? { server: api.fixedServer, token: invite } : pasted;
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
          invite={invite ?? (pasted !== null && pasted.server === signingIn ? pasted.token : undefined)}
          onInvite={setPasted}
          onClose={() => {
            setSigningIn(null);
          }}
          onSignedIn={() => {
            setSigningIn(null);
            reload();
          }}
        />
      )}
      {joining !== null && signingIn === null && accounts.status === "ready" && (
        <JoinDialog
          api={api}
          server={joining.server}
          token={joining.token}
          signedIn={accounts.value.some((a) => a.server === joining.server && a.signedIn)}
          onSignIn={() => {
            setSigningIn(joining.server);
          }}
          onSignedOut={reload}
          onClose={() => {
            if (joining === pasted) {
              setPasted(null);
              return;
            }
            // The token leaves the address, so going back never offers it again.
            replaceRoute({ section: "settings" });
          }}
        />
      )}
      <LiveSharing />
    </section>
  );
}

/** One server: who is signed in as which device, where the token is kept, the accepted certificate, and what can be done. */
function AccountRow({ api, account, onChanged, onSignIn }: { readonly api: AccountsApi; readonly account: AccountView; readonly onChanged: () => void; readonly onSignIn: () => void }) {
  const t = useT();
  const [devicesShown, setDevicesShown] = useState(false);
  // The server's own page (R-3.6.175), where the platform can ask its server.
  const [serverShown, setServerShown] = useState(false);
  /** An export or import under way in the Server panel: it stays open, and signed in, until it ends. */
  const [serverBusy, setServerBusy] = useState(false);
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
            {api.serverPage !== undefined && (
              <button
                type="button"
                className="button"
                aria-expanded={serverShown}
                disabled={serverBusy}
                onClick={() => {
                  setServerShown((now) => !now);
                }}
              >
                {t("server.title")}
              </button>
            )}
            <button type="button" className="button" disabled={busy || serverBusy} onClick={signOut}>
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
      {serverShown && account.signedIn && <ServerPanel api={api} server={account.server} onBusy={setServerBusy} />}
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
 * With a hosted server configured, a new sign-in first offers it and "Your own server" (R-3.6.173);
 * the address field also takes an email address or a domain, whose server the platform looks up
 * where it can (R-3.8.22, the desktop app), and an invite link, whose server it signs in to and
 * whose vault is then joined (`onInvite`), or, where the platform can't join, said to be joined by
 * opening the link in a browser. Reached from an invite (`invite`, or a link in the address field),
 * it offers Create account for the invited address even where the server takes no new accounts
 * (R-3.8.2, assumed 2026-12-22, not confirmed).
 */
export function SignInDialog({
  api,
  server: given,
  invite,
  onInvite,
  onClose,
  onSignedIn,
  cloud = CLOUD,
}: {
  readonly api: AccountsApi;
  readonly server: string;
  /** The invite token the sign-in was opened for (the Join dialog). */
  readonly invite?: string | undefined;
  /** Signed in with an invite link in the address field: its invite, on the server signed in to, to join. */
  readonly onInvite?: ((link: InviteLink) => void) | undefined;
  readonly onClose: () => void;
  readonly onSignedIn: (account: AccountView) => void;
  /** The hosted server offered as the first door; the product's configuration by default. */
  readonly cloud?: HostedServer | null;
}) {
  const t = useT();
  const titleId = useId();
  const serverId = useId();
  const serverHintId = useId();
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
  // Signed in with an invite link in the address field, where the app can't join by itself.
  const [joinInBrowser, setJoinInBrowser] = useState<AccountView | null>(null);
  // The doors: shown only for a new sign-in where a hosted server is configured (R-3.6.173).
  const [door, setDoor] = useState<"choose" | "cloud" | "own">(api.fixedServer === undefined && given === "" && cloud !== null ? "choose" : "own");
  // What the server offers, where the platform can ask (R-3.8.20): no Create account where it
  // takes none. Not known, everything is offered and the server's refusal says the rest.
  const known = api.fixedServer ?? (given === "" ? null : given);
  const info = useLoad(() => (api.info === undefined || known === null ? Promise.resolve(null) : api.info(known)), [api, known], toAccountsFailure);
  const noAccounts = signupClosed || (invite === undefined && info.status === "ready" && info.value !== null && !takesAccounts(info.value));

  /**
   * The server to sign in to: an invite link's; else, where the platform looks it up, the server an
   * email address or a domain names, shown in the field from then on (R-3.8.22); else the address.
   */
  const target = (link: InviteLink | null): Promise<string> => {
    const typed = link?.server ?? server.trim();
    if (link !== null || typed.includes("://") || api.findServer === undefined) return Promise.resolve(typed);
    return api.findServer(typed).then((found) => {
      setServer(found);
      return found;
    });
  };
  const attempt = (signUp: boolean) => {
    setBusy(true);
    setFailure(null);
    const link = parseInviteLink(server);
    const token = invite ?? link?.token;
    // The server asked, once known: a certificate to accept is that server's.
    let chosen = server.trim();
    target(link)
      .then((found) => {
        chosen = found;
        const request = { server: found, email: email.trim(), password, deviceName };
        return signUp ? api.signUp(token === undefined ? request : { ...request, invite: token }) : api.signIn(request);
      })
      .then(
        (account) => {
          setBusy(false);
          if (link === null) onSignedIn(account);
          else if (api.acceptInvite === undefined) setJoinInBrowser(account);
          else {
            // Joined from Settings → Accounts, on the server as signed in to.
            onInvite?.({ server: account.server, token: link.token });
            onSignedIn(account);
          }
        },
        (raw: unknown) => {
          setBusy(false);
          const refused = toAccountsFailure(raw);
          const fingerprint = refused.certificate === undefined ? null : acceptable(refused.certificate);
          if (refused.certificate !== undefined && fingerprint !== null) {
            setAsked({ server: chosen, problem: refused.certificate, fingerprint, signUp });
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

  if (door === "choose" && cloud !== null) {
    return (
      <Dialog labelledBy={titleId} onClose={onClose}>
        <h2 id={titleId} className="dialog__title">
          {t("accounts.signInTitle")}
        </h2>
        <p>{t("accounts.door.choose")}</p>
        <div className="dialog__actions">
          <button
            type="button"
            className="button button--primary"
            onClick={() => {
              setServer(cloud.server);
              setDoor("cloud");
            }}
          >
            {cloud.name}
          </button>
          <button
            type="button"
            className="button"
            onClick={() => {
              setDoor("own");
            }}
          >
            {t("accounts.door.own")}
          </button>
          <button type="button" className="button" onClick={onClose}>
            {t("accounts.cancel")}
          </button>
        </div>
      </Dialog>
    );
  }

  if (joinInBrowser !== null) {
    const done = () => {
      onSignedIn(joinInBrowser);
    };
    return (
      <Dialog labelledBy={titleId} onClose={done}>
        <h2 id={titleId} className="dialog__title">
          {t("accounts.signInTitle")}
        </h2>
        <p role="status">{t("accounts.inviteInBrowser")}</p>
        <div className="dialog__actions">
          <button type="button" className="button button--primary" onClick={done}>
            {t("accounts.join.close")}
          </button>
        </div>
      </Dialog>
    );
  }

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
          {/* The hosted door names its server; its address is the configuration's (R-3.6.173). */}
          {door === "cloud" && cloud !== null && <p className="dialog__note">{t("sync.server", { server: cloud.name })}</p>}
          {/* The web app signs in only to the server that serves it (R-3.12.8): no address to give. */}
          {api.fixedServer === undefined && door === "own" && (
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
                aria-describedby={serverHintId}
                onChange={(event) => {
                  setServer(event.target.value);
                  setFailure(null);
                  setSignupClosed(false);
                }}
              />
              <p id={serverHintId} className="dialog__note">
                {t("accounts.serverHint")}
              </p>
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
          {/* A server that takes no more accounts offers only signing in (R-3.4.32, R-3.8.20). */}
          {!noAccounts && (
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

/** An invite refusal in the UI's words. */
const INVITE_REFUSED: Readonly<Record<InviteRefusal, MessageKey>> = {
  expired: "accounts.join.expired",
  notFound: "accounts.join.notFound",
  wrongAccount: "accounts.join.wrongAccount",
  alreadyMember: "accounts.join.alreadyMember",
  quota: "accounts.join.quota",
};

/**
 * Joining the vault an invite link is for (R-3.6.174, R-3.8.22): signed in, **Join vault**
 * accepts the invite; signed out, the dialog asks to sign in with the invited address first.
 * What happened is said in the dialog: the vault joined (opened, as any server vault, from
 * Open from server) or why not.
 */
export function JoinDialog({
  api,
  server,
  token,
  signedIn,
  onSignIn,
  onSignedOut,
  onClose,
}: {
  readonly api: AccountsApi;
  readonly server: string;
  readonly token: string;
  readonly signedIn: boolean;
  readonly onSignIn: () => void;
  /** Signed out from here (the invite is for another address): the same invite stays open. */
  readonly onSignedOut: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const titleId = useId();
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<InviteOutcome | null>(null);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const join = () => {
    if (api.acceptInvite === undefined) return;
    setBusy(true);
    setFailure(null);
    api.acceptInvite(server, token).then(
      (result) => {
        setBusy(false);
        setOutcome(result);
      },
      (raw: unknown) => {
        setBusy(false);
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  // For another address: signing out here keeps the invite, which then asks to sign in again.
  const signOut = () => {
    setBusy(true);
    setFailure(null);
    api.signOut(server).then(
      () => {
        setBusy(false);
        setOutcome(null);
        onSignedOut();
      },
      (raw: unknown) => {
        setBusy(false);
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  const wrongAccount = outcome !== null && "refused" in outcome && outcome.refused === "wrongAccount";
  return (
    <Dialog labelledBy={titleId} onClose={onClose}>
      <h2 id={titleId} className="dialog__title">
        {t("accounts.join.title")}
      </h2>
      {outcome === null && <p>{t("accounts.join.ask", { server })}</p>}
      {outcome === null && !signedIn && <p className="dialog__note">{t("accounts.join.signInFirst")}</p>}
      {outcome !== null && "joined" in outcome && (
        <p role="status">{t("accounts.join.joined", { vault: outcome.joined.name })}</p>
      )}
      {outcome !== null && "refused" in outcome && (
        <p className="section__status section__status--error" role="alert">
          {t(INVITE_REFUSED[outcome.refused])}
        </p>
      )}
      {failure !== null && <AccountsErrorMessage failure={failure} />}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onClose}>
          {t(outcome === null ? "accounts.cancel" : "accounts.join.close")}
        </button>
        {outcome === null && !signedIn && (
          <button type="button" className="button button--primary" onClick={onSignIn}>
            {t("accounts.signIn")}
          </button>
        )}
        {outcome === null && signedIn && (
          <button type="button" className="button button--primary" disabled={busy} onClick={join}>
            {t("accounts.join.action")}
          </button>
        )}
        {wrongAccount && (
          <button type="button" className="button button--primary" disabled={busy} onClick={signOut}>
            {t("accounts.signOut")}
          </button>
        )}
      </div>
    </Dialog>
  );
}
