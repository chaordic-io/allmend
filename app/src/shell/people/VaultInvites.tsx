// SPDX-License-Identifier: AGPL-3.0-or-later
// Invites beside a vault's members in Settings → People (R-3.6.123, R-3.8.8, R-3.8.22;
// docs/proposals/open-vaults-and-unknown-projects.md, task 06): for an owner of a vault on a
// server (the role the server gives the account), **Invite…** (an email address and a role, then
// the invite link to copy, which the server sends nowhere) and the open invites with Revoke. The
// invite is valid the server's default 7 days; the app offers no other. Role changes and
// removing members are not here yet; they can follow in the same place.
import { useId, useState, type SyntheticEvent } from "react";
import { useIntl } from "react-intl";
import type { VaultSummary } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { toAccountsFailure, type AccountsApi, type AccountsFailure, type CreatedInvite, type InviteRole, type VaultInvite } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { Dialog } from "../Dialog";
import { GLYPHS } from "../format";
import { accountsErrorKey } from "../settings/accountErrors";
import { useAccountsRevision } from "../settings/accountsRevision";
import { stateOf, useSyncStates } from "../syncStates";
import { useCopy } from "../ui/copy";
import { useLoad } from "../useLoad";

const ROLES: Readonly<Record<InviteRole, MessageKey>> = {
  editor: "settings.people.role.editor",
  viewer: "settings.people.role.viewer",
};

/** A refused invite or revoke in the app's words: the server's reason where it gives one. */
export function inviteErrorKey(failure: AccountsFailure): MessageKey {
  if (failure.serverCode === "already_member") return "settings.invites.error.alreadyMember";
  if (failure.serverCode === "invite_pending") return "settings.invites.error.pending";
  if (failure.serverCode === "quota_exceeded" || failure.field === "quota") return "settings.invites.error.quota";
  if (failure.serverCode === "forbidden") return "settings.invites.error.notOwner";
  if (failure.code === "unavailable") return "settings.invites.error.offline";
  if (failure.code === "refused" && failure.field === "email") return "settings.invites.error.email";
  return accountsErrorKey(failure);
}

function InviteError({ failure }: { readonly failure: AccountsFailure }) {
  const t = useT();
  return (
    <p className="section__status section__status--error" role="alert">
      {t(inviteErrorKey(failure))}
    </p>
  );
}

/** The invite link with **Copy link**; a webview that can't copy says so, and the link stays selectable. */
function InviteLink({ link }: { readonly link: string }) {
  const t = useT();
  const labelId = useId();
  const { copied, copy } = useCopy(link);
  return (
    <div className="field-stack">
      <span id={labelId}>{t("settings.invites.link")}</span>
      <input className="settings__input" type="text" readOnly value={link} aria-labelledby={labelId} onFocus={(event) => {
          event.target.select();
        }} />
      <div className="field-row">
        <button
          type="button"
          className="button"
          aria-describedby={labelId}
          onClick={copy}
        >
          {t("settings.invites.copy")}
        </button>
      </div>
      <p className="dialog__note" role="status">
        {copied === "yes" ? t("settings.invites.copied") : copied === "failed" ? t("settings.invites.copyFailed") : ""}
      </p>
    </div>
  );
}

/** Invite…: the address and the role (Editor first), then the link the invite carries, shown once. */
function InviteDialog({ api, vault, onClose }: { readonly api: AccountsApi; readonly vault: VaultSummary; readonly onClose: (made: boolean) => void }) {
  const t = useT();
  const intl = useIntl();
  const titleId = useId();
  const emailId = useId();
  const roleId = useId();
  const [email, setEmail] = useState("");
  const [role, setRole] = useState<InviteRole>("editor");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const [made, setMade] = useState<CreatedInvite | null>(null);
  const close = () => {
    onClose(made !== null);
  };
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (api.invite === undefined || email.trim() === "" || busy) return;
    setBusy(true);
    setFailure(null);
    api.invite(vault.id, email.trim(), role).then(
      (created) => {
        setBusy(false);
        setMade(created);
      },
      (raw: unknown) => {
        setBusy(false);
        setFailure(toAccountsFailure(raw));
      },
    );
  };
  return (
    <Dialog labelledBy={titleId} onClose={close}>
      <h2 id={titleId} className="dialog__title">
        {t("settings.invites.title", { vault: vault.name })}
      </h2>
      {made === null ? (
        <form onSubmit={submit} aria-labelledby={titleId}>
          <div className="field-stack">
            <label htmlFor={emailId}>{t("settings.invites.email")}</label>
            <input
              id={emailId}
              className="settings__input"
              type="email"
              autoComplete="off"
              spellCheck={false}
              value={email}
              aria-invalid={failure !== null && inviteErrorKey(failure) === "settings.invites.error.email"}
              onChange={(event) => {
                setEmail(event.target.value);
                setFailure(null);
              }}
            />
          </div>
          <div className="field-stack">
            <label htmlFor={roleId}>{t("settings.invites.role")}</label>
            <select
              id={roleId}
              className="settings__select"
              value={role}
              onChange={(event) => {
                setRole(event.target.value === "viewer" ? "viewer" : "editor");
              }}
            >
              <option value="editor">{t(ROLES.editor)}</option>
              <option value="viewer">{t(ROLES.viewer)}</option>
            </select>
            <p className="field-hint">{t(role === "editor" ? "settings.invites.editorHelp" : "settings.invites.viewerHelp")}</p>
          </div>
          {failure !== null && <InviteError failure={failure} />}
          <div className="dialog__actions">
            <button type="button" className="button" onClick={close}>
              {t("settings.people.cancel")}
            </button>
            <button type="submit" className="button button--primary" disabled={email.trim() === "" || busy}>
              {t("settings.invites.create")}
            </button>
          </div>
        </form>
      ) : (
        <>
          <p>{t("settings.invites.made", { email: made.invite.email, date: intl.formatDate(new Date(made.invite.expiresAt), { dateStyle: "medium" }) })}</p>
          <p className="dialog__note">{t("settings.invites.noEmail")}</p>
          <InviteLink link={made.link} />
          <div className="dialog__actions">
            <button type="button" className="button button--primary" onClick={close}>
              {t("settings.invites.done")}
            </button>
          </div>
        </>
      )}
    </Dialog>
  );
}

/** One open invite: the address, its role and when it expires, and Revoke, which asks in place. */
function InviteRow({ api, vault, invite, onRevoked }: { readonly api: AccountsApi; readonly vault: VaultSummary; readonly invite: VaultInvite; readonly onRevoked: () => void }) {
  const t = useT();
  const intl = useIntl();
  const [asking, setAsking] = useState(false);
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const label = t("settings.invites.revokeLabel", { email: invite.email });
  const expires = t("settings.invites.expires", { date: intl.formatDate(new Date(invite.expiresAt), { dateStyle: "medium" }) });
  const detail = `${t(ROLES[invite.role])}${GLYPHS.separator}${expires}`;
  return (
    <li className="list__row list__row--actions people__row">
      <span className="list__title">{invite.email}</span>
      <span className="list__detail">{detail}</span>
      {asking ? (
        <span className="people__confirm" role="group" aria-label={label}>
          <span className="people__ask">{t("settings.invites.revokeAsk", { email: invite.email })}</span>
          <button
            type="button"
            className="button"
            onClick={() => {
              setFailure(null);
              api.revokeInvite?.(vault.id, invite.id).then(onRevoked, (raw: unknown) => {
                setFailure(toAccountsFailure(raw));
              });
            }}
          >
            {t("settings.invites.revoke")}
          </button>
          <button
            type="button"
            className="button"
            onClick={() => {
              setAsking(false);
              setFailure(null);
            }}
          >
            {t("settings.people.cancel")}
          </button>
        </span>
      ) : (
        <span className="list__row-action people__actions">
          <button
            type="button"
            className="button"
            aria-label={label}
            onClick={() => {
              setAsking(true);
            }}
          >
            {t("settings.invites.revoke")}
          </button>
        </span>
      )}
      {failure !== null && <InviteError failure={failure} />}
    </li>
  );
}

/**
 * Under a vault's members (a vault on a server): for an owner, Invite… and the open invites; for
 * anyone else nothing. `ownerHere` is what the members last heard say (the account's own row an
 * owner): while the server can't be reached, an owner is told why Invite… isn't offered.
 */
export function VaultInvites({ vault, ownerHere }: { readonly vault: VaultSummary; readonly ownerHere: boolean }) {
  const t = useT();
  const api = usePlatform().accounts;
  const [round, setRound] = useState(0);
  const [inviting, setInviting] = useState(false);
  const headingId = useId();
  const supported = api?.vaultInvites !== undefined && api.invite !== undefined && api.revokeInvite !== undefined;
  // A sign-in, sign-out or reconnect in Settings → Accounts changes what the server tells this
  // account, and a vault whose server comes back (its sync state turns synced again) is asked
  // again, so Invite… follows both without leaving Settings (as VaultOpeners and ServerTokens do).
  const accounts = useAccountsRevision();
  // Counted only from a known settled state that wasn't synced (offline, error, local), so the
  // state first becoming known reads nothing again. An ordinary round goes syncing then synced:
  // "syncing" is no change, as in SyncPeopleProvider. Adjusted while rendering, as React advises.
  const state = stateOf(useSyncStates([vault.id]), vault.id)?.state ?? null;
  const [backs, setBacks] = useState({ state, count: 0 });
  if (state !== "syncing" && state !== backs.state) {
    setBacks({ state, count: state === "synced" && backs.state !== null ? backs.count + 1 : backs.count });
  }
  const listed = useLoad(
    () => (supported ? (api.vaultInvites?.(vault.id) ?? Promise.resolve(null)) : Promise.resolve(null)),
    [api, supported, vault.id, round, accounts, backs.count],
    toAccountsFailure,
  );
  if (api === undefined || !supported) return null;
  if (listed.status === "error") {
    return ownerHere && listed.error.code === "unavailable" ? <p className="detail__empty">{t("settings.invites.offline")}</p> : null;
  }
  if (listed.status !== "ready" || !listed.value?.owner) return null;
  const again = () => {
    setRound((r) => r + 1);
  };
  const invites = listed.value.invites;
  return (
    <div className="people__invites">
      <button
        type="button"
        className="button"
        aria-label={t("settings.invites.inviteLabel", { vault: vault.name })}
        onClick={() => {
          setInviting(true);
        }}
      >
        {t("settings.invites.invite")}
      </button>
      {invites.length > 0 && (
        <>
          <h4 id={headingId} className="people__subheading">
            {t("settings.invites.open")}
          </h4>
          <ul className="list" aria-labelledby={headingId}>
            {invites.map((invite) => (
              <InviteRow key={invite.id} api={api} vault={vault} invite={invite} onRevoked={again} />
            ))}
          </ul>
        </>
      )}
      {inviting && (
        <InviteDialog
          api={api}
          vault={vault}
          onClose={(made) => {
            setInviting(false);
            if (made) again();
          }}
        />
      )}
    </div>
  );
}
