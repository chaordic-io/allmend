// SPDX-License-Identifier: AGPL-3.0-or-later
// The Agents page's cards (R-3.6.82, R-3.10.33): the core lists each agent once per vault it is
// known in; the page shows one card per name, its sections from every vault in the scope.
import type { AgentColor, AgentPresence, AgentSummary, TaskRow, VaultId, WaitingDecision } from "../../core/types";
import { GLYPHS } from "../format";

/**
 * An agent's name with its case folded as vault-core folds it for claims and the Agents page
 * (NFC, each character's lower case, NFC again; review question vault-core-session#2, assumed
 * 2026-11-30, not confirmed): `Claude` and `claude` are one agent.
 */
export function agentKey(name: string): string {
  return Array.from(name.normalize("NFC"), (c) => c.toLowerCase())
    .join("")
    .normalize("NFC");
}

/** The handle tasks are assigned to (`agent:claude`); not text in any language. */
export function agentHandle(name: string): string {
  return `agent:${name}`;
}

/** One agent across the scope's vaults. */
export interface AgentCard {
  readonly name: string;
  /** Its display name, from the first vault that sets one. */
  readonly label: string | null;
  /** Its colour, from the first vault that sets one, else the core's generated one. */
  readonly color: AgentColor;
  /** Each vault's entry, in the order the core gave them. */
  readonly entries: readonly AgentSummary[];
  /** The newest presence on this device. */
  readonly presence: AgentPresence | null;
  /** The newest change by it. */
  readonly lastChange: string | null;
  readonly working: readonly TaskRow[];
  readonly stale: readonly TaskRow[];
  readonly waiting: readonly WaitingDecision[];
  readonly assigned: readonly TaskRow[];
  readonly counts: AgentSummary["counts"];
}

const time = (at: string | null | undefined): number => {
  const ms = at === null || at === undefined ? Number.NaN : Date.parse(at);
  return Number.isNaN(ms) ? Number.NEGATIVE_INFINITY : ms;
};

const newest = <T>(items: readonly T[], at: (item: T) => string | null | undefined): T | null =>
  items.reduce<T | null>((best, item) => (best === null || time(at(item)) > time(at(best)) ? item : best), null);

/** When the card's agent was last active: its newest presence or change. */
export function activeAt(card: Pick<AgentCard, "presence" | "lastChange">): number {
  return Math.max(time(card.presence?.last_seen), time(card.lastChange));
}

/**
 * One card per agent name, its case folded ({@link agentKey}), spelled as the first vault whose
 * `config.toml` has it spells it, else as the first vault does; the most recently active first,
 * then by name (as the core orders each vault's).
 */
export function groupAgents(list: readonly AgentSummary[]): AgentCard[] {
  const byName = new Map<string, AgentSummary[]>();
  for (const entry of list) {
    const key = agentKey(entry.name);
    byName.set(key, [...(byName.get(key) ?? []), entry]);
  }
  const cards = [...byName.values()].map((entries): AgentCard => {
    const first = entries[0];
    if (first === undefined) throw new Error("a group always has an entry");
    const name = (entries.find((e) => e.configured) ?? first).name;
    const presence = newest(
      entries.flatMap((e) => (e.presence === null ? [] : [e.presence])),
      (p) => p.last_seen,
    );
    return {
      name,
      label: entries.find((e) => e.label !== null)?.label ?? null,
      color: (entries.find((e) => e.color_set) ?? first).color,
      entries,
      presence,
      lastChange: newest(entries, (e) => e.last_change)?.last_change ?? null,
      working: entries.flatMap((e) => e.working),
      stale: entries.flatMap((e) => e.stale),
      waiting: entries.flatMap((e) => e.waiting),
      assigned: entries.flatMap((e) => e.assigned),
      counts: {
        working: sum(entries, (e) => e.counts.working),
        stale: sum(entries, (e) => e.counts.stale),
        waiting: sum(entries, (e) => e.counts.waiting),
        assigned: sum(entries, (e) => e.counts.assigned),
      },
    };
  });
  return cards.sort((a, b) => activeAt(b) - activeAt(a) || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

function sum<T>(items: readonly T[], f: (item: T) => number): number {
  return items.reduce((total, item) => total + f(item), 0);
}

/** How many decisions wait on a person, each once however many agents' tasks it holds up (the sidebar's badge, R-3.6.82). */
export function waitingDecisions(list: readonly AgentSummary[]): number {
  return new Set(list.flatMap((a) => a.waiting.map((w) => `${w.decision.vault}\n${w.decision.path}\n${String(w.decision.line)}`))).size;
}

/** The name an agent is shown by: its display name, else its own. */
export function shownAgentName(agent: { readonly name: string; readonly label: string | null }): string {
  return agent.label ?? agent.name;
}

/** An agent as marks elsewhere show it: its card's name, colour and display name. */
export interface AgentIdentity {
  readonly name: string;
  readonly color: AgentColor;
  readonly label: string | null;
}

/** Each agent's identity by its folded name ({@link agentKey}), for marks shown elsewhere (the Changes feed, a note's "edited by"). */
export function colorsByName(list: readonly AgentSummary[]): ReadonlyMap<string, AgentIdentity> {
  return new Map(groupAgents(list).map((card) => [agentKey(card.name), { name: card.name, color: card.color, label: card.label }]));
}

/**
 * An agent named in `vault` (an actor's `agent:<name>`) as marks show it: as that vault names it,
 * else as the cards do (the scope's list); undefined for an agent on no list.
 */
export function agentIn(list: readonly AgentSummary[], vault: VaultId, name: string): AgentIdentity | undefined {
  return colorsByName(list.filter((a) => a.vault === vault)).get(agentKey(name)) ?? colorsByName(list).get(agentKey(name));
}

/** One "One agent" option of the Changes feed (R-3.6.83): the handle it filters by and the text it shows. */
export interface AgentOption {
  readonly name: string;
  readonly text: string;
}

/**
 * The Changes feed's "One agent" options (R-3.6.83, review question app-ui-editor#5, assumed
 * 2026-11-30, not confirmed): each agent by its shown text, with its handle after it, as the
 * Agents page shows a handle a display name hides (R-3.6.82), only when that text is another
 * option's too (equal under the locale's collation, letter case ignored); sorted by the text
 * with the locale's collation, equal texts by name.
 */
export function agentOptions(agents: readonly { readonly name: string; readonly text: string }[], locale: string): AgentOption[] {
  const same = new Intl.Collator(locale, { sensitivity: "accent" });
  const order = new Intl.Collator(locale);
  return agents
    .map((agent, i) =>
      agents.some((other, j) => j !== i && same.compare(other.text, agent.text) === 0)
        ? { name: agent.name, text: [agent.text, agentHandle(agent.name)].join(GLYPHS.separator) }
        : { name: agent.name, text: agent.text },
    )
    .sort((a, b) => order.compare(a.text, b.text) || order.compare(a.name, b.name));
}
