// SPDX-License-Identifier: AGPL-3.0-or-later
// The tests' wall-clock limit (vite.config.ts): under coverage, the gate's run beside the other
// checks, it is wide enough that the machine's load can't fail a test (regression: "starts a long
// list with its parents folded" and "pages the feed" took 0.5 s alone and timed out at 5 s in the
// gate's parallel pass, 2026-12-14 on CI and 2026-12-18 here); in every other run it stays at
// Vitest's 5 s, so a slow test still shows.
import { expect, it } from "vitest";

it("is 60 s under coverage and 5 s otherwise", (ctx) => {
  const timeout = (ctx.task as { readonly timeout?: number }).timeout;
  expect(timeout).toBe(process.env["ALLMEND_COVERAGE"] === "1" ? 60_000 : 5_000);
});
