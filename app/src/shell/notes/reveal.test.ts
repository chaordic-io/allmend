// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.148, R-3.6.149: "Show in notes tree" and the vault menu's choice of an open vault reach the
// tree that shows the note, also one that mounts just after the request.
import { afterEach, describe, expect, it, vi } from "vitest";
import { onRevealInTree, revealInTree } from "./reveal";

afterEach(() => {
  vi.useRealTimers();
});

describe("R-3.6.148: show in notes tree", () => {
  it("reaches every listening tree; one that takes it ends the request", () => {
    const seen: string[] = [];
    const stop = onRevealInTree((request) => {
      seen.push(`${request.vault}|${request.path}`);
      return request.vault === "v1";
    });
    revealInTree("v1", "a/b.md");
    // Taken: a tree mounting later doesn't get it again.
    const late = vi.fn(() => true);
    const stopLate = onRevealInTree(late);
    expect(late).not.toHaveBeenCalled();
    expect(seen).toEqual(["v1|a/b.md"]);
    stop();
    stopLate();
  });

  it("gives a request no tree took to a tree that mounts a moment later, and not long after", () => {
    vi.useFakeTimers();
    revealInTree("v2", "");
    const soon = vi.fn(() => true);
    onRevealInTree(soon)();
    expect(soon).toHaveBeenCalledWith({ vault: "v2", path: "" });
    // Taken now: the next mount gets nothing.
    const next = vi.fn(() => true);
    onRevealInTree(next)();
    expect(next).not.toHaveBeenCalled();
    // One no tree takes expires.
    revealInTree("v3", "x.md");
    vi.advanceTimersByTime(2500);
    const later = vi.fn(() => true);
    onRevealInTree(later)();
    expect(later).not.toHaveBeenCalled();
  });
});
