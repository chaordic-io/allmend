// SPDX-License-Identifier: AGPL-3.0-or-later
// "Give this to an agent" (R-3.6.85; docs/proposals/agents-in-the-app.md §3.3, context-packs.md
// §3.6): pick an agent, see and shape the context it gets, then Give writes the assignment, the
// task's `@id` and its `Context:` list in one change (`set_context`), and shows the ready prompt
// (R-3.3.91) to paste into the agent, with Claude Code's terminal line.
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { AgentSummary, TaskRef, TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import { formatHash } from "../../routing/routes";
import { useAppState } from "../AppState";
import { CoreErrorMessage, useReportError } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { AgentMark } from "../agents/AgentMark";
import { agentHandle, groupAgents, shownAgentName, type AgentCard } from "../agents/agents";
import { useLoad } from "../useLoad";
import { ConnectDialog, Copyable } from "../views/ConnectDialog";
import { claudeLine, contextName, isClaudeCode, namesAfterWrite, readyPrompt, type ContextItem } from "./context";
import { ContextSection, contextEdit, promptItems, useContextChoice } from "./ContextSection";

interface Given {
  readonly agent: AgentCard;
  readonly id: string;
  readonly exclude: readonly string[];
  readonly claude: boolean;
}

/**
 * The ready prompt with Copy, Claude Code's terminal line (on Windows one that starts Claude Code
 * in the vault, the prompt then pasted), and the pointer for a sandboxed agent.
 */
function Ready({ given, title, folder }: { readonly given: Given; readonly title: string; readonly folder: string | null }) {
  const t = useT();
  const prompt = readyPrompt(t, given.id, title, given.exclude);
  const terminal = given.claude && folder !== null ? claudeLine(folder, prompt) : null;
  return (
    <div className="give__ready">
      <p role="status" className="give__given">
        {t("give.given", { name: shownAgentName(given.agent) })}
      </p>
      <Copyable label={t("give.prompt")} text={prompt} />
      {terminal !== null && <Copyable label={t(terminal.pastePrompt ? "give.terminalPaste" : "give.terminal")} text={terminal.line} />}
      <p className="dialog__note">
        {t("give.sandbox")} <a href={formatHash({ section: "settings" })}>{t("give.openSettings")}</a>
      </p>
    </div>
  );
}

/** The agents known in the task's vault (R-3.10.33), one per name, each with its mark; and "Connect an agent…". */
function AgentPicker({
  cards,
  chosen,
  onChoose,
  onConnect,
}: {
  readonly cards: readonly AgentCard[];
  readonly chosen: string | null;
  readonly onChoose: (name: string) => void;
  readonly onConnect: () => void;
}) {
  const t = useT();
  const headingId = useId();
  const name = useId();
  return (
    <section className="give__agents" aria-labelledby={headingId}>
      <h3 id={headingId} className="context__title">
        {t("give.agent")}
      </h3>
      {cards.length === 0 && <p className="dialog__note">{t("give.agentNone")}</p>}
      {cards.length > 0 && (
        <div role="radiogroup" aria-labelledby={headingId} className="give__agent-list">
          {cards.map((card) => (
            <label key={card.name} className="give__agent">
              <input
                type="radio"
                name={name}
                value={card.name}
                checked={chosen === card.name}
                onChange={() => {
                  onChoose(card.name);
                }}
              />
              <AgentMark name={shownAgentName(card)} color={card.color} decorative />
              <span className="give__agent-name">{shownAgentName(card)}</span>
              {card.label !== null && <code className="give__agent-handle">{agentHandle(card.name)}</code>}
            </label>
          ))}
        </div>
      )}
      <button type="button" className="button give__connect" onClick={onConnect}>
        {t("give.connect")}
      </button>
    </section>
  );
}

/** What both context dialogs share: the task, its context choice and the app's services. */
function useContextDialog(row: TaskRow) {
  const t = useT();
  const core = useCore();
  const { bump } = useAppState();
  const report = useReportError();
  const titleId = useId();
  const task: TaskRef = { vault: row.vault, path: row.path, line: row.line, id: row.id };
  const choice = useContextChoice(task);
  return { t, core, bump, report, titleId, task, choice };
}

/** The dialog, for the task `row`. */
export function GiveDialog({ row, onClose }: { readonly row: TaskRow; readonly onClose: () => void }) {
  const { t, core, bump, report, titleId, task, choice } = useContextDialog(row);
  const platform = usePlatform();
  const { vaults } = useAppState();
  const [tick, setTick] = useState(0);
  const [connecting, setConnecting] = useState(false);
  const agents = useLoad(() => core.listAgents({ kind: "vault", vault: row.vault }), [core, row.vault, tick]);
  const connections = useLoad(() => platform.agents?.connections() ?? Promise.resolve([]), [platform, tick]);
  const cards = agents.status === "ready" ? groupAgents(agents.value) : [];
  const [chosen, setChosen] = useState<string | null>(null);
  // One agent known: it is the choice already.
  const agent = cards.find((c) => c.name === chosen) ?? (cards.length === 1 ? cards[0] : undefined) ?? null;
  const [given, setGiven] = useState<Given | null>(null);
  const [busy, setBusy] = useState(false);
  const vault = vaults?.find((v) => v.id === row.vault) ?? null;
  const folder = vault?.location.kind === "folder" ? vault.location.path : null;

  const give = async () => {
    if (agent === null || choice.pack.status !== "ready") return;
    setBusy(true);
    try {
      const result = await core.applyOps(row.vault, [{ kind: "set_context", task, ...contextEdit(choice, choice.pack.value), assign: agentHandle(agent.name) }]);
      bump();
      // The core gave the task an `@id` in the same change when it had none.
      const id = result.task?.id ?? row.id ?? (await core.getTask(task)).task.id;
      // The core always gives a task Give assigns an `@id` (R-3.6.85), so this is a broken
      // invariant: said, never a silent stop.
      if (id === null) throw new CoreError("internal", "Give left the task without an @id");
      const entry: AgentSummary | undefined = agent.entries[0];
      // Named after the write: the list's lines may have moved a task without an @id in the
      // task's note down, so the pack is read again to find it (only then). Should that read
      // fail, the names from before stand; the write itself succeeded.
      const named = promptItems(choice);
      const moved = named.exclude.some((i) => i.kind === "task" && i.id === null && i.path === task.path);
      const after = moved ? await core.getTaskContext({ ...task, id }, {}).catch(() => null) : null;
      const name = (items: readonly ContextItem[]) => (after === null ? items.map(contextName) : namesAfterWrite(items, after));
      setGiven({
        agent,
        id,
        exclude: name(named.exclude),
        claude: entry !== undefined && isClaudeCode(entry, connections.status === "ready" ? connections.value : []),
      });
    } catch (raw: unknown) {
      report(raw);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Dialog labelledBy={titleId} onClose={onClose} className="dialog--give">
        <h2 id={titleId} className="dialog__title">
          {t("give.title", { title: row.title })}
        </h2>
        <div className="give__body">
          {given === null ? (
            <>
              {agents.status === "error" ? (
                <CoreErrorMessage error={agents.error} />
              ) : (
                <AgentPicker
                  cards={cards}
                  chosen={agent?.name ?? null}
                  onChoose={setChosen}
                  onConnect={() => {
                    if (platform.agents === undefined) {
                      // The web build connects from the desktop app: Settings says so (R-3.6.78).
                      onClose();
                      window.location.hash = formatHash({ section: "settings" });
                    } else setConnecting(true);
                  }}
                />
              )}
              <ContextSection task={task} choice={choice} />
            </>
          ) : (
            <Ready given={given} title={row.title} folder={folder} />
          )}
        </div>
        <div className="dialog__actions">
          {given === null ? (
            <>
              <button type="button" className="button" onClick={onClose}>
                {t("give.cancel")}
              </button>
              <button type="button" className="button button--primary" disabled={agent === null || choice.pack.status !== "ready" || busy} onClick={() => void give()}>
                {t("give.give")}
              </button>
            </>
          ) : (
            <button type="button" className="button button--primary" onClick={onClose}>
              {t("give.close")}
            </button>
          )}
        </div>
      </Dialog>
      {connecting && platform.agents !== undefined && (
        <ConnectDialog
          agents={platform.agents}
          onClose={() => {
            setConnecting(false);
            setTick((n) => n + 1);
          }}
          onConnected={() => {
            setTick((n) => n + 1);
          }}
        />
      )}
    </>
  );
}

/** "Edit context" (R-3.6.85): the Context section alone; Save writes the list without assigning anyone. */
export function EditContextDialog({ row, onClose }: { readonly row: TaskRow; readonly onClose: () => void }) {
  const { t, core, bump, report, titleId, task, choice } = useContextDialog(row);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    // Nothing changed: the list stays as written, notes on its bullets included.
    if (!choice.changed || choice.pack.status !== "ready") {
      onClose();
      return;
    }
    setBusy(true);
    try {
      await core.applyOps(row.vault, [{ kind: "set_context", task, ...contextEdit(choice, choice.pack.value) }]);
      bump();
      onClose();
    } catch (raw: unknown) {
      report(raw);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--give">
      <h2 id={titleId} className="dialog__title">
        {t("give.editTitle", { title: row.title })}
      </h2>
      <div className="give__body">
        <ContextSection task={task} choice={choice} />
      </div>
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onClose}>
          {t("give.cancel")}
        </button>
        <button type="button" className="button button--primary" disabled={busy || choice.pack.status !== "ready"} onClick={() => void save()}>
          {t("give.save")}
        </button>
      </div>
    </Dialog>
  );
}
