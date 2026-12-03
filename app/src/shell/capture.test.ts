// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { OffsetMap } from "../core/spans";
import { insertPick, pickerAt, rankProjects, shiftIgnored } from "./capture";

describe("R-3.6.18: chips turned back into text follow edits", () => {
  it("keeps an ignored span on the same words when text is typed before or after it", () => {
    fc.assert(
      fc.property(fc.string({ maxLength: 10 }), fc.string({ maxLength: 10 }), fc.string({ maxLength: 10 }), (before, after, typed) => {
        const words = "tomorrow";
        const text = `${before}${words}${after}`;
        const map = new OffsetMap(text);
        const span = { start: map.toByte(before.length), end: map.toByte(before.length + words.length) };
        const atStart = shiftIgnored(text, `${typed}${text}`, [span]);
        const next = `${typed}${text}`;
        const nextMap = new OffsetMap(next);
        for (const s of atStart) expect(next.slice(nextMap.toUnit(s.start), nextMap.toUnit(s.end))).toBe(words);
        const atEnd = shiftIgnored(text, `${text}${typed}`, [span]);
        expect(atEnd).toEqual([span]);
      }),
    );
  });

  it("drops a span the edit touched", () => {
    expect(shiftIgnored("call tomorrow", "call tomorow", [{ start: 5, end: 13 }])).toEqual([]);
    expect(shiftIgnored("same", "same", [{ start: 0, end: 4 }])).toEqual([{ start: 0, end: 4 }]);
  });
});

describe("R-3.6.18: the > and @ pickers", () => {
  it("finds the word being typed after > or @", () => {
    expect(pickerAt("Call Bob >Web", 13)).toEqual({ kind: "target", query: "Web", from: 9 });
    expect(pickerAt('Plan >"Web', 10)).toEqual({ kind: "target", query: "Web", from: 5 });
    expect(pickerAt("ask @sa", 7)).toEqual({ kind: "assign", query: "sa", from: 4 });
    expect(pickerAt(">", 1)).toEqual({ kind: "target", query: "", from: 0 });
    expect(pickerAt("mail a@b", 8)).toBeNull();
    expect(pickerAt("no picker", 9)).toBeNull();
  });

  it("writes the pick, quoting names with spaces", () => {
    expect(insertPick("Call >Web", 9, 5, ">", "Website relaunch")).toEqual({ text: 'Call >"Website relaunch" ', caret: 25 });
    expect(insertPick("ask @sa tomorrow", 7, 4, "@", "sam")).toEqual({ text: "ask @sam tomorrow", caret: 9 });
  });
});

describe("R-3.7.15: the # project picker", () => {
  it("finds the project being typed after #, never after an escaped \\#", () => {
    expect(pickerAt("Buy domain #Web", 15)).toEqual({ kind: "project", query: "Web", from: 11 });
    expect(pickerAt('Plan #"Web', 10)).toEqual({ kind: "project", query: "Web", from: 5 });
    expect(pickerAt("Issue \\#12", 10)).toBeNull();
    expect(pickerAt("a#b", 3)).toBeNull();
  });

  it("writes the pick with #, quoting names with spaces", () => {
    expect(insertPick("Buy #Web", 8, 4, "#", "Website relaunch")).toEqual({ text: 'Buy #"Website relaunch" ', caret: 24 });
  });

  const projects = [
    { key: "website", title: "Website relaunch", folder: "projects/Website relaunch" },
    { key: "garden", title: "Garden", folder: "projects/Garden" },
    { key: "q1", title: "New website for Q1", folder: "projects/New website for Q1" },
    { key: "cafe", title: "Café opening", folder: "projects/Café opening" },
  ];

  it("offers names that start with what is typed first, ignoring case and accents", () => {
    expect(rankProjects(projects, "web", "en-US").map((p) => p.key)).toEqual(["website", "q1"]);
    expect(rankProjects(projects, "CAFE", "en-US").map((p) => p.key)).toEqual(["cafe"]);
    expect(rankProjects(projects, "q1", "en-US").map((p) => p.key)).toEqual(["q1"]);
    expect(rankProjects(projects, "", "en-US")).toHaveLength(4);
  });

  it("only offers projects with every word typed, each once", () => {
    fc.assert(
      fc.property(fc.string({ maxLength: 8 }), (query) => {
        const ranked = rankProjects(projects, query, "en-US");
        expect(new Set(ranked).size).toBe(ranked.length);
        const fold = (t: string) => t.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
        for (const p of ranked) {
          const names = fold(`${p.title} ${p.key} ${p.folder}`);
          for (const word of fold(query).split(/\s+/).filter((w) => w !== "")) expect(names).toContain(word);
        }
      }),
    );
  });
});
