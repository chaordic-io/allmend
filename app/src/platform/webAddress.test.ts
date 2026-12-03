// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.13, R-3.10.13: only an absolute http or https address with a host opens as a web link.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { isWebAddress } from "./webAddress";

describe("isWebAddress", () => {
  it("accepts every http and https address", () => {
    fc.assert(
      fc.property(fc.webUrl({ validSchemes: ["http", "https"], withQueryParameters: true, withFragments: true }), (url) => {
        expect(isWebAddress(url)).toBe(true);
      }),
    );
  });

  it("refuses every other scheme, whatever follows it", () => {
    const scheme = fc.constantFrom("javascript", "data", "file", "mailto", "ftp", "blob", "vbscript", "about");
    fc.assert(
      fc.property(scheme, fc.string(), (s, rest) => {
        expect(isWebAddress(`${s}:${rest}`)).toBe(false);
      }),
    );
  });
});
