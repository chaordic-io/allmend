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

/** Updates itself `steps` times, each a macrotask after the last: a chain of loads, each starting the next. */
function Chain({ steps }: { readonly steps: number }) {
  const [done, setDone] = useState(0);
  useEffect(() => {
    if (done >= steps) return;
    const timer = setTimeout(() => {
      setDone((n) => n + 1);
    }, 0);
    return () => {
      clearTimeout(timer);
    };
  }, [done, steps]);
  return <p>{`done ${String(done)}`}</p>;
}

describe("settle: until React is quiet, not a fixed number of rounds (R-3.6.154)", () => {
  it("waits out a chain of updates longer than a fixed few rounds, all inside act", async () => {
    // Regression: four fixed rounds ended before the fifth step, which then landed outside act
    // (an act warning, which fails the test through setup.ts).
    render(<Chain steps={8} />);
    await settle();
    expect(screen.getByText("done 8")).toBeInTheDocument();
  });

  it("ends soon when nothing is going on", async () => {
    render(<Chain steps={0} />);
    const started = performance.now();
    await settle();
    expect(screen.getByText("done 0")).toBeInTheDocument();
    // Not a budget: a guard against waiting out a fixed timeout, with a wide margin.
    expect(performance.now() - started).toBeLessThan(1_000);
  });

  // A component that commits on every round would let settle() return with work still going on;
  // it says so instead.
  it("fails when React never stops committing", async () => {
    render(<Forever />);
    try {
      await expect(settle()).rejects.toThrow(/still committing after 50 rounds/);
    } finally {
      forever.on = false;
    }
  });
});

/** Commits again on every macrotask, until it is told to stop (the test stops it, so cleanup can settle). */
const forever = { on: true };
function Forever() {
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!forever.on) return;
    const timer = setTimeout(() => {
      setN((x) => x + 1);
    }, 0);
    return () => {
      clearTimeout(timer);
    };
  }, [n]);
  return <p>{n}</p>;
}
