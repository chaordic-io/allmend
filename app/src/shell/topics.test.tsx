// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: a change names what it touched, and a load reloads only for a change of what it reads.
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import fc from "fast-check";
import { afterChange, AppStateProvider, NO_CHANGES, revisionOf, scopedRevisionOf, TOPICS, topicsOf, useRevision, useScopedRevision, useVaultRevisions, vaultRevisionOf, type AppState, type Changes, type Topic, type VaultChange } from "./AppState";
import { outsideChange } from "./useVaultState";
import { changeOf } from "./tasks/useTaskActions";
import { appStateOf } from "../test/render";
import { VAULT } from "../test/fakeCore";
import type { NotePath, TaskRef, VaultId } from "../core/types";

const task: TaskRef = { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 3, id: null };

describe("R-3.6.154: topicsOf", () => {
  it("is every topic for a change that says nothing of what it touched", () => {
    expect([...topicsOf(undefined)].sort()).toEqual([...TOPICS].sort());
    expect([...topicsOf({})].sort()).toEqual([...TOPICS].sort());
  });

  it("is the history and the notes for a note's text", () => {
    expect([...topicsOf({ paths: ["Inbox.md"] })].sort()).toEqual(["history", "notes"]);
  });

  it("adds the projects for an index note, any letter case, any depth", () => {
    expect(topicsOf({ paths: ["Work/Website/index.md"] }).has("projects")).toBe(true);
    expect(topicsOf({ paths: ["INDEX.MD"] }).has("projects")).toBe(true);
    expect(topicsOf({ paths: ["Work/reindex.md"] }).has("projects")).toBe(false);
  });

  it("adds the files and the projects when a file came, went or moved", () => {
    expect([...topicsOf({ paths: ["New.md"], files: true })].sort()).toEqual(["files", "history", "notes", "projects"]);
  });

  it("is every topic for the vault's own files (its settings, its members)", () => {
    expect([...topicsOf({ paths: [".allmend/members.json"] })].sort()).toEqual([...TOPICS].sort());
  });
});

describe("R-3.6.154: changeOf (a task write)", () => {
  it("changes lines only for the task ops that edit a line", () => {
    expect(changeOf([{ kind: "complete", task }], { files: [{ path: task.path, hash: null }], created: null })).toEqual({ paths: ["Inbox.md"], files: false });
    expect(changeOf([{ kind: "set_priority", task, priority: "high" }], { files: [], created: null }).files).toBe(false);
  });

  it("changes lines only for a title edit and No project, unless the title edit made a project (R-3.7.15)", () => {
    expect(changeOf([{ kind: "edit_title", task, title: "Water the plants #Garden" }], { files: [{ path: task.path, hash: null }], created: null }).files).toBe(false);
    expect(changeOf([{ kind: "clear_project", task }], { files: [{ path: task.path, hash: null }], created: null }).files).toBe(false);
    expect(changeOf([{ kind: "edit_title", task, title: "Water the plants #Errands", unknown_project: "create" }], { files: [], created: "Errands/index.md" as NotePath }).files).toBe(true);
    // No project moving a task to an Inbox.md that was missing creates it: the files reload.
    expect(changeOf([{ kind: "clear_project", task }], { files: [{ path: "Inbox.md" as NotePath, hash: null }], created: "Inbox.md" as NotePath }).files).toBe(true);
  });

  it("names the vault the ops were applied to, when given (R-3.6.154: another vault's loads stay)", () => {
    expect(changeOf([{ kind: "complete", task }], { files: [{ path: task.path, hash: null }], created: null }, VAULT.id)).toEqual({ vault: VAULT.id, paths: ["Inbox.md"], files: false });
  });

  it("says files moved for an op that makes a note, or any op it does not know to edit lines only", () => {
    expect(changeOf([{ kind: "promote_to_note", task }], { files: [], created: "Task.md" as NotePath }).files).toBe(true);
    expect(changeOf([{ kind: "delete_note", vault: VAULT.id, path: task.path } as never], { files: [], created: null }).files).toBe(true);
  });
});

describe("R-3.6.154: useRevision", () => {
  const wrap = (state: AppState) =>
    function Wrapper({ children }: { readonly children: ReactNode }) {
      return <AppStateProvider value={state}>{children}</AppStateProvider>;
    };
  const at = (topics: Partial<Record<Topic, number>>): AppState => ({
    ...appStateOf(VAULT),
    revision: 1,
    topics: { history: 0, notes: 0, files: 0, projects: 0, settings: 0, ...topics },
  });

  it("changes with its own topics only", () => {
    let state = at({});
    const { result, rerender } = renderHook(() => useRevision("projects"), { wrapper: ({ children }) => wrap(state)({ children }) });
    const first = result.current;
    act(() => {
      state = at({ notes: 5, history: 5 });
    });
    rerender();
    expect(result.current).toBe(first);
    act(() => {
      state = at({ notes: 5, history: 5, projects: 1 });
    });
    rerender();
    expect(result.current).not.toBe(first);
  });

  it("is revisionOf the state it reads: the topics' counters in order, or the app-wide revision without them", () => {
    expect(revisionOf(at({ notes: 3, files: 1, settings: 2 }), "notes", "files", "settings")).toBe("3.1.2");
    expect(revisionOf({ revision: 9 }, "history", "settings")).toBe("9");
    const state = at({ history: 4 });
    const { result } = renderHook(() => useRevision("history", "notes"), { wrapper: wrap(state) });
    expect(result.current).toBe(revisionOf(state, "history", "notes"));
  });

  it("follows the app-wide revision where there are no per-topic ones (a test's own state)", () => {
    const { result } = renderHook(() => useRevision("notes"), { wrapper: wrap({ ...appStateOf(VAULT), revision: 7 }) });
    expect(result.current).toBe("7");
  });
});

describe("R-3.6.154: a change in one vault reloads only what reads that vault", () => {
  const A = "v-a" as VaultId;
  const B = "v-b" as VaultId;
  const PATHS = ["Inbox.md", "Work/index.md", ".allmend/config.toml", "Notes/Plan.md", "Files/a.pdf"];
  const change: fc.Arbitrary<VaultChange | undefined> = fc.option(
    fc.record(
      {
        vault: fc.constantFrom(A, B),
        paths: fc.subarray(PATHS),
        files: fc.boolean(),
      },
      { requiredKeys: [] },
    ),
    { nil: undefined },
  );

  const asState = (changes: Changes) => ({ revision: changes.revision, topics: changes.topics, changes });

  it("never misses a reload: every topic a change touches moves the app-wide revision and that vault's (or, naming no vault, every vault's); another vault's stays", () => {
    fc.assert(
      fc.property(fc.array(change, { maxLength: 30 }), (changes) => {
        let state: Changes = NO_CHANGES;
        for (const c of changes) {
          const next = afterChange(state, c);
          const touched = topicsOf(c);
          for (const topic of TOPICS) {
            const moved = (s: Changes) => revisionOf(asState(s), topic);
            expect(moved(next) !== moved(state)).toBe(touched.has(topic));
            for (const vault of [A, B]) {
              const before = vaultRevisionOf(asState(state), vault, topic);
              const after = vaultRevisionOf(asState(next), vault, topic);
              const ours = c?.vault === undefined || c.vault === vault;
              expect(after !== before).toBe(ours && touched.has(topic));
              // A load over every vault reads the app-wide revision.
              expect(scopedRevisionOf(asState(next), { kind: "all" }, topic)).toBe(revisionOf(asState(next), topic));
              expect(scopedRevisionOf(asState(next), { kind: "vault", vault }, topic)).toBe(after);
            }
          }
          expect(next.revision).toBe(state.revision + 1);
          state = next;
        }
      }),
    );
  });

  it("an outside change names its vault, and a file that may have come, gone or moved; with no paths, anything in that vault", () => {
    expect(outsideChange(A, ["Inbox.md"])).toEqual({ vault: A, paths: ["Inbox.md"], files: true });
    expect(outsideChange(A, [])).toEqual({ vault: A });
    expect([...topicsOf(outsideChange(A, []))].sort()).toEqual([...TOPICS].sort());
    const next = afterChange(NO_CHANGES, outsideChange(B, ["Inbox.md"]));
    expect(vaultRevisionOf(asState(next), A, ...TOPICS)).toBe(vaultRevisionOf(asState(NO_CHANGES), A, ...TOPICS));
    expect(vaultRevisionOf(asState(next), B, "notes", "files")).not.toBe(vaultRevisionOf(asState(NO_CHANGES), B, "notes", "files"));
  });

  const wrap = (get: () => AppState) =>
    function Wrapper({ children }: { readonly children: ReactNode }) {
      return <AppStateProvider value={get()}>{children}</AppStateProvider>;
    };
  const stateAt = (changes: Changes): AppState => ({ ...appStateOf(VAULT), revision: changes.revision, topics: changes.topics, changes });

  it("useScopedRevision over one vault holds through another vault's change, and moves with its own", () => {
    let changes = NO_CHANGES;
    const { result, rerender } = renderHook(() => useScopedRevision({ kind: "vault", vault: A }, "notes"), { wrapper: wrap(() => stateAt(changes)) });
    const first = result.current;
    changes = afterChange(changes, { vault: B, paths: ["Inbox.md"], files: true });
    rerender();
    expect(result.current).toBe(first);
    changes = afterChange(changes, { vault: A, paths: ["Inbox.md"] });
    rerender();
    expect(result.current).not.toBe(first);
  });

  it("useVaultRevisions gives each vault's own revision", () => {
    let changes = NO_CHANGES;
    const { result, rerender } = renderHook(() => useVaultRevisions([A, B], "notes"), { wrapper: wrap(() => stateAt(changes)) });
    const first = new Map(result.current);
    changes = afterChange(changes, { vault: B, paths: ["Inbox.md"] });
    rerender();
    expect(result.current.get(A)).toBe(first.get(A));
    expect(result.current.get(B)).not.toBe(first.get(B));
    expect(renderHook(() => useVaultRevisions([], "notes"), { wrapper: wrap(() => stateAt(changes)) }).result.current.size).toBe(0);
  });

  // A desktop vault's id is its folder's path, which may hold a tab or a newline (Linux, macOS).
  it("useVaultRevisions keeps an id with a tab or a newline whole", () => {
    const odd = "/home/me/Notes\nArchive\tOld" as VaultId;
    let changes = NO_CHANGES;
    const { result, rerender } = renderHook(() => useVaultRevisions([odd, A], "notes"), { wrapper: wrap(() => stateAt(changes)) });
    expect([...result.current.keys()]).toEqual([odd, A]);
    const first = result.current.get(odd);
    changes = afterChange(changes, { vault: odd, paths: ["Inbox.md"] });
    rerender();
    expect(result.current.get(odd)).not.toBe(first);
  });

  it("useVaultRevisions gives every vault id, whatever it holds, its own revision", () => {
    fc.assert(
      fc.property(fc.uniqueArray(fc.string(), { maxLength: 5 }), (ids) => {
        const vaults = ids as VaultId[];
        // Each vault changed a different number of times, so each has a revision of its own.
        const changes = vaults.reduce((at, vault, i) => Array.from({ length: i }).reduce<Changes>((c) => afterChange(c, { vault, paths: ["Inbox.md"] }), at), NO_CHANGES);
        const state = stateAt(changes);
        const { result, unmount } = renderHook(() => useVaultRevisions(vaults, "notes", "files"), { wrapper: wrap(() => state) });
        expect([...result.current]).toEqual(vaults.map((v) => [v, vaultRevisionOf(state, v, "notes", "files")]));
        unmount();
      }),
      { numRuns: 30 },
    );
  });
});
