// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.100: a note's or task's link as the core writes it, for "Copy link" and drag to link; a
// task without an id gets one first; a drag carries what it links, and anything else links nothing.
import { describe, expect, it, vi } from "vitest";
import type { NotePath, TaskId } from "../../core/types";
import { createDemoCore } from "../../test/demoData";
import { idlessTask, VAULT } from "../../test/fakeCore";
import { LINK_DRAG, linkSourceOf, linkTextFor, offerLink, vaultOf, type LinkSource } from "./copyLink";

/** A drag's data, as a browser keeps it. */
function transfer(): DataTransfer {
  const data = new Map<string, string>();
  return {
    effectAllowed: "none",
    setData: (type: string, value: string) => {
      data.set(type, value);
    },
    getData: (type: string) => data.get(type) ?? "",
  } as unknown as DataTransfer;
}

describe("R-3.6.100: a link to copy or drag", () => {
  it("a note's is `[[…]]`, written by the core from the note it goes into", async () => {
    const core = createDemoCore();
    const source: LinkSource = { kind: "note", vault: VAULT.id, path: "projects/Plan.md" as NotePath };
    expect(await linkTextFor(core, source, () => undefined)).toBe("[[Plan]]");
    expect(core.applied).toEqual([]);
  });

  it("a task's is `[[@id]]`, giving a task without one an id first", async () => {
    const core = createDemoCore();
    const at = idlessTask(core);
    // The id given shows everywhere at once: a new revision, only when one was given.
    const bump = vi.fn();
    expect(await linkTextFor(core, { kind: "task", task: at }, bump)).toBe("[[@t-9z9z]]");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "ensure_id", task: at }]);
    expect(bump).toHaveBeenCalledTimes(1);
    expect(await linkTextFor(core, { kind: "task", task: { ...at, id: "t-1a2b" as TaskId } }, bump)).toBe("[[@t-1a2b]]");
    expect(core.applied).toHaveLength(1);
    expect(bump).toHaveBeenCalledTimes(1);
  });

  it("a task's dragged ref, id or none, is read back as it was sent", () => {
    for (const id of [null, "t-1a2b"]) {
      const data = transfer();
      const source: LinkSource = { kind: "task", task: { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 3, id: id as TaskId | null } };
      offerLink(data, source);
      expect(linkSourceOf(data)).toEqual(source);
    }
  });

  it("a drag carries what it links, offered as a link as well as a move", () => {
    const data = transfer();
    const source: LinkSource = { kind: "note", vault: VAULT.id, path: "Inbox.md" as NotePath };
    offerLink(data, source);
    expect(data.effectAllowed).toBe("linkMove");
    expect(linkSourceOf(data)).toEqual(source);
    expect(vaultOf(source)).toBe(VAULT.id);
  });

  it("anything else under the type, or nothing, links nothing", () => {
    expect(linkSourceOf(null)).toBeNull();
    expect(linkSourceOf(transfer())).toBeNull();
    // Regression (review): a note or task of the wrong shape threw in the editor's drop.
    const malformed = ['{"kind":"task"}', '{"kind":"note"}', '{"kind":"note","vault":"v","path":3}', '{"kind":"task","task":{"vault":"v","path":"a.md","line":"3","id":null}}', '{"kind":"task","task":{"vault":"v","path":"a.md","line":3}}', "null"];
    for (const raw of ["not json", "{}", '{"kind":"folder"}', "[]", ...malformed]) {
      const data = transfer();
      data.setData(LINK_DRAG, raw);
      expect(linkSourceOf(data), raw).toBeNull();
    }
  });
});
