// SPDX-License-Identifier: AGPL-3.0-or-later
// The Notes tab's "Recent" list (R-3.6.1) where storage refuses it or holds something else.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/** A fresh copy of the module: it keeps what storage refused for the session. */
async function load() {
  vi.resetModules();
  return import("./recent");
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("R-3.6.1: the recent notes", () => {
  it("keeps the list for the session where storage refuses to write it (a private window)", async () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("refused", "QuotaExceededError");
    });
    const { recentNotes, rememberNote } = await load();
    rememberNote("v1", "a.md");
    rememberNote("v1", "b.md");
    expect(recentNotes()).toEqual([
      { vault: "v1", path: "b.md" },
      { vault: "v1", path: "a.md" },
    ]);
    expect(window.localStorage.getItem("recent-notes")).toBeNull();
  });

  it("goes back to storage once it takes the list again", async () => {
    const setItem = vi.spyOn(Storage.prototype, "setItem").mockImplementationOnce(() => {
      throw new DOMException("refused", "QuotaExceededError");
    });
    const { recentNotes, rememberNote } = await load();
    rememberNote("v1", "a.md");
    setItem.mockRestore();
    rememberNote("v1", "b.md");
    expect(JSON.parse(window.localStorage.getItem("recent-notes") ?? "null")).toEqual([
      { vault: "v1", path: "b.md" },
      { vault: "v1", path: "a.md" },
    ]);
    // What another window stores now is what the list shows: nothing held back overrides it.
    window.localStorage.setItem("recent-notes", JSON.stringify([{ vault: "v2", path: "c.md" }]));
    expect(recentNotes()).toEqual([{ vault: "v2", path: "c.md" }]);
  });

  it("reads a stored value that isn't a list of notes as an empty list, without throwing", async () => {
    const { recentNotes } = await load();
    for (const stored of ["not json", "{}", '[{"vault":1}]', "null", '"text"']) {
      window.localStorage.setItem("recent-notes", stored);
      expect(recentNotes(), stored).toEqual([]);
    }
    // Good entries beside bad ones are kept.
    window.localStorage.setItem("recent-notes", '[{"vault":"v1","path":"a.md"},{"path":"b.md"},7]');
    expect(recentNotes()).toEqual([{ vault: "v1", path: "a.md" }]);
  });

  it("answers the same array until the list changes, as useSyncExternalStore needs", async () => {
    const { recentNotes, rememberNote } = await load();
    rememberNote("v1", "a.md");
    const first = recentNotes();
    expect(recentNotes()).toBe(first);
    rememberNote("v1", "a.md"); // already at the top: nothing changes
    expect(recentNotes()).toBe(first);
    rememberNote("v1", "b.md");
    expect(recentNotes()).not.toBe(first);
  });
});

describe("R-3.6.148: Remove from Recent", () => {
  it("takes only that note of that vault off the list, and leaves a list without it as it is", async () => {
    const { forgetNote, recentNotes, rememberNote } = await load();
    rememberNote("v1", "a.md");
    rememberNote("v2", "a.md");
    rememberNote("v1", "b.md");
    forgetNote("v1", "a.md");
    expect(recentNotes()).toEqual([
      { vault: "v1", path: "b.md" },
      { vault: "v2", path: "a.md" },
    ]);
    expect(JSON.parse(window.localStorage.getItem("recent-notes") ?? "null")).toEqual(recentNotes());
    const before = recentNotes();
    forgetNote("v1", "gone.md");
    expect(recentNotes()).toBe(before);
  });
});
