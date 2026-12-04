// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.57: the status menu's choices and the ops they send
// (docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md;
// docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md, which
// removed To do and Done from the menu and made choosing the checked option clear it).
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { CaptureDefaults, NotePath, PlainDate, TaskRef, VaultId } from "../../core/types";
import { currentPick, pickKey, samePick, sameStatus, statusOp, statusPicks, withStatus, type StatusPick } from "./statusPicks";

const STATUSES = ["In progress", "Blocked", "Waiting"];
const REF: TaskRef = { vault: "v" as VaultId, path: "Inbox.md" as NotePath, line: 3, id: null };
const keys = (picks: readonly StatusPick[]) => picks.map(pickKey);

const BLOCKED: StatusPick = { kind: "status", name: "Blocked" };
const CANCELLED: StatusPick = { kind: "cancelled" };

describe("R-3.6.57: the status menu's choices", () => {
  it("R-3.6.57: lists the vault's statuses in order, then Cancelled; never To do or Done", () => {
    expect(keys(statusPicks(STATUSES, null, true))).toEqual(["status:In progress", "status:Blocked", "status:Waiting", "cancelled"]);
    expect(keys(statusPicks([], null, true))).toEqual(["cancelled"]);
  });

  it("R-3.6.57: capture's button offers the vault's statuses only", () => {
    expect(keys(statusPicks(STATUSES, null, false))).toEqual(["status:In progress", "status:Blocked", "status:Waiting"]);
    expect(keys(statusPicks([], null, false))).toEqual([]);
  });

  it("R-3.6.57: a status the vault does not define is listed as written, after the vault's own", () => {
    expect(keys(statusPicks(STATUSES, { kind: "status", name: "On hold" }, true))).toEqual(["status:In progress", "status:Blocked", "status:Waiting", "status:On hold", "cancelled"]);
    // One the vault defines, in another case, is that status, not another entry (R-3.1.65).
    expect(statusPicks(STATUSES, { kind: "status", name: "blocked" }, true)).toHaveLength(4);
  });

  it("R-3.6.57: checks Cancelled for a cancelled task, the status of an open one, and nothing for an open task without one or a done task", () => {
    expect(currentPick({ status: "open", status_name: null })).toBeNull();
    expect(currentPick({ status: "open", status_name: "Blocked" })).toEqual(BLOCKED);
    expect(currentPick({ status: "done", status_name: null })).toBeNull();
    // A done task's kept `@status` is ignored (R-3.1.65).
    expect(currentPick({ status: "done", status_name: "Blocked" })).toBeNull();
    expect(currentPick({ status: "cancelled", status_name: null })).toEqual(CANCELLED);
  });

  it("R-3.1.65: compares status names ignoring case and Unicode form", () => {
    expect(sameStatus("In progress", "in PROGRESS")).toBe(true);
    expect(sameStatus("Café", "CAFÉ")).toBe(true);
    expect(sameStatus("Blocked", "Waiting")).toBe(false);
    expect(samePick(BLOCKED, { kind: "status", name: "blocked" })).toBe(true);
    expect(samePick(BLOCKED, CANCELLED)).toBe(false);
    expect(samePick(CANCELLED, null)).toBe(false);
  });

  const name = fc.oneof(fc.constantFrom(...STATUSES, "blocked", "On hold"), fc.string({ minLength: 1, maxLength: 12 }));
  const current: fc.Arbitrary<StatusPick | null> = fc.oneof(fc.constant(null), fc.constant(CANCELLED), name.map((n) => ({ kind: "status" as const, name: n })));

  it("R-3.6.57: at most one choice is checked, none exactly when the task has no status and is not cancelled (property)", () => {
    fc.assert(
      fc.property(current, (now) => {
        const checked = statusPicks(STATUSES, now, true).filter((p) => samePick(p, now));
        expect(checked).toHaveLength(now === null ? 0 : 1);
      }),
    );
  });

  it("R-3.1.66: a status sends set_status with it, Cancelled cancel", () => {
    expect(statusOp(BLOCKED, null, REF)).toEqual({ kind: "set_status", task: REF, status: "Blocked" });
    expect(statusOp(BLOCKED, { kind: "status", name: "Waiting" }, REF)).toEqual({ kind: "set_status", task: REF, status: "Blocked" });
    expect(statusOp(CANCELLED, BLOCKED, REF)).toEqual({ kind: "cancel", task: REF });
    expect(statusOp(CANCELLED, null, REF)).toEqual({ kind: "cancel", task: REF });
  });

  it("R-3.6.57, R-3.1.66: choosing the checked status again clears it, and a checked Cancelled reopens the task", () => {
    expect(statusOp(BLOCKED, { kind: "status", name: "blocked" }, REF)).toEqual({ kind: "set_status", task: REF, status: null });
    expect(statusOp(CANCELLED, CANCELLED, REF)).toEqual({ kind: "set_status", task: REF, status: null });
  });

  it("R-3.6.57: every choice sends exactly one of set_status with it, set_status null or cancel (property)", () => {
    const pick: fc.Arbitrary<StatusPick> = fc.oneof(fc.constant(CANCELLED), name.map((n) => ({ kind: "status" as const, name: n })));
    fc.assert(
      fc.property(pick, current, (chosen, now) => {
        const op = statusOp(chosen, now, REF);
        if (samePick(chosen, now)) expect(op).toEqual({ kind: "set_status", task: REF, status: null });
        else if (chosen.kind === "cancelled") expect(op).toEqual({ kind: "cancel", task: REF });
        else expect(op).toEqual({ kind: "set_status", task: REF, status: chosen.name });
      }),
    );
  });
});

describe("R-3.6.57, R-3.10.19: the status a captured task takes", () => {
  it("R-3.6.57: puts the button's status into the list's defaults, or takes it out for none", () => {
    const due = "2026-11-28" as PlainDate;
    expect(withStatus(null, null)).toBeNull();
    expect(withStatus(null, "Blocked")).toEqual({ status: "Blocked" });
    expect(withStatus({ due }, "Waiting")).toEqual({ due, status: "Waiting" });
    expect(withStatus({ due, status: "Blocked" }, null)).toEqual({ due });
    expect(withStatus({ status: "Blocked" }, null)).toBeNull();
  });

  it("R-3.6.57: keeps every other default as it is (property)", () => {
    const defaults: fc.Arbitrary<CaptureDefaults> = fc.record(
      { due: fc.constant("2026-11-28" as PlainDate), project: fc.string(), tag: fc.string(), priority: fc.constantFrom("high" as const, "medium" as const, "low" as const), status: fc.string() },
      { requiredKeys: [] },
    );
    fc.assert(
      fc.property(fc.option(defaults, { nil: null }), fc.option(fc.string({ minLength: 1 }), { nil: null }), (base, status) => {
        const out = withStatus(base, status);
        const rest = Object.fromEntries(Object.entries(base ?? {}).filter(([key]) => key !== "status"));
        expect({ ...out }).toEqual(status === null ? rest : { ...rest, status });
      }),
    );
  });
});
