// SPDX-License-Identifier: AGPL-3.0-or-later
// The `allmend` CLI the desktop bundles carry (R-3.6.74; docs/proposals/agents-in-the-app.md §3.1):
// builds it and puts it where Tauri's `bundle.externalBin` takes it from,
// `src-tauri/binaries/allmend-<target triple>[.exe]`. Tauri runs this before building a bundle
// (`src-tauri/tauri.bundle.json`'s beforeBuildCommand), with the bundle's target triple in
// TAURI_ENV_TARGET_TRIPLE; the app copies the CLI to a stable per-user folder at its start
// (`src-tauri/src/cli_copy.rs`).
//
// A universal macOS bundle (`--target universal-apple-darwin`, release.yml; R-3.6.137) takes one
// program for both architectures: the CLI is built for each and joined with `lipo`.
//
// Run (from app/): node scripts/sidecar.ts

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** What to build and where to put it. */
export interface Plan {
  /** The arguments to `cargo`. */
  readonly cargo: readonly string[];
  /** The built CLI. */
  readonly from: string;
  /** Where `externalBin: ["binaries/allmend"]` expects it. */
  readonly to: string;
}

/** The host's target triple from `rustc -vV`'s `host:` line. */
export function hostTriple(rustcVersion: string): string {
  const host = /^host: (\S+)$/m.exec(rustcVersion)?.[1];
  if (host === undefined) throw new Error("`rustc -vV` names no host");
  return host;
}

/**
 * The plan for `target` (the bundle's triple, or the host's when not given): built for the host
 * without `--target`, so the build shares the workspace's cache; a release build unless Tauri
 * builds a debug bundle.
 */
export function plan(env: Readonly<Record<string, string | undefined>>, host: string, app: string): Plan {
  const target = env.TAURI_ENV_TARGET_TRIPLE ?? host;
  const debug = env.TAURI_ENV_DEBUG === "true";
  const exe = target.includes("windows") ? ".exe" : "";
  const targetDir = env.CARGO_TARGET_DIR ?? resolve(app, "..", "target");
  const profile = debug ? "debug" : "release";
  const cross = target === host ? [] : ["--target", target];
  return {
    cargo: ["build", "--locked", "-p", "vault-cli", "--bin", "allmend", ...(debug ? [] : ["--release"]), ...cross],
    from: join(targetDir, ...(target === host ? [] : [target]), profile, `allmend${exe}`),
    to: join(app, "src-tauri", "binaries", `allmend-${target}${exe}`),
  };
}

/** The target triple Tauri names a universal macOS build with. */
export const UNIVERSAL_MAC = "universal-apple-darwin";

/** The architectures a universal macOS program carries. */
export const UNIVERSAL_PARTS = ["aarch64-apple-darwin", "x86_64-apple-darwin"] as const;

/** A universal macOS CLI: one build per architecture, then `lipo` joins them into `to`. */
export interface UniversalPlan {
  readonly parts: readonly Plan[];
  /** The arguments to `lipo`. */
  readonly lipo: readonly string[];
  readonly to: string;
}

/** The plan for a universal macOS bundle, or `null` when the bundle is for one target. */
export function universalPlan(env: Readonly<Record<string, string | undefined>>, host: string, app: string): UniversalPlan | null {
  if (env.TAURI_ENV_TARGET_TRIPLE !== UNIVERSAL_MAC) return null;
  const parts = UNIVERSAL_PARTS.map((target) => plan({ ...env, TAURI_ENV_TARGET_TRIPLE: target }, host, app));
  const to = join(app, "src-tauri", "binaries", `allmend-${UNIVERSAL_MAC}`);
  return { parts, lipo: ["-create", "-output", to, ...parts.map((p) => p.from)], to };
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const app = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const host = hostTriple(execFileSync("rustc", ["-vV"], { encoding: "utf8" }));
  const universal = universalPlan(process.env, host, app);
  if (universal === null) {
    const p = plan(process.env, host, app);
    execFileSync("cargo", p.cargo, { stdio: "inherit", cwd: app });
    mkdirSync(dirname(p.to), { recursive: true });
    copyFileSync(p.from, p.to);
    process.stdout.write(`sidecar: ${p.to}\n`);
  } else {
    for (const p of universal.parts) execFileSync("cargo", p.cargo, { stdio: "inherit", cwd: app });
    mkdirSync(dirname(universal.to), { recursive: true });
    execFileSync("lipo", universal.lipo, { stdio: "inherit" });
    process.stdout.write(`sidecar: ${universal.to}\n`);
  }
}
