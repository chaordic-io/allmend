// SPDX-License-Identifier: AGPL-3.0-or-later
// One answer for the same question asked twice at once (R-3.6.154): after a change, several parts
// of the screen ask the core the same thing in the same moment (the sidebar's, the notes tree's
// and the page's project lists; a list's people and its "Assigned to" names), and each used to
// make the core answer again. A read asked while the same read (method and arguments) is still
// being answered gets that answer.
//
// Never an answer from before a change: every call that is not a read (a write, an undo, a vault
// opened) starts a new generation when it is made and again when it is done, and so does every
// event the core sends (a file changed outside the app); a read joins only a read of its own
// generation. The reads that do not depend on the clock (KEPT: the project, view and people
// lists, the notes tree, …) are also kept once answered, until the next generation; the others
// are shared while in flight only, except a task's details (KEPT_BRIEFLY), which are kept for 10 s
// and never past the next generation, so a getTask within 10 s of another may not see the clock
// move (a claim gone stale) (R-3.6.154;
// docs/decisions/2026-12-04-loads-reload-only-for-the-changes-they-read.md, "Kept lists").
import type { CoreApi } from "./api";
import type { VaultId, VaultScope } from "./types";

/** The core's reads that the screen asks for in several places at once. */
export const SHARED_READS = [
  "queryTasks",
  "listProjects",
  "listViews",
  "listAssignees",
  "listAgents",
  "people",
  "peopleFile",
  "backlinks",
  "graph",
  "linkStates",
  "bookmarks",
  "templates",
  "procedures",
  "offeredProcedures",
  "history",
  "historyUnreviewedCount",
  "listConflicts",
  "syncConflicts",
  "listFolders",
  "stats",
  "noteHealth",
  "getTask",
] as const satisfies readonly (keyof CoreApi)[];

const READS: ReadonlySet<string> = new Set(SHARED_READS);

/**
 * The reads whose answers are also kept until the next change, not only shared in flight: a
 * list's "Assigned to" names and people, the project and view lists, the notes tree: asked again
 * by every list or page that opens, and the same until something changes. None depends on the
 * clock (today, overdue), which changes with no change to the vault.
 */
const KEPT: ReadonlySet<string> = new Set<keyof CoreApi>([
  "listProjects",
  "listViews",
  "listAssignees",
  "people",
  "peopleFile",
  "bookmarks",
  "templates",
  "procedures",
  "offeredProcedures",
  "listFolders",
]);

/**
 * Reads kept briefly as well (ms), until the next change at the latest: a task's details, which
 * a pointer resting on a row's details action asks for ahead (R-3.6.154), so the panel opened a
 * moment later has them at once. Only briefly: a held task's "stale" chip follows the clock.
 */
const KEPT_BRIEFLY: ReadonlyMap<string, number> = new Map<keyof CoreApi, number>([["getTask", 10_000]]);

/**
 * Reads that are not shared but change nothing either, so they start no new generation (the
 * editor parses on every key). The vault lists are not among them: a vault mounted meanwhile
 * (one the app was started with) shows in them, and is a change.
 */
const NEUTRAL: ReadonlySet<string> = new Set<keyof CoreApi>([
  "folderKind",
  "getTaskContext",
  "listNotes",
  "readNote",
  "parseNote",
  "procedureCheck",
  "editProcedure",
  "editTable",
  "newTable",
  "resolveLink",
  "linkFor",
  "linkPreview",
  "embed",
  "templateText",
  "previewRun",
  "suggest",
  "search",
  "searchStatus",
  "readFile",
  "listAttachments",
  "fileInfo",
  "capturePreview",
  "titleProject",
  "captureDateOrder",
  "contextText",
  "noteVersions",
  "readVersion",
  "deletedNotes",
  "syncNotice",
  "syncStatus",
  "agentActivity",
  "agentReads",
  "readsEnabled",
  "defaultPersonHandle",
]);

/** One sharing core per core: what keys its own memory by the core (a grammar's date order) finds it again. */
const shared = new WeakMap<CoreApi, CoreApi>();

/** Per sharing core, the count of writes to a vault (`writesTo`). */
const writeCounts = new WeakMap<CoreApi, (vault: VaultId) => string>();

/**
 * How far the writes made through the sharing core `core` to vault `vault` have come: it moves
 * with every call that is not a read (when it is made and when it is done) naming that vault, or
 * naming none (a call over every vault, a vault opened), also one that tells the UI of no change
 * (a note saved by the editor). "" for a core that is not a sharing one. What keeps answers per
 * vault past a list's life (a list's title link states) keys them by this as well as by the UI's
 * revision (R-3.6.154).
 */
export function writesTo(core: CoreApi, vault: VaultId): string {
  return writeCounts.get(core)?.(vault) ?? "";
}

/** A core method's first parameter (undefined for one that takes none). */
type FirstArg<K extends keyof CoreApi> = CoreApi[K] extends (...args: infer A) => unknown ? (A extends [infer F, ...unknown[]] ? F : undefined) : never;

/** The methods whose first argument names a vault: a vault id, a scope, a task or a request carrying `vault`. */
type NamingVault = { [K in keyof CoreApi]: FirstArg<K> extends VaultId | VaultScope | { readonly vault: VaultId } ? K : never }[keyof CoreApi];

/**
 * The methods whose first argument is not a vault (a folder, a note's text, a locale) or that
 * take none: a call to one names no vault, so it moves every vault's count, and its argument is
 * never kept as a vault's key (a note's whole text would be). Exhaustive by type: a new method
 * whose first parameter is not a vault fails to compile until it is listed here.
 */
const NAMING_NO_VAULT: ReadonlySet<string> = new Set(
  Object.keys({
    listVaults: true,
    openVault: true,
    listUnavailableVaults: true,
    retryVault: true,
    forgetVault: true,
    folderKind: true,
    listRecentVaults: true,
    openRecentVault: true,
    clearRecentVaults: true,
    parseNote: true,
    procedureCheck: true,
    editProcedure: true,
    editTable: true,
    newTable: true,
    capturePreview: true,
    captureDateOrder: true,
    contextText: true,
    syncStatus: true,
    subscribe: true,
  } satisfies Record<Exclude<keyof CoreApi, NamingVault>, true>),
);

/** The vault a call's first argument names (a vault id, a task, a scope over one vault), or null. */
function vaultNamed(method: string, first: unknown): string | null {
  if (NAMING_NO_VAULT.has(method)) return null;
  if (typeof first === "string") return first;
  if (typeof first === "object" && first !== null && "vault" in first && typeof first.vault === "string") return first.vault;
  return null;
}

/**
 * `core`, with the reads above shared while in flight, the KEPT ones also kept until the next
 * generation, and the KEPT_BRIEFLY ones (a task's details) kept for their time, never past the
 * next generation; the same object for the same core.
 */
export function shareReads(core: CoreApi): CoreApi {
  let made = shared.get(core);
  if (made === undefined) {
    const writes = new Map<string, number>();
    let everywhere = 0;
    const wrote = (vault: string | null) => {
      if (vault === null) everywhere += 1;
      else writes.set(vault, (writes.get(vault) ?? 0) + 1);
    };
    made = makeShared(core, wrote);
    shared.set(core, made);
    writeCounts.set(made, (vault) => `${String(everywhere)}:${String(writes.get(vault) ?? 0)}`);
  }
  return made;
}

function makeShared(core: CoreApi, wrote: (vault: string | null) => void): CoreApi {
  let generation = 0;
  const inFlight = new Map<string, Promise<unknown>>();
  // Answers kept for the current generation only (KEPT, KEPT_BRIEFLY): emptied by the next change.
  const answered = new Map<string, { readonly value: unknown; readonly at: number }>();
  const next = () => {
    generation += 1;
    answered.clear();
  };
  const wrapped = new Map<PropertyKey, unknown>();
  return new Proxy(core, {
    get(target, property, receiver) {
      const value: unknown = Reflect.get(target, property, receiver);
      if (typeof value !== "function") return value;
      const known = wrapped.get(property);
      if (known !== undefined) return known;
      let fn: unknown;
      if (property === "subscribe") {
        fn = (listener: Parameters<CoreApi["subscribe"]>[0]) =>
          target.subscribe((event) => {
            next();
            listener(event);
          });
      } else if (typeof property === "string" && READS.has(property)) {
        const brief = KEPT_BRIEFLY.get(property);
        const keep = KEPT.has(property) || brief !== undefined;
        fn = (...args: unknown[]) => {
          const key = `${String(generation)}|${property}|${JSON.stringify(args)}`;
          const kept = keep ? answered.get(key) : undefined;
          if (kept !== undefined && (brief === undefined || performance.now() - kept.at < brief)) return Promise.resolve(kept.value);
          const running = inFlight.get(key);
          if (running !== undefined) return running;
          // Looked up at call time, so a test's spy on the core sees the call.
          const method = Reflect.get(target, property, receiver) as (...a: unknown[]) => Promise<unknown>;
          const answer = method.apply(target, args);
          inFlight.set(key, answer);
          const done = () => {
            if (inFlight.get(key) === answer) inFlight.delete(key);
          };
          answer.then((result) => {
            done();
            // Kept only while nothing changed since it was asked.
            if (keep && key.startsWith(`${String(generation)}|`)) answered.set(key, { value: result, at: performance.now() });
          }, done);
          return answer;
        };
      } else {
        const neutral = typeof property === "string" && NEUTRAL.has(property);
        fn = (...args: unknown[]) => {
          const vault = vaultNamed(String(property), args[0]);
          const change = () => {
            next();
            wrote(vault);
          };
          if (!neutral) change();
          const method = Reflect.get(target, property, receiver) as (...a: unknown[]) => unknown;
          const result = method.apply(target, args);
          // Once more when it is done, failed or not: a read asked while it ran may have been
          // answered from before it (the core's calls set no order), and is neither joined nor
          // kept after it.
          if (!neutral && result instanceof Promise) result.then(change, change);
          return result;
        };
      }
      wrapped.set(property, fn);
      return fn;
    },
  });
}
