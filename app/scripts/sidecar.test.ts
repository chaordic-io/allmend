// SPDX-License-Identifier: AGPL-3.0-or-later
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { hostTriple, plan, UNIVERSAL_MAC, universalPlan } from "./sidecar";

const APP = "/repo/app";
const LINUX = "x86_64-unknown-linux-gnu";

describe("the bundled CLI (R-3.6.74)", () => {
  it("reads the host triple from rustc", () => {
    expect(hostTriple("rustc 1.100.0\nbinary: rustc\nhost: aarch64-apple-darwin\nrelease: 1.100.0\n")).toBe("aarch64-apple-darwin");
    expect(() => hostTriple("rustc 1.100.0\n")).toThrow(/no host/);
  });

  it("builds a release CLI for the host into the shared target folder, named as externalBin expects", () => {
    const p = plan({}, LINUX, APP);
    expect(p.cargo).toEqual(["build", "--locked", "-p", "vault-cli", "--bin", "allmend", "--release"]);
    expect(p.from).toBe(join("/repo", "target", "release", "allmend"));
    expect(p.to).toBe(join(APP, "src-tauri", "binaries", `allmend-${LINUX}`));
    expect(plan({ TAURI_ENV_TARGET_TRIPLE: LINUX, CARGO_TARGET_DIR: "/t" }, LINUX, APP).from).toBe(join("/t", "release", "allmend"));
  });

  it("builds for another target with --target, and names a Windows program with .exe", () => {
    const p = plan({ TAURI_ENV_TARGET_TRIPLE: "x86_64-pc-windows-msvc" }, LINUX, APP);
    expect(p.cargo).toContain("--target");
    expect(p.from).toBe(join("/repo", "target", "x86_64-pc-windows-msvc", "release", "allmend.exe"));
    expect(p.to).toBe(join(APP, "src-tauri", "binaries", "allmend-x86_64-pc-windows-msvc.exe"));
    const native = plan({ TAURI_ENV_TARGET_TRIPLE: "x86_64-pc-windows-msvc" }, "x86_64-pc-windows-msvc", APP);
    expect(native.cargo).not.toContain("--target");
  });

  it("builds a universal macOS CLI from both architectures, joined by lipo (R-3.6.137)", () => {
    expect(universalPlan({ TAURI_ENV_TARGET_TRIPLE: "aarch64-apple-darwin" }, "aarch64-apple-darwin", APP)).toBeNull();
    expect(universalPlan({}, LINUX, APP)).toBeNull();
    const u = universalPlan({ TAURI_ENV_TARGET_TRIPLE: UNIVERSAL_MAC }, "aarch64-apple-darwin", APP);
    expect(u).not.toBeNull();
    if (u === null) return;
    expect(u.to).toBe(join(APP, "src-tauri", "binaries", "allmend-universal-apple-darwin"));
    // The host's architecture builds without --target (the workspace's cache), the other with it.
    expect(u.parts.map((p) => p.from)).toEqual([
      join("/repo", "target", "release", "allmend"),
      join("/repo", "target", "x86_64-apple-darwin", "release", "allmend"),
    ]);
    expect(u.parts[0]?.cargo).not.toContain("--target");
    expect(u.parts[1]?.cargo).toEqual(expect.arrayContaining(["--target", "x86_64-apple-darwin", "--release"]));
    expect(u.lipo).toEqual(["-create", "-output", u.to, ...u.parts.map((p) => p.from)]);
  });

  it("follows a debug bundle with a debug CLI", () => {
    const p = plan({ TAURI_ENV_DEBUG: "true" }, LINUX, APP);
    expect(p.cargo).not.toContain("--release");
    expect(p.from).toBe(join("/repo", "target", "debug", "allmend"));
  });

  it("is what the bundle config ships, and it runs before every bundle build", () => {
    const app = resolve(import.meta.dirname, "..");
    const config = JSON.parse(readFileSync(join(app, "src-tauri", "tauri.bundle.json"), "utf8")) as {
      build: { beforeBuildCommand: string };
      bundle: { externalBin: string[] };
    };
    expect(config.bundle.externalBin).toEqual(["binaries/allmend"]);
    expect(config.build.beforeBuildCommand).toContain("node scripts/sidecar.ts");
    // The plain config (dev, tests, e2e builds) carries no sidecar, so they need no CLI build.
    const plain = JSON.parse(readFileSync(join(app, "src-tauri", "tauri.conf.json"), "utf8")) as { bundle: Record<string, unknown> };
    expect(plain.bundle.externalBin).toBeUndefined();
    // Every bundle build passes the bundle config.
    const make = readFileSync(join(app, "..", "Makefile"), "utf8");
    const release = readFileSync(join(app, "..", ".github", "workflows", "release.yml"), "utf8");
    for (const [name, text] of [
      ["Makefile", make],
      ["release.yml", release],
    ] as const) {
      const builds = text.split("\n").filter((l) => l.includes("tauri build --bundles"));
      expect(builds.length, name).toBeGreaterThan(0);
      for (const line of builds) expect(line, name).toContain("--config src-tauri/tauri.bundle.json");
    }
  });
});
