// SPDX-License-Identifier: AGPL-3.0-or-later
import { createContext, use, useCallback, useMemo, useState, type ReactNode } from "react";
import type { CoreError } from "../core/errors";
import { usePane } from "./layout/pane";
import type { RecentVault, VaultId, VaultScope, VaultSummary, WeekdayName } from "../core/types";

/** Every open vault. */
export const ALL_VAULTS: VaultScope = { kind: "all" };

/**
 * What a load can read, so that it reloads only for a change of what it reads (R-3.6.154;
 * docs/decisions/2026-12-04-loads-reload-only-for-the-changes-they-read.md):
 * - `history`: the vault's history (every change adds to it);
 * - `notes`: the text of notes: tasks, links, callouts, a note's own text;
 * - `files`: which files there are and where (the notes tree, a file's page);
 * - `projects`: the projects (a folder's `index.md`, or files that came, went or moved);
 * - `settings`: the vault's own files under `.allmend/` (its settings, its members).
 */
export type Topic = "history" | "notes" | "files" | "projects" | "settings";
export const TOPICS: readonly Topic[] = ["history", "notes", "files", "projects", "settings"];

/** What changed, as far as the one who changed it knows. Nothing said: anything may have. */
export interface VaultChange {
  /** The vault it changed; none said: any open vault may have changed. */
  readonly vault?: VaultId;
  /** The vault paths written. */
  readonly paths?: readonly string[];
  /** Whether a file came, went or moved (not only its text changed). */
  readonly files?: boolean;
}

/** The topics a change touches; unknown, every one. */
export function topicsOf(change: VaultChange | undefined): ReadonlySet<Topic> {
  const paths = change?.paths;
  if (change === undefined || paths === undefined || paths.some((p) => p.startsWith(".allmend/"))) return new Set(TOPICS);
  const topics = new Set<Topic>(["history", "notes"]);
  if (change.files === true) {
    topics.add("files");
    topics.add("projects");
  }
  // A project is a folder whose index.md says so (R-3.1.36): any index note may change one.
  if (paths.some((p) => /(^|\/)index\.md$/i.test(p))) topics.add("projects");
  return topics;
}

/** Each topic's counter. */
export type TopicCounts = Readonly<Record<Topic, number>>;

const NO_COUNTS: TopicCounts = { history: 0, notes: 0, files: 0, projects: 0, settings: 0 };

/**
 * The counters of every change so far (R-3.6.154): the app-wide revision, each topic's own (moved
 * by every change), and, for a load that reads one vault only, the changes that named no vault
 * (`everywhere`, any vault may have changed) apart from each vault's own (`byVault`), so a change
 * in one vault never reloads what another vault's lists read.
 */
export interface Changes {
  readonly revision: number;
  readonly topics: TopicCounts;
  readonly everywhere: TopicCounts;
  readonly byVault: Readonly<Record<VaultId, TopicCounts>>;
}

export const NO_CHANGES: Changes = { revision: 0, topics: NO_COUNTS, everywhere: NO_COUNTS, byVault: {} };

const counted = (counts: TopicCounts, touched: ReadonlySet<Topic>): TopicCounts =>
  Object.fromEntries(TOPICS.map((t) => [t, counts[t] + (touched.has(t) ? 1 : 0)])) as Record<Topic, number>;

/** `changes` after `change`: every counter of a topic it touched moves, in its vault's or everywhere's. */
export function afterChange(changes: Changes, change: VaultChange | undefined): Changes {
  const touched = topicsOf(change);
  const vault = change?.vault;
  return {
    revision: changes.revision + 1,
    topics: counted(changes.topics, touched),
    everywhere: vault === undefined ? counted(changes.everywhere, touched) : changes.everywhere,
    byVault: vault === undefined ? changes.byVault : { ...changes.byVault, [vault]: counted(changes.byVault[vault] ?? NO_COUNTS, touched) },
  };
}

/** What every view shares: the mounted vaults and a revision that changes with the vault. */
export interface AppState {
  /** Null until the core has answered. */
  readonly vaults: readonly VaultSummary[] | null;
  /** The first mounted vault: what a route without a vault names. */
  readonly vault: VaultSummary | null;
  /**
   * The vault new things are written to (quick capture, New project, new procedures, notes from a
   * template, today's note): the chosen one, else the first mounted one (R-3.6.149, review
   * question app-ui#3, assumed 2026-12-07). One value, so no action drifts to another vault.
   */
  readonly target: VaultSummary | null;
  /** Every open vault: what the counts that call for attention (conflicts, agents, changes) and the pickers span. */
  readonly scope: VaultScope;
  /**
   * The vault chosen in the vault menu (R-3.6.149, assumed 2026-12-07): kept from place to place
   * and on this device; null for "All vaults", and while one vault is open.
   */
  readonly chosen: VaultSummary | null;
  /** What the built-in task views, the projects and views lists and the Notes tab show: the chosen vault, or every open vault. */
  readonly shown: VaultScope;
  /** Chooses a vault in the vault menu, or "All vaults" (null). */
  readonly choose: (id: VaultId | null) => void;
  /** Changes whenever the core reports a change, or this app made one. */
  readonly revision: number;
  /** Each topic's own revision: it changes only with a change that touches the topic. */
  readonly topics?: TopicCounts;
  /** The changes per vault (`Changes`), for the loads that read one vault; absent in a test's own state. */
  readonly changes?: Changes;
  /** Says the vault changed; with what changed, only the loads that read it load again. */
  readonly bump: (change?: VaultChange) => void;
  readonly vaultError: CoreError | null;
  readonly openFolder: () => Promise<void>;
  /** Opens (or starts) the vault kept in the browser's own storage. */
  readonly openBrowserVault: () => Promise<void>;
  readonly closeVault: (vault: VaultSummary) => Promise<void>;
  /** Remembered folders that couldn't be reached at start: not open, still remembered (R-3.6.33). */
  readonly unavailable: readonly string[];
  /** Tries an unavailable folder again; it opens once it can be reached. */
  readonly retryVault: (folder: string) => Promise<void>;
  /** Closes an unavailable folder: it is no longer remembered. */
  readonly forgetVault: (folder: string) => Promise<void>;
  /** The vaults closed on this device, newest first (R-3.6.149); none on the web. */
  readonly recent: readonly RecentVault[];
  /** Opens a recent vault; one that can't be reached is said so and never made a vault. */
  readonly openRecent: (folder: string) => Promise<void>;
  /** Empties "Open recent". */
  readonly clearRecent: () => Promise<void>;
  /** Reads the recent vaults again, with whether each can be reached now (the menu opening). */
  readonly refreshRecent: () => void;
  /**
   * A picked plain folder waiting for the user to say it becomes a vault (R-3.6.149), with what
   * the question names it; null when nothing is asked.
   */
  readonly makeVault: MakeVault | null;
  /**
   * A vault the shell opened by itself (Open from server, R-3.4.34): read from the core's list
   * and brought into view as any vault opened. Absent in a test's own state.
   */
  readonly vaultOpened?: (id: VaultId) => Promise<void>;
  /**
   * An open vault the shell changed (an Upload under a name typed renames it, R-3.4.34): read
   * again from the core's list, staying where the user is. Absent in a test's own state.
   */
  readonly vaultUpdated?: (id: VaultId) => Promise<void>;
}

/**
 * The question before a plain folder becomes a vault: its name, and the two answers; making it one
 * says whether it gets the starter templates (R-3.6.149).
 */
export interface MakeVault {
  readonly name: string;
  readonly confirm: (starters: boolean) => void;
  readonly cancel: () => void;
}

const Context = createContext<AppState | null>(null);

export function AppStateProvider({ value, children }: { readonly value: AppState; readonly children: ReactNode }) {
  return <Context value={value}>{children}</Context>;
}

export function useAppState(): AppState {
  const state = use(Context);
  if (state === null) throw new Error("useAppState outside AppStateProvider");
  return state;
}

/**
 * `now`, a revision, as a load reads it: in a tab kept drawn but hidden (R-3.6.109) it holds
 * still, so the hidden page loads nothing, and catches up once the tab is shown again
 * (R-3.6.154).
 */
function useHeld(now: string): string {
  const { shown } = usePane();
  const [held, setHeld] = useState(now);
  if (shown && held !== now) setHeld(now);
  return shown ? now : held;
}

/**
 * The revision of what a load reads, for its dependencies in place of the app-wide `revision`:
 * it changes only with a change that touches one of `topics` (R-3.6.154). Without per-topic
 * revisions (a test's own app state), the app-wide one. Held while its tab is hidden.
 */
export function useRevision(...topics: readonly Topic[]): string {
  return useHeld(revisionOf(useAppState(), ...topics));
}

/**
 * `useRevision` for a load over `scope`: over one vault, it changes only with a change of that
 * vault (or one that named no vault), so a change in another vault reloads nothing it shows.
 */
export function useScopedRevision(scope: VaultScope, ...topics: readonly Topic[]): string {
  return useHeld(scopedRevisionOf(useAppState(), scope, ...topics));
}

/**
 * `useRevision` for a load made of one read per vault (`vaults`), each read again on its own:
 * each vault's revision of `topics` (`vaultRevisionOf`), held while the tab is hidden.
 */
export function useVaultRevisions(vaults: readonly VaultId[], ...topics: readonly Topic[]): ReadonlyMap<VaultId, string> {
  const state = useAppState();
  // One string (held as one): the pairs [id, revision] as JSON, since a desktop vault's id is its
  // folder's path, which may hold any character.
  const held = useHeld(JSON.stringify(vaults.map((vault) => [vault, vaultRevisionOf(state, vault, ...topics)])));
  return useMemo(() => new Map(JSON.parse(held) as [VaultId, string][]), [held]);
}

/** `useRevision` for an app state at hand (the shell, which makes the state it provides). */
export function revisionOf(state: Pick<AppState, "revision" | "topics">, ...topics: readonly Topic[]): string {
  const at = state.topics;
  if (at === undefined) return String(state.revision);
  return topics.map((topic) => String(at[topic])).join(".");
}

/**
 * The revision of what vault `vault` holds of `topics`: it moves with each change of that vault,
 * or of no vault said, that touches one of them. Without per-vault counters (a test's own app
 * state), `revisionOf`.
 */
export function vaultRevisionOf(state: Pick<AppState, "revision" | "topics" | "changes">, vault: VaultId, ...topics: readonly Topic[]): string {
  const changes = state.changes;
  if (changes === undefined) return revisionOf(state, ...topics);
  const own = changes.byVault[vault] ?? NO_COUNTS;
  return topics.map((topic) => `${String(changes.everywhere[topic])}:${String(own[topic])}`).join(".");
}

/** `revisionOf` for a load over `scope`: one vault's own (`vaultRevisionOf`), or every vault's. */
export function scopedRevisionOf(state: Pick<AppState, "revision" | "topics" | "changes">, scope: VaultScope, ...topics: readonly Topic[]): string {
  return scope.kind === "vault" ? vaultRevisionOf(state, scope.vault, ...topics) : revisionOf(state, ...topics);
}

/**
 * What a route to something in vault `id` carries: the vault, while several vaults are open, so
 * a note of the second vault never opens in the first (one open vault is never ambiguous, and its
 * routes stay as they were).
 */
export function useInVault(): (id: string) => { readonly vault?: string } {
  const { vaults } = useAppState();
  const several = (vaults?.length ?? 0) > 1;
  // The same function while that holds, so the openers built on it keep theirs.
  return useCallback((id: string) => (several ? { vault: id } : {}), [several]);
}

/**
 * The first day of the week in vault `id`'s date pickers (or the vault new things go to): its
 * `week_start` (R-3.3.4); Monday (the config's default) while no vault is open.
 */
export function useWeekStart(id?: string): WeekdayName {
  const { vault, vaults } = useAppState();
  const found = id === undefined ? vault : (vaults?.find((v) => v.id === id) ?? vault);
  return found?.week_start ?? "monday";
}
