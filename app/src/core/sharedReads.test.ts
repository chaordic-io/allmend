// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.154: the same read asked twice at once is answered once; never with an answer from
// before a change (./sharedReads.ts).
import { describe, expect, it, vi } from "vitest";
import type { CoreApi } from "./api";
import type { CoreEvent } from "./types";
import { CoreError } from "./errors";
import { shareReads } from "./sharedReads";
import { createFakeCore, okResult, VAULT } from "../test/fakeCore";

/** A promise and its resolve, to answer a read when the test says. */
function later<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

describe("R-3.6.154: shareReads", () => {
  it("answers the same read asked twice in flight once, and asks again once it is answered", async () => {
    const core = createFakeCore();
    // A read that depends on the clock (today, overdue): shared in flight, never kept.
    const spy = vi.spyOn(core, "queryTasks");
    const shared = shareReads(core);
    const scope = { kind: "vault", vault: VAULT.id } as const;
    const query = { kind: "query", text: "due:today" } as const;
    const [a, b] = [shared.queryTasks(scope, query), shared.queryTasks(scope, query)];
    expect(spy).toHaveBeenCalledTimes(1);
    expect(await a).toBe(await b);
    await shared.queryTasks(scope, query);
    expect(spy).toHaveBeenCalledTimes(2);
  });

  it("keeps a list's answer (projects, people, …) until the next change, then asks again", async () => {
    const core = createFakeCore();
    const spy = vi.spyOn(core, "listProjects");
    const shared = shareReads(core);
    const scope = { kind: "all" } as const;
    const first = await shared.listProjects(scope);
    expect(await shared.listProjects(scope)).toBe(first);
    expect(spy).toHaveBeenCalledTimes(1);
    await shared.applyOps(VAULT.id, []);
    await shared.listProjects(scope);
    expect(spy).toHaveBeenCalledTimes(2);
    // A vault list read may show a vault mounted meanwhile: a change too.
    await shared.listVaults();
    await shared.listProjects(scope);
    expect(spy).toHaveBeenCalledTimes(3);
  });

  it("asks again for other arguments", () => {
    const core = createFakeCore();
    const spy = vi.spyOn(core, "listProjects");
    const shared = shareReads(core);
    void shared.listProjects({ kind: "vault", vault: VAULT.id });
    void shared.listProjects({ kind: "all" });
    expect(spy).toHaveBeenCalledTimes(2);
  });

  it("never joins a read from before a write, nor from before an outside change", async () => {
    const core = createFakeCore();
    const first = later<Awaited<ReturnType<CoreApi["listProjects"]>>>();
    const spy = vi.spyOn(core, "listProjects").mockReturnValueOnce(first.promise);
    const shared = shareReads(core);
    const scope = { kind: "all" } as const;
    const before = shared.listProjects(scope);
    await shared.applyOps(VAULT.id, []);
    // Asked after the write while the earlier read is still out: asked again.
    void shared.listProjects(scope);
    expect(spy).toHaveBeenCalledTimes(2);
    // An outside change, told through subscribe, starts a new generation too.
    let tell: ((event: CoreEvent) => void) | null = null;
    vi.spyOn(core, "subscribe").mockImplementation((listener) => {
      tell = listener;
      return () => undefined;
    });
    const heard: CoreEvent[] = [];
    shared.subscribe((event) => heard.push(event));
    // Same generation as the read after the write, still out: it joins that one.
    const third = shared.listProjects(scope);
    expect(spy).toHaveBeenCalledTimes(2);
    const event: CoreEvent = { kind: "vaultChanged", vault: VAULT.id, paths: [] };
    (tell as unknown as (event: CoreEvent) => void)(event);
    void shared.listProjects(scope);
    expect(heard).toEqual([event]);
    expect(spy).toHaveBeenCalledTimes(3);
    first.resolve([]);
    await before;
    await third;
  });

  // Regression: the generation went up only when a write was made, so a read made while the
  // write ran (and answered from before it: the core's calls set no order) was joined and kept
  // for the reads after it.
  it("neither joins nor keeps after a write a read made while the write ran, whether it succeeded or failed", async () => {
    const core = createFakeCore();
    const spy = vi.spyOn(core, "listProjects");
    const query = vi.spyOn(core, "queryTasks");
    const shared = shareReads(core);
    const scope = { kind: "all" } as const;
    const tasks = { kind: "query", text: "due:today" } as const;
    for (const outcome of ["resolve", "reject"] as const) {
      const write = later<Awaited<ReturnType<CoreApi["applyOps"]>>>();
      let fail!: (error: Error) => void;
      const failed = new Promise<never>((_, reject) => {
        fail = reject;
      });
      vi.spyOn(core, "applyOps").mockReturnValueOnce(outcome === "resolve" ? write.promise : failed);
      const calls = spy.mock.calls.length;
      const queries = query.mock.calls.length;
      const writing = shared.applyOps(VAULT.id, []);
      await shared.listProjects(scope);
      const during = shared.queryTasks(scope, tasks);
      if (outcome === "resolve") write.resolve(okResult());
      else fail(new Error("refused"));
      await writing.catch(() => undefined);
      await shared.listProjects(scope);
      void shared.queryTasks(scope, tasks);
      expect(spy.mock.calls.length - calls).toBe(2);
      expect(query.mock.calls.length - queries).toBe(2);
      await during;
    }
  });

  it("keeps no failed read, nor shares it after it failed: the next call asks the core again", async () => {
    const core = createFakeCore();
    const shared = shareReads(core);
    const scope = { kind: "all" } as const;
    const tasks = { kind: "query", text: "due:today" } as const;
    // A kept read (listProjects) and one shared in flight only (queryTasks).
    core.failNext("listProjects", new CoreError("io"));
    await expect(shared.listProjects(scope)).rejects.toBeInstanceOf(CoreError);
    expect(await shared.listProjects(scope)).toEqual(core.data.projects);
    core.failNext("queryTasks", new CoreError("io"));
    await expect(shared.queryTasks(scope, tasks)).rejects.toBeInstanceOf(CoreError);
    await expect(shared.queryTasks(scope, tasks)).resolves.toBeDefined();
  });

  it("starts no new generation for a read it does not share (the editor parses on every key)", () => {
    const core = createFakeCore();
    const spy = vi.spyOn(core, "listProjects");
    const shared = shareReads(core);
    const scope = { kind: "all" } as const;
    void shared.listProjects(scope);
    void shared.parseNote("Inbox.md" as never, "# Inbox");
    void shared.listProjects(scope);
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it("is the same object for the same core, so memories kept by core find it again", () => {
    const core = createFakeCore();
    expect(shareReads(core)).toBe(shareReads(core));
    expect(shareReads(createFakeCore())).not.toBe(shareReads(core));
  });
});

describe("R-3.6.154: a task's details kept briefly", () => {
  it("answers the same task's details again for 10 s, then asks the core again", async () => {
    const core = createFakeCore();
    const spy = vi.spyOn(core, "getTask").mockResolvedValue({} as never);
    const now = vi.spyOn(performance, "now").mockReturnValue(1_000);
    const shared = shareReads(core);
    const address = { vault: VAULT.id, path: "Inbox.md", line: 3, id: null } as never;
    await shared.getTask(address);
    now.mockReturnValue(10_999);
    await shared.getTask(address);
    expect(spy).toHaveBeenCalledTimes(1);
    now.mockReturnValue(11_000);
    await shared.getTask(address);
    expect(spy).toHaveBeenCalledTimes(2);
  });
});
