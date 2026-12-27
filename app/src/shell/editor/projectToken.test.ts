// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's unknown-project check (docs/proposals/open-vaults-and-unknown-projects.md §Q6), on the
// core's own parse.
import { describe, expect, it } from "vitest";
import { coreParse } from "../../test/coreParse";
import { unknownProjectToken } from "./projectToken";

describe("unknownProjectToken", () => {
  it("compares a token with the keys exactly, as the core does (R-3.1.37; review app-ui-editor#1)", () => {
    const projects = [{ key: "acme" }, { key: "Web" }];
    const note = coreParse("Plan.md", "# Plan\n- [ ] Call Bob @project(Acme)\n- [ ] Call Sam @project(acme)\n- [ ] Site @project(web)\n- [ ] Site @project(Web)\n- [ ] No token\nText\n");
    expect(unknownProjectToken(note, 2, projects)).toBe("Acme");
    expect(unknownProjectToken(note, 3, projects)).toBeNull();
    expect(unknownProjectToken(note, 4, projects)).toBe("web");
    expect(unknownProjectToken(note, 5, projects)).toBeNull();
    expect(unknownProjectToken(note, 6, projects)).toBeNull();
    expect(unknownProjectToken(note, 7, projects)).toBeNull();
  });
});
