// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.26: every query parse error the core can report has words in the catalogues. This reads
// the Rust enum (crates/vault-core/src/query/error.rs), so a new kind there fails here first.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { QUERY_ERROR_MESSAGES, queryErrorMessage } from "./queryErrors";

const rust = readFileSync(join(import.meta.dirname, "../../../crates/vault-core/src/query/error.rs"), "utf8");
const enumBody = /pub enum ErrorKind \{([\s\S]*?)\n\}/.exec(rust)?.[1] ?? "";
const variants = [...enumBody.matchAll(/^\s{4}([A-Z][A-Za-z]+),$/gm)].map((m) => (m[1] ?? "").replace(/[A-Z]/g, (c, i: number) => (i === 0 ? c : `_${c}`)).toLowerCase());

describe("R-3.6.26: query errors in the UI's words", () => {
  it("covers exactly the core's error kinds", () => {
    expect(variants.length).toBeGreaterThan(10);
    expect(Object.keys(QUERY_ERROR_MESSAGES).sort()).toEqual([...variants].sort());
  });

  it("uses each kind's key, and a general message for a kind this build doesn't know", () => {
    expect(queryErrorMessage({ kind: "unknown_key", start: 0, end: 3 })).toBe("query.unknown_key");
    expect(queryErrorMessage({ kind: "from_the_future", start: 0, end: 0 })).toBe("query.invalid");
  });
});
