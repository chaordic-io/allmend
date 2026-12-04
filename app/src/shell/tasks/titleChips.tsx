// SPDX-License-Identifier: AGPL-3.0-or-later
// Link chips in task titles (R-3.6.96; docs/proposals/friendlier-linking.md §3.7): a list asks the
// core once for the states of all its titles' links (one `linkStates` per vault in the list, each
// link resolved from the note its title is written in), never once per row, and again when the
// vault's revision changes; its titles read them from here.
import { createContext, use, useMemo, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { LinkQuery, LinkState, NotePath, TaskRow, TitleMark, VaultId } from "../../core/types";
import { useRevision } from "../AppState";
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

/** The states of `rows`' title links: one `linkStates` call per vault for all of them (R-3.6.96). */
export function useTitleLinkStates(rows: readonly Titled[]): ReadonlyMap<string, LinkState> {
  const core = useCore();
  const linksRev = useRevision("notes", "files");
  const queries = useMemo(() => titleQueries(rows), [rows]);
  // Asked again only when the links asked about, or the vault's revision, change.
  const signature = [...queries.values()].flatMap((m) => [...m.keys()]).join("\n");
  const states = useLoad(
    () =>
      Promise.all(
        [...queries].map(async ([vault, byKey]) => {
          const keys = [...byKey.keys()];
          const asked = [...byKey.values()];
          const first = asked[0];
          if (first === undefined) return [];
          const answer = await core.linkStates(vault, first.from ?? ("" as NotePath), asked);
          return keys.map((key, i) => [key, answer[i] ?? ({ kind: "missing" } as const)] as const);
        }),
      ).then((pairs) => new Map<string, LinkState>(pairs.flat())),
    // `queries` follows `signature`: the rows' other changes ask nothing (R-3.6.96).
    [core, signature, linksRev],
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
