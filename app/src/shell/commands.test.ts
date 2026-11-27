import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { filterCommands, matchesWords, type Command } from "./commands";

const command = (label: string, id = label): Command => ({ id, group: "actions", label, run: () => undefined });
const commands = fc.uniqueArray(fc.string({ maxLength: 12 }), { maxLength: 8 }).map((labels) => labels.map((l, i) => command(l, String(i))));

describe("filterCommands", () => {
  it("lists every command for an empty or blank query", () => {
    fc.assert(
      fc.property(commands, fc.constantFrom("", " ", "\t  "), (all, query) => {
        expect(filterCommands(all, query, "en-US")).toEqual(all);
      }),
    );
  });

  it("returns a subsequence of the commands, in order", () => {
    fc.assert(
      fc.property(commands, fc.string({ maxLength: 4 }), (all, query) => {
        const shown = filterCommands(all, query, "en-US");
        const positions = shown.map((c) => all.indexOf(c));
        expect(positions.every((p) => p >= 0)).toBe(true);
        expect([...positions].sort((a, b) => a - b)).toEqual(positions);
      }),
    );
  });

  it("always finds a command by its own label", () => {
    fc.assert(
      fc.property(commands, (all) => {
        for (const c of all) expect(filterCommands(all, c.label, "en-US")).toContain(c);
      }),
    );
  });

  it("ignores case and accents, and matches words in any order", () => {
    const all = [command("Aller à Aujourd’hui"), command("Ändringar"), command("Use dark theme")];
    expect(filterCommands(all, "aujourd", "fr-FR").map((c) => c.label)).toEqual(["Aller à Aujourd’hui"]);
    expect(filterCommands(all, "andr", "sv").map((c) => c.label)).toEqual(["Ändringar"]);
    expect(filterCommands(all, "theme DARK", "en-US").map((c) => c.label)).toEqual(["Use dark theme"]);
    expect(filterCommands(all, "nothing", "en-US")).toEqual([]);
  });
});

describe("matchesWords", () => {
  it("is what filterCommands keeps", () => {
    fc.assert(
      fc.property(commands, fc.string({ maxLength: 4 }), (all, query) => {
        expect(filterCommands(all, query, "en-US")).toEqual(all.filter((c) => matchesWords(c.label, query, "en-US")));
      }),
    );
    expect(matchesWords("Website relaunch", "relaunch WEB", "en-US")).toBe(true);
    expect(matchesWords("Website relaunch", "shop", "en-US")).toBe(false);
  });
});
