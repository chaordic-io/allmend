// SPDX-License-Identifier: AGPL-3.0-or-later
import { act } from "@testing-library/react";
import { vi } from "vitest";

/**
 * Lets the work the app has started (a load after a write, the sidebar's lists after the first
 * render) finish inside act: a few macrotasks, after each of which act keeps flushing until React has no
 * work left. The fake cores answer in microtasks, so every such load lands within it. With fake
 * timers on, the timer would never fire; the test that set them drives the clock itself.
 */
export async function settle(): Promise<void> {
  if (vi.isFakeTimers()) return;
  // A load can start another when it lands (the notes tree reloads its folders, then the
  // projects whose closed folders it leaves out, R-3.6.60), each a macrotask later: a few rounds let a chain
  // finish, not only its first link.
  for (let round = 0; round < 4; round += 1) {
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  }
}
