// SPDX-License-Identifier: AGPL-3.0-or-later
// Review finding test-support#1 (task app-sync/19): the journeys' build of allmend-server left the
// coverage run's rustc wrapper and cargo-llvm-cov's variables in its environment, so it could leave
// an instrumented server in the folder crates/test-support builds into, which cargo then took as
// up to date. It now leaves out what test-support's build leaves out.
import { describe, expect, it } from "vitest";
import { freePort, serverBuildEnv, testPorts } from "./syncServer";

describe("serverBuildEnv", () => {
  it("leaves out the coverage run's flags, wrapper and cargo-llvm-cov's variables", () => {
    const env = serverBuildEnv({
      PATH: "/bin",
      HOME: "/home/someone",
      RUSTFLAGS: "-C instrument-coverage",
      CARGO_ENCODED_RUSTFLAGS: "x",
      LLVM_PROFILE_FILE: "p",
      RUSTC_WRAPPER: "/w",
      RUSTC_WORKSPACE_WRAPPER: "/w",
      __CARGO_LLVM_COV_RUSTC_WRAPPER: "1",
      __CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS: "x",
      CARGO_LLVM_COV_TARGET_DIR: "t",
    });
    expect(env).toEqual({ PATH: "/bin", HOME: "/home/someone" });
  });
});

// Review finding test-support#1 (task app-sync/19): the server's and the proxy's ports came from
// port 0, the system's ephemeral range, which a container's published port can take before the
// server binds the one released. They now come from test-support's own range, below it.
describe("freePort", () => {
  it("takes test-support's range, below every system's ephemeral ports", () => {
    expect(testPorts()).toEqual({ start: 20_000, end: 32_768 });
  });

  it("gives ports in that range, free to listen on", async () => {
    const { start, end } = testPorts();
    for (let i = 0; i < 20; i++) {
      const port = await freePort();
      expect(port).toBeGreaterThanOrEqual(start);
      expect(port).toBeLessThan(end);
    }
  });
});
