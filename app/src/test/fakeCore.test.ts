// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import type { NotePath } from "../core/types";
import { createFakeCore, VAULT } from "./fakeCore";

describe("fakeCore", () => {
  it("refuses a suggestion search from a note outside one vault's scope, as both cores do (R-3.2.24)", async () => {
    const core = createFakeCore();
    const from = "Inbox.md" as NotePath;
    await expect(core.suggest({ kind: "all" }, "plan", ["notes"], from)).rejects.toMatchObject({ code: "invalid" });
    expect(core.suggested).toEqual([]);
    await expect(core.suggest({ kind: "all" }, "plan", ["notes"], null)).resolves.toEqual([]);
    await expect(core.suggest({ kind: "vault", vault: VAULT.id }, "plan", ["notes"], from)).resolves.toEqual([]);
  });
});
