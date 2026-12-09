// SPDX-License-Identifier: AGPL-3.0-or-later
// Link chips in task titles (R-3.6.96; docs/proposals/friendlier-linking.md §3.7): a list asks the
// core once for the states of all its titles' links (one `linkStates` per vault in the list, each
// link resolved from the note its title is written in), never once per row, and again only for
// links that vault has not answered since its last change; its titles read them from here.
import { createContext, use, useMemo, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import { writesTo } from "../../core/sharedReads";
import type { LinkQuery, LinkState, NotePath, TaskRow, TitleMark, VaultId } from "../../core/types";
import { useVaultRevisions } from "../AppState";
import { linkKey } from "../editor/linkChips";
import { useLoad } from "../useLoad";
import { useKept } from "./stableRows";

/** The question for a title mark's link, or null for a tag. */
export function markQuery(from: NotePath, mark: TitleMark): LinkQuery | null {
  if (mark.kind !== "link" || mark.link === undefined) return null;
  return { ...mark.link, heading: mark.heading ?? null, from };
}

/** The key a title link's state is kept under: its vault, the note it is written in and what it names. */
export function titleLinkKey(vault: VaultId, from: NotePath, query: LinkQuery): string {
  return `${vault}\u0000${from}\u0000${linkKey(query)}`;
}

const States = createContext<ReadonlyMap<string, LinkState>>(new Map());

type Titled = Pick<TaskRow, "vault" | "path" | "title_marks">;

/** The questions for `rows`' title links, per vault, each once. */
export function titleQueries(rows: readonly Titled[]): ReadonlyMap<VaultId, ReadonlyMap<string, LinkQuery>> {
  const out = new Map<VaultId, Map<string, LinkQuery>>();
  for (const row of rows) {
    for (const mark of row.title_marks) {
      const query = markQuery(row.path, mark);
      if (query === null) continue;
      const vault = out.get(row.vault) ?? new Map<string, LinkQuery>();
      vault.set(titleLinkKey(row.vault, row.path, query), query);
      out.set(row.vault, vault);
    }
  }
  return out;
}

/**
 * The link states each vault answered, per core, at that vault's revision of what they read (its
 * notes and files): a list asks only for the links its vault has not answered since its last
 * change, so moving between Today, Upcoming and the Inbox asks again only for links not yet seen,
 * and a change in one vault asks again only that vault (R-3.6.154).
 */
export interface Answered {
  readonly revision: string;
  readonly states: Map<string, LinkState>;
}
const answeredBy = new WeakMap<object, Map<VaultId, Answered>>();
/** The most a vault's answers keep before they start again: a bound, never reached by a list's own links. */
const MOST_KEPT = 20_000;

/**
 * The states of `queries` (per vault, by key) from `ask`, each vault's taken from `answered`
 * while it is at `revisions`' revision there and asked for what it lacks: one call per vault, for
 * the links not yet answered at that revision, none when every one was.
 */
export async function linkStatesOf(
  queries: ReadonlyMap<VaultId, ReadonlyMap<string, LinkQuery>>,
  revisions: ReadonlyMap<VaultId, string>,
  answered: Map<VaultId, Answered>,
  ask: (vault: VaultId, from: NotePath, asked: readonly LinkQuery[]) => Promise<readonly LinkState[]>,
): Promise<Map<string, LinkState>> {
  const pairs = await Promise.all(
    [...queries].map(async ([vault, byKey]) => {
      const revision = revisions.get(vault) ?? "";
      let kept = answered.get(vault);
      if (kept?.revision !== revision || kept.states.size > MOST_KEPT) {
        kept = { revision, states: new Map() };
        answered.set(vault, kept);
      }
      const states = kept.states;
      const missing = [...byKey].filter(([key]) => !states.has(key));
      const first = missing[0];
      if (first !== undefined) {
        const answer = await ask(vault, first[1].from ?? ("" as NotePath), missing.map(([, query]) => query));
        missing.forEach(([key], i) => {
          // Without an answer the link is missing (as before), but not kept: it is asked again.
          const state = answer[i];
          if (state !== undefined) states.set(key, state);
        });
      }
      return [...byKey.keys()].map((key) => [key, states.get(key) ?? ({ kind: "missing" } as const)] as const);
    }),
  );
  return new Map<string, LinkState>(pairs.flat());
}

/** The states of `rows`' title links: one `linkStates` call per vault for those not yet answered (R-3.6.96, R-3.6.154). */
export function useTitleLinkStates(rows: readonly Titled[]): ReadonlyMap<string, LinkState> {
  const core = useCore();
  const queries = useMemo(() => titleQueries(rows), [rows]);
  // Each vault's own revision: a change in one vault asks again only for its links.
  const revisions = useVaultRevisions([...queries.keys()], "notes", "files");
  // Asked again only when the links asked about, or one of their vaults' revision, change.
  const signature = [...queries.values()].flatMap((m) => [...m.keys()]).join("\n");
  const states = useLoad(
    () => {
      let answered = answeredBy.get(core);
      if (answered === undefined) {
        answered = new Map();
        answeredBy.set(core, answered);
      }
      // The UI's revision moves with the changes it is told of; the writes count also moves with
      // those it is not (a note the editor saved), so a list opened after either asks again.
      const at = new Map([...queries.keys()].map((vault) => [vault, `${revisions.get(vault) ?? ""}\u0000${writesTo(core, vault)}`]));
      return linkStatesOf(queries, at, answered, (vault, from, asked) => core.linkStates(vault, from, asked));
    },
    // `queries` follows `signature`: the rows' other changes ask nothing (R-3.6.96).
    [core, signature, revisions],
  );
  // Without states (asking, or the core failed), chips show the links' own words: never an error in a title.
  const next = states.status === "ready" ? states.value : EMPTY;
  // R-3.6.154: an answer equal to the one shown is that one, so the titles that read it (every
  // row's) don't render again after a reload that changed none of them.
  return useKept(next, (shown, input) =>
    shown.size === input.size && [...input].every(([key, state]) => JSON.stringify(shown.get(key)) === JSON.stringify(state)) ? shown : input,
  );
}

const EMPTY: ReadonlyMap<string, LinkState> = new Map();

/** Gives the titles inside the states of their links. */
export function TitleLinkStates({ states, children }: { readonly states: ReadonlyMap<string, LinkState>; readonly children: ReactNode }) {
  return <States value={states}>{children}</States>;
}

/** The state of a title mark's link, if the list has it. */
export function useTitleLinkState(): (vault: VaultId, from: NotePath, mark: TitleMark) => LinkState | undefined {
  const states = use(States);
  return (vault, from, mark) => {
    const query = markQuery(from, mark);
    return query === null ? undefined : states.get(titleLinkKey(vault, from, query));
  };
}
