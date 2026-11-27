import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { matchTaskKey, nextPriority, TASK_KEYS } from "./taskKeys";

const press = (key: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean }> = {}) => ({
  key,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  ...mods,
});

describe("R-3.6.14: the task list's keys", () => {
  it("maps the keys from 06", () => {
    expect(Object.fromEntries(["j", "k", "x", "e", "t", "m", "d", "1", "4", "Enter", "o", "p"].map((k) => [k, matchTaskKey(press(k))]))).toEqual({
      j: "next",
      k: "previous",
      x: "toggle",
      e: "edit",
      t: "today",
      m: "tomorrow",
      d: "date",
      "1": "p1",
      "4": "p4",
      Enter: "detail",
      o: "source",
      p: "triage",
    });
  });

  it("leaves chords with Ctrl, Cmd or Alt to the app's shortcuts, and unknown keys alone", () => {
    fc.assert(
      fc.property(fc.constantFrom(...Object.keys(TASK_KEYS)), fc.constantFrom("ctrlKey", "metaKey", "altKey"), (key, mod) => {
        expect(matchTaskKey(press(key, { [mod]: true }))).toBeNull();
      }),
    );
    expect(matchTaskKey(press("toString"))).toBeNull();
    expect(matchTaskKey(press("q"))).toBeNull();
  });

  it("sets a priority, and pressing the same one again clears it", () => {
    expect(nextPriority("p1", null)).toBe(1);
    expect(nextPriority("p2", 1)).toBe(2);
    expect(nextPriority("p3", 3)).toBeNull();
  });
});
