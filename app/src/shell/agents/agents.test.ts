// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { AgentSummary, VaultId } from "../../core/types";
import { agentOf, task } from "../../test/fakeCore";
import { agentHandle, agentKey, agentOptions, colorsByName, groupAgents, shownAgentName, waitingDecisions } from "./agents";

const WORK = "v-work" as VaultId;

describe("R-3.6.82: one card per agent across the vaults", () => {
  it("merges a name's entries, its identity from the first vault that sets it, newest presence and change", () => {
    const a = task("A", { assignees: ["agent:claude"] });
    const b = task("B", { vault: WORK, assignees: ["agent:claude"] });
    const list: AgentSummary[] = [
      agentOf("claude", { color: "orange", presence: { last_seen: "2026-11-30T10:00:00Z", client: "x", read_only: false, mount: null }, last_change: "2026-11-30T11:00:00Z", assigned: [a] }),
      agentOf("bot"),
      agentOf("claude", { vault: WORK, label: "Claude", color: "pink", color_set: true, presence: { last_seen: "2026-11-30T12:00:00Z", client: "y", read_only: true, mount: null }, last_change: "2026-11-30T09:00:00Z", assigned: [b] }),
    ];
    const [claude, bot] = groupAgents(list);
    expect(claude?.name).toBe("claude");
    expect(claude?.label).toBe("Claude");
    expect(claude?.color).toBe("pink");
    expect(claude?.presence?.client).toBe("y");
    expect(claude?.lastChange).toBe("2026-11-30T11:00:00Z");
    expect(claude?.assigned.map((r) => r.title)).toEqual(["A", "B"]);
    expect(claude?.counts.assigned).toBe(2);
    expect(claude?.entries).toHaveLength(2);
    // Without activity, after the active ones, by name.
    expect(bot?.name).toBe("bot");
    expect(groupAgents([agentOf("b"), agentOf("a")]).map((c) => c.name)).toEqual(["a", "b"]);
    expect(shownAgentName({ name: "claude", label: null })).toBe("claude");
    // Keyed by the folded name, with the card's spelling (review question vault-core-session#2).
    expect(colorsByName(list).get("claude")).toEqual({ name: "claude", color: "pink", label: "Claude" });
  });

  it("counts each decision once for the badge, whoever waits on it", () => {
    const decision = task("Decide");
    const other = task("Other");
    const list = [
      agentOf("claude", { waiting: [{ decision, waiting: [task("X")] }] }),
      agentOf("bot", { waiting: [{ decision, waiting: [task("Y")] }, { decision: other, waiting: [task("Z")] }] }),
    ];
    expect(waitingDecisions(list)).toBe(2);
    expect(waitingDecisions([])).toBe(0);
  });

  it("keeps every entry and orders the cards by activity, for any lists", () => {
    const entry = fc.record({
      name: fc.constantFrom("a", "b", "c"),
      vault: fc.constantFrom("v1", "v2"),
      seen: fc.option(fc.integer({ min: 0, max: 1e6 }), { nil: null }),
      changed: fc.option(fc.integer({ min: 0, max: 1e6 }), { nil: null }),
    });
    fc.assert(
      fc.property(fc.array(entry, { maxLength: 8 }), (entries) => {
        const iso = (s: number) => new Date(Date.UTC(2026, 0, 1) + s * 1000).toISOString();
        const list = entries.map((e) =>
          agentOf(e.name, {
            vault: e.vault as VaultId,
            presence: e.seen === null ? null : { last_seen: iso(e.seen), client: null, read_only: false, mount: null },
            last_change: e.changed === null ? null : iso(e.changed),
          }),
        );
        const cards = groupAgents(list);
        expect(cards.reduce((n, c) => n + c.entries.length, 0)).toBe(list.length);
        expect(new Set(cards.map((c) => c.name)).size).toBe(cards.length);
        const active = cards.map((c) => Math.max(Date.parse(c.presence?.last_seen ?? "") || -Infinity, Date.parse(c.lastChange ?? "") || -Infinity));
        expect(active).toEqual([...active].sort((x, y) => y - x));
      }),
    );
  });
});

describe("review question vault-core-session#2: an agent's name folds case, as the core folds it", () => {
  it("folds as vault-core's eq_folded does", () => {
    expect(agentKey("Claude")).toBe("claude");
    expect(agentKey("CLAUDE")).toBe(agentKey("claude"));
    // NFD and NFC are one name; İ lowers to i and a combining dot, as Rust's char::to_lowercase.
    expect(agentKey("Cafe\u0301")).toBe(agentKey("CAFÉ"));
    expect(agentKey("İ")).toBe("i\u0307");
    // Each character on its own: a final Σ lowers to σ, not ς, as in the core.
    expect(agentKey("ΑΣ")).toBe("ασ");
    expect(agentHandle("claude")).toBe("agent:claude");
  });

  it("gives one card to the spellings of one agent across vaults, spelled as a vault's config.toml spells it", () => {
    const list: AgentSummary[] = [
      agentOf("claude", { assigned: [task("A")] }),
      agentOf("Claude", { vault: WORK, configured: true, label: "Helper", assigned: [task("B", { vault: WORK })] }),
    ];
    const cards = groupAgents(list);
    expect(cards.map((c) => c.name)).toEqual(["Claude"]);
    expect(cards[0]?.label).toBe("Helper");
    expect(cards[0]?.assigned.map((r) => r.title)).toEqual(["A", "B"]);
    // Without a configured one, the first vault's spelling.
    expect(groupAgents([agentOf("bOt"), agentOf("bot", { vault: WORK })]).map((c) => c.name)).toEqual(["bOt"]);
    expect(colorsByName(list).get(agentKey("CLAUDE"))?.name).toBe("Claude");
  });

  it("keeps the same cards whatever case the names are in", () => {
    fc.assert(
      fc.property(fc.array(fc.tuple(fc.constantFrom("claude", "bot", "codex"), fc.constantFrom("v1", "v2"), fc.integer({ min: 0, max: 255 })), { maxLength: 8 }), (entries) => {
        const spell = (name: string, mask: number) => Array.from(name, (c, i) => ((mask >> i % 8) & 1 ? c.toUpperCase() : c)).join("");
        const plain = groupAgents(entries.map(([name, vault]) => agentOf(name, { vault: vault as VaultId })));
        const cased = groupAgents(entries.map(([name, vault, mask]) => agentOf(spell(name, mask), { vault: vault as VaultId })));
        expect(cased.map((c) => agentKey(c.name)).sort()).toEqual(plain.map((c) => c.name).sort());
        expect(cased.map((c) => c.entries.length).sort()).toEqual(plain.map((c) => c.entries.length).sort());
      }),
    );
  });
});

describe("R-3.6.83, review question app-ui-editor#5: the One agent options", () => {
  it("adds the handle only to options whose text another option shows too", () => {
    const options = agentOptions(
      [
        { name: "claude", text: "Claude (agent)" },
        { name: "bot", text: "Claude (agent)" },
        { name: "helper", text: "claude (agent)" },
        { name: "codex", text: "Codex (agent)" },
      ],
      "en-US",
    );
    expect(options).toEqual([
      { name: "bot", text: "Claude (agent) · agent:bot" },
      { name: "claude", text: "Claude (agent) · agent:claude" },
      { name: "helper", text: "claude (agent) · agent:helper" },
      { name: "codex", text: "Codex (agent)" },
    ]);
    // An accent tells two texts apart.
    expect(agentOptions([{ name: "a", text: "Café" }, { name: "b", text: "Cafe" }], "en-US").map((o) => o.text)).toEqual(["Cafe", "Café"]);
    expect(agentOptions([], "en-US")).toEqual([]);
  });

  it("orders the options by their text with the locale's collation", () => {
    const agents = [
      { name: "z", text: "Zed" },
      { name: "o", text: "Ola" },
      { name: "oe", text: "Öz" },
    ];
    // Swedish puts Ö after Z; German files it with O.
    expect(agentOptions(agents, "sv").map((o) => o.name)).toEqual(["o", "z", "oe"]);
    expect(agentOptions(agents, "de-DE").map((o) => o.name)).toEqual(["o", "oe", "z"]);
    // Not by handle: the handle order would be o, oe, z in both.
    expect(agentOptions([{ name: "a", text: "Zed" }, { name: "b", text: "Ada" }], "en-US").map((o) => o.name)).toEqual(["b", "a"]);
  });
});
