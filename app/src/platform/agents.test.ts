// SPDX-License-Identifier: AGPL-3.0-or-later
// The connect engine's replies are checked at the boundary (R-3.6.75 to R-3.6.81): the fixture
// replies decode as they are, and anything else is a TypeError, never a cast.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import {
  CHANGE_CHECK_CHOICES,
  DEFAULT_CHANGE_CHECK,
  decodeCheckStarted,
  decodeCheckStatus,
  decodeConnection,
  decodeConnections,
  decodeConnectOutcome,
  decodeDisconnect,
  decodeForget,
  decodeNothing,
  decodeOverview,
  decodePlan,
  decodePresence,
  decodeRecords,
  decodeSandbox,
  decodeTarget,
  decodeTerminal,
  decodeUndo,
} from "./agents";
import fixture from "./fixtures/agents.json";

const decoders = [decodeCheckStarted, decodeCheckStatus, decodeNothing("x"), decodeOverview, decodePlan, decodeSandbox, decodeConnection, decodeConnections, decodeConnectOutcome, decodeDisconnect, decodeUndo, decodePresence, decodeTerminal, decodeTarget, decodeRecords];

describe("the connect engine's replies", () => {
  it("decode as the fixtures write them, unchanged", () => {
    expect(decodeOverview(fixture.overview)).toEqual(fixture.overview);
    for (const plan of [fixture.planFile, fixture.planCommand, fixture.planCopy]) expect(decodePlan(plan)).toEqual(plan);
    // Every reason the engine gives (engine.rs `copy_reason`), the read-only target's too.
    for (const copyReason of ["unconfirmed", "noCli", "unreadable", "readOnly"]) expect(decodePlan({ ...fixture.planCopy, copyReason }).copyReason).toBe(copyReason);
    expect(decodeSandbox(fixture.sandbox)).toEqual(fixture.sandbox);
    expect(decodeConnections(fixture.connections)).toEqual(fixture.connections);
    for (const outcome of [fixture.connected, fixture.changedSincePlan, fixture.failed]) expect(decodeConnectOutcome(outcome)).toEqual(outcome);
    for (const terminal of [fixture.terminalAvailable, fixture.terminalAdded, fixture.terminalOnPath, fixture.terminalNoCli, fixture.terminalReadOnly, fixture.terminalUnreadable, fixture.terminalWindows]) expect(decodeTerminal(terminal)).toEqual(terminal);
    // R-3.6.77: a damaged record moved aside, and one that can't be changed now.
    expect(decodeRecords(fixture.recordsMovedAside)).toEqual({ movedAside: fixture.recordsMovedAside.movedAside, locked: null });
    expect(decodeRecords(fixture.recordsLocked)).toEqual({ movedAside: null, locked: { path: fixture.recordsLocked.lockedPath, why: "newerVersion" } });
    expect(decodeRecords({ movedAside: null, lockedPath: null, locked: null })).toEqual({ movedAside: null, locked: null });
    expect(decodeDisconnect({ outcome: "changed" })).toEqual({ outcome: "changed" });
    expect(decodeDisconnect({ outcome: "unknown" })).toEqual({ outcome: "unknown" });
    expect(decodeDisconnect(fixture.disconnectFailed)).toEqual(fixture.disconnectFailed);
    expect(decodeUndo({ outcome: "restored" })).toBe("restored");
    expect(decodePresence({ lastSeen: null })).toBeNull();
    expect(decodePresence({ lastSeen: "2026-11-29T10:00:00Z" })).toBe("2026-11-29T10:00:00Z");
    expect(() => {
      decodeForget(null);
    }).not.toThrow();
    // R-3.3.93: the sandbox check, as vault_core::vault::probe writes it (snake_case lines).
    expect(decodeCheckStarted(fixture.checkStarted)).toBe("K7Q2XM");
    expect(decodeCheckStatus(fixture.checkWaiting)).toEqual({ state: "waiting" });
    expect(decodeCheckStatus(fixture.checkDone)).toEqual({
      state: "done",
      result: { sameVault: "pass", writesReachApp: "fail", locksShared: "pass", ownedByYou: "not_checked", mount: "9p" },
    });
    expect(decodeCheckStatus({ ...fixture.checkDone, result: { ...fixture.checkDone.result, mount: null } })).toMatchObject({ result: { mount: null } });
  });

  it("offers the change-check intervals the shell accepts (R-3.6.87)", () => {
    // The fixture's list is pinned to app/src-tauri/src/changes.rs CHOICES and DEFAULT_SECS by core_bridge.rs.
    expect([...CHANGE_CHECK_CHOICES]).toEqual(fixture.changeCheck.choices);
    expect(DEFAULT_CHANGE_CHECK).toBe(fixture.changeCheck.default);
  });

  it("lists a recorded connection of a row this build doesn't have, with the others", () => {
    // Written by a newer version or by hand: the shell serves it under its id (connect/mod.rs).
    const unknown = { ...fixture.connections[0], id: "c-9", target: "vscode", targetName: "vscode" };
    const listed = decodeConnections([...fixture.connections, unknown]);
    expect(listed.map((c) => c.id)).toEqual(["c-1", "c-2", "c-9"]);
    expect(listed[2]?.target).toBe("vscode");
    // Review question app-shell#4: its state is "unknown" (it can only be forgotten).
    expect(decodeConnection({ ...unknown, state: "unknown" }).state).toBe("unknown");
  });

  it("rejects malformed replies", () => {
    const target = fixture.overview.targets[0];
    const connection = fixture.connections[0];
    const bad: [(raw: unknown) => unknown, unknown][] = [
      [decodeOverview, null],
      [decodeOverview, { cli: 3, targets: [] }],
      [decodeOverview, { cli: null, targets: {} }],
      [decodeTarget, { ...target, id: "vscode" }],
      [decodeTarget, { ...target, connect: "deeplink" }],
      [decodeTarget, { ...target, hint: "wait" }],
      [decodeTarget, { ...target, detected: "yes" }],
      [decodePlan, { ...fixture.planFile, change: { kind: "file", path: "/x" } }],
      [decodePlan, { ...fixture.planFile, change: { kind: "edit" } }],
      [decodePlan, { ...fixture.planCommand, change: { kind: "command", command: "x", folder: 1 } }],
      [decodePlan, { ...fixture.planCopy, copyReason: "unknown" }],
      [decodePlan, { ...fixture.planCopy, target: "vscode" }],
      [decodePlan, { ...fixture.planFile, token: undefined }],
      [decodeSandbox, { ...fixture.sandbox, staticBuilds: [1] }],
      [decodeSandbox, { ...fixture.sandbox, setupKind: "ini" }],
      [decodeConnection, { ...connection, state: "broken" }],
      [decodeConnection, { ...connection, how: "copy" }],
      [decodeConnections, { ...connection }],
      [decodeConnectOutcome, { kind: "connected" }],
      [decodeConnectOutcome, { kind: "failed" }],
      [decodeConnectOutcome, { kind: "done" }],
      [decodeDisconnect, { outcome: "restored" }],
      [decodeDisconnect, { outcome: "failed" }],
      [decodeUndo, { outcome: "removed" }],
      [decodeForget, {}],
      [decodePresence, { lastSeen: 5 }],
      [decodeTerminal, { state: "elsewhere", at: null, change: null }],
      [decodeTerminal, [fixture.terminalAdded]],
      [decodeRecords, { ...fixture.recordsLocked, locked: "later" }],
      [decodeRecords, { ...fixture.recordsLocked, lockedPath: null }],
      [decodeRecords, { ...fixture.recordsMovedAside, movedAside: { path: "/x" } }],
      [decodeRecords, null],
      [decodeCheckStarted, { code: 7 }],
      [decodeCheckStatus, { state: "paused" }],
      [decodeCheckStatus, { state: "done" }],
      [decodeCheckStatus, { state: "done", result: { ...fixture.checkDone.result, locks_shared: "maybe" } }],
      [decodeCheckStatus, { state: "done", result: { ...fixture.checkDone.result, mount: "nfs" } }],
      [decodeNothing("x"), {}],
    ];
    for (const [decode, raw] of bad) expect(() => decode(raw), JSON.stringify(raw)).toThrow(TypeError);
  });

  it("throws only TypeError, whatever comes back", () => {
    fc.assert(
      fc.property(fc.anything(), (raw) => {
        for (const decode of decoders) {
          try {
            decode(raw);
          } catch (error) {
            expect(error).toBeInstanceOf(TypeError);
          }
        }
      }),
    );
  });
});
