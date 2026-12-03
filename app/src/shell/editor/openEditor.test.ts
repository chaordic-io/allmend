// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { ContentHash, NotePath, VaultId } from "../../core/types";
import { openEditorPaths, registerEditor, saveOpenEditor, saveOpenEditors, trackLeaving } from "./openEditor";
import { keepUnsaved, saveKeptVault, takeUnsaved, type Unsaved } from "./unsaved";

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

  it("E13: saves every open editor and waits for the last saves of closed ones before the window closes", async () => {
    let saved = 0;
    const stop = registerEditor("v-a", "One.md", () => {
      saved += 1;
      return Promise.resolve(null);
    });
    let land: (ok: boolean) => void = () => undefined;
    trackLeaving(new Promise<boolean>((resolve) => (land = resolve)));
    const all = saveOpenEditors();
    let settled = false;
    void all.then(() => (settled = true));
    await Promise.resolve();
    expect(settled).toBe(false);
    land(true);
    expect(await all).toBe(true);
    expect(saved).toBe(1);
    // An editor whose text can't be saved, or a closed one's save that failed: not all saved.
    const failing = registerEditor("v-a", "Two.md", () => Promise.resolve(new CoreError("io")));
    expect(await saveOpenEditors()).toBe(false);
    failing();
    trackLeaving(Promise.resolve(false));
    expect(await saveOpenEditors()).toBe(false);
    // Settled saves are no longer waited for.
    expect(await saveOpenEditors()).toBe(true);
    stop();
  });

  it("E13: tries again the text a closed editor couldn't save, and keeps the window open while it can't", async () => {
    const vault = "v-k" as VaultId;
    const path = "Kept.md" as NotePath;
    const kept: Unsaved = { text: "Typed", expected: "h1" as ContentHash };
    const written: Unsaved[] = [];
    let refuse = true;
    keepUnsaved(vault, path, kept, (unsaved) => {
      if (refuse) return Promise.reject(new CoreError("io"));
      written.push(unsaved);
      return Promise.resolve();
    });
    expect(await saveOpenEditors()).toBe(false);
    // Still kept, for when the note is opened again.
    refuse = false;
    expect(await saveOpenEditors()).toBe(true);
    expect(written).toEqual([kept]);
    // Saved: no longer kept, nor tried again.
    expect(takeUnsaved(vault, path)).toBeUndefined();
    expect(await saveOpenEditors()).toBe(true);
    expect(written).toHaveLength(1);
  });

  it("E13: a change made elsewhere says itself why kept text blocks it; the keeper reports only at the window's close and a vault's", async () => {
    const vault = "v-r" as VaultId;
    const path = "Reported.md" as NotePath;
    const reports: boolean[] = [];
    keepUnsaved(vault, path, { text: "Typed", expected: "h1" as ContentHash }, (_kept, report) => {
      reports.push(report);
      return Promise.reject(new CoreError("io"));
    });
    expect(await saveOpenEditor(vault, path)).toEqual(new CoreError("io"));
    expect(await saveKeptVault(vault)).toEqual(new CoreError("io"));
    expect(await saveOpenEditors()).toBe(false);
    expect(reports).toEqual([false, true, true]);
    takeUnsaved(vault, path);
  });
});
