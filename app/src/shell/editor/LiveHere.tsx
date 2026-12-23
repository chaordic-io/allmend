// SPDX-License-Identifier: AGPL-3.0-or-later
// Who else has a note open (R-3.6.176, R-3.6.178; docs/proposals/app-sync.md §3.15, §Q15 (a)):
// under the note's title, the names of the others with it open and whether the note is being
// edited live with them; in the notes tree, a mark on each note someone else has open. Members of
// the vault see it; a person who turned sharing their presence off is never in it.
import { useSyncExternalStore } from "react";
import { useIntl } from "react-intl";
import type { LiveApi, LivePresence } from "../../core/live";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { usePlatform } from "../../platform/PlatformProvider";
import type { LiveState } from "./liveSession";

const NOBODY: readonly LivePresence[] = [];

/** The others with a note of `vault` open, as the live hub last heard; none without live co-editing. */
export function useLivePresence(vault: VaultId): readonly LivePresence[] {
  const live: LiveApi | undefined = usePlatform().live;
  return useSyncExternalStore(
    (listener) => live?.subscribe(listener) ?? (() => undefined),
    () => live?.open(vault) ?? NOBODY,
  );
}

/** Each person once, by name (`someone` when the member list doesn't name them yet). */
export function namesOf(people: readonly LivePresence[], someone: string): string[] {
  const names: string[] = [];
  const seen = new Set<string>();
  for (const p of people) {
    if (seen.has(p.actor)) continue;
    seen.add(p.actor);
    names.push(p.name ?? someone);
  }
  return names;
}

/** Where a list of people stands in its sentence: the words for those unnamed follow it (German declines them). */
type Case = "subject" | "with" | "by";

/** The people as a sentence names them: those the member list names, and how many more it doesn't. */
function who(people: readonly LivePresence[]): { readonly named: string[]; readonly unnamed: number; readonly count: number } {
  const named = namesOf(
    people.filter((p) => p.name !== null),
    "",
  );
  const unnamed = new Set(people.filter((p) => p.name === null && !people.some((q) => q.actor === p.actor && q.name !== null)).map((p) => p.actor)).size;
  return { named, unnamed, count: named.length + unnamed };
}

/**
 * The people in the language's own list form: the named, then those the member list doesn't name
 * yet as one item ("someone else", "2 others") worded for where the list stands (`grammaticalCase`).
 */
function useListOf(): (people: ReturnType<typeof who>, grammaticalCase: Case) => string {
  const t = useT();
  const intl = useIntl();
  return ({ named, unnamed }, grammaticalCase) => {
    const items = unnamed === 0 ? named : [...named, t("live.others", { count: unnamed, case: grammaticalCase })];
    return intl.formatList(items, { type: "conjunction" });
  };
}

/** The line under a note's title: who else has it open, or who it is edited live with. */
export function LiveHere({ vault, path, state }: { readonly vault: VaultId; readonly path: NotePath; readonly state: LiveState }) {
  const t = useT();
  const listOf = useListOf();
  const open = useLivePresence(vault).filter((p) => p.note === path);
  const people = state.kind === "off" ? open : state.with;
  if (people.length === 0) return null;
  const them = who(people);
  let text: string;
  if (state.kind === "off") {
    // Nobody named starts the sentence: its own words, capitalised as a sentence starts.
    text = them.named.length === 0 ? t("live.hereOthers", { count: them.unnamed }) : t("live.here", { names: listOf(them, "subject"), count: them.count });
  } else if (state.kind === "joining") {
    text = t("live.joining", { names: listOf(them, "with") });
  } else {
    // Who else has it open without editing (a viewer) is still named (assumed 2026-12-22, not
    // confirmed: docs/assumptions/app-sync.md).
    const inSession = new Set(state.with.map((p) => p.actor));
    const watching = who(open.filter((p) => !inSession.has(p.actor)));
    text =
      watching.count === 0
        ? t("live.together", { names: listOf(them, "with") })
        : t("live.togetherAlsoOpen", { names: listOf(them, "with"), viewers: listOf(watching, "subject"), count: watching.count });
  }
  return (
    <p className={state.kind === "live" ? "note__live note__live--on" : "note__live"} role="status">
      <span className="note__live-dot" aria-hidden="true" />
      {text}
    </p>
  );
}

/**
 * The tree's mark on a note others have open (R-3.6.178), `people` those with it open. Its words
 * describe the row (by `id`) rather than name it: the row is still named by the note.
 */
export function LiveMark({ people, id }: { readonly people: readonly LivePresence[]; readonly id: string }) {
  const t = useT();
  const listOf = useListOf();
  if (people.length === 0) return null;
  const label = t("live.treeOpen", { names: listOf(who(people), "by") });
  return (
    <span className="tree__live" title={label} aria-hidden="true">
      <span id={id} className="visually-hidden">
        {label}
      </span>
    </span>
  );
}
