// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → People (R-3.6.123; docs/proposals/people-and-agents-list.md §3.6): per mounted vault,
// a local vault's collaborators (`.allmend/members.json`, written by the core as one change by this
// app) with "Edit name", "Remove" and "Add a collaborator"; a synced vault's members, read-only,
// with Invite… and the open invites for its owner (VaultInvites), and any collaborators left from
// before it was on a sync server.
import { useEffect, useId, useState, type SyntheticEvent } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { Collaborator, SyncStatus, VaultSummary } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { GLYPHS } from "../format";
import { useSyncNames } from "../syncPeople";
import { stateOf, useSyncStates } from "../syncStates";
import { useLoad } from "../useLoad";
import { at, orderPeople } from "./people";
import { VaultInvites } from "./VaultInvites";

const ROLES: Readonly<Record<string, MessageKey>> = {
  owner: "settings.people.role.owner",
  editor: "settings.people.role.editor",
  viewer: "settings.people.role.viewer",
};

/** A row's detail: the handle (when the name stands above it) before `rest`. */
function withHandle(handle: string | null, rest: string): string {
  if (handle === null) return rest;
  return rest === "" ? at(handle) : `${at(handle)}${GLYPHS.separator}${rest}`;
}

/** The message a refused field says (R-3.10.46): the core names the field, the app words it. */
function fieldError(error: CoreError | null, field: "name" | "handle"): boolean {
  return error !== null && error.code === "invalid" && error.field === field;
}

/**
 * One collaborator's row: Edit name (when `editable`) and Remove, each asking in place. A synced
 * vault's leftovers are not editable: they get Remove only (R-3.6.123, R-3.1.82).
 */
function CollaboratorRow({ vault, person, editable, onChanged }: { readonly vault: VaultSummary; readonly person: Collaborator; readonly editable: boolean; readonly onChanged: () => void }) {
  const t = useT();
  const core = useCore();
  const fail = useReportError();
  const inputId = useId();
  const [mode, setMode] = useState<"show" | "rename" | "remove">("show");
  const [name, setName] = useState(person.name ?? "");
  const [error, setError] = useState<CoreError | null>(null);
  const shown = person.name ?? at(person.handle);
  const save = (event: SyntheticEvent) => {
    event.preventDefault();
    core.setPerson(vault.id, person.handle, name.trim()).then(
      () => {
        setMode("show");
        setError(null);
        onChanged();
      },
      (raw: unknown) => {
        setError(toCoreError(raw));
      },
    );
  };
  return (
    <li className="list__row list__row--actions people__row">
      {mode === "rename" ? (
        <form className="people__form" onSubmit={save}>
          <label htmlFor={inputId} className="visually-hidden">
            {t("settings.people.newName", { handle: at(person.handle) })}
          </label>
          <input
            id={inputId}
            className="settings__input"
            type="text"
            value={name}
            aria-invalid={fieldError(error, "name")}
            onChange={(event) => {
              setName(event.target.value);
              setError(null);
            }}
          />
          <button type="submit" className="button button--primary">
            {t("settings.people.saveName")}
          </button>
          <button
            type="button"
            className="button"
            onClick={() => {
              setMode("show");
              setName(person.name ?? "");
              setError(null);
            }}
          >
            {t("settings.people.cancel")}
          </button>
          {fieldError(error, "name") ? (
            <p className="section__status section__status--error" role="alert">
              {t("settings.people.invalidName")}
            </p>
          ) : (
            error !== null && <CoreErrorMessage error={error} />
          )}
        </form>
      ) : (
        <>
          <span className="list__title">{shown}</span>
          <span className="list__detail">{withHandle(person.name === null ? null : person.handle, t("settings.people.openTasks", { count: person.open_tasks }))}</span>
          {mode === "remove" ? (
            <span className="people__confirm" role="group" aria-label={t("settings.people.removeLabel", { name: shown })}>
              <span className="people__ask">{t("settings.people.removeAsk", { name: shown, count: person.open_tasks })}</span>
              <button
                type="button"
                className="button"
                onClick={() => {
                  core.removePerson(vault.id, person.handle).then(onChanged, fail);
                }}
              >
                {t("settings.people.remove")}
              </button>
              <button
                type="button"
                className="button"
                onClick={() => {
                  setMode("show");
                }}
              >
                {t("settings.people.cancel")}
              </button>
            </span>
          ) : (
            <span className="list__row-action people__actions">
              {editable && (
                <button
                  type="button"
                  className="button"
                  aria-label={t("settings.people.renameLabel", { name: shown })}
                  onClick={() => {
                    setMode("rename");
                  }}
                >
                  {t("settings.people.rename")}
                </button>
              )}
              <button
                type="button"
                className="button"
                aria-label={t("settings.people.removeLabel", { name: shown })}
                onClick={() => {
                  setMode("remove");
                }}
              >
                {t("settings.people.remove")}
              </button>
            </span>
          )}
        </>
      )}
    </li>
  );
}

/** "Add a collaborator": the name, then the handle the core would give it, editable (R-3.1.83). */
function AddCollaborator({ vault, onAdded }: { readonly vault: VaultSummary; readonly onAdded: () => void }) {
  const t = useT();
  const core = useCore();
  const nameId = useId();
  const handleId = useId();
  const willId = useId();
  const [name, setName] = useState("");
  /** The handle typed over the default; null follows the name. */
  const [typed, setTyped] = useState<string | null>(null);
  const [error, setError] = useState<CoreError | null>(null);
  const trimmed = name.trim();
  // The handle the core would give the name typed (R-3.1.83); asked only once there is a name.
  const [suggested, setSuggested] = useState<{ readonly name: string; readonly handle: string } | null>(null);
  useEffect(() => {
    if (trimmed === "") return;
    let current = true;
    core.defaultPersonHandle(vault.id, trimmed).then(
      (next) => {
        if (current) setSuggested({ name: trimmed, handle: next });
      },
      () => {
        // The field stays empty; the core gives the handle on save all the same.
      },
    );
    return () => {
      current = false;
    };
  }, [core, vault.id, trimmed]);
  const handle = typed ?? (suggested !== null && suggested.name === trimmed ? suggested.handle : "");
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (trimmed === "") return;
    core.addPerson(vault.id, trimmed, typed === null ? undefined : typed.trim()).then(
      () => {
        setName("");
        setTyped(null);
        setError(null);
        onAdded();
      },
      (raw: unknown) => {
        setError(toCoreError(raw));
      },
    );
  };
  return (
    <form className="people__add" onSubmit={submit} aria-label={t("settings.people.add")}>
      <h4 className="people__subheading">{t("settings.people.add")}</h4>
      <div className="people__fields">
        <label htmlFor={nameId} className="people__label">
          {t("settings.people.name")}
        </label>
        <input
          id={nameId}
          className="settings__input"
          type="text"
          autoComplete="off"
          value={name}
          aria-invalid={fieldError(error, "name")}
          onChange={(event) => {
            setName(event.target.value);
            setError(null);
          }}
        />
        <label htmlFor={handleId} className="people__label">
          {t("settings.people.handle")}
        </label>
        <input
          id={handleId}
          className="settings__input"
          type="text"
          autoComplete="off"
          spellCheck={false}
          value={handle}
          aria-invalid={fieldError(error, "handle")}
          aria-describedby={willId}
          onChange={(event) => {
            setTyped(event.target.value.toLowerCase());
            setError(null);
          }}
        />
      </div>
      <p id={willId} className="dialog__note">
        {handle === "" ? null : t("settings.people.willAssign", { handle: at(handle) })}
      </p>
      {fieldError(error, "name") && (
        <p className="section__status section__status--error" role="alert">
          {t("settings.people.invalidName")}
        </p>
      )}
      {fieldError(error, "handle") && (
        <p className="section__status section__status--error" role="alert">
          {t("settings.people.invalidHandle")}
        </p>
      )}
      {error !== null && !fieldError(error, "name") && !fieldError(error, "handle") && <CoreErrorMessage error={error} />}
      <button type="submit" className="button button--primary" disabled={trimmed === ""}>
        {t("settings.people.save")}
      </button>
    </form>
  );
}

function VaultPeople({ vault, titled, local }: { readonly vault: VaultSummary; readonly titled: boolean; readonly local: boolean | null }) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const fail = useReportError();
  const { revision, bump } = useAppState();
  const me = useSyncNames().meOf(vault.id);
  const headingId = useId();
  const [setAside, setSetAside] = useState<string | null>(null);
  // Read again when the vault goes onto a server or off it (an Upload, a Disconnect), which
  // changes no file the vault's revision follows: counted from its first known state, so the
  // state becoming known reads nothing again. Adjusted while rendering, as React advises.
  const [turns, setTurns] = useState({ local, count: 0 });
  if (local !== null && local !== turns.local) setTurns({ local, count: turns.local === null ? turns.count : turns.count + 1 });
  const file = useLoad(() => core.peopleFile(vault.id), [core, vault.id, revision, turns.count]);
  const people = useLoad(() => core.people({ kind: "vault", vault: vault.id }), [core, vault.id, revision]);
  if (file.status === "error") return <CoreErrorMessage error={file.error} />;
  if (file.status !== "ready") return null;
  const f = file.value;
  const changed = () => {
    bump();
  };
  const collaborators = (
    <ul className="list">
      {f.collaborators.map((c) => (
        <CollaboratorRow key={c.handle} vault={vault} person={c} editable={!f.synced} onChanged={changed} />
      ))}
    </ul>
  );
  const members = people.status === "ready" ? orderPeople(people.value, intl.locale).filter((p) => p.sources.includes("member")) : [];
  return (
    <div className="people__vault" role="group" aria-labelledby={titled ? headingId : undefined}>
      {titled && (
        <h3 id={headingId} className="people__vault-name">
          {vault.name}
        </h3>
      )}
      {f.synced ? (
        <>
          <h4 className="people__subheading">{t("settings.people.members")}</h4>
          <p className="detail__empty">
            {f.members_as_of === null
              ? t("settings.people.membersLater")
              : t("settings.people.membersAsOf", { time: intl.formatDate(new Date(f.members_as_of), { dateStyle: "medium", timeStyle: "short" }) })}
          </p>
          <ul className="list">
            {members.map((m) => {
              const role = m.role === null ? null : ROLES[m.role];
              return (
                <li key={m.handle} className="list__row">
                  <span className="list__title">{m.name ?? at(m.handle)}</span>
                  <span className="list__detail">{withHandle(m.name === null ? null : m.handle, role === undefined ? (m.role ?? "") : role === null ? "" : t(role))}</span>
                </li>
              );
            })}
          </ul>
          <VaultInvites vault={vault} ownerHere={members.some((m) => m.handle === me && m.role === "owner")} />
          {f.collaborators.length > 0 && (
            <>
              <h4 className="people__subheading">{t("settings.people.notMembers")}</h4>
              <p className="detail__empty">{t("settings.people.notMembersHelp")}</p>
              {collaborators}
            </>
          )}
        </>
      ) : (
        <>
          {f.damaged !== null && (
            <div className="people__damaged">
              <p className="section__status section__status--error">{t("settings.people.damaged")}</p>
              <button
                type="button"
                className="button"
                onClick={() => {
                  core.setAsideMembersFile(vault.id).then((path) => {
                    setSetAside(path);
                    bump();
                  }, fail);
                }}
              >
                {t("settings.people.startOver")}
              </button>
            </div>
          )}
          {setAside !== null && (
            <p className="detail__empty" role="status">
              {t("settings.people.setAside", { path: setAside })}
            </p>
          )}
          {f.skipped.length > 0 && <p className="detail__empty">{t("settings.people.skipped", { count: f.skipped.length })}</p>}
          {f.damaged === null && f.collaborators.length === 0 && <p className="detail__empty">{t("settings.people.none")}</p>}
          {collaborators}
          {f.damaged === null && <AddCollaborator vault={vault} onAdded={changed} />}
        </>
      )}
    </div>
  );
}

/** Whether a vault is on this device only, as its sync state says; null while that isn't known. */
function localOf(status: SyncStatus | null): boolean | null {
  return status === null ? null : status.state === "local";
}

/** Settings → People (R-3.6.123): after Settings → Agents, one block per mounted vault. */
export function PeopleSection() {
  const t = useT();
  const { vaults } = useAppState();
  const headingId = useId();
  const sync = useSyncStates(vaults?.map((v) => v.id) ?? null);
  if (vaults === null || vaults.length === 0) return null;
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("settings.people")}</h2>
      <p className="detail__empty">{t("settings.people.help")}</p>
      {vaults.map((vault) => (
        <VaultPeople key={vault.id} vault={vault} titled={vaults.length > 1} local={localOf(stateOf(sync, vault.id))} />
      ))}
    </section>
  );
}
