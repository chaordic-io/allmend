// SPDX-License-Identifier: AGPL-3.0-or-later
// "Give this to an agent" and the Context section (R-3.6.85; decision
// 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links): what the dialog
// derives from the core's pack (R-3.10.34) without reading markdown. The pack says what each item
// is; these helpers name it for `exclude`, write the entry the task's `Context:` list keeps
// (R-3.1.72) and word its reason from the catalogue.
import type { AgentSummary, ContextEntry, ContextPack, ContextReason, SearchHit } from "../../core/types";
import type { AgentConnection } from "../../platform/agents";
import type { MessageKey } from "../../i18n/messages";
import { parseActor } from "../changes/describe";
import { agentKey } from "../agents/agents";

type T = (key: MessageKey, values?: Record<string, string | number | Date>) => string;
type List = (items: readonly string[]) => string;

/** What an item is, for keys, the core's `exclude` and the task's list. */
export type ContextItem = Pick<ContextEntry, "kind" | "path" | "id" | "heading" | "line" | "title" | "name"> & { readonly text?: string };

/**
 * What `exclude` names an item by (R-3.10.34): the name the core's pack gives
 * it, so the app never rebuilds the rule (a task by its id, or `path:line` without one; a section
 * by `path#heading`, else its path).
 */
export function contextName(item: ContextItem): string {
  return item.name;
}

/**
 * Whether an item of the pack is one of the task's attached cards rather than a line of its Context
 * section (R-3.6.39; decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list):
 * a file, or a note as a whole, from its `Context:` list; a heading of a note, a task and a text
 * stay in the section. The core's `TaskDetail.notes` follows the same rule.
 */
export function isAttachedCard(item: Pick<ContextEntry, "tier" | "kind" | "heading">): boolean {
  return item.tier === "attached" && (item.kind === "file" || item.kind === "note") && item.heading === null;
}

/** The key an item is listed once by in the dialog. */
export function itemKey(item: ContextItem): string {
  if (item.kind === "text") return `x:${item.path}:${String(item.line ?? 0)}`;
  if (item.kind === "task") return item.id === null ? `l:${item.path}:${String(item.line ?? 0)}` : `t:${item.id}`;
  if (item.kind === "change") return `c:${item.id ?? item.path}`;
  return `p:${item.path}#${item.heading ?? ""}`;
}

/**
 * The entry the task's `Context:` list gets for an item (R-3.1.72): a task as `[[@t-…]]`, a note
 * by its path without `.md` (`[[Plans/Budget 2027#Events]]`, which resolves by path first,
 * R-3.2.22), a file by its path, a text bullet as its text (how `remove` names it); null for what
 * has no stable link (a task without an `@id`, a change from history), which is then not written.
 */
export function contextLink(item: ContextItem): string | null {
  switch (item.kind) {
    case "text":
      return item.text ?? null;
    case "task":
      return item.id === null ? null : `[[@${item.id}]]`;
    case "note": {
      const target = item.path.replace(/\.md$/iu, "");
      return `[[${item.heading === null ? target : `${target}#${item.heading}`}]]`;
    }
    case "file":
      return `[[${item.path}]]`;
    case "change":
      return null;
  }
}

/**
 * The item of `candidates` an Attach pick names, by what it resolves to rather than its link's
 * text (a suggestion inserts a note by its title, the list writes it by its path): a task hit by
 * its `@id`, or by where it is (a task the pack lists from before it was given an id, R-3.6.21),
 * a heading hit by its note's path and the heading, a note hit by its path and no heading;
 * undefined when none does.
 */
export function pickedItem<I extends ContextItem>(hit: Pick<SearchHit, "kind" | "path" | "insert" | "task">, candidates: readonly I[]): I | undefined {
  const fold = (text: string) => text.trim().toLocaleLowerCase();
  const at = hit.task ?? null;
  return candidates.find((i) => {
    switch (hit.kind) {
      case "tasks":
        return i.kind === "task" && ((i.id !== null && `@${i.id}` === hit.insert) || (at !== null && i.path === at.path && i.line === at.line));
      case "headings":
        // A heading hit inserts `<note title>#<heading>`.
        return i.kind === "note" && i.path === hit.path && i.heading !== null && fold(hit.insert).endsWith(`#${fold(i.heading)}`);
      case "notes":
        return i.kind === "note" && i.path === hit.path && i.heading === null;
    }
  });
}

/** Why an item is in the pack, in the UI's language, its arguments (a project, the matched words) filled in. */
export function reasonText(t: T, list: List, reason: ContextReason): string {
  switch (reason.kind) {
    case "task":
      return t("give.reason.task");
    case "attached":
      if (reason.by === null) return t("give.reason.attached");
      if (reason.by === "app") return t("give.reason.attachedApp");
      // Mid-sentence, after "by": the actor as the catalogue words it there ("the command line", "der Kommandozeile").
      return t("give.reason.attachedBy", { who: t("give.reason.attachedBy.actor", parseActor(reason.by)) });
    case "blocker":
      return t("give.reason.blocker");
    case "blockerNote":
      return t("give.reason.blockerNote");
    case "linked":
      return t("give.reason.linked");
    case "linksHere":
      return t("give.reason.linksHere");
    case "projectOverview":
      return t("give.reason.projectOverview", { project: reason.project });
    case "projectDecision":
      return t("give.reason.projectDecision", { project: reason.project });
    case "projectOutcome":
      return t("give.reason.projectOutcome", { project: reason.project });
    case "parent":
      return t("give.reason.parent");
    case "sibling":
      return t("give.reason.sibling");
    case "waiting":
      return t("give.reason.waiting");
    case "readBySimilar":
      return t("give.reason.readBySimilar", { count: reason.tasks });
    case "matches":
      return t("give.reason.matches", { words: list(reason.words.map((word) => t("give.word", { word }))) });
    case "changed":
      return t("give.reason.changed");
    case "rules":
      return t("give.reason.rules");
  }
}

/**
 * The names of `items` as a pack read after Give wrote the task's list has them (R-3.10.34): a
 * task without an `@id` is named by its line, and the lines the list took push down the tasks
 * below it in the task's note, so such a task is found again by its note and title, the nearest
 * line at or below where it was; anything else keeps its name.
 */
export function namesAfterWrite(items: readonly ContextItem[], pack: Pick<ContextPack, "items">): string[] {
  const tasks = pack.items.filter((c) => c.kind === "task" && c.id === null);
  return items.map((item) => {
    if (item.kind !== "task" || item.id !== null) return contextName(item);
    const was = item.line ?? 0;
    const found = tasks
      .filter((c) => c.path === item.path && c.title === item.title && (c.line ?? 0) >= was)
      .sort((a, b) => (a.line ?? 0) - (b.line ?? 0))[0];
    return contextName(found ?? item);
  });
}

/** Names as the ready prompt lists them: each a JSON string, as vault-core's `quoted_list`. */
function quotedList(names: readonly string[]): string {
  return names.map((n) => JSON.stringify(n)).join(", ");
}

/**
 * `text` as one word for a POSIX shell, as vault-core's `shell_quote`: in single quotes, each
 * `'` written `'\''`, so the shell expands nothing in it.
 */
export function shellQuote(text: string): string {
  return `'${text.replace(/'/gu, `'\\''`)}'`;
}

/**
 * The CLI's equal of the prompt's `get_task_context` call (R-3.3.90, R-3.3.91), as vault-core's
 * `context_command`: `allmend context <id>` and `--exclude` for each item left out.
 */
export function contextCommand(id: string, exclude: readonly string[]): string {
  return [`allmend context ${id}`, ...exclude.map((e) => `--exclude ${shellQuote(e)}`)].join(" ");
}

/**
 * The ready prompt (R-3.3.91) in the UI's language, as vault-core's `work_on_task_prompt`
 * writes it in English: the task's id and title and the items the person removed as `exclude`,
 * again in the CLI fallback (review question app-ui-core#2); it tells the agent to open the
 * links it needs.
 */
export function readyPrompt(t: T, id: string, title: string, exclude: readonly string[]): string {
  const leaveOut = exclude.length === 0 ? "" : t("give.readyPromptExclude", { list: quotedList(exclude) });
  return t("give.readyPrompt", { id, title, exclude: leaveOut, cli: contextCommand(id, exclude) });
}

/** Whether a folder path is a Windows one (a drive letter or a share). */
function isWindowsPath(folder: string): boolean {
  return /^[A-Za-z]:[\\/]/u.test(folder) || folder.startsWith("\\\\");
}

/**
 * `text` inside double quotes for a POSIX shell: `\`, `"`, `$` and `` ` `` escaped with a
 * backslash, and each `!` (which interactive bash and zsh expand from history even in double
 * quotes) put in single quotes between the double-quoted parts, so the shell gives back exactly
 * `text`.
 */
export function quoteForShell(text: string): string {
  const escaped = text.replace(/[\\"$`]/gu, (c) => `\\${c}`).replace(/!/gu, `"'!'"`);
  return `"${escaped}"`;
}

/**
 * `text` inside single quotes for PowerShell (5.1 and 7): nothing is expanded there, and each
 * quote PowerShell reads as a single quote (`'` and the typographic ‘ ’ ‚ ‛) is doubled.
 */
export function quoteForPowerShell(text: string): string {
  return `'${text.replace(/['\u2018\u2019\u201A\u201B]/gu, (c) => c + c)}'`;
}

/** Claude Code's terminal line, and whether the person pastes the prompt into it once it runs. */
export interface ClaudeLine {
  readonly line: string;
  readonly pastePrompt: boolean;
}

/**
 * The terminal line for Claude Code (R-3.6.85): `cd "<vault folder>" && claude "<prompt>"`, its
 * `[prompt]` argument. For a Windows folder `Set-Location -LiteralPath '<folder>'; claude`
 * with no prompt on the line, which the person then pastes: Windows PowerShell 5.1 has no `&&`,
 * and through `claude.cmd` cmd.exe would read a `&` in a task title as a command (review
 * questions app-ui#3, delta1#2; assumed 2026-11-30, not confirmed).
 */
export function claudeLine(folder: string, prompt: string): ClaudeLine {
  if (isWindowsPath(folder)) return { line: `Set-Location -LiteralPath ${quoteForPowerShell(folder)}; claude`, pastePrompt: true };
  return { line: `cd ${quoteForShell(folder)} && claude ${quoteForShell(prompt)}`, pastePrompt: false };
}

/**
 * Whether an agent is Claude Code, so its terminal line is shown (R-3.6.85): a connection made
 * from this device for Claude Code under its name, its presence through the `claude-code`
 * client, or the name Claude Code's setup gives it (`claude`) when nothing else says what it is
 * (assumed 2026-11-30, not confirmed).
 */
export function isClaudeCode(agent: Pick<AgentSummary, "name" | "presence">, connections: readonly Pick<AgentConnection, "target" | "agent">[]): boolean {
  const key = agentKey(agent.name);
  const connected = connections.filter((c) => agentKey(c.agent) === key);
  if (connected.some((c) => c.target === "claude-code")) return true;
  const client = agent.presence?.client ?? null;
  if (client !== null) return /^claude[-_ ]?code$/iu.test(client);
  return connected.length === 0 && key === "claude";
}
