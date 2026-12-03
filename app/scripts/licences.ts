// SPDX-License-Identifier: AGPL-3.0-or-later
// The licence check of what the npm side ships (E6; `make app-licences`). cargo-deny checks the
// Rust tree against deny.toml; this checks every production package in the npm lockfiles against
// the same allow list, read from deny.toml so there is one list. Anything else fails, unless it
// is an exception below, pinned to its version, with the reason it is acceptable.
//
// Run: node scripts/licences.ts <deny.toml> <package-lock.json>...

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** A production package that may ship although its licence is not on the allow list. */
export interface Exception {
  /** Its lockfile path, e.g. `node_modules/elkjs`. */
  readonly path: string;
  /** The exact version the reason was checked for; another version is checked afresh. */
  readonly version: string;
  /** The licence the lockfile gives (`null`: none). */
  readonly licence: string | null;
  readonly reason: string;
  /** A file (relative to app/) that must contain `contains`, as what keeps the reason true. */
  readonly guard?: { readonly file: string; readonly contains: string };
  /** False when its code never reaches the build, so the third-party notices leave it out (scripts/notices.ts). */
  readonly ships?: false;
}

export const EXCEPTIONS: readonly Exception[] = [
  {
    path: "node_modules/elkjs",
    version: "0.12.1",
    licence: "EPL-2.0 OR GPL-3.0-or-later",
    reason:
      "never ships: vite.config.ts replaces mermaid's optional ELK layout (elkjs/lib/elk.bundled.js) with a stub (docs/SPEC.md R-3.6.48)",
    guard: { file: "vite.config.ts", contains: '"elkjs/lib/elk.bundled.js": fileURLToPath(new URL("./src/shell/editor/elkStub.ts"' },
    ships: false,
  },
  {
    path: "node_modules/khroma",
    version: "2.1.0",
    licence: null,
    reason: "MIT: its package.json names no licence, but the licence file it ships is the MIT licence",
  },
  {
    path: "node_modules/robust-predicates",
    version: "3.0.3",
    licence: "Unlicense",
    reason:
      "a public-domain dedication, as CC0-1.0, which deny.toml allows; GPLv3-compatible on the FSF licence list, so fit for AGPL-3.0-or-later (docs/proposals/publishing-pass.md §2)",
  },
];

/** The `allow` list of deny.toml's `[licenses]` table. */
export function allowList(denyToml: string): Set<string> {
  const table = /^\[licenses\]\s*$([\s\S]*?)(?=^\[)/m.exec(denyToml)?.[1] ?? "";
  const list = /^allow\s*=\s*\[([\s\S]*?)^\]/m.exec(table)?.[1];
  if (list === undefined) throw new Error("deny.toml has no [licenses] allow list");
  const ids = list
    .split("\n")
    .map((line) => line.replace(/#.*$/, ""))
    .flatMap((line) => [...line.matchAll(/"([^"]+)"/g)].map((m) => m[1] ?? ""));
  return new Set(ids);
}

/**
 * Whether an SPDX expression is satisfied by the allow list: an `OR` needs one side allowed, an
 * `AND` both; `A WITH B` must be allowed as written. Anything that does not parse is not allowed.
 */
export function allowed(expression: string, allow: ReadonlySet<string>): boolean {
  const tokens = expression.match(/\(|\)|[^\s()]+/g) ?? [];
  let at = 0;
  const peek = () => tokens[at];
  const or = (): boolean | null => {
    let ok = and();
    while (ok !== null && peek() === "OR") {
      at += 1;
      const next = and();
      ok = next === null ? null : ok || next;
    }
    return ok;
  };
  const and = (): boolean | null => {
    let ok = atom();
    while (ok !== null && peek() === "AND") {
      at += 1;
      const next = atom();
      ok = next === null ? null : ok && next;
    }
    return ok;
  };
  const atom = (): boolean | null => {
    const token = tokens[at];
    at += 1;
    if (token === "(") {
      const inner = or();
      if (tokens[at] !== ")") return null;
      at += 1;
      return inner;
    }
    if (token === undefined || ["(", ")", "AND", "OR", "WITH"].includes(token)) return null;
    if (peek() === "WITH") {
      const exception = tokens[at + 1];
      if (exception === undefined || ["(", ")", "AND", "OR", "WITH"].includes(exception)) return null;
      at += 2;
      return allow.has(`${token} WITH ${exception}`);
    }
    return allow.has(token);
  };
  const ok = or();
  return ok === true && at === tokens.length;
}

interface LockEntry {
  readonly version?: string;
  readonly license?: string;
  readonly dev?: boolean;
  readonly link?: boolean;
}

/**
 * The problems with one lockfile's production packages (dev-only ones are left out; a package a
 * dev tool and a shipped one both need is checked). `read` reads a guard's file.
 */
export function problems(
  lockfile: string,
  allow: ReadonlySet<string>,
  exceptions: readonly Exception[],
  read: (file: string) => string,
): string[] {
  const lock = JSON.parse(lockfile) as { packages?: Record<string, LockEntry> };
  if (lock.packages === undefined) return ["the lockfile has no `packages` (lockfileVersion 2 or later)"];
  const out: string[] = [];
  for (const [path, entry] of Object.entries(lock.packages)) {
    if (path === "" || entry.dev === true || entry.link === true) continue;
    const licence = entry.license ?? null;
    if (licence !== null && allowed(licence, allow)) continue;
    const version = entry.version ?? "?";
    const exception = exceptions.find((e) => e.path === path && e.version === version && e.licence === licence);
    const named = `${path}@${version} (${licence ?? "no licence given"})`;
    if (exception === undefined) {
      out.push(`${named} is not on deny.toml's allow list and has no exception`);
    } else if (exception.guard !== undefined && !read(exception.guard.file).includes(exception.guard.contains)) {
      out.push(`${named}: its exception needs ${exception.guard.file} to contain ${exception.guard.contains}`);
    }
  }
  return out;
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [deny, ...lockfiles] = process.argv.slice(2);
  if (deny === undefined || lockfiles.length === 0) {
    process.stderr.write("usage: node scripts/licences.ts <deny.toml> <package-lock.json>...\n");
    process.exit(2);
  }
  const allow = allowList(readFileSync(deny, "utf8"));
  const app = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const found = lockfiles.flatMap((file) =>
    problems(readFileSync(file, "utf8"), allow, EXCEPTIONS, (f) => readFileSync(resolve(app, f), "utf8")).map((p) => `${file}: ${p}`),
  );
  for (const p of found) process.stderr.write(`${p}\n`);
  process.exit(found.length === 0 ? 0 : 1);
}
