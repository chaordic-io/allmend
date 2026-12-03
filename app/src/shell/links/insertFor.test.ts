// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import type { NotePath, SearchHit } from "../../core/types";
import { createDemoCore } from "../../test/demoData";
import { idlessTask, okResult, VAULT } from "../../test/fakeCore";
import { insertFor } from "./insertFor";

const hit = (insert: string, task: NonNullable<SearchHit["task"]> | null): SearchHit => ({ kind: "tasks", vault: VAULT.id, path: "Inbox.md" as NotePath, label: "Pay rent", insert, task });

describe("R-3.6.21: a picked task is linked by its id", () => {
  it("writes the suggestion as it is when it has one, asking nothing", async () => {
    const core = createDemoCore();
    expect(await insertFor(core, hit("@t-1a2b", null))).toBe("@t-1a2b");
    expect(core.applied).toEqual([]);
  });

  it("gives a task without an id one first, then links it by that id", async () => {
    const core = createDemoCore();
    const at = idlessTask(core);
    expect(await insertFor(core, hit("", at))).toBe("@t-9z9z");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "ensure_id", task: at }]);
  });

  it("fails rather than write an empty link when no id comes back", async () => {
    const core = createDemoCore();
    core.result = () => ({ ...okResult(), task: null });
    await expect(insertFor(core, hit("", { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 3, id: null }))).rejects.toMatchObject({ code: "internal" });
  });
});
