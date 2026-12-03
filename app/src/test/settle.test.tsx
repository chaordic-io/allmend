// SPDX-License-Identifier: AGPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { useEffect, useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { settle } from "./settle";

/** Loads in two steps, as the app does after a write: a list, then what the list names. */
function Loads() {
  const [list, setList] = useState<string | null>(null);
  const [item, setItem] = useState<string | null>(null);
  useEffect(() => {
    void Promise.resolve("list").then(setList);
  }, []);
  useEffect(() => {
    if (list !== null) void Promise.resolve().then(() => Promise.resolve(`${list}, item`)).then(setItem);
  }, [list]);
  return <p>{item ?? list ?? "loading"}</p>;
}

describe("settle: the loads a test did not wait for finish inside act", () => {
  // Regression: "moves a note dropped onto a folder" failed now and then when the refresh after
  // the move landed after the test had ended, outside act. setup.ts settles before cleanup.
  it("lets chained loads finish, without an act warning", async () => {
    render(<Loads />);
    expect(screen.getByText("loading")).toBeInTheDocument();
    await settle();
    // No act warning either: setup.ts fails any test that logs one.
    expect(screen.getByText("list, item")).toBeInTheDocument();
  });

  it("returns at once under fake timers, which would never fire its timeout", async () => {
    vi.useFakeTimers();
    try {
      await settle();
    } finally {
      vi.useRealTimers();
    }
  });
});
