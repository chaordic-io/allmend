import { describe, expect, it } from "vitest";
import { openEditorPaths, registerEditor, saveOpenEditor } from "./openEditor";

describe("E13: the open editors, for a change to their note made elsewhere", () => {
  it("lists the notes open in a vault until their editors unregister", async () => {
    const saved: string[] = [];
    const flush = (path: string) => () => {
      saved.push(path);
      return Promise.resolve(null);
    };
    const offA = registerEditor("v1", "Work/Plan.md", flush("Work/Plan.md"));
    const offB = registerEditor("v2", "Inbox.md", flush("Inbox.md"));
    expect(openEditorPaths("v1")).toEqual(["Work/Plan.md"]);
    expect(openEditorPaths("v2")).toEqual(["Inbox.md"]);
    expect(await saveOpenEditor("v1", "Work/Plan.md")).toBeNull();
    expect(await saveOpenEditor("v1", "Inbox.md")).toBeNull();
    expect(saved).toEqual(["Work/Plan.md"]);
    offA();
    offB();
    expect(openEditorPaths("v1")).toEqual([]);
    expect(openEditorPaths("v2")).toEqual([]);
  });
});
