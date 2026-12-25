// SPDX-License-Identifier: AGPL-3.0-or-later
// THIRD-PARTY-NOTICES.txt, which every desktop bundle carries (R-3.6.145; docs/proposals/
// publishing-pass.md Q11 (a); decision 2026-12-03-bundles-carry-third-party-notices-made-with-
// cargo-about): the licences of the third-party code the bundle ships, as MIT, BSD,
// Apache-2.0 and the others require next to a binary.
//
// - Rust: cargo-about (pinned in mise.toml) over the dependency trees of the programs a bundle
//   holds, offline (`--frozen`): the app (app/src-tauri) and the `allmend` CLI beside it
//   (crates/vault-cli) for the bundles' platforms (about.toml `targets`), and the two WebAssembly
//   modules the app's web build takes in (crates/vault-wasm, crates/pdf-wasm; vite.config.ts
//   `@vault-wasm`, `@pdf-wasm`) for wasm32: each licence text with the crates under it.
// - npm: the production packages of the lockfiles whose code the app's build takes in
//   (app/package-lock.json, crates/vault-wasm/js/package-lock.json), each with the licence file
//   it ships (`npm ci` installed them). Left out: packages for another operating system or CPU
//   (native Node add-ons, never in a web page's bundle) and those `licences.ts` says never ship.
//
// Before writing, the file is checked against the trees as cargo resolves them (`cargo tree`) and
// the lockfiles: every crate and package must be listed, or it fails and writes nothing. Tauri
// runs this before bundling (`src-tauri/tauri.bundle.json`), and the bundle takes the file in as
// a resource (`bundle.resources`); `make notices-check` runs it in the gate without writing.
//
// The server image carries its own (R-3.8.19; product owner 2026-12-25): `--for image` lists
// what the image ships instead, the server (crates/allmend-server) for the image's Linux platforms
// and the web app it serves (the same WebAssembly modules and npm packages), checked the same way;
// deploy/allmend-server/Dockerfile runs it in its `notices` stage.
//
// Run (from app/): node scripts/notices.ts [--for bundle|image] [--check] [--out <file>]

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { EXCEPTIONS, type Exception } from "./licences.ts";

/** Where the bundle takes the file from (relative to app/; `tauri.bundle.json`). */
export const NOTICES_OUT = "src-tauri/notices/THIRD-PARTY-NOTICES.txt";

/** The file's name in the bundle, which the shell opens (app/src-tauri/src/notices.rs). */
export const NOTICES_FILE = "THIRD-PARTY-NOTICES.txt";

/** The target the WebAssembly modules are built for (`make wasm`). */
export const WASM_TARGET = "wasm32-unknown-unknown";

/** A Rust program a desktop bundle holds. */
export interface Program {
  /** Its manifest, relative to the repository. */
  readonly manifest: string;
  /** Its package's Cargo name: its own crates are Allmend, not a third party. */
  readonly name: string;
  /** Built for the bundles' platforms (about.toml `targets`), or for wasm32 into the web build. */
  readonly build: "native" | "wasm";
}

/**
 * The programs a desktop bundle holds: the app and the CLI as native binaries, and the WebAssembly
 * modules the app's web build (its `dist`, which every bundle embeds) takes in.
 */
export const PROGRAMS: readonly Program[] = [
  { manifest: "app/src-tauri/Cargo.toml", name: "vault-app", build: "native" },
  { manifest: "crates/vault-cli/Cargo.toml", name: "vault-cli", build: "native" },
  { manifest: "crates/vault-wasm/Cargo.toml", name: "vault-wasm", build: "wasm" },
  { manifest: "crates/pdf-wasm/Cargo.toml", name: "pdf-wasm", build: "wasm" },
];

/**
 * The programs the server image holds: the server as a native binary, and the WebAssembly modules
 * the web app it serves takes in (the Dockerfile's `wasm` stage builds them).
 */
export const IMAGE_PROGRAMS: readonly Program[] = [
  { manifest: "crates/allmend-server/Cargo.toml", name: "allmend-server", build: "native" },
  { manifest: "crates/vault-wasm/Cargo.toml", name: "vault-wasm", build: "wasm" },
  { manifest: "crates/pdf-wasm/Cargo.toml", name: "pdf-wasm", build: "wasm" },
];

/**
 * The platforms the server image is built for: Linux on x86-64 and ARM64, the platforms of its
 * distroless base. One notices file covers an image built on either.
 */
export const IMAGE_TARGETS: readonly string[] = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"];

/** What a notices file is for: the desktop bundles, or the server image. */
export type Shipment = "bundle" | "image";

/** A shipment's programs and native targets (the bundles' are about.toml's `targets`). */
export function shipment(kind: Shipment, aboutToml: string): { readonly programs: readonly Program[]; readonly native: readonly string[] } {
  return kind === "image" ? { programs: IMAGE_PROGRAMS, native: IMAGE_TARGETS } : { programs: PROGRAMS, native: aboutTargets(aboutToml) };
}

/** The `--for` argument: `bundle` (the default) or `image`. */
export function shipmentArg(args: readonly string[]): Shipment {
  const at = args.indexOf("--for");
  if (at < 0) return "bundle";
  const value = args[at + 1];
  if (value === "bundle" || value === "image") return value;
  throw new Error(`--for takes bundle or image, not ${value ?? "nothing"}`);
}

/** The targets a program's crates are resolved for: the bundles' platforms, or wasm32. */
export function programTargets(build: Program["build"], native: readonly string[]): string[] {
  return build === "wasm" ? [WASM_TARGET] : [...native];
}

/** The npm lockfiles whose production packages the app's build takes in (relative to the repository). */
export const LOCKFILES = ["app/package-lock.json", "crates/vault-wasm/js/package-lock.json"] as const;

/** A crate or package: its name and version, as the file lists it. */
export interface Component {
  readonly name: string;
  readonly version: string;
  /** Its licence as its metadata states it (an SPDX expression), or null. */
  readonly licence: string | null;
}

/** One licence text and the crates cargo-about found it for. */
export interface LicenceText {
  readonly id: string;
  readonly name: string;
  readonly text: string;
  readonly usedBy: readonly string[];
}

/** The Rust half: every crate, and each licence text with its crates. */
export interface RustNotices {
  readonly crates: readonly Component[];
  readonly texts: readonly LicenceText[];
}

/** An npm package with the licence files it ships. */
export interface NpmPackage extends Component {
  readonly files: readonly { readonly name: string; readonly text: string }[];
}

const key = (c: { readonly name: string; readonly version: string }) => `${c.name} ${c.version}`;

interface AboutJson {
  readonly crates: readonly { readonly package: { readonly name: string; readonly version: string; readonly license?: string | null } }[];
  readonly licenses: readonly {
    readonly id: string;
    readonly name: string;
    readonly text: string;
    readonly used_by: readonly { readonly crate: { readonly name: string; readonly version: string } }[];
  }[];
}

/** cargo-about's JSON (`--format json`) of one or more runs, merged: crates and texts once each. */
export function rustNotices(runs: readonly string[]): RustNotices {
  const crates = new Map<string, Component>();
  const texts = new Map<string, { id: string; name: string; text: string; usedBy: Set<string> }>();
  for (const run of runs) {
    const about = JSON.parse(run) as AboutJson;
    for (const { package: p } of about.crates) crates.set(key(p), { name: p.name, version: p.version, licence: p.license ?? null });
    for (const licence of about.licenses) {
      const text = licence.text.trim();
      const id = `${licence.id}\n${text}`;
      const entry = texts.get(id) ?? { id: licence.id, name: licence.name, text, usedBy: new Set<string>() };
      for (const { crate } of licence.used_by) entry.usedBy.add(key(crate));
      texts.set(id, entry);
    }
  }
  const byKey = (a: { name: string; version: string }, b: { name: string; version: string }) => key(a).localeCompare(key(b), "en");
  return {
    crates: [...crates.values()].sort(byKey),
    texts: [...texts.values()]
      .map((t) => ({ id: t.id, name: t.name, text: t.text, usedBy: [...t.usedBy].sort((a, b) => a.localeCompare(b, "en")) }))
      .sort((a, b) => a.id.localeCompare(b.id, "en") || (a.usedBy[0] ?? "").localeCompare(b.usedBy[0] ?? "", "en")),
  };
}

/**
 * The third-party crates in `cargo tree --prefix none --format '{p}'` output: `name vX.Y.Z`
 * lines, the workspace's own (a path in parentheses) left out, each once.
 */
export function treeCrates(output: string): string[] {
  const crates = new Set<string>();
  for (const line of output.split("\n")) {
    const match = /^(\S+) v(\S+)(.*)$/.exec(line.trim());
    if (match === null) continue;
    const [, name = "", version = "", rest = ""] = match;
    // A path dependency is one of the workspace's crates: Allmend itself.
    if (/\((?:\/|[A-Za-z]:\\)/.test(rest)) continue;
    crates.add(`${name} ${version}`);
  }
  return [...crates].sort();
}

interface LockEntry {
  readonly name?: string;
  readonly version?: string;
  readonly license?: string;
  readonly dev?: boolean;
  readonly link?: boolean;
  readonly os?: readonly string[];
  readonly cpu?: readonly string[];
}

/** A lockfile path's package name: what follows its last `node_modules/`. */
export function packageName(path: string): string {
  return path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
}

/**
 * The packages of an npm lockfile (v2 or later) whose code a web page's bundle can take in: the
 * production ones (not dev-only, not a link to a folder of this repository), without those for
 * another system (`os`, `cpu`: native Node add-ons) or that `exceptions` say never ship.
 */
export function shippedPackages(lockfile: string, exceptions: readonly Exception[]): { readonly path: string; readonly component: Component }[] {
  const lock = JSON.parse(lockfile) as { packages?: Record<string, LockEntry> };
  if (lock.packages === undefined) throw new Error("the lockfile has no `packages` (lockfileVersion 2 or later)");
  const out: { path: string; component: Component }[] = [];
  for (const [path, entry] of Object.entries(lock.packages)) {
    if (path === "" || entry.dev === true || entry.link === true) continue;
    if (entry.os !== undefined || entry.cpu !== undefined) continue;
    const version = entry.version ?? "?";
    if (exceptions.some((e) => e.path === path && e.version === version && e.ships === false)) continue;
    out.push({ path, component: { name: entry.name ?? packageName(path), version, licence: entry.license ?? null } });
  }
  return out;
}

/** The licence files in a package's folder: LICENSE, LICENCE, COPYING, NOTICE, any extension. */
export function licenceFiles(names: readonly string[]): string[] {
  return names.filter((n) => /^(licen[cs]e|copying|notice)([.-].*)?$/i.test(n)).sort();
}

/** Every package's licence files, read from its installed folder under `root`; fails on a package without one. */
export function readPackages(root: string, shipped: readonly { readonly path: string; readonly component: Component }[]): NpmPackage[] {
  return shipped.map(({ path, component }) => {
    const dir = join(root, path);
    if (!existsSync(dir)) throw new Error(`${path} is not installed under ${root}: run npm ci first`);
    const names = licenceFiles(readdirSync(dir)).filter((n) => statSync(join(dir, n)).isFile());
    if (names.length === 0) throw new Error(`${path}@${component.version} ships no licence file`);
    return { ...component, files: names.map((name) => ({ name, text: readFileSync(join(dir, name), "utf8").trim() })) };
  });
}

const RULE = "=".repeat(78);
const LINE = "-".repeat(78);

/** The file: a heading, the lists of crates and packages, then each licence text with what it covers. */
export function render(version: string, source: string, rust: RustNotices, npm: readonly NpmPackage[]): string {
  const packages = [...new Map(npm.map((p) => [key(p), p])).values()].sort((a, b) => key(a).localeCompare(key(b), "en"));
  const out: string[] = [
    `Allmend ${version}: third-party notices`,
    "",
    "Allmend is free software under the GNU Affero General Public License, version 3 or later",
    `(the LICENSE file; source code: ${source}). It includes the`,
    "third-party software listed below, each under its own licence, reproduced in full.",
    "",
    RULE,
    `Rust crates (${String(rust.crates.length)})`,
    RULE,
    ...rust.crates.map((c) => `- ${key(c)} (${c.licence ?? "see its licence text below"})`),
    "",
    RULE,
    `npm packages (${String(packages.length)})`,
    RULE,
    ...packages.map((p) => `- ${key(p)} (${p.licence ?? "see its licence text below"})`),
    "",
    RULE,
    "Licence texts of the Rust crates",
    RULE,
  ];
  for (const t of rust.texts) out.push("", LINE, `${t.name} (${t.id})`, `Used by: ${t.usedBy.join(", ")}`, LINE, "", t.text);
  out.push("", RULE, "Licence texts of the npm packages", RULE);
  for (const p of packages) for (const f of p.files) out.push("", LINE, `${key(p)}: ${f.name}`, LINE, "", f.text);
  return `${out.join("\n")}\n`;
}

/** What `expected` names that the file's lists leave out (`- name version (…)` lines). */
export function unlisted(notices: string, expected: readonly string[]): string[] {
  const listed = new Set([...notices.matchAll(/^- (\S+) (\S+) \(/gm)].map((m) => `${m[1] ?? ""} ${m[2] ?? ""}`));
  return expected.filter((e) => !listed.has(e));
}

/** The web address of a package.json `repository.url` (`git+https://….git`). */
export function repositoryUrl(url: string): string {
  return url.replace(/^git\+/, "").replace(/\.git$/, "");
}

/** The `targets` of about.toml, which `cargo tree` is asked for too. */
export function aboutTargets(aboutToml: string): string[] {
  const list = /^targets\s*=\s*\[([\s\S]*?)\]/m.exec(aboutToml)?.[1];
  if (list === undefined) throw new Error("about.toml has no targets");
  return [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1] ?? "");
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const check = args.includes("--check");
  const kind = shipmentArg(args);
  const at = args.indexOf("--out");
  const app = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const repo = resolve(app, "..");
  if (kind === "image" && !check && (at < 0 || args[at + 1] === undefined)) throw new Error("--for image writes only where --out says");
  const out = at >= 0 && args[at + 1] !== undefined ? resolve(args[at + 1] ?? "") : join(app, NOTICES_OUT);
  const run = (command: string, argv: readonly string[]) => execFileSync(command, argv, { cwd: repo, encoding: "utf8", maxBuffer: 1 << 30 });
  const { programs, native: targets } = shipment(kind, readFileSync(join(repo, "about.toml"), "utf8"));
  // Every platform's crates, as Cargo.lock pins them (a build fetches only its own platform's),
  // so the runs below can be offline: cargo-about then reads licences from the crates alone and
  // never fetches one from a crate's repository (E6).
  run("cargo", ["fetch", "--locked"]);
  const rust = rustNotices(
    programs.map((p) =>
      run("cargo", ["about", "generate", "--format", "json", "--frozen", "--fail", "-c", "about.toml", "-m", p.manifest, ...programTargets(p.build, targets).flatMap((t) => ["--target", t])]),
    ),
  );
  // One `cargo tree` per kind of build, each for its own targets.
  const tree = [
    ...new Set(
      (["native", "wasm"] as const).flatMap((build) => {
        const built = programs.filter((p) => p.build === build);
        if (built.length === 0) return [];
        const triples = programTargets(build, targets);
        return treeCrates(
          run("cargo", ["tree", "--locked", "--offline", "-e", "normal,build", ...built.flatMap((p) => ["-p", p.name]), ...triples.flatMap((t) => ["--target", t]), "--prefix", "none", "--format", "{p}"]),
        );
      }),
    ),
  ];
  const shipped = LOCKFILES.flatMap((lockfile) => {
    const root = dirname(join(repo, lockfile));
    return readPackages(root, shippedPackages(readFileSync(join(repo, lockfile), "utf8"), EXCEPTIONS));
  });
  const pkg = JSON.parse(readFileSync(join(app, "package.json"), "utf8")) as { version: string; repository: { url: string } };
  const notices = render(pkg.version, repositoryUrl(pkg.repository.url), rust, shipped);
  const missing = unlisted(notices, [...tree, ...shipped.map(key)]);
  if (missing.length > 0) {
    process.stderr.write(`THIRD-PARTY-NOTICES.txt leaves out ${String(missing.length)} shipped crates or packages:\n${missing.map((m) => `  ${m}\n`).join("")}`);
    process.exit(1);
  }
  const summary = `${kind}: ${String(rust.crates.length)} crates, ${String(new Set(shipped.map(key)).size)} npm packages`;
  if (check) {
    process.stdout.write(`THIRD-PARTY-NOTICES.txt: complete (${summary})\n`);
  } else {
    mkdirSync(dirname(out), { recursive: true });
    writeFileSync(out, notices);
    process.stdout.write(`THIRD-PARTY-NOTICES.txt: ${out} (${summary})\n`);
  }
}
