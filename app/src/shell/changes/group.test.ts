// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { Actor, ChangeEntry, NotePath, VaultId } from "../../core/types";
import { present } from "../../test/render";
import { actorKey, GROUP_WINDOW_MS, groupChanges } from "./group";

const actors: Actor[] = ["agent:Claude", "user:me", "device:Phone", "external"];
const entry = (i: number, actor: Actor, minutesAgo: number, paths: string[], reviewed = true): ChangeEntry => ({
  id: `c-${String(i)}`,
  vault: "v" as VaultId,
  actor,
  at: new Date(Date.UTC(2026, 10, 25, 12) - minutesAgo * 60_000).toISOString(),
  op: "modify",
  paths: paths as NotePath[],
  undoable: true,
  reviewed,
  overwrote: null,
  events: [],
});

const feed = fc
  .array(fc.record({ actor: fc.constantFrom(...actors), gap: fc.integer({ min: 0, max: 40 }), file: fc.constantFrom("a.md", "b.md", "c.md"), reviewed: fc.boolean() }), { maxLength: 20 })
  .map((rows) => {
    let minutes = 0;
    return rows.map((r, i) => {
      minutes += r.gap;
      return entry(i, r.actor, minutes, [r.file], r.reviewed);
    });
  });

describe("R-3.6.23: the Changes feed's groups", () => {
  it("keeps every entry once, in order, each group one actor within the window", () => {
    fc.assert(
      fc.property(feed, (entries) => {
        const groups = groupChanges(entries);
        expect(groups.flatMap((g) => g.entries)).toEqual(entries);
        for (const g of groups) {
          expect(new Set(g.entries.map((e) => actorKey(e.actor))).size).toBe(1);
          g.entries.forEach((e, i) => {
            const next = g.entries[i + 1];
            if (next !== undefined) expect(Date.parse(e.at) - Date.parse(next.at)).toBeLessThanOrEqual(GROUP_WINDOW_MS);
          });
          expect(g.unreviewed).toBe(g.entries.filter((e) => !e.reviewed).length);
        }
      }),
    );
  });

  it("counts distinct files, and splits by actor and time", () => {
    const claude = present(actors[0]);
    const me = present(actors[1]);
    const groups = groupChanges([entry(1, claude, 0, ["a.md"]), entry(2, claude, 5, ["a.md", "b.md"]), entry(3, me, 6, ["a.md"]), entry(4, me, 60, ["c.md"])]);
    // An agent's key folds its name's case (review question vault-core-session#2; this pinned `agent:Claude`).
    expect(groups.map((g) => [actorKey(g.actor), g.entries.length, g.files])).toEqual([
      ["agent:claude", 2, 2],
      ["user:me", 1, 1],
      ["user:me", 1, 1],
    ]);
    expect(actors.map(actorKey)).toEqual(["agent:claude", "user:me", "device:Phone", "external"]);
  });

  it("keeps one agent's changes together whatever case its name is in, and no one else's", () => {
    // Review question vault-core-session#2: `agent:Claude` and `agent:claude` are one agent.
    const groups = groupChanges([entry(1, "agent:Claude", 0, ["a.md"]), entry(2, "agent:claude", 1, ["b.md"]), entry(3, "user:Me", 2, ["a.md"]), entry(4, "user:me", 3, ["a.md"])]);
    expect(groups.map((g) => [g.actor, g.entries.length])).toEqual([
      ["agent:Claude", 2],
      ["user:Me", 1],
      ["user:me", 1],
    ]);
  });
});
