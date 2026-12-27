// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { CORE_ERROR_CODES, CoreError, toCoreError } from "./errors";

describe("toCoreError", () => {
  it("keeps the code and message the shell sends", () => {
    for (const code of CORE_ERROR_CODES) {
      const error = toCoreError({ code, message: "detail" });
      expect(error).toBeInstanceOf(CoreError);
      expect(error.code).toBe(code);
      expect(error.message).toBe("detail");
    }
  });

  it("keeps a refusal the app words itself, and drops one it doesn't know (R-3.10.3)", () => {
    // `linkTakenOver` replaces `danglingLink`, which the core no longer sends (R-3.10.25, review
    // answers Q1 and Q3, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md).
    const refusal = { kind: "linkTakenOver", note: "Plan.md", link: "logo.png" };
    const error = toCoreError({ code: "invalid", message: "detail", refusal });
    expect(error.refusal).toEqual(refusal);
    expect(toCoreError({ code: "invalid", message: "detail" }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "other", note: "a" } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "linkTakenOver", note: 1, link: "x" } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "danglingLink", note: "Plan.md", link: "logo.png" } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: null }).refusal).toBeUndefined();
    const duplicate = { kind: "duplicateBlockerId", id: "t-dupe" };
    expect(toCoreError({ code: "invalid", refusal: duplicate }).refusal).toEqual(duplicate);
    expect(toCoreError({ code: "invalid", refusal: { kind: "duplicateBlockerId", id: 7 } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "duplicateBlockerId" } }).refusal).toBeUndefined();
    const readOnly = { kind: "readOnly", path: "/home/a/.cursor/mcp.json" };
    expect(toCoreError({ code: "conflict", refusal: readOnly }).refusal).toEqual(readOnly);
    expect(toCoreError({ code: "conflict", refusal: { kind: "readOnly", path: 1 } }).refusal).toBeUndefined();
    const locked = { kind: "connectionsLocked", path: "/home/a/.config/allmend/connections.json", why: "newerVersion" };
    expect(toCoreError({ code: "unavailable", refusal: locked }).refusal).toEqual(locked);
    expect(toCoreError({ code: "unavailable", refusal: { ...locked, why: "later" } }).refusal).toBeUndefined();
    // R-3.10.43: a refused input value, named, or with no name when the values fail together.
    for (const input of ["client", ""]) {
      expect(toCoreError({ code: "invalid", refusal: { kind: "invalidInput", input } }).refusal).toEqual({ kind: "invalidInput", input });
    }
    expect(toCoreError({ code: "invalid", refusal: { kind: "invalidInput", input: 3 } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "invalidInput" } }).refusal).toBeUndefined();
    // R-3.10.53: a name the Input field gave that can be no input, with each reason; an unknown reason is dropped.
    for (const reason of ["empty", "character", "variable", "inputs", "unwritable"]) {
      expect(toCoreError({ code: "invalid", refusal: { kind: "inputName", reason } }).refusal).toEqual({ kind: "inputName", reason });
    }
    expect(toCoreError({ code: "invalid", refusal: { kind: "inputName", reason: "long" } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "inputName" } }).refusal).toBeUndefined();
    // R-3.10.46: the collaborators file’s refusals, and R-3.7.15’s parentsProject, carry only their kind; anything else is dropped.
    for (const kind of ["syncedVault", "damagedMembersFile", "parentsProject"]) {
      expect(toCoreError({ code: "invalid", refusal: { kind } }).refusal).toEqual({ kind });
      expect(toCoreError({ code: "invalid", refusal: { kind, path: ".allmend/members.json" } }).refusal).toEqual({ kind });
    }
    // R-3.7.15: a project that does not exist, asked about with its name (review app-ui#3).
    for (const token of [true, false]) {
      const unknown = { kind: "unknownProject", name: "acme", token };
      expect(toCoreError({ code: "invalid", field: "unknown_project", refusal: unknown }).refusal).toEqual(unknown);
    }
    expect(toCoreError({ code: "invalid", refusal: { kind: "unknownProject", name: "acme" } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "unknownProject", name: 3, token: true } }).refusal).toBeUndefined();
    // R-3.1.89, R-3.10.51: another author's comment, or a work log entry naming none.
    for (const author of ["agent:claude", null]) {
      const notOwn = { kind: "notOwnComment", index: 2, author };
      expect(toCoreError({ code: "invalid", refusal: notOwn }).refusal).toEqual(notOwn);
    }
    expect(toCoreError({ code: "invalid", refusal: { kind: "notOwnComment", index: "2", author: "app" } }).refusal).toBeUndefined();
    expect(toCoreError({ code: "invalid", refusal: { kind: "notOwnComment", index: 2 } }).refusal).toBeUndefined();
  });

  it("R-3.10.30: keeps a claimRefused refusal with each reason's names, and drops a malformed one", () => {
    const hold = { by: ["agent:claude"], instance: "one", since: "2026-11-29T08:00:00Z", stale: false };
    const kept = [
      { reason: "held", hold },
      { reason: "done" },
      { reason: "cancelled" },
      { reason: "blocked" },
      { reason: "not_assigned" },
      { reason: "has_status", status: "Waiting" },
      { reason: "assigned_to_others", assignees: ["sam", "mia"] },
      // R-3.4.30: a claim a sync server would have to confirm that changes nothing in the file.
      { reason: "unconfirmable" },
    ];
    for (const reason of kept) {
      expect(toCoreError({ code: "conflict", refusal: { kind: "claimRefused", ...reason } }).refusal).toEqual({ kind: "claimRefused", reason });
    }
    // A hold without `instance`, `since` or `stale` (serde's defaults) reads as none, none, fresh.
    expect(toCoreError({ code: "conflict", refusal: { kind: "claimRefused", reason: "held", hold: { by: [] } } }).refusal).toEqual({
      kind: "claimRefused",
      reason: { reason: "held", hold: { by: [], instance: null, since: null, stale: false } },
    });
    const dropped = [
      { reason: "held" },
      { reason: "held", hold: { by: "agent:claude" } },
      { reason: "held", hold: { by: [1] } },
      { reason: "held", hold: { ...hold, stale: "yes" } },
      { reason: "held", hold: { ...hold, since: 7 } },
      { reason: "has_status" },
      { reason: "has_status", status: 3 },
      { reason: "assigned_to_others", assignees: "sam" },
      { reason: "expired" },
      {},
    ];
    for (const reason of dropped) expect(toCoreError({ code: "conflict", refusal: { kind: "claimRefused", ...reason } }).refusal, JSON.stringify(reason)).toBeUndefined();
    // Dropped, the error is still the conflict it was.
    expect(toCoreError({ code: "conflict", refusal: { kind: "claimRefused" } }).code).toBe("conflict");
  });

  it("passes a CoreError through unchanged", () => {
    const error = new CoreError("conflict");
    expect(toCoreError(error)).toBe(error);
    expect(error.message).toBe("conflict");
  });

  it("turns anything else into an internal error", () => {
    fc.assert(
      fc.property(fc.anything(), (raw) => {
        const error = toCoreError(raw);
        expect(CORE_ERROR_CODES).toContain(error.code);
      }),
    );
    expect(toCoreError("command core_open_vault not found").code).toBe("internal");
    expect(toCoreError(new Error("boom")).message).toBe("boom");
    expect(toCoreError({ code: "teapot" }).code).toBe("internal");
  });
});
