// SPDX-License-Identifier: AGPL-3.0-or-later
import { act } from "@testing-library/react";
import { vi } from "vitest";
import { commitCount } from "./reactCommits";

/** Macrotask rounds in a row without a React commit, after which the app counts as settled. */
const QUIET_ROUNDS = 2;
/** The most rounds settle() waits: a chain this long is a bug, not something to wait out. */
const MAX_ROUNDS = 50;

/**
 * Lets the work the app has started (a load after a write, the sidebar's lists after the first
 * render) finish inside act: macrotask rounds, after each of which act keeps flushing until React
 * has no work left, until React has committed nothing for two rounds in a row. The fake cores
 * answer in microtasks, so every such load lands within it. With fake timers on, the timer would
 * never fire; the test that set them drives the clock itself.
 *
 * Until quiet, not a fixed number of rounds (R-3.6.154; decision
 * 2026-12-04-timing-claims-take-the-best-run-and-run-alone): a load can start another when it
 * lands (the notes tree reloads its folders, then the projects whose closed folders it leaves
 * out, R-3.6.60), and React's own scheduling of work begun outside act (while a findBy* waited)
 * splits it over more macrotasks on a loaded machine. Four fixed rounds then ended before the
 * last update, which landed outside act: TaskList's "carries its link too" failed a full gate
 * with an act warning on 2026-12-03, once in about 26 runs.
 */
export async function settle(): Promise<void> {
  if (vi.isFakeTimers()) return;
  let quiet = 0;
  for (let round = 0; round < MAX_ROUNDS && quiet < QUIET_ROUNDS; round += 1) {
    const before = commitCount();
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
    quiet = commitCount() === before ? quiet + 1 : 0;
  }
  // Said here, where the cause is, not later as an act warning or an unrelated failure.
  if (quiet < QUIET_ROUNDS) throw new Error(`settle(): React was still committing after ${String(MAX_ROUNDS)} rounds: an update that never ends`);
}

/**
 * Lets `ms` pass on the fake clock, inside act: the one way a test on a fake clock moves it.
 * Never `shouldAdvanceTime` (task app-sync/19): a fake clock that followed the real one let the
 * app's timers (the lists' 100 ms coalescing, the sidebar's and notices' reloads) fire between two
 * acts on a loaded machine, an act warning the gate saw on 2026-12-22. So a test on the fake clock
 * waits by no polling (findBy*, waitFor, settle()): each step lets time pass here, then looks.
 */
export async function passTime(ms = 500): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}
