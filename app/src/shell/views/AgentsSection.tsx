// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings → Agents (SPEC R-3.6.78, R-3.6.81, R-3.6.87, R-3.6.90): the agents connected from this device,
// "Connect an agent", "Use `allmend` in my terminal", "Check for changes by other programs" and what agents read.
// The web build has no connect engine and says to connect from the desktop app.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import { useDateFormat } from "../../i18n/I18nProvider";
import { useT } from "../../i18n/useT";
import { CHANGE_CHECK_CHOICES, type AgentConnection, type AgentsApi, type ChangeCheckSeconds, type RecordsState, type TerminalPath } from "../../platform/agents";
import { applyChangeCheck, parseChangeCheck, readChangeCheck } from "../../platform/changeCheck";
import { usePlatform } from "../../platform/PlatformProvider";
import { formatHash } from "../../routing/routes";
import { CLI_NAME, PRODUCT_NAME } from "../../product";
import { useAppState } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { lockedReason } from "../errors";
import { formatInstant, GLYPHS } from "../format";
import { ChoiceDialog } from "../notes/NotesDialogs";
import { ServerTokens } from "../settings/ServerTokens";
import { AGENT_PREFIX, ConnectDialog } from "./ConnectDialog";

type RowAction = "disconnect" | "undo" | "forget";

function ConnectionRow({
  connection,
  failed,
  busy,
  pending,
  onAction,
}: {
  readonly connection: AgentConnection;
  /** The output of a remove command that just failed (the record is kept; Forget drops it). */
  readonly failed: string | null;
  /** An action on some connection is running: every row's buttons wait for it. */
  readonly busy: boolean;
  /** The action running on this row, if any. */
  readonly pending: RowAction | null;
  readonly onAction: (action: RowAction) => void;
}) {
  const t = useT();
  const intl = useIntl();
  const { preference: dateFormat } = useDateFormat();
  const titleId = useId();
  const { state } = connection;
  const actor = AGENT_PREFIX + connection.agent;
  return (
    <li className="list__row agent-row" aria-labelledby={titleId}>
      <div className="agent-row__about">
        <span id={titleId} className="list__title">
          {connection.targetName} <code className="agent-row__name">{actor}</code>
        </span>
        <span className="list__detail">
          {t("agents.vault", { vault: connection.vaultName })}
          {GLYPHS.separator}
          {connection.readOnly ? t("agents.access.read") : t("agents.access.edit")}
        </span>
        <span className="list__detail agent-row__how">
          {connection.how === "file" && connection.path !== null ? t("agents.row.file", { path: connection.path }) : t("agents.row.command")}
        </span>
        <span className="list__detail">
          {connection.lastSeen === null ? t("agents.row.notSeen") : t("agents.row.lastSeen", { time: formatInstant(intl, connection.lastSeen, dateFormat) })}
        </span>
        {state === "changed" && <span className="list__detail agent-row__state">{t("agents.row.changed")}</span>}
        {state === "gone" && <span className="list__detail agent-row__state">{t("agents.row.gone", { target: connection.targetName })}</span>}
        {/* A row this build doesn't have, which its app may still hold: Disconnect isn't offered, Forget is, and it says to remove it there or with a newer version (review questions app-shell#4 and Q21). */}
        {state === "unknown" && <span className="list__detail agent-row__state">{t("agents.row.unknown", { product: PRODUCT_NAME, target: connection.targetName })}</span>}
        {pending === "disconnect" && (
          <span className="list__detail" role="status">
            {t("agents.disconnecting")}
          </span>
        )}
        {failed !== null && (
          <div role="alert">
            <p className="list__detail agent-row__state">{t("agents.disconnect.failed", { target: connection.targetName })}</p>
            <pre className="connect__code">{failed}</pre>
          </div>
        )}
      </div>
      <div className="agent-row__actions">
        {state === "connected" && (
          <button type="button" className="button" disabled={busy} onClick={() => {
            onAction("disconnect");
          }}>
            {t("agents.disconnect")}
          </button>
        )}
        {connection.canUndo && (
          <button type="button" className="button" disabled={busy} onClick={() => {
            onAction("undo");
          }}>
            {t("agents.undo")}
          </button>
        )}
        {(state !== "connected" || failed !== null) && (
          <button type="button" className="button" disabled={busy} onClick={() => {
            onAction("forget");
          }}>
            {t("agents.forget")}
          </button>
        )}
      </div>
    </li>
  );
}

/** "Use `allmend` in my terminal" (R-3.6.81): where it is, or the change and a button to make it. */
function Terminal({ agents, onError }: { readonly agents: AgentsApi; readonly onError: (error: CoreError) => void }) {
  const t = useT();
  const headingId = useId();
  const [path, setPath] = useState<TerminalPath | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let active = true;
    agents.terminal().then(
      (found) => {
        if (active) setPath(found);
      },
      (raw: unknown) => {
        if (active) onError(toCoreError(raw));
      },
    );
    return () => {
      active = false;
    };
  }, [agents, onError]);
  const change = (work: () => Promise<TerminalPath>) => {
    setBusy(true);
    work().then(setPath, (raw: unknown) => {
      onError(toCoreError(raw));
    }).finally(() => {
      setBusy(false);
    });
  };
  if (path === null) return null;
  const at = path.at ?? "";
  // On Windows the change is a folder added to the user's Path, not lines at the end of a file.
  const userPath = path.kind === "userPath";
  return (
    <div className="agents__terminal" role="group" aria-labelledby={headingId}>
      <h3 id={headingId} className="agents__subtitle">
        {t("agents.terminal.title", { command: CLI_NAME })}
      </h3>
      {path.state === "onPath" && <p className="list__detail">{t("agents.terminal.onPath", { command: CLI_NAME, at })}</p>}
      {path.state === "noCli" && <p className="list__detail">{t("agents.terminal.noCli", { command: CLI_NAME })}</p>}
      {(path.state === "readOnly" || path.state === "unreadable") && (
        <>
          <p className="list__detail">{t(path.state === "readOnly" ? "agents.terminal.readOnly" : "agents.terminal.unreadable", { at })}</p>
          {path.change !== null && <pre className="connect__code">{path.change}</pre>}
        </>
      )}
      {path.state === "available" && (
        <>
          <p className="list__detail">{t(userPath ? "agents.terminal.available.userPath" : "agents.terminal.available", { command: CLI_NAME, at })}</p>
          {path.change !== null && <pre className="connect__code">{path.change}</pre>}
          <button type="button" className="button" disabled={busy} onClick={() => {
            change(() => agents.terminalAdd());
          }}>
            {t("agents.terminal.add")}
          </button>
        </>
      )}
      {path.state === "added" && (
        <>
          <p className="list__detail" role="status">
            {t(userPath ? "agents.terminal.added.userPath" : "agents.terminal.added", { command: CLI_NAME, at })}
          </p>
          {path.change !== null && <pre className="connect__code">{path.change}</pre>}
          <button type="button" className="button" disabled={busy} onClick={() => {
            change(() => agents.terminalUndo());
          }}>
            {t("agents.undo")}
          </button>
        </>
      )}
    </div>
  );
}

/**
 * "Check for changes by other programs" (R-3.6.87): how often the app also reads the history log and
 * scans the vault's files, besides the file watcher; remembered on this device, applied at once.
 */
function ChangeCheckSetting({ agents }: { readonly agents: AgentsApi }) {
  const t = useT();
  const id = useId();
  const helpId = useId();
  const [seconds, setSeconds] = useState<ChangeCheckSeconds>(readChangeCheck);
  // The setting's own refusal: the next change clears it, so it never contradicts the choice shown.
  const [error, setError] = useState<CoreError | null>(null);
  return (
    <div className="agents__terminal">
      <h3 id={id} className="agents__subtitle">
        {t("agents.changeCheck.label")}
      </h3>
      <select
        aria-labelledby={id}
        className="settings__select"
        aria-describedby={helpId}
        value={seconds}
        onChange={(event) => {
          const next = parseChangeCheck(event.target.value);
          setSeconds(next);
          setError(null);
          applyChangeCheck(agents, next, true).catch((raw: unknown) => {
            setError(toCoreError(raw));
          });
        }}
      >
        {CHANGE_CHECK_CHOICES.map((choice) => (
          <option key={choice} value={choice}>
            {choice === 0 ? t("agents.changeCheck.off") : t("agents.changeCheck.every", { seconds: choice })}
          </option>
        ))}
      </select>
      <p id={helpId} className="list__detail">
        {t("agents.changeCheck.help")}
      </p>
      {error !== null && <CoreErrorMessage error={error} />}
    </div>
  );
}

/** Every open vault: the read log is device state, kept in each vault this device has open. */
const ALL_VAULTS = { kind: "all" } as const;

/**
 * "What agents read" (R-3.6.90, R-3.3.97): the switch for this device's read log in every open
 * vault, on by default, and "Forget what agents read", asked once, then saying how many it forgot.
 */
function ReadLogSetting() {
  const t = useT();
  const core = useCore();
  const id = useId();
  const helpId = useId();
  const [on, setOn] = useState<boolean | null>(null);
  const [asking, setAsking] = useState(false);
  const [forgotten, setForgotten] = useState<number | null>(null);
  const [error, setError] = useState<CoreError | null>(null);
  // Read again whenever the open vaults change (opened, closed, tried again on this same page)
  // and after a change that failed, which may have changed some vaults and not others: the
  // switch is on only while every open vault has it on (R-3.6.90).
  const { vaults } = useAppState();
  const [failures, setFailures] = useState(0);
  useEffect(() => {
    let current = true;
    core.readsEnabled(ALL_VAULTS).then(
      (value) => {
        if (current) setOn(value);
      },
      (raw: unknown) => {
        if (current) setError(toCoreError(raw));
      },
    );
    return () => {
      current = false;
    };
  }, [core, vaults, failures]);
  return (
    <div className="agents__terminal">
      <h3 id={id} className="agents__subtitle">
        {t("agents.readLog.title")}
      </h3>
      <label className="field-check">
        <input
          type="checkbox"
          aria-describedby={helpId}
          checked={on === true}
          disabled={on === null}
          onChange={(event) => {
            const next = event.target.checked;
            setError(null);
            setForgotten(null);
            core.setReadsEnabled(ALL_VAULTS, next).then(
              () => {
                setOn(next);
              },
              (raw: unknown) => {
                setError(toCoreError(raw));
                setFailures((n) => n + 1);
              },
            );
          }}
        />
        <span>{t("agents.readLog.label", { product: PRODUCT_NAME })}</span>
      </label>
      <p id={helpId} className="list__detail">
        {t("agents.readLog.help")}
      </p>
      <button
        type="button"
        className="button"
        onClick={() => {
          setError(null);
          setForgotten(null);
          setAsking(true);
        }}
      >
        {t("agents.readLog.forget")}
      </button>
      {forgotten !== null && (
        <p className="detail__empty" role="status">
          {t("agents.readLog.forgotten", { count: forgotten })}
        </p>
      )}
      {error !== null && <CoreErrorMessage error={error} />}
      {asking && (
        <ChoiceDialog
          title={t("agents.readLog.forgetTitle")}
          body={() => <p>{t("agents.readLog.forgetBody")}</p>}
          onClose={() => {
            setAsking(false);
          }}
          action={
            <button
              type="button"
              className="button button--primary"
              onClick={() => {
                setAsking(false);
                core.forgetReads(ALL_VAULTS).then(setForgotten, (raw: unknown) => {
                  setError(toCoreError(raw));
                });
              }}
            >
              {t("agents.readLog.forgetConfirm")}
            </button>
          }
        />
      )}
    </div>
  );
}

function DesktopAgents({ agents }: { readonly agents: AgentsApi }) {
  const t = useT();
  const [connections, setConnections] = useState<readonly AgentConnection[] | null>(null);
  const [error, setError] = useState<CoreError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** A damaged record moved aside (told once, kept while the section is open) and whether changes are refused now (R-3.6.77). */
  const [movedAside, setMovedAside] = useState<RecordsState["movedAside"]>(null);
  const [locked, setLocked] = useState<RecordsState["locked"]>(null);
  /** The connection whose remove command just failed, and what it said. */
  const [failed, setFailed] = useState<{ readonly id: string; readonly output: string } | null>(null);
  const [connecting, setConnecting] = useState(false);
  /** How many times Connect closed: the server tokens are read again after each, as it may have issued one. */
  const [connects, setConnects] = useState(0);
  /** The action running, if any: a command row's Disconnect can take up to a minute (R-3.6.76). */
  const [pending, setPending] = useState<{ readonly id: string; readonly action: RowAction } | null>(null);
  /** Set at once, before the disabled buttons render: a double click sends one call. */
  const running = useRef(false);
  const reload = useCallback(() => {
    agents.records().then(
      (state) => {
        if (state.movedAside !== null) setMovedAside(state.movedAside);
        setLocked(state.locked);
      },
      (raw: unknown) => {
        setError(toCoreError(raw));
      },
    );
    agents.connections().then(setConnections, (raw: unknown) => {
      setError(toCoreError(raw));
    });
  }, [agents]);
  useEffect(() => {
    reload();
  }, [reload]);
  const act = (connection: AgentConnection, action: RowAction) => {
    // One at a time: a second click on a slow Disconnect would fail on the record the first
    // one removed, and its error would hide that the first one worked.
    if (running.current) return;
    running.current = true;
    setPending({ id: connection.id, action });
    setError(null);
    setNotice(null);
    setFailed(null);
    const done =
      action === "disconnect"
        ? agents.disconnect(connection.id).then((outcome) => {
            // Changed by hand: left alone, and the record kept so it can be forgotten (R-3.6.77).
            if (outcome.outcome === "changed") setNotice(t("agents.disconnect.changed", { target: connection.targetName }));
            // The other app's own remove command failed: its output is shown, and Forget offered.
            if (outcome.outcome === "failed") setFailed({ id: connection.id, output: outcome.output });
          })
        : action === "undo"
          ? agents.undo(connection.id).then((outcome) => {
              if (outcome === "changed") setNotice(t("agents.undo.changed", { path: connection.path ?? connection.targetName }));
            })
          : agents.forget(connection.id);
    // Read the records again after a refusal too: the reason changes are refused (R-3.6.77) may have
    // started, changed or ended since the section opened, and the standing notice follows it.
    done
      .then(reload, (raw: unknown) => {
        setError(toCoreError(raw));
        reload();
      })
      .finally(() => {
        running.current = false;
        setPending(null);
      });
  };
  return (
    <>
      {movedAside !== null && (
        <p className="detail__empty" role="status">
          {t("agents.records.movedAside", { product: PRODUCT_NAME, path: movedAside.path, kept: movedAside.kept })}
        </p>
      )}
      {locked !== null && (
        <p className="section__status section__status--error" role="status">
          {lockedReason(t, locked.path, locked.why)}
        </p>
      )}
      {connections !== null && connections.length === 0 && <p className="detail__empty">{t("agents.none")}</p>}
      {connections !== null && connections.length > 0 && (
        <ul className="list">
          {connections.map((connection) => (
            <ConnectionRow
              key={connection.id}
              connection={connection}
              failed={failed?.id === connection.id ? failed.output : null}
              busy={pending !== null}
              pending={pending?.id === connection.id ? pending.action : null}
              onAction={(action) => {
              act(connection, action);
            }} />
          ))}
        </ul>
      )}
      {notice !== null && (
        <p className="detail__empty" role="status">
          {notice}
        </p>
      )}
      {error !== null && <CoreErrorMessage error={error} />}
      <button type="button" className="button button--primary" onClick={() => {
        setConnecting(true);
      }}>
        {t("agents.connect")}
      </button>
      <p>
        <a href={formatHash({ section: "help", topic: "agents" })}>{t("help.agents.link")}</a>
      </p>
      <ServerTokens refresh={connects} />
      <Terminal agents={agents} onError={setError} />
      <ChangeCheckSetting agents={agents} />
      <ReadLogSetting />
      {connecting && (
        <ConnectDialog
          agents={agents}
          onClose={() => {
            setConnecting(false);
            setConnects((n) => n + 1);
            reload();
          }}
          onConnected={reload}
        />
      )}
    </>
  );
}

/** Settings → Agents, after the vaults (R-3.6.25, R-3.6.78). */
export function AgentsSection() {
  const t = useT();
  const { agents } = usePlatform();
  const headingId = useId();
  return (
    <section className="settings__section" aria-labelledby={headingId}>
      <h2 id={headingId}>{t("agents.title")}</h2>
      {agents === undefined ? <p className="detail__empty">{t("agents.webOnly")}</p> : <DesktopAgents agents={agents} />}
    </section>
  );
}
