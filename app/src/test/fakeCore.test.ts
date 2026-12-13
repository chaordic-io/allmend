// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import type { NotePath } from "../core/types";
import { createFakeCore, detailOf, keyOf, refOf, task, VAULT } from "./fakeCore";

describe("fakeCore", () => {
  it("refuses a suggestion search from a note outside one vault's scope, as both cores do (R-3.2.24)", async () => {
    const core = createFakeCore();
    const from = "Inbox.md" as NotePath;
    await expect(core.suggest({ kind: "all" }, "plan", ["notes"], from)).rejects.toMatchObject({ code: "invalid" });
    expect(core.suggested).toEqual([]);
    await expect(core.suggest({ kind: "all" }, "plan", ["notes"], null)).resolves.toEqual([]);
    await expect(core.suggest({ kind: "vault", vault: VAULT.id }, "plan", ["notes"], from)).resolves.toEqual([]);
  });

  it("attaches to a task as the core does: a missing task refused, a taken name kept apart, the same bytes reused (app-ui#4)", async () => {
    const row = task("Pay the rent");
    const core = createFakeCore({ tasks: { inbox: [row] } });
    core.data.details[keyOf(refOf(row))] = detailOf(row);
    const gone = { ...refOf(row), line: row.line + 40 };
    await expect(core.attachToTask(gone, "plan.pdf", new Uint8Array([1]))).rejects.toMatchObject({ code: "notFound" });
    expect(core.data.files["attachments/plan.pdf"]).toBeUndefined();
    await expect(core.attachToTask(refOf(row), "plan.pdf", new Uint8Array([1]))).resolves.toEqual({ path: "attachments/plan.pdf", link: "[[attachments/plan.pdf]]" });
    await expect(core.attachToTask(refOf(row), "plan.pdf", new Uint8Array([2]))).resolves.toMatchObject({ path: "attachments/plan 2.pdf" });
    await expect(core.attachToTask(refOf(row), "plan.pdf", new Uint8Array([1]))).resolves.toMatchObject({ path: "attachments/plan.pdf" });
    expect(core.data.files["attachments/plan.pdf"]).toEqual(new Uint8Array([1]));
    expect(core.data.details[keyOf(refOf(row))]?.attachments).toEqual(["attachments/plan.pdf", "attachments/plan 2.pdf"]);
    expect(core.data.tasks["inbox"]?.[0]?.attachments).toBe(2);
  });
});
