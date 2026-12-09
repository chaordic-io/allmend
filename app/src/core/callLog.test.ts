// SPDX-License-Identifier: AGPL-3.0-or-later
// The performance harness's log of core calls (./callLog.ts): off unless the page asks, then
// each call with when it was made and answered, and each event the core sends.
import { describe, expect, it, vi } from "vitest";
import { CALL_LOG, logCalls, type LoggedCall } from "./callLog";
import { CoreError } from "./errors";
import type { NotePath } from "./types";
import { createFakeCore, VAULT } from "../test/fakeCore";

describe("the performance harness's call log", () => {
  it("logs nothing while the page has no log, and passes every call and answer through", async () => {
    const core = createFakeCore();
    const spy = vi.spyOn(core, "listProjects");
    const host: Record<string, unknown> = {};
    const logged = logCalls(core, host);
    expect(await logged.listProjects({ kind: "all" })).toEqual(await core.listProjects({ kind: "all" }));
    expect(spy).toHaveBeenCalledTimes(2);
    expect(host[CALL_LOG]).toBeUndefined();
  });

  it("logs each call with when it was made and answered, a failure marked, once the page has a log", async () => {
    const core = createFakeCore();
    let now = 100;
    const host: Record<string, unknown> = { [CALL_LOG]: [] };
    const logged = logCalls(core, host, () => now++);
    await logged.listProjects({ kind: "all" });
    vi.spyOn(core, "readNote").mockRejectedValueOnce(new CoreError("notFound", "no such note"));
    await expect(logged.readNote(VAULT.id, "Missing.md" as NotePath)).rejects.toThrow(CoreError);
    const log = host[CALL_LOG] as LoggedCall[];
    expect(log.map((c) => c.method)).toEqual(["listProjects", "readNote"]);
    expect(log[0]).toEqual({ method: "listProjects", start: 100, end: 101 });
    expect(log[1]).toMatchObject({ method: "readNote", failed: true });
    expect(log[1]?.end).not.toBeNull();
  });

  it("shows a call in flight with no end until it is answered", async () => {
    const core = createFakeCore();
    let answer: (v: never[]) => void = () => undefined;
    vi.spyOn(core, "listViews").mockReturnValueOnce(new Promise((r) => (answer = r)));
    const host: Record<string, unknown> = { [CALL_LOG]: [] };
    const pending = logCalls(core, host).listViews({ kind: "all" });
    const log = host[CALL_LOG] as LoggedCall[];
    expect(log[0]?.end).toBeNull();
    answer([]);
    await pending;
    expect(log[0]?.end).not.toBeNull();
  });

  it("logs the core's events as they reach the app", () => {
    const core = createFakeCore();
    const host: Record<string, unknown> = { [CALL_LOG]: [] };
    const seen: string[] = [];
    const stop = logCalls(core, host, () => 7).subscribe((event) => seen.push(event.kind));
    core.emit({ kind: "timeZoneChanged" });
    stop();
    expect(seen).toEqual(["timeZoneChanged"]);
    expect(host[CALL_LOG]).toEqual([{ method: "event:timeZoneChanged", start: 7, end: 7 }]);
  });
});
