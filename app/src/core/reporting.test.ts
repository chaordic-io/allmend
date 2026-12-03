// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it, vi } from "vitest";
import { createFakeCore } from "../test/fakeCore";
import { CoreError } from "./errors";
import { reportIfInternal, withErrorReports } from "./reporting";

describe("R-3.6.35: internal errors are reported", () => {
  it("reports a call that fails with internal, and rejects as before", async () => {
    const fake = createFakeCore();
    const report = vi.fn();
    const core = withErrorReports(fake, report);
    fake.failNext("listNotes", new CoreError("internal", "index broken"));
    await expect(core.listNotes({ kind: "all" })).rejects.toMatchObject({ code: "internal", message: "index broken" });
    expect(report).toHaveBeenCalledOnce();
    expect(report).toHaveBeenCalledWith(expect.objectContaining({ code: "internal" }), "listNotes");
  });

  it("never reports expected errors", async () => {
    const fake = createFakeCore();
    const report = vi.fn();
    const core = withErrorReports(fake, report);
    for (const code of ["notFound", "conflict", "invalid", "io", "unavailable"] as const) {
      fake.failNext("listNotes", new CoreError(code));
      await expect(core.listNotes({ kind: "all" })).rejects.toMatchObject({ code });
    }
    expect(await core.listVaults()).toEqual([]);
    expect(report).not.toHaveBeenCalled();
  });

  it("keeps events, and a report that throws never hides the error", async () => {
    const fake = createFakeCore();
    const core = withErrorReports(fake, () => {
      throw new Error("report broken");
    });
    const events: unknown[] = [];
    const stop = core.subscribe((e) => events.push(e));
    fake.emit({ kind: "timeZoneChanged" });
    stop();
    expect(events).toEqual([{ kind: "timeZoneChanged" }]);
    fake.failNext("listNotes", new CoreError("internal"));
    await expect(core.listNotes({ kind: "all" })).rejects.toMatchObject({ code: "internal" });
    // Anything else thrown counts as internal.
    const report = vi.fn();
    reportIfInternal(report, "a string", "refresh");
    reportIfInternal(report, { code: "io", message: "lapsed" }, "refresh");
    expect(report).toHaveBeenCalledOnce();
    expect(report).toHaveBeenCalledWith(expect.objectContaining({ code: "internal", message: "a string" }), "refresh");
  });
});
