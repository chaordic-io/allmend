// R-3.6.70: the claim helpers: holders named as the app names assignees, whom a write went over
// (the "moved underneath" notice), and when "Take this" and "Release claim" apply.
import fc from "fast-check";
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import { CoreError, type ClaimRefusal } from "../../core/errors";
import type { Hold, Op } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import type { MessageKey } from "../../i18n/messages";
import { refOf, task } from "../../test/fakeCore";
import { errorReason } from "../errors";
import { canRelease, canTake, holderNames, movedUnderneath, sameHolders } from "./claims";

const intl = createIntl({ locale: "en-US", messages: en });
const t = (key: MessageKey, values?: Record<string, string | number>) => intl.formatMessage({ id: key }, values);
const list = (items: readonly string[]) => intl.formatList(items, { type: "conjunction" });
const hold = (by: readonly string[], stale = false): Hold => ({ by, instance: null, since: null, stale });

describe("R-3.6.70: holders", () => {
  it("names a person by their handle and an agent by its name, marked as one where asked", () => {
    expect(holderNames(t, list, ["agent:claude"], false)).toBe("claude");
    expect(holderNames(t, list, ["agent:claude"], true)).toBe("claude (agent)");
    expect(holderNames(t, list, ["sam", "agent:claude"], false)).toBe("sam and claude");
    expect(holderNames(t, list, ["sam", "mia", "agent:claude"], true)).toBe("sam, mia, and claude (agent)");
  });

  it("the same holders in any order are the same; none is never the same as a hold", () => {
    fc.assert(
      fc.property(fc.uniqueArray(fc.string({ minLength: 1, maxLength: 6 }), { maxLength: 5 }), fc.boolean(), (by, stale) => {
        const shuffled = [...by].reverse();
        expect(sameHolders(hold(by), hold(shuffled, stale))).toBe(true);
        expect(sameHolders(null, hold(by))).toBe(false);
        expect(sameHolders(hold([...by, "other-holder-x"]), hold(by))).toBe(false);
      }),
    );
  });
});

describe("R-3.6.70: the moved-underneath notice", () => {
  const row = task("Write the docs");
  const ref = refOf(row);
  const priority: Op = { kind: "set_priority", task: ref, priority: "high" };

  it("is the hold the write went over when the row showed none", () => {
    expect(movedUnderneath(row, [priority], { held_before: hold(["sam"]) })).toEqual(hold(["sam"]));
    expect(movedUnderneath(row, [priority], { held_before: hold([]) })).toEqual(hold([]));
  });

  it("is the hold when the row showed other holders, none when it showed these", () => {
    const shown = { ...row, hold: hold(["agent:claude"]) };
    expect(movedUnderneath(shown, [priority], { held_before: hold(["sam"]) })).toEqual(hold(["sam"]));
    expect(movedUnderneath(shown, [priority], { held_before: hold(["agent:claude"], true) })).toBeNull();
  });

  it("is none when nobody held it, for a claim op, or for ops that name no task", () => {
    expect(movedUnderneath(row, [priority], { held_before: null })).toBeNull();
    expect(movedUnderneath(row, [priority], {})).toBeNull();
    expect(movedUnderneath(row, [{ kind: "claim_task", task: ref }], { held_before: hold(["sam"]) })).toBeNull();
    expect(movedUnderneath(row, [{ kind: "release_claim", task: ref }], { held_before: hold(["sam"]) })).toBeNull();
    expect(movedUnderneath(row, [{ kind: "create_folder", path: "x" }], { held_before: hold(["sam"]) })).toBeNull();
    expect(movedUnderneath(row, [], { held_before: hold(["sam"]) })).toBeNull();
  });
});

describe("R-3.6.70: Take this and Release claim apply", () => {
  it("Take this to an open task nobody holds, Release claim to a held one, whoever holds it", () => {
    const open = task("Open");
    expect([canTake(open), canRelease(open)]).toEqual([true, false]);
    for (const by of [[], ["sam"], ["agent:claude"]]) {
      const held = { ...open, hold: hold(by, by.length === 0) };
      expect([canTake(held), canRelease(held)]).toEqual([false, true]);
    }
    expect(canTake(task("Done", { status: "done" }))).toBe(false);
    expect(canTake(task("Dropped", { status: "cancelled" }))).toBe(false);
  });
});

describe("R-3.6.70: a refused claim in words", () => {
  const refused = (reason: ClaimRefusal) => errorReason(t, list, new CoreError("conflict", "refused", undefined, { kind: "claimRefused", reason }));

  it("says why, one sentence for each reason", () => {
    expect(refused({ reason: "held", hold: hold(["agent:claude"]) })).toBe("claude has already taken this task.");
    expect(refused({ reason: "held", hold: hold(["sam", "agent:claude"]) })).toBe("sam and claude have already taken this task.");
    expect(refused({ reason: "held", hold: hold([]) })).toBe(en["error.claimHeldSomeone"]);
    expect(refused({ reason: "done" })).toBe(en["error.claimDone"]);
    expect(refused({ reason: "cancelled" })).toBe(en["error.claimCancelled"]);
    expect(refused({ reason: "blocked" })).toBe("A blocker is still open, so this task can’t be taken yet.");
    expect(refused({ reason: "has_status", status: "Waiting" })).toBe("This task is marked “Waiting”, so it can’t be taken.");
    expect(refused({ reason: "not_assigned" })).toBe(en["error.claimNotAssigned"]);
    expect(refused({ reason: "assigned_to_others", assignees: ["sam", "mia"] })).toBe("This task is assigned to sam and mia, so it can’t be taken.");
  });

  it("a conflict without a refusal says what a conflict means", () => {
    expect(errorReason(t, list, new CoreError("conflict"))).toBe(en["error.conflict"]);
  });

  it("R-3.6.76: a read-only file is named rather than told to try again (the same helper, other refusal)", () => {
    const readOnly = new CoreError("conflict", "read-only", undefined, { kind: "readOnly", path: "/home/me/.zshrc" });
    expect(errorReason(t, list, readOnly)).toBe("/home/me/.zshrc is read-only, so it was left as it is.");
  });

  it("R-3.6.77: a refusal of the locked record of connections names the file and why, and says nothing was changed", () => {
    const path = "/home/me/.config/allmend/connections.json";
    const locked = (why: "unreadable" | "newerVersion") => errorReason(t, list, new CoreError("unavailable", "locked", undefined, { kind: "connectionsLocked", path, why }));
    expect(locked("unreadable")).toBe(`Can’t change connections now: Allmend can’t read its list of connections (${path}). Nothing was changed.`);
    expect(locked("newerVersion")).toBe(`Can’t change connections now: the list of connections (${path}) was saved by a newer version of Allmend. Nothing was changed.`);
  });
});
