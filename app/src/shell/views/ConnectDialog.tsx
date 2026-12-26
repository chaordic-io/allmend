// SPDX-License-Identifier: AGPL-3.0-or-later
// The Connect dialog (SPEC R-3.6.78 to R-3.6.80; docs/proposals/agents-in-the-app.md §3.2): choose
// the agent, how it connects, the vault, its name and access, then review the planned change and
// connect, or follow the sandbox or Copy setup steps; then the live check. What the engine names
// (products, commands, paths, file contents) is shown as it comes, never translated.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { VaultId } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";
import type { AgentPlan, AgentsApi, AgentsOverview, AgentTarget, CheckLine, CopyReason, Hint, PlanRequest, SandboxCheckResult, SandboxCheckStatus, SandboxSetup } from "../../platform/agents";
import { AgentsHelp, RUN_AS_YOU } from "../agents/AgentsHelp";
import { rememberCheck } from "../agents/sandboxChecks";
import { toAccountsFailure, type AccountsFailure } from "../../platform/accounts";
import { usePlatform } from "../../platform/PlatformProvider";
import { CLI_NAME, PRODUCT_NAME } from "../../product";
import { useAppState } from "../AppState";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { accountsErrorKey } from "../settings/accountErrors";
import { stateOf, useSyncStates } from "../syncStates";
import { useLoad } from "../useLoad";

/** Every setup names the agent `agent:<name>` (R-3.6.75); never translated. */
export const AGENT_PREFIX = "agent:";
/** Between a choice's parts, so its accessible name reads as words, not "Claude CodeFound…". */
const SPACE = " ";

/** Whether `name` can name an agent token on a server (R-3.8.7): 1 to 64 of `A-Z a-z 0-9 . - _`. */
export function tokenNameOk(name: string): boolean {
  return /^[A-Za-z0-9._-]{1,64}$/.test(name);
}

/** How long the live check waits before it adds the row's hint (R-3.6.79). */
export const HINT_AFTER_MS = 120_000;
/** How often the live check asks for the agent's presence (R-3.6.79). */
export const POLL_MS = 1_000;

type How = "connect" | "sandbox" | "copy";
/** The agent chosen: a row of the engine's table, or "Another agent". */
type Choice = AgentTarget | "other";

type Step =
  | { readonly kind: "agent" }
  | { readonly kind: "how" }
  | { readonly kind: "details" }
  | { readonly kind: "review"; readonly plan: AgentPlan; readonly changed: boolean; readonly failed: string | null }
  | { readonly kind: "copy"; readonly plan: AgentPlan }
  | { readonly kind: "sandbox"; readonly setup: SandboxSetup }
  | { readonly kind: "probe"; readonly setup: SandboxSetup }
  | { readonly kind: "help"; readonly from: Step }
  | { readonly kind: "why"; readonly from: Step }
  | { readonly kind: "cloud" }
  | { readonly kind: "check" };

const HINTS: Readonly<Record<Hint, MessageKey>> = {
  restart: "connect.hint.restart",
  newSession: "connect.hint.newSession",
  reload: "connect.hint.reload",
  trust: "connect.hint.trust",
};

const COPY_REASONS: Readonly<Record<CopyReason, MessageKey>> = {
  unconfirmed: "connect.copyReason.unconfirmed",
  noCli: "connect.copyReason.noCli",
  unreadable: "connect.copyReason.unreadable",
  readOnly: "connect.copyReason.readOnly",
};

/** The ways a choice connects (R-3.6.78): Connect where the row connects on this OS and there is a
 * CLI to point at, the sandbox for the rows that run in one, Copy setup always. */
export function waysOf(choice: Choice, cli: string | null): readonly How[] {
  if (choice === "other") return ["copy"];
  return [...(choice.connect !== "copy" && cli !== null ? (["connect"] as const) : []), ...(choice.sandbox ? (["sandbox"] as const) : []), "copy"];
}

/** A block of text (a path, a command, a setup) with a button that copies it. */
export function Copyable({ label, text, children }: { readonly label: string; readonly text: string; readonly children?: ReactNode }) {
  const t = useT();
  const labelId = useId();
  const [copied, setCopied] = useState<"no" | "yes" | "failed">("no");
  return (
    <div className="connect__block">
      <div className="connect__block-head">
        <span id={labelId} className="connect__label">
          {label}
        </span>
        <button
          type="button"
          className="button button--small"
          aria-describedby={labelId}
          onClick={() => {
            // A webview without the clipboard API (or one that refuses it) says so, and the text stays selectable.
            // The DOM types promise a clipboard, but a page outside a secure context has none.
            const clipboard = navigator.clipboard as Clipboard | undefined;
            const write = clipboard?.writeText(text) ?? Promise.reject(new Error("no clipboard"));
            write.then(
              () => {
                setCopied("yes");
              },
              () => {
                setCopied("failed");
              },
            );
          }}
        >
          {t("connect.copy")}
        </button>
      </div>
      <pre className="connect__code" aria-labelledby={labelId}>
        {children ?? text}
      </pre>
      <p className="dialog__note" role="status">
        {copied === "yes" ? t("connect.copied") : copied === "failed" ? t("connect.copyFailed") : ""}
      </p>
    </div>
  );
}

/** A unified diff as text, its added and removed lines marked (the text itself keeps + and -). */
function Diff({ diff, label }: { readonly diff: string; readonly label: string }) {
  const lines = diff.endsWith("\n") ? diff.slice(0, -1).split("\n") : diff.split("\n");
  return (
    <pre className="connect__code connect__diff" aria-label={label}>
      {lines.map((line, index) => {
        const header = line.startsWith("+++") || line.startsWith("---");
        const shown = line + "\n";
        const mark = header ? "" : line.startsWith("+") ? " connect__diff-line--add" : line.startsWith("-") ? " connect__diff-line--del" : "";
        return (
          // A diff's lines repeat and never move: their place is their identity.
          <span key={index} className={`connect__diff-line${mark}`}>
            {shown}
          </span>
        );
      })}
    </pre>
  );
}

/**
 * The live check (R-3.6.79): waits for the agent's presence in the vault newer than the check's
 * start, asked every second; after two minutes it adds the row's hint and keeps waiting.
 */
function LiveCheck({
  agents,
  vault,
  agent,
  waiting,
  hint,
  onDone,
  headingRef,
  headingId,
}: {
  readonly agents: AgentsApi;
  readonly vault: VaultId;
  readonly agent: string;
  /** Who is waited for: the product name, or `agent:<name>` for another agent. */
  readonly waiting: string;
  readonly hint: string;
  readonly onDone: () => void;
  readonly headingRef: React.RefObject<HTMLHeadingElement | null>;
  readonly headingId: string;
}) {
  const t = useT();
  const [seen, setSeen] = useState(false);
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (seen) return;
    const started = Date.now();
    let active = true;
    const poll = setInterval(() => {
      agents.presence(vault, agent).then(
        (at) => {
          if (active && at !== null && Date.parse(at) > started) setSeen(true);
        },
        // A presence that can't be read is asked again a second later; a shell failure is
        // reported by the platform adapter.
        () => undefined,
      );
    }, POLL_MS);
    const later = setTimeout(() => {
      setLate(true);
    }, HINT_AFTER_MS);
    return () => {
      active = false;
      clearInterval(poll);
      clearTimeout(later);
    };
  }, [seen, agents, vault, agent]);
  const prompt = t("connect.check.prompt", { product: PRODUCT_NAME });
  return (
    <>
      <h3 ref={headingRef} id={headingId} className="connect__step" tabIndex={-1}>
        {seen ? t("connect.check.connected") : t("connect.step.check", { name: waiting })}
      </h3>
      <p role="status" className="connect__status">
        {seen ? t("connect.check.connectedDetail", { name: waiting, agent: `${AGENT_PREFIX}${agent}` }) : t("connect.check.waiting")}
      </p>
      {!seen && (
        <>
          <Copyable label={t("connect.check.ask")} text={prompt} />
          {late && <p className="connect__hint">{hint}</p>}
        </>
      )}
      <div className="dialog__actions">
        <button type="button" className="button button--primary" onClick={onDone}>
          {seen ? t("connect.done") : t("connect.close")}
        </button>
      </div>
    </>
  );
}

/** How often the sandbox check asks where it stands (R-3.3.93). */
export const CHECK_POLL_MS = 1_000;

/** The four lines of a sandbox check, each with its name and its fix (R-3.3.93). */
const CHECK_ROWS: readonly { readonly key: keyof Omit<SandboxCheckResult, "mount">; readonly label: MessageKey; readonly fix: MessageKey }[] = [
  { key: "sameVault", label: "connect.probe.sameVault", fix: "connect.probe.sameVault.fix" },
  { key: "writesReachApp", label: "connect.probe.writes", fix: "connect.probe.writes.fix" },
  { key: "locksShared", label: "connect.probe.locks", fix: "connect.probe.locks.fix" },
  { key: "ownedByYou", label: "connect.probe.owner", fix: "connect.probe.owner.fix" },
];

const LINE_MARKS: Readonly<Record<CheckLine, string>> = { pass: "✓", fail: "✗", not_checked: "–" };
const LINE_STATES: Readonly<Record<CheckLine, MessageKey>> = {
  pass: "connect.probe.pass",
  fail: "connect.probe.fail",
  not_checked: "connect.probe.notChecked",
};

/**
 * "Check connection" for a sandbox (R-3.3.93): a code, the command to run in the sandbox, then the
 * four lines, each ✗ with its fix. Offered, not required (Q-7.2): "Next" goes on to the live check
 * whatever it found. The check ends (its files go) when the step is left.
 */
function SandboxCheck({
  agents,
  vault,
  agent,
  setup,
  onNext,
  back,
  headingRef,
  headingId,
}: {
  readonly agents: AgentsApi;
  readonly vault: VaultId;
  readonly agent: string;
  readonly setup: SandboxSetup;
  readonly onNext: () => void;
  readonly back: ReactNode;
  readonly headingRef: React.RefObject<HTMLHeadingElement | null>;
  readonly headingId: string;
}) {
  const t = useT();
  const [round, setRound] = useState(0);
  const [code, setCode] = useState<string | null>(null);
  const [status, setStatus] = useState<SandboxCheckStatus>({ state: "waiting" });
  const [error, setError] = useState<CoreError | null>(null);
  // The help, and from it why a sandbox (R-3.6.95), are shown in place of the check, which stays
  // mounted: its code stays valid and a result stays on screen for Back (R-3.6.88).
  const [helping, setHelping] = useState<"no" | "help" | "why">("no");
  // A view replaced in place (the help, a new round) gives the heading focus, as a new step does.
  const [moved, setMoved] = useState(0);
  useEffect(() => {
    if (moved > 0) headingRef.current?.focus();
  }, [moved, headingRef]);
  const show = (help: "no" | "help" | "why") => {
    setHelping(help);
    setMoved((n) => n + 1);
  };
  useEffect(() => {
    let active = true;
    let started: string | null = null;
    let poll: ReturnType<typeof setInterval> | undefined;
    agents.checkStart(vault).then(
      (given) => {
        if (!active) {
          void agents.checkCancel(vault, given).catch(() => undefined);
          return;
        }
        started = given;
        setCode(given);
        poll = setInterval(() => {
          agents.checkStatus(vault, given).then(
            (now) => {
              if (!active) return;
              setStatus(now);
              if (now.state === "done") rememberCheck(vault, agent, now.result, new Date());
              if (now.state === "done" || now.state === "expired" || now.state === "gone") clearInterval(poll);
            },
            // Asked again a second later; a shell failure is reported by the platform adapter.
            () => undefined,
          );
        }, CHECK_POLL_MS);
      },
      (raw: unknown) => {
        if (active) setError(toCoreError(raw));
      },
    );
    return () => {
      active = false;
      clearInterval(poll);
      if (started !== null) void agents.checkCancel(vault, started).catch(() => undefined);
    };
  }, [agents, vault, agent, round]);
  const command = code === null ? "" : `${CLI_NAME} check --vault ${setup.mount} --code ${code}`;
  const result = status.state === "done" ? status.result : null;
  if (helping !== "no") {
    const backTo = (to: "no" | "help") => (
      <button type="button" className="button" onClick={() => {
        show(to);
      }}>
        {t("connect.back")}
      </button>
    );
    return helping === "why" ? (
      <SandboxWhy back={backTo("help")} headingRef={headingRef} headingId={headingId} />
    ) : (
      <SandboxHelp
        back={backTo("no")}
        onWhy={() => {
          show("why");
        }}
        headingRef={headingRef}
        headingId={headingId}
      />
    );
  }
  return (
    <>
      <h3 ref={headingRef} id={headingId} className="connect__step" tabIndex={-1}>
        {t("connect.step.probe")}
      </h3>
      {code !== null && (
        <>
          <Copyable label={t("connect.probe.run")} text={command} />
          <p role="status" className="connect__status">
            {status.state === "waiting"
              ? t("connect.probe.waiting")
              : status.state === "running"
                ? t("connect.probe.running")
                : status.state === "done"
                  ? t("connect.probe.done")
                  : t("connect.probe.expired")}
          </p>
        </>
      )}
      {result !== null && (
        <ul className="connect__results" aria-label={t("connect.probe.results")}>
          {CHECK_ROWS.map((row) => {
            const line = result[row.key];
            return (
              <li key={row.key} className={`connect__result connect__result--${line}`}>
                <span aria-hidden="true" className="connect__mark">
                  {LINE_MARKS[line]}
                </span>
                {SPACE}
                <span className="connect__result-name">{t(row.label)}</span>
                <span className="visually-hidden">{SPACE}{t(LINE_STATES[line])}</span>
                {line === "fail" && <p className="connect__fix">{t(row.fix, { product: PRODUCT_NAME, ...RUN_AS_YOU })}</p>}
              </li>
            );
          })}
        </ul>
      )}
      {error !== null && <CoreErrorMessage error={error} />}
      <div className="dialog__actions">
        {back}
        <button type="button" className="button" onClick={() => {
          show("help");
        }}>
          {t("connect.help.open")}
        </button>
        {(error !== null || status.state === "done" || status.state === "expired" || status.state === "gone") && (
          <button type="button" className="button" onClick={() => {
            setCode(null);
            setStatus({ state: "waiting" });
            setError(null);
            setRound((n) => n + 1);
            // The button goes with the round it ends: focus moves to the step's heading.
            setMoved((n) => n + 1);
          }}>
            {t("connect.probe.again")}
          </button>
        )}
        <button type="button" className="button button--primary" onClick={onNext}>
          {t("connect.probe.next")}
        </button>
      </div>
    </>
  );
}

/**
 * The address a cloud agent adds as its remote MCP server (R-3.6.78, R-3.11.5): the server's
 * public URL (`GET /info`'s `url`, R-3.8.20) with `/mcp`, else the address this computer syncs
 * with, which is the public URL unless a proxy says otherwise.
 */
export function mcpAddress(server: string, publicUrl: string | null): string {
  return `${(publicUrl ?? server).replace(/\/+$/, "")}/mcp`;
}

/** An open vault that syncs, as connect by URL offers it for a cloud agent's token. */
export interface CloudVault {
  readonly id: VaultId;
  readonly name: string;
  readonly server: string;
}

/** A token Connect issued an agent in the cloud, shown once beside its server's address. */
interface Issued {
  readonly server: string;
  readonly agent: string;
  readonly secret: string;
}

/**
 * Connect by URL (R-3.6.78; docs/proposals/app-sync.md §3.13a): for each server an open vault
 * syncs with, its `/mcp` address to copy. The agent signs in through the server's OAuth pages
 * (R-3.11.4), where the user picks the vaults and the access; the token it gets is an agent token
 * named after the agent (R-3.11.6), listed and revoked under Server tokens. For a hosted agent
 * that cannot sign in through OAuth, it also issues a token for the vault, name and access chosen
 * here and shows its secret once, beside the address (product owner 2026-12-25); the secret is
 * never kept, and closing doesn't revoke it (assumed 2026-12-25, not confirmed; A163).
 */
function CloudConnect({
  vaults,
  preferred,
  onBack,
  onDone,
  onBusy,
  headingRef,
  headingId,
}: {
  readonly vaults: readonly CloudVault[];
  /** The vault chosen first, when it syncs: the one open. */
  readonly preferred: VaultId | null;
  readonly onBack: () => void;
  readonly onDone: () => void;
  /**
   * Told when a token starts and stops being made, so the dialog cannot be dismissed (Escape,
   * the backdrop) before its one-time secret is shown.
   */
  readonly onBusy: (busy: boolean) => void;
  readonly headingRef: React.RefObject<HTMLHeadingElement | null>;
  readonly headingId: string;
}) {
  const t = useT();
  const accounts = usePlatform().accounts;
  const issue = accounts?.issueCloudAgentToken?.bind(accounts);
  const tokenId = useId();
  const vaultId = useId();
  const nameId = useId();
  const nameHintId = useId();
  const [publicUrls, setPublicUrls] = useState<ReadonlyMap<string, string>>(new Map());
  const [vault, setVault] = useState<VaultId | null>(preferred);
  const [name, setName] = useState("");
  const [readOnly, setReadOnly] = useState(false);
  const [busy, setBusyHere] = useState(false);
  const setBusy = (now: boolean) => {
    setBusyHere(now);
    onBusy(now);
  };
  const [failure, setFailure] = useState<AccountsFailure | null>(null);
  const [issued, setIssued] = useState<readonly Issued[]>([]);
  const servers = [...new Set(vaults.map((v) => v.server))];
  // By value: the list is made anew on every render of the dialog.
  const asked = servers.join("\n");
  useEffect(() => {
    let active = true;
    for (const server of asked.split("\n")) {
      // A server that doesn't answer keeps the address this computer syncs with.
      accounts?.info?.(server).then(
        (info) => {
          if (active && info !== null) setPublicUrls((now) => new Map(now).set(server, info.url));
        },
        () => undefined,
      );
    }
    return () => {
      active = false;
    };
  }, [accounts, asked]);
  const chosen = vaults.find((v) => v.id === vault) ?? vaults[0] ?? null;
  // Trimmed as the setup trims a name (R-3.6.78).
  const agent = name.trim();
  const nameOk = tokenNameOk(agent);
  const create = () => {
    if (issue === undefined || chosen === null || !nameOk) return;
    setBusy(true);
    setFailure(null);
    issue(chosen.id, agent, readOnly).then(
      (made) => {
        setIssued((now) => [...now, { server: chosen.server, agent: made.token.name, secret: made.secret }]);
        setName("");
        setBusy(false);
      },
      (raw: unknown) => {
        setFailure(toAccountsFailure(raw));
        setBusy(false);
      },
    );
  };
  const failureText = (shown: AccountsFailure) =>
    shown.serverCode === "token_name_taken"
      ? t("connect.ownToken.nameTaken", { agent: `${AGENT_PREFIX}${agent}` })
      : shown.code === "invalid" && shown.field === "agent"
        ? t("connect.ownToken.badName")
        : t(accountsErrorKey(shown));
  return (
    <>
      <h3 ref={headingRef} id={headingId} className="connect__step" tabIndex={-1}>
        {t("connect.step.cloud")}
      </h3>
      <p className="connect__field">{t("connect.cloud.intro")}</p>
      {servers.map((server) => (
        <div key={server}>
          <Copyable label={t("connect.cloud.address", { server })} text={mcpAddress(server, publicUrls.get(server) ?? null)} />
          {issued
            .filter((made) => made.server === server)
            .map((made) => (
              <Copyable key={made.secret} label={t("connect.cloud.token.secret", { agent: `${AGENT_PREFIX}${made.agent}`, server })} text={made.secret} />
            ))}
        </div>
      ))}
      {issued.length > 0 && (
        <p className="dialog__note" role="status">
          {t("connect.cloud.token.once")}
        </p>
      )}
      <p className="dialog__note">{t("connect.cloud.signIn")}</p>
      <p className="dialog__note">{t("connect.cloud.reach")}</p>
      {issue !== undefined && chosen !== null && (
        <form
          aria-labelledby={tokenId}
          onSubmit={(event) => {
            event.preventDefault();
            create();
          }}
        >
          <h4 id={tokenId} className="connect__substep">
            {t("connect.cloud.token")}
          </h4>
          <p className="dialog__note">{t("connect.cloud.token.intro")}</p>
          {vaults.length === 1 ? (
            <p className="connect__field">{t("agents.vault", { vault: chosen.name })}</p>
          ) : (
            <div className="connect__field">
              <label htmlFor={vaultId} className="connect__label">
                {t("connect.vault")}
              </label>
              <select id={vaultId} className="settings__select" value={chosen.id} onChange={(event) => {
                setVault(event.target.value as VaultId);
              }}>
                {vaults.map((v) => (
                  <option key={v.id} value={v.id}>
                    {v.name}
                  </option>
                ))}
              </select>
            </div>
          )}
          <div className="connect__field">
            <label htmlFor={nameId} className="connect__label">
              {t("connect.name")}
            </label>
            <div className="connect__name">
              <span className="connect__prefix" aria-hidden="true">
                {AGENT_PREFIX}
              </span>
              <input
                id={nameId}
                className="connect__input"
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={name}
                aria-invalid={agent !== "" && !nameOk}
                aria-describedby={agent !== "" && !nameOk ? nameHintId : undefined}
                onChange={(event) => {
                  setName(event.target.value);
                  setFailure(null);
                }}
              />
            </div>
            {agent !== "" && !nameOk && (
              <p id={nameHintId} className="dialog__note dialog__note--error">
                {t("connect.ownToken.badName")}
              </p>
            )}
          </div>
          <fieldset className="connect__field connect__access">
            <legend className="connect__label">{t("connect.access")}</legend>
            <label className="connect__radio">
              <input type="radio" name="cloud-access" checked={!readOnly} onChange={() => {
                setReadOnly(false);
              }} />
              {t("agents.access.edit")}
            </label>
            <label className="connect__radio">
              <input type="radio" name="cloud-access" checked={readOnly} onChange={() => {
                setReadOnly(true);
              }} />
              {t("agents.access.read")}
            </label>
          </fieldset>
          {failure !== null && (
            <p className="dialog__note dialog__note--error" role="alert">
              {failureText(failure)}
            </p>
          )}
          <div className="dialog__actions">
            <button type="submit" className="button" disabled={busy || !nameOk}>
              {t("connect.cloud.token.create")}
            </button>
          </div>
        </form>
      )}
      {/* While a token is being made, leaving would throw away the secret the server shows only
          once, and the token would stay on the server unseen. */}
      <div className="dialog__actions">
        <button type="button" className="button" disabled={busy} onClick={onBack}>
          {t("connect.back")}
        </button>
        <button type="button" className="button button--primary" disabled={busy} onClick={onDone}>
          {t("connect.done")}
        </button>
      </div>
    </>
  );
}

/** Which sandboxes work and how to set them up (R-3.3.93; docs/spikes/2026-11-30-sandbox-mounts.md). */
const HELP_SECTIONS: readonly { readonly title: MessageKey; readonly body: MessageKey }[] = [
  { title: "connect.help.linux.title", body: "connect.help.linux.body" },
  { title: "connect.help.desktop.title", body: "connect.help.desktop.body" },
  { title: "connect.help.check.title", body: "connect.help.check.body" },
  { title: "connect.help.remote.title", body: "connect.help.remote.body" },
];

function SandboxHelp({
  back,
  onWhy,
  headingRef,
  headingId,
}: {
  readonly back: ReactNode;
  readonly onWhy: () => void;
  readonly headingRef: React.RefObject<HTMLHeadingElement | null>;
  readonly headingId: string;
}) {
  const t = useT();
  return (
    <>
      <h3 ref={headingRef} id={headingId} className="connect__step" tabIndex={-1}>
        {t("connect.help.title")}
      </h3>
      {HELP_SECTIONS.map((section) => (
        <section key={section.title} className="connect__help" aria-label={t(section.title)}>
          <h4 className="connect__substep">{t(section.title)}</h4>
          <p className="connect__help-body">{t(section.body, { product: PRODUCT_NAME, command: CLI_NAME, ...RUN_AS_YOU })}</p>
        </section>
      ))}
      <WhyLink onWhy={onWhy} />
      <div className="dialog__actions">{back}</div>
    </>
  );
}

/**
 * "Why a sandbox?" (R-3.6.95): opens the Recommended setup inside the dialog, as a step with Back,
 * so the flow, its typed name and a running check are kept (R-3.6.88).
 */
function WhyLink({ onWhy }: { readonly onWhy: () => void }) {
  const t = useT();
  return (
    <p>
      <button type="button" className="link-button" onClick={onWhy}>
        {t("help.agents.link")}
      </button>
    </p>
  );
}

/** The Recommended setup (R-3.6.95) as a step of the dialog, without its link out to Settings. */
function SandboxWhy({ back, headingRef, headingId }: { readonly back: ReactNode; readonly headingRef: React.RefObject<HTMLHeadingElement | null>; readonly headingId: string }) {
  const t = useT();
  return (
    <>
      <h3 ref={headingRef} id={headingId} className="connect__step" tabIndex={-1}>
        {t("help.agents.title")}
      </h3>
      <AgentsHelp settingsLink={false} sectionLevel={4} />
      <div className="dialog__actions">{back}</div>
    </>
  );
}

export function ConnectDialog({ agents, onClose, onConnected }: { readonly agents: AgentsApi; readonly onClose: () => void; readonly onConnected: () => void }) {
  const t = useT();
  const { vaults, vault: current } = useAppState();
  const core = useCore();
  const titleId = useId();
  const stepId = useId();
  const nameId = useId();
  const nameErrorId = useId();
  const nameHintId = useId();
  const vaultId = useId();
  const accessId = useId();
  const ownHintId = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const accounts = usePlatform().accounts;
  const issueToken = accounts?.issueAgentToken?.bind(accounts);
  const forgetToken = accounts?.forgetAgentToken?.bind(accounts);
  const listTokens = accounts?.agentTokens?.bind(accounts);
  const restoreToken = accounts?.restoreAgentToken?.bind(accounts);
  /**
   * The agent token this dialog issued (R-3.4.36, R-3.6.78; assumed 2026-12-23, not confirmed):
   * forgotten when the option is unticked (or the name or server changed) and the details are
   * submitted again, and when the dialog closes before the setup was given, so what the sync
   * uses always matches what the dialog last showed.
   */
  const issuedHere = useRef<{ readonly server: string; readonly agent: string } | null>(null);
  /**
   * The token the agent had before the dialog, when the dialog replaced it with one of another
   * role or scope (R-3.6.78; assumed 2026-12-23, not confirmed): given back with its role and
   * vaults when the option is unticked (or the name or server changed) and the details are
   * submitted again, and when the dialog closes before the setup was given, so a cancelled
   * Connect never leaves the agent with more access than it had.
   */
  const replacedHere = useRef<{ readonly server: string; readonly agent: string; readonly role: string; readonly vaultIds: readonly string[] } | null>(null);
  /** The setup was given (connected, or its copy or sandbox setup shown): a token issued for it stays. */
  const settled = useRef(false);
  const [overview, setOverview] = useState<AgentsOverview | null>(null);
  const [step, setStepState] = useState<Step>({ kind: "agent" });
  const [moved, setMoved] = useState(0);
  const [choice, setChoice] = useState<Choice | null>(null);
  const [how, setHow] = useState<How>("copy");
  const folders = (vaults ?? []).filter((v) => v.location.kind === "folder");
  const [vault, setVault] = useState<VaultId | null>((current?.location.kind === "folder" ? current.id : folders[0]?.id) ?? null);
  const [name, setName] = useState("");
  const [readOnly, setReadOnly] = useState(false);
  /** Whether the agent gets its own sign-in on the vault's server (R-3.4.36, §Q22 (b)): off, as the device vouching for it is the default. */
  const [ownToken, setOwnToken] = useState(false);
  /** Why its own sign-in could not be made, shown at the option. */
  const [tokenFailure, setTokenFailure] = useState<AccountsFailure | null>(null);
  /**
   * The agent and server whose sign-in could not be forgotten or given back on the Cancel just
   * shown (R-3.6.78): the next Cancel closes and leaves it. Cleared once the dialog takes up the
   * token work again, so a later Cancel tries once more.
   */
  const [closeFailed, setCloseFailed] = useState<{ readonly server: string; readonly agent: string } | null>(null);
  const [nameError, setNameError] = useState(false);
  const [error, setError] = useState<CoreError | null>(null);
  const [busy, setBusy] = useState(false);
  /** A token being made on the cloud step: until its secret is shown the dialog stays open. */
  const [cloudBusy, setCloudBusy] = useState(false);
  /** Where the sandbox mounts the vault, once its setup is shown. */
  const [mount, setMount] = useState<string | null>(null);
  /**
   * Whether the latest recording of the agent in the vault's list failed (R-3.6.124), and on
   * which path: after Connect the agent is connected; when a setup is shown, nothing is yet.
   */
  const [registerFailed, setRegisterFailed] = useState<"connected" | "setup" | null>(null);
  /** The latest recording, so an earlier one's failure never shows after it. */
  const registering = useRef(0);
  // The agents this vault knows already (R-3.6.124): the name field says when the name is one.
  const people = useLoad(() => (vault === null ? Promise.resolve([]) : core.people({ kind: "vault", vault })), [core, vault]);
  const handle = `${AGENT_PREFIX}${name}`.toLowerCase();
  const known = people.status === "ready" && people.value.some((p) => p.kind === "agent" && p.handle.toLowerCase() === handle);

  useEffect(() => {
    let active = true;
    agents.overview().then(
      (loaded) => {
        if (!active) return;
        setOverview(loaded);
        // The first step's heading takes focus once it is there.
        setMoved((n) => n + 1);
      },
      (raw: unknown) => {
        if (active) setError(toCoreError(raw));
      },
    );
    return () => {
      active = false;
    };
  }, [agents]);

  // Each new step's heading takes focus, so a screen reader says where the dialog is now.
  useEffect(() => {
    if (moved > 0) heading.current?.focus();
  }, [moved]);
  const setStep = (next: Step) => {
    setStepState(next);
    setError(null);
    setMoved((n) => n + 1);
  };

  const cli = overview?.cli ?? null;
  const target = choice === "other" ? null : choice;
  const targetName = target?.name ?? null;
  const ways = choice === null ? [] : waysOf(choice, cli);
  const vaultSummary = folders.find((v) => v.id === vault) ?? null;
  const folder = vaultSummary?.location.kind === "folder" ? vaultSummary.location.path : "";
  // The vault's server, when it syncs: the agent's own sign-in is offered there.
  const syncStates = useSyncStates(folders.map((v) => v.id));
  const vaultSync = vault === null ? null : stateOf(syncStates, vault);
  // The open vaults that sync, with their servers: a cloud agent connects to one of them by URL (§3.13a).
  const cloudVaults: CloudVault[] = folders.flatMap((v) => {
    const known = stateOf(syncStates, v.id);
    return known === null || known.state === "local" || known.server === undefined ? [] : [{ id: v.id, name: v.name, server: known.server }];
  });
  const server = vaultSync !== null && vaultSync.state !== "local" ? vaultSync.server : undefined;
  const offerOwn = issueToken !== undefined && server !== undefined;
  // The setup trims the name (as the engine does), so a stray space never refuses the option.
  const agentName = name.trim();
  const ownNameOk = tokenNameOk(agentName);

  /** Forgets the token this dialog issued, if any (R-3.4.36, assumed 2026-12-23). */
  const forgetIssued = async () => {
    const issued = issuedHere.current;
    if (issued === null || forgetToken === undefined) return;
    await forgetToken(issued.server, issued.agent);
    issuedHere.current = null;
  };

  /** Gives the agent whose token this dialog replaced its earlier role and vaults back (R-3.6.78, assumed 2026-12-23). */
  const restoreReplaced = async () => {
    const replaced = replacedHere.current;
    if (replaced === null || restoreToken === undefined) return;
    await restoreToken(replaced.server, replaced.agent, replaced.role, replaced.vaultIds);
    replacedHere.current = null;
  };

  /**
   * Gives the agent its own sign-in when asked for (R-3.4.36), and forgets one this dialog
   * issued, or gives back one it replaced, that is no longer asked for: whether the setup may go on.
   */
  const ownSignIn = async (): Promise<boolean> => {
    const wanted = offerOwn && ownToken && ownNameOk && vault !== null;
    const issued = issuedHere.current;
    const replaced = replacedHere.current;
    const same = (held: { readonly server: string; readonly agent: string } | null) => wanted && held !== null && held.server === server && held.agent === agentName;
    setCloseFailed(null);
    if (!wanted && issued === null && replaced === null) return true;
    setBusy(true);
    setTokenFailure(null);
    try {
      if (issued !== null && !same(issued)) await forgetIssued();
      if (replaced !== null && !same(replaced)) await restoreReplaced();
      if (!wanted) return true;
      // A token kept for the agent before this dialog is not this dialog's to forget. Listed
      // whenever the dialog holds no token of its own (also after forgetting one for another name).
      // A listing that fails says nothing about it, so it is asked once more; failing again, no
      // token is issued over one the dialog could not see (its role and vaults could not be given
      // back on Cancel), and the failure is shown at the option to try again (R-3.6.78).
      const listed = issuedHere.current === null && listTokens !== undefined ? await listTokens(server).catch(() => listTokens(server)) : [];
      const kept = listed.find((token) => token.keptHere && token.name.toLowerCase() === agentName.toLowerCase());
      const made = await issueToken(vault, agentName, readOnly);
      // Not by its id: a token of another role or scope (or one refused) is issued anew with a new
      // id, and the agent still had one before the dialog, so Cancel must not forget the new one
      // (R-3.6.78); it gives back the role and vaults of one that worked, never more access.
      if (issuedHere.current === null && kept === undefined) issuedHere.current = { server, agent: agentName };
      if (kept !== undefined && !kept.refused && made.id !== kept.id && replacedHere.current === null) {
        replacedHere.current = { server, agent: agentName, role: kept.role, vaultIds: kept.vaultIds };
      }
      return true;
    } catch (raw: unknown) {
      setTokenFailure(toAccountsFailure(raw));
      return false;
    } finally {
      setBusy(false);
    }
  };

  /**
   * Closes the dialog; for a setup never given, a token it issued is forgotten and one it
   * replaced given back first.
   */
  const close = () => {
    if (settled.current || closeFailed !== null || (issuedHere.current === null && replacedHere.current === null)) {
      onClose();
      return;
    }
    setBusy(true);
    // A failure says that the agent keeps the sign-in chosen here and the dialog stays open, so
    // the agent is never left with more access unknown to the user (R-3.6.78, assumed 2026-12-23,
    // not confirmed); the next Cancel closes and leaves it.
    const held = replacedHere.current ?? issuedHere.current;
    void Promise.allSettled([forgetIssued(), restoreReplaced()]).then((results) => {
      if (results.every((result) => result.status === "fulfilled")) {
        onClose();
        return;
      }
      setBusy(false);
      setTokenFailure(null);
      if (held !== null) setCloseFailed({ server: held.server, agent: held.agent });
      setStep({ kind: "details" });
    });
  };

  const request = (): PlanRequest | null => (choice === null || vault === null ? null : { target: choice === "other" ? "other" : choice.id, vault, agent: name, readOnly });

  /**
   * Records the agent as `[agents.<name>]` with the row's product name once its setup is given
   * (R-3.6.124, §Q7 (a)). The write is a vault change like any other: the app takes it in as it
   * takes in every change to `config.toml`, so nothing is reloaded here.
   */
  const register = (asked: PlanRequest, label: string | null, connected: boolean) => {
    const attempt = ++registering.current;
    setRegisterFailed(null);
    core.registerAgent(asked.vault, asked.agent, label ?? undefined).catch(() => {
      if (attempt === registering.current) setRegisterFailed(connected ? "connected" : "setup");
    });
  };

  const pick = (next: Choice) => {
    // Another agent: an earlier one's failed recording no longer applies.
    registering.current++;
    setRegisterFailed(null);
    // A changed name makes the next Cancel try giving back the token again.
    setCloseFailed(null);
    setChoice(next);
    setName(next === "other" ? "" : next.defaultAgent);
    setNameError(false);
    const options = waysOf(next, cli);
    if (options.length === 1) {
      setHow("copy");
      setStep({ kind: "details" });
    } else {
      setStep({ kind: "how" });
    }
  };

  /** Runs an engine call; an invalid name is shown at the name field, any other error as an alert. */
  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (raw: unknown) {
      const failure = toCoreError(raw);
      if (failure.code === "invalid" && failure.field === "agent") setNameError(true);
      else setError(failure);
    } finally {
      setBusy(false);
    }
  };

  const plan = (changed: boolean) =>
    run(async () => {
      const asked = request();
      if (asked === null) return;
      if (how === "sandbox") {
        const setup = await agents.sandbox(asked);
        setNameError(false);
        setMount(setup.mount);
        settled.current = true;
        setStep({ kind: "sandbox", setup });
        register(asked, targetName, false);
        return;
      }
      const planned = await agents.plan(asked);
      setNameError(false);
      if (how !== "connect") settled.current = true;
      setStep(how === "connect" ? { kind: "review", plan: planned, changed, failed: null } : { kind: "copy", plan: planned });
      if (how !== "connect") register(asked, targetName, false);
    });

  const connect = (planned: AgentPlan) =>
    run(async () => {
      const asked = request();
      if (asked === null) return;
      const outcome = await agents.connect(asked, planned.token);
      if (outcome.kind === "connected") {
        settled.current = true;
        onConnected();
        register(asked, targetName, true);
        setStep({ kind: "check" });
      } else if (outcome.kind === "changedSincePlan") {
        // The file changed since it was shown: the user reviews the change as it is now (R-3.6.76).
        const again = await agents.plan(asked);
        setStep({ kind: "review", plan: again, changed: true, failed: null });
      } else {
        setStepState({ kind: "review", plan: planned, changed: false, failed: outcome.output });
      }
    });

  const back = (to: Step) => (
    <button type="button" className="button" onClick={() => {
      setStep(to);
    }}>
      {t("connect.back")}
    </button>
  );
  const backToDetails = back({ kind: "details" });
  const stepHeading = (key: MessageKey, values?: Record<string, string>) => (
    <h3 ref={heading} id={stepId} className="connect__step" tabIndex={-1}>
      {t(key, values)}
    </h3>
  );
  const copyStep = (planned: AgentPlan) => (
    <>
      <Copyable label={t("connect.copy.line")} text={planned.line} />
      <Copyable label={t("connect.copy.setup")} text={planned.setup} />
    </>
  );
  const checkButton = (
    <button type="button" className="button button--primary" onClick={() => {
      setStep({ kind: "check" });
    }}>
      {t("connect.checkConnection")}
    </button>
  );

  let body: ReactNode;
  if (overview === null) {
    body = error === null ? <p role="status">{t("connect.loading")}</p> : null;
  } else if (step.kind === "agent") {
    const found = overview.targets.filter((row) => row.detected);
    const rest = overview.targets.filter((row) => !row.detected);
    const option = (row: AgentTarget) => (
      <li key={row.id}>
        <button type="button" className="connect__choice" onClick={() => {
          pick(row);
        }}>
          <span className="connect__choice-name">{row.name}</span>{SPACE}
          {row.detected && <span className="connect__badge">{t("connect.found")}</span>}
        </button>
      </li>
    );
    body = (
      <>
        {stepHeading("connect.step.agent")}
        <ul className="connect__choices" aria-labelledby={stepId}>
          {found.map(option)}
          {rest.map(option)}
          <li>
            <button type="button" className="connect__choice" onClick={() => {
              pick("other");
            }}>
              <span className="connect__choice-name">{t("connect.other")}</span>{SPACE}
              <span className="connect__choice-detail">{t("connect.other.detail")}</span>
            </button>
          </li>
          {cloudVaults.length > 0 && (
            <li>
              <button type="button" className="connect__choice" onClick={() => {
                setStep({ kind: "cloud" });
              }}>
                <span className="connect__choice-name">{t("connect.cloud")}</span>{SPACE}
                <span className="connect__choice-detail">{t("connect.cloud.detail")}</span>
              </button>
            </li>
          )}
        </ul>
      </>
    );
  } else if (step.kind === "how") {
    const detail = (way: How) =>
      way === "connect"
        ? target?.connect === "file"
          ? t("connect.how.connect.file", { product: PRODUCT_NAME, path: target.configPath ?? "" })
          : t("connect.how.connect.command", { product: PRODUCT_NAME, target: targetName ?? "" })
        : way === "sandbox"
          ? t("connect.how.sandbox.detail")
          : t("connect.how.copy.detail");
    const label: Record<How, MessageKey> = { connect: "connect.how.connect", sandbox: "connect.how.sandbox", copy: "connect.how.copy" };
    body = (
      <>
        {stepHeading("connect.step.how", { target: targetName ?? "" })}
        <ul className="connect__choices" aria-labelledby={stepId}>
          {ways.map((way) => (
            <li key={way}>
              <button type="button" className="connect__choice" onClick={() => {
                setHow(way);
                setStep({ kind: "details" });
              }}>
                <span className="connect__choice-name">{t(label[way])}</span>{SPACE}
                {way === "sandbox" && <span className="connect__badge">{t("connect.recommended")}</span>}{SPACE}
                <span className="connect__choice-detail">{detail(way)}</span>
              </button>
            </li>
          ))}
        </ul>
        <div className="dialog__actions">{back({ kind: "agent" })}</div>
      </>
    );
  } else if (step.kind === "details") {
    body = (
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void ownSignIn().then((go) => {
            if (go) void plan(false);
          });
        }}
      >
        {stepHeading("connect.step.details")}
        {folders.length === 0 && <p className="dialog__note dialog__note--error">{t("connect.noVault")}</p>}
        {folders.length === 1 && vaultSummary !== null && <p className="connect__field">{t("agents.vault", { vault: vaultSummary.name })}</p>}
        {folders.length > 1 && (
          <div className="connect__field">
            <label htmlFor={vaultId} className="connect__label">
              {t("connect.vault")}
            </label>
            <select id={vaultId} className="settings__select" value={vault ?? ""} onChange={(event) => {
              setVault(event.target.value as VaultId);
            }}>
              {folders.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.name}
                </option>
              ))}
            </select>
          </div>
        )}
        <div className="connect__field">
          <label htmlFor={nameId} className="connect__label">
            {t("connect.name")}
          </label>
          <div className="connect__name">
            <span className="connect__prefix" aria-hidden="true">
              {AGENT_PREFIX}
            </span>
            <input
              id={nameId}
              className="connect__input"
              type="text"
              autoComplete="off"
              spellCheck={false}
              value={name}
              aria-invalid={nameError}
              aria-describedby={nameError ? nameErrorId : name === "" ? undefined : nameHintId}
              onChange={(event) => {
                setName(event.target.value);
                setNameError(false);
                setCloseFailed(null);
              }}
            />
          </div>
          {nameError ? (
            <p id={nameErrorId} className="dialog__note dialog__note--error">
              {t("connect.name.invalid")}
            </p>
          ) : (
            name !== "" && (
              // What the name becomes (R-3.6.124): an agent the vault knows keeps its tasks and history.
              <p id={nameHintId} className="dialog__note">
                {known ? t("connect.name.known") : t("connect.name.hint", { handle: `@${AGENT_PREFIX}${name}` })}
              </p>
            )
          )}
        </div>
        <fieldset className="connect__field connect__access">
          <legend id={accessId} className="connect__label">
            {t("connect.access")}
          </legend>
          <label className="connect__radio">
            <input type="radio" name="access" checked={!readOnly} onChange={() => {
              setReadOnly(false);
              setCloseFailed(null);
            }} />
            {t("agents.access.edit")}
          </label>
          <label className="connect__radio">
            <input type="radio" name="access" checked={readOnly} onChange={() => {
              setReadOnly(true);
              setCloseFailed(null);
            }} />
            {t("agents.access.read")}
          </label>
        </fieldset>
        {offerOwn && (
          // §3.17, §Q22 (b): the server then records the agent itself and holds it to its access.
          <div className="connect__field">
            <label className="connect__radio">
              <input
                type="checkbox"
                checked={ownToken && ownNameOk}
                disabled={!ownNameOk}
                aria-describedby={ownHintId}
                onChange={(event) => {
                  setOwnToken(event.target.checked);
                  setTokenFailure(null);
                  setCloseFailed(null);
                }}
              />
              {t("connect.ownToken", { agent: `${AGENT_PREFIX}${agentName}`, server })}
            </label>
            <p id={ownHintId} className="dialog__note">
              {ownNameOk || agentName === "" ? t("connect.ownToken.hint") : t("connect.ownToken.badName")}
            </p>
            {tokenFailure !== null && (
              <p className="dialog__note dialog__note--error" role="alert">
                {tokenFailure.serverCode === "token_name_taken" ? t("connect.ownToken.nameTaken", { agent: `${AGENT_PREFIX}${agentName}` }) : t(accountsErrorKey(tokenFailure))}
              </p>
            )}
          </div>
        )}
        {closeFailed !== null && (
          // Shown whether or not the option is still offered: the agent holds the sign-in either way (R-3.6.78).
          <p className="dialog__note dialog__note--error" role="alert">
            {t("connect.ownToken.restoreFailed", { agent: `${AGENT_PREFIX}${closeFailed.agent}`, server: closeFailed.server })}
          </p>
        )}
        <div className="dialog__actions">
          {back(ways.length > 1 ? { kind: "how" } : { kind: "agent" })}
          <button type="submit" className="button button--primary" disabled={busy || vault === null}>
            {how === "connect" ? t("connect.review") : t("connect.next")}
          </button>
        </div>
      </form>
    );
  } else if (step.kind === "review") {
    const planned = step.plan;
    const change = planned.change;
    body = (
      <>
        {stepHeading("connect.step.review")}
        {step.changed && <p className="connect__notice" role="status">{t("connect.review.changed")}</p>}
        {change === null ? (
          <>
            <p className="connect__notice">
              {t(COPY_REASONS[planned.copyReason ?? "unconfirmed"], { product: PRODUCT_NAME, target: targetName ?? "", command: CLI_NAME })}
            </p>
            {copyStep(planned)}
          </>
        ) : change.kind === "file" ? (
          <>
            <p className="connect__field">
              <span className="connect__label">{t("connect.review.file")}</span> <code className="connect__path">{change.path}</code>
              {change.created && <span className="connect__badge">{t("connect.review.created")}</span>}
            </p>
            <Diff diff={change.diff} label={t("connect.review.diff", { path: change.path })} />
            <p className="dialog__note">{t("connect.review.secret")}</p>
          </>
        ) : (
          <>
            <Copyable label={t("connect.review.command")} text={change.command} />
            {change.folder !== null && (
              <p className="connect__field">
                {t("connect.review.folder")} <code className="connect__path">{change.folder}</code>
              </p>
            )}
          </>
        )}
        {step.failed !== null && (
          <div role="alert">
            <p className="dialog__note dialog__note--error">{t("connect.review.failed")}</p>
            <pre className="connect__code">{step.failed}</pre>
          </div>
        )}
        <div className="dialog__actions">
          {backToDetails}
          {change === null ? (
            checkButton
          ) : (
            <button type="button" className="button button--primary" disabled={busy} onClick={() => void connect(planned)}>
              {busy ? t("connect.connecting") : t("connect.connect")}
            </button>
          )}
        </div>
      </>
    );
  } else if (step.kind === "copy") {
    body = (
      <>
        {stepHeading("connect.step.copy")}
        {copyStep(step.plan)}
        <div className="dialog__actions">
          {backToDetails}
          {checkButton}
        </div>
      </>
    );
  } else if (step.kind === "sandbox") {
    const setup = step.setup;
    const mapping = setup.vaultFolder + " → " + setup.mount;
    body = (
      <>
        {stepHeading("connect.step.sandbox")}
        <ol className="connect__steps">
          <li>
            <h4 className="connect__substep">{t("connect.sandbox.get", { command: CLI_NAME })}</h4>
            {setup.cli !== null && <Copyable label={t("connect.sandbox.cli")} text={setup.cli} />}
            <Copyable label={t("connect.sandbox.builds")} text={setup.staticBuilds.join("\n")} />
          </li>
          <li>
            <h4 className="connect__substep">{t("connect.sandbox.mount", { mount: setup.mount })}</h4>
            <Copyable label={t("connect.sandbox.folder")} text={setup.vaultFolder}>
              {mapping}
            </Copyable>
          </li>
          <li>
            <h4 className="connect__substep">{t("connect.sandbox.setup", { target: targetName ?? "" })}</h4>
            <Copyable label={t("connect.sandbox.setupBlock")} text={setup.setup} />
            <Copyable label={t("connect.copy.line")} text={setup.line} />
          </li>
        </ol>
        <WhyLink
          onWhy={() => {
            setStep({ kind: "why", from: step });
          }}
        />
        <div className="dialog__actions">
          {backToDetails}
          <button type="button" className="button" onClick={() => {
            setStep({ kind: "help", from: step });
          }}>
            {t("connect.help.open")}
          </button>
          <button type="button" className="button button--primary" onClick={() => {
            setStep({ kind: "probe", setup });
          }}>
            {t("connect.checkConnection")}
          </button>
        </div>
      </>
    );
  } else if (step.kind === "probe") {
    body =
      vault === null ? null : (
        <SandboxCheck
          agents={agents}
          vault={vault}
          agent={name}
          setup={step.setup}
          onNext={() => {
            setStep({ kind: "check" });
          }}
          back={back({ kind: "sandbox", setup: step.setup })}
          headingRef={heading}
          headingId={stepId}
        />
      );
  } else if (step.kind === "help") {
    body = (
      <SandboxHelp
        back={back(step.from)}
        onWhy={() => {
          setStep({ kind: "why", from: step });
        }}
        headingRef={heading}
        headingId={stepId}
      />
    );
  } else if (step.kind === "cloud") {
    body = <CloudConnect vaults={cloudVaults} preferred={vault} onBack={() => {
      setStep({ kind: "agent" });
    }} onDone={close} onBusy={setCloudBusy} headingRef={heading} headingId={stepId} />;
  } else if (step.kind === "why") {
    body = <SandboxWhy back={back(step.from)} headingRef={heading} headingId={stepId} />;
  } else if (vault !== null) {
    const waiting = targetName ?? `${AGENT_PREFIX}${name}`;
    // In a sandbox the vault is at its mount, not at the folder on this computer.
    const where = how === "sandbox" && mount !== null ? mount : folder;
    const hint = target === null ? t("connect.hint.other") : t(HINTS[target.hint], { target: target.name, folder: where });
    body = <LiveCheck agents={agents} vault={vault} agent={name} waiting={waiting} hint={hint} onDone={onClose} headingRef={heading} headingId={stepId} />;
  }

  return (
    <Dialog labelledBy={titleId} onClose={cloudBusy ? undefined : close} className="dialog--connect">
      <h2 id={titleId} className="dialog__title">
        {t("connect.title")}
      </h2>
      {body}
      {error !== null && <CoreErrorMessage error={error} />}
      {registerFailed !== null && (
        <p className="dialog__note dialog__note--error" role="alert">
          {t(registerFailed === "connected" ? "connect.registerFailed" : "connect.registerFailedSetup")}
        </p>
      )}
      {step.kind !== "check" && step.kind !== "cloud" && (
        <div className="dialog__actions connect__close">
          <button type="button" className="button" onClick={close}>
            {t("connect.cancel")}
          </button>
        </div>
      )}
    </Dialog>
  );
}
