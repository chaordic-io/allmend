// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.122, R-3.10.45: how the app names, orders and matches the core's people list, and what the
// assignee combobox offers for a typed text.
import fc from "fast-check";
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import type { Person, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import type { MessageKey } from "../../i18n/messages";
import { assignable, assigneeOptions, labelHasHandle, matchPeople, orderPeople, personLabel } from "./people";

const intl = createIntl({ locale: "en-US", messages: en });
const t = (key: MessageKey, values?: Record<string, string | number>) => intl.formatMessage({ id: key }, values);
const V = "v-personal" as VaultId;

const person = (handle: string, extra: Partial<Person> = {}): Person => ({
  vault: V,
  handle,
  name: null,
  kind: handle.startsWith("agent:") ? "agent" : "person",
  sources: ["collaborator"],
  role: null,
  former: false,
  color: null,
  open_tasks: 0,
  ...extra,
});

const SAM = person("sam", { name: "Sam Meier" });
const ZOE = person("zoe", { name: "Zoë Brandt" });
const CLAUDE = person("agent:claude", { name: "Claude Code", sources: ["agent_config"], color: "orange" });
const CODEX = person("agent:codex", { sources: ["history"] });
const OLD = person("old", { sources: ["in_use"], former: true });
const LEE = person("lee", { sources: ["in_use"] });

describe("R-3.6.122: the people list's names", () => {
  it("names a person by display name, an agent as an agent, a former member by handle", () => {
    expect(personLabel(t, SAM)).toBe("Sam Meier");
    expect(personLabel(t, CLAUDE)).toBe("Claude Code (agent)");
    expect(personLabel(t, CODEX)).toBe("codex (agent)");
    expect(personLabel(t, OLD)).toBe("@old (former member)");
    expect(personLabel(t, LEE)).toBe("@lee");
    // The handle is shown beside the name only where the name doesn't hold it already.
    expect([SAM, CLAUDE, OLD, LEE].map(labelHasHandle)).toEqual([false, false, true, true]);
  });

  it("R-3.10.45: orders people, then agents, then handles in use only, each by the locale's collation", () => {
    const ordered = orderPeople([LEE, CODEX, ZOE, CLAUDE, SAM, OLD], "en-US");
    expect(ordered.map((p) => p.handle)).toEqual(["sam", "zoe", "agent:claude", "agent:codex", "lee", "old"]);
    // Swedish sorts Ö after Z; the core's order is a fallback the app re-sorts.
    const ostlund = person("ostlund", { name: "Östlund" });
    expect(orderPeople([ostlund, ZOE], "sv").map((p) => p.handle)).toEqual(["zoe", "ostlund"]);
    expect(orderPeople([ostlund, ZOE], "de-DE").map((p) => p.handle)).toEqual(["ostlund", "zoe"]);
  });

  it("matches every typed word in the name or the handle, ignoring case and accents, starts first", () => {
    const all = [SAM, ZOE, CLAUDE, CODEX, LEE];
    expect(matchPeople(all, "cla", "en-US").map((p) => p.handle)).toEqual(["agent:claude"]);
    expect(matchPeople(all, "@ZOE", "en-US").map((p) => p.handle)).toEqual(["zoe"]);
    expect(matchPeople(all, "zoe brandt", "en-US").map((p) => p.handle)).toEqual(["zoe"]);
    expect(matchPeople(all, "agent:co", "en-US").map((p) => p.handle)).toEqual(["agent:codex"]);
    // "e" is in several: those starting with it are none, so the order given stays.
    expect(matchPeople(all, "me", "en-US").map((p) => p.handle)).toEqual(["sam"]);
    expect(matchPeople(all, "", "en-US")).toHaveLength(5);
    expect(matchPeople([SAM, person("mel", { name: "Mel" })], "me", "en-US").map((p) => p.handle)).toEqual(["mel", "sam"]);
  });
});

describe("R-3.6.18: what capture's @ picker finds", () => {
  // Review question delta1#1 (recommended answer): capture finds people as the assignee combobox
  // and the `>` picker do, any word anywhere with those starting with it first; for a while it
  // matched only by the start, so "@chen" missed "Lee Chen".
  it("finds a word anywhere in the name or handle, those starting with it first", () => {
    const all = [SAM, ZOE, CLAUDE, CODEX, LEE];
    // "Claude Code" (its name) and agent:codex both hold "ode"; neither starts with it.
    expect(matchPeople(all, "ode", "en-US").map((p) => p.handle)).toEqual(["agent:claude", "agent:codex"]);
    expect(matchPeople(all, "cla", "en-US").map((p) => p.handle)).toEqual(["agent:claude"]);
    expect(matchPeople(all, "@", "en-US")).toHaveLength(5);
  });
});

describe("R-3.6.122: what the assignee combobox offers", () => {
  const base = { people: [SAM, ZOE, CLAUDE, LEE], assigned: ["sam"], synced: false, locale: "en-US" };

  it("leaves out the people assigned already", () => {
    const options = assigneeOptions({ ...base, text: "" });
    expect(options.map((o) => (o.kind === "person" ? o.person.handle : o.kind))).toEqual(["zoe", "agent:claude", "lee"]);
  });

  it("offers to assign a new handle, then to add the name as a collaborator, in a local vault", () => {
    expect(assigneeOptions({ ...base, text: "Lee Chen" })).toEqual([{ kind: "add", name: "Lee Chen" }]);
    expect(assigneeOptions({ ...base, text: "mia" })).toEqual([
      { kind: "assign", handle: "mia", anyway: false },
      { kind: "add", name: "mia" },
    ]);
    // A typed `@handle` is a handle, not a name to add.
    expect(assigneeOptions({ ...base, text: "@mia" })).toEqual([{ kind: "assign", handle: "mia", anyway: false }]);
    // A handle someone has, or that is assigned already, is offered as that person or not at all.
    expect(assigneeOptions({ ...base, text: "lee" }).map((o) => o.kind)).toEqual(["person"]);
    expect(assigneeOptions({ ...base, text: "SAM" })).toEqual([]);
  });

  it("offers \"Assign anyway\" and no collaborator in a synced vault", () => {
    expect(assigneeOptions({ ...base, synced: true, text: "mia" })).toEqual([{ kind: "assign", handle: "mia", anyway: true }]);
  });

  it("R-3.1.82: offers no collaborator when the collaborators file can't be read, only the handle", () => {
    expect(assigneeOptions({ ...base, membersDamaged: true, text: "mia" })).toEqual([{ kind: "assign", handle: "mia", anyway: false }]);
    expect(assigneeOptions({ ...base, membersDamaged: true, text: "Lee Chen" })).toEqual([]);
  });

  it("offers nothing the format can't hold", () => {
    expect(assignable("x)")).toBe(false);
    // Regression: a local vault still offered "Add “x)” as a collaborator" (R-3.6.122).
    expect(assigneeOptions({ people: [], text: "x)", assigned: [], synced: false, locale: "en-US" })).toEqual([]);
    expect(assignable("a b")).toBe(false);
    expect(assignable("agent:claude")).toBe(true);
    expect(assigneeOptions({ ...base, text: "@x)" })).toEqual([]);
  });

  it("never offers an assigned handle and every person offered matches every typed word (property)", () => {
    const handle = fc.stringMatching(/^[a-z][a-z0-9-]{0,6}$/);
    fc.assert(
      fc.property(fc.uniqueArray(handle, { maxLength: 8 }), fc.array(handle, { maxLength: 4 }), fc.string({ maxLength: 6 }), fc.boolean(), (handles, assigned, text, synced) => {
        const people = handles.map((h) => person(h));
        const options = assigneeOptions({ people, text, assigned, synced, locale: "en-US" });
        const taken = new Set(assigned);
        for (const o of options) {
          if (o.kind === "person") {
            expect(taken.has(o.person.handle)).toBe(false);
            expect(matchPeople([o.person], text, "en-US")).toHaveLength(1);
          }
          if (o.kind === "assign") {
            expect(assignable(o.handle)).toBe(true);
            expect(o.anyway).toBe(synced);
            expect(taken.has(o.handle) || handles.includes(o.handle)).toBe(false);
          }
          if (o.kind === "add") expect(synced).toBe(false);
        }
      }),
    );
  });
});
