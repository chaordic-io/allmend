// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: a change names what it touched, and a load reloads only for a change of what it reads.
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";
import { AppStateProvider, revisionOf, TOPICS, topicsOf, useRevision, type AppState, type Topic } from "./AppState";
import { changeOf } from "./tasks/useTaskActions";
import { appStateOf } from "../test/render";
import { VAULT } from "../test/fakeCore";
import type { NotePath, TaskRef } from "../core/types";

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
