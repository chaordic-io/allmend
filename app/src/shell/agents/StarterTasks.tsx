// SPDX-License-Identifier: AGPL-3.0-or-later
// Starter tasks (R-3.6.86; docs/proposals/agents-in-the-app.md §3.3, §Q7): the empty Agents page
// offers three small tasks for an agent to try, in a project of their own. Nothing is written
// until the click: then the project and the three tasks, each assigned to the agent, titles in
// the UI's language.
import { useId, useState } from "react";
import { useCore } from "../../core/CoreProvider";
import { CoreError } from "../../core/errors";
import type { NotePath, Op, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { useReportError } from "../CoreErrorMessage";
import { useToast } from "../Toast";
import { agentHandle } from "./agents";

/** The agent the field starts with: the name Claude Code's setup gives it (assumed 2026-11-30, not confirmed). */
export const STARTER_AGENT = "claude";

/** The longest actor name, in UTF-8 bytes (vault-core history/actor.rs `MAX_NAME_BYTES`, R-3.3.41). */
const MAX_AGENT_NAME_BYTES = 128;

/**
 * A name `agent:<name>` takes as an assignee an agent can write as: an actor name as vault-core
 * takes one (history/actor.rs `valid_name`, R-3.3.41: non-empty, at most 128 UTF-8 bytes, no
 * whitespace or control character) that is also a token value `@assign(…)` can hold (R-3.1.13,
 * R-3.1.27: no backtick or `]]`, parentheses balanced).
 */
export function validAgentName(name: string): boolean {
  if (name === "" || new TextEncoder().encode(name).length > MAX_AGENT_NAME_BYTES) return false;
  if (/[\p{White_Space}\p{Cc}`]/u.test(name) || name.includes("]]")) return false;
  let depth = 0;
  for (const c of name) {
    if (c === "(") depth += 1;
    else if (c === ")") depth -= 1;
    if (depth < 0) return false;
  }
  return depth === 0;
}

/**
 * Writes the project and its three tasks (R-3.6.86) into `vault`: `create_project` at the vault's
 * root, then the tasks into its `index.md`. A project of that name already there (a second click)
 * gets the tasks again rather than a refusal.
 */
export async function addStarterTasks(core: ReturnType<typeof useCore>, vault: VaultSummary, project: string, titles: readonly string[], agent: string): Promise<void> {
  let index: NotePath | null;
  try {
    index = (await core.applyOps(vault.id, [{ kind: "create_project", name: project, folder: "" }])).created;
  } catch (raw: unknown) {
    if (!(raw instanceof CoreError) || raw.code !== "invalid") throw raw;
    index = (await core.listProjects({ kind: "vault", vault: vault.id })).find((p) => p.title === project)?.index ?? null;
    if (index === null) throw raw;
  }
  if (index === null) throw new CoreError("internal", "create_project made no index.md");
  const path = index;
  const ops: Op[] = titles.map((title) => ({ kind: "create_task", task: { title, tokens: [["assign", agentHandle(agent)]] }, target: { kind: "note", path, heading: null } }));
  await core.applyOps(vault.id, ops);
}

export function StarterTasks() {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const report = useReportError();
  const { target: vault, bump } = useAppState();
  const headingId = useId();
  const fieldId = useId();
  const errorId = useId();
  const [name, setName] = useState(STARTER_AGENT);
  const [invalid, setInvalid] = useState(false);
  const [busy, setBusy] = useState(false);
  if (vault === null) return null;
  const project = t("agentsPage.starter.project");
  const titles = [t("agentsPage.starter.task1"), t("agentsPage.starter.task2"), t("agentsPage.starter.task3")];
  return (
    <section className="starter" aria-labelledby={headingId}>
      <h2 id={headingId} className="starter__title">
        {t("agentsPage.starter.title")}
      </h2>
      <p className="starter__body">{t("agentsPage.starter.body", { project })}</p>
      <ul className="starter__tasks">
        {titles.map((title) => (
          <li key={title}>{title}</li>
        ))}
      </ul>
      <form
        className="starter__form"
        onSubmit={(event) => {
          event.preventDefault();
          const agent = name.trim();
          if (!validAgentName(agent)) {
            setInvalid(true);
            return;
          }
          setInvalid(false);
          setBusy(true);
          addStarterTasks(core, vault, project, titles, agent)
            .then(() => {
              bump();
              toast({ text: t("agentsPage.starter.added", { project }) });
            }, report)
            .finally(() => {
              setBusy(false);
            });
        }}
      >
        <label htmlFor={fieldId} className="starter__label">
          {t("agentsPage.starter.agent")}
        </label>
        <div className="starter__row">
          <span className="starter__prefix" aria-hidden="true">
            {agentHandle("")}
          </span>
          <input
            id={fieldId}
            type="text"
            className="outcome__input starter__input"
            autoComplete="off"
            spellCheck={false}
            value={name}
            aria-invalid={invalid}
            aria-describedby={invalid ? errorId : undefined}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
          <button type="submit" className="button button--primary" disabled={busy}>
            {t("agentsPage.starter.add")}
          </button>
        </div>
        {invalid && (
          <p id={errorId} className="dialog__note dialog__note--error">
            {t("agentsPage.starter.invalid")}
          </p>
        )}
      </form>
    </section>
  );
}
