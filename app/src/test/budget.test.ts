// SPDX-License-Identifier: AGPL-3.0-or-later
// The timing tests' budgets (crates/vault-wasm/js/test/budget.ts, which the app's timing tests use too): enforced unless CI asks for `report`, which only CI's
// gate does (decision 2026-12-12-ci-reports-the-typescript-timing-tests-times-too).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BUDGETS, budgetVerdict, REPORTED, withinBudget } from "@vault-wasm/js/test/budget";

const root = join(import.meta.dirname, "..", "..", "..");
const read = (path: string) => readFileSync(join(root, path), "utf8");

describe("the timing tests' budgets", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.restoreAllMocks();
  });

  /** The lines withinBudget writes to stderr while `check` runs. */
  function written(check: () => void): string[] {
    const lines: string[] = [];
    vi.spyOn(process.stderr, "write").mockImplementation((chunk: string | Uint8Array) => {
      lines.push(String(chunk));
      return true;
    });
    check();
    return lines;
  }

  it("withinBudget reads ALLMEND_SCALE_BUDGETS: over the budget it prints one line when CI asks for `report`, and fails without", () => {
    vi.stubEnv("ALLMEND_SCALE_BUDGETS", "report");
    const reported = written(() => {
      withinBudget("parse", 20, 16, "of 19, 20");
    });
    expect(reported).toEqual([`${REPORTED}: parse took 20.00 ms, budget 16 ms (of 19, 20)\n`]);
    vi.stubEnv("ALLMEND_SCALE_BUDGETS", undefined);
    expect(written(() => {
      expect(() => {
        withinBudget("parse", 20, 16);
      }).toThrow("parse took 20.00 ms, budget 16 ms");
    })).toEqual([]);
    vi.stubEnv("ALLMEND_SCALE_BUDGETS", "off");
    expect(() => {
      withinBudget("parse", 20, 16);
    }).toThrow(`${BUDGETS} is \`off\``);
  });

  it("withinBudget prints nothing for a time within its budget, enforced or reported", () => {
    for (const mode of [undefined, "report"]) {
      vi.stubEnv("ALLMEND_SCALE_BUDGETS", mode);
      expect(written(() => {
        withinBudget("parse", 9, 16);
      })).toEqual([]);
    }
  });

  it("a time within its budget passes, enforced or reported", () => {
    fc.assert(
      fc.property(fc.double({ min: 0, max: 1e4, noNaN: true }), fc.double({ min: 0, max: 1e4, noNaN: true }), (took, slack) => {
        const budget = took + slack + 0.001;
        expect(budgetVerdict("parse", took, budget, undefined)).toBeNull();
        expect(budgetVerdict("parse", took, budget, "report")).toBeNull();
      }),
    );
  });

  it("a time over its budget fails when enforced and is only reported when CI asks", () => {
    fc.assert(
      fc.property(fc.double({ min: 0, max: 1e4, noNaN: true }), fc.double({ min: 0, max: 1e4, noNaN: true }), (budget, over) => {
        const took = budget + over;
        expect(() => budgetVerdict("parse", took, budget, undefined)).toThrow(/parse took .* ms, budget/);
        expect(budgetVerdict("parse", took, budget, "report")?.startsWith(`${REPORTED}: parse took`)).toBe(true);
      }),
    );
    expect(budgetVerdict("parse", 18.77, 16, "report", "of 17.3, 18.8")).toBe(`${REPORTED}: parse took 18.77 ms, budget 16 ms (of 17.3, 18.8)`);
  });

  it("any other value fails, so a typo can't turn the check off", () => {
    for (const mode of ["", "Report", "off", "reports", "1"]) {
      expect(() => budgetVerdict("parse", 1, 16, mode)).toThrow(`${BUDGETS} is \`${mode}\``);
    }
  });

  // The budgets hold on the reference machine: only CI's gate step sets the variable, and never
  // the Makefile, the setup or the other workflows.
  it("only CI's gate asks for `report`", () => {
    expect(read(".github/workflows/check.yml")).toMatch(/- run: make check\n\s+env:\n\s+ALLMEND_SCALE_BUDGETS: report\n/);
    expect(read(".github/workflows/check.yml").match(/ALLMEND_SCALE_BUDGETS:/g)).toHaveLength(1);
    for (const path of ["Makefile", ".github/workflows/release.yml", "mise.toml", "scripts/setup.sh"]) {
      // Comments may name it (the Makefile's says CI sets it); no other line may.
      const lines = read(path).split("\n").filter((line) => !/^\s*#/.test(line));
      expect(lines.filter((line) => line.includes("ALLMEND_SCALE_BUDGETS")), path).toEqual([]);
    }
  });
});
