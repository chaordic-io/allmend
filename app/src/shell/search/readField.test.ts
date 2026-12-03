// SPDX-License-Identifier: AGPL-3.0-or-later
// The one field's text (R-3.6.54): a leading `>` asks for commands only; the rest is the words.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { COMMANDS_ONLY, readField } from "./SearchOrCommand";

describe("readField", () => {
  it("reads a leading > (after any spaces) as commands only, the rest trimmed as the words", () => {
    expect(readField("")).toEqual({ commandsOnly: false, query: "" });
    expect(readField("  plan  ")).toEqual({ commandsOnly: false, query: "plan" });
    expect(readField(">upcom")).toEqual({ commandsOnly: true, query: "upcom" });
    expect(readField(" >  upcom ")).toEqual({ commandsOnly: true, query: "upcom" });
    expect(readField(">")).toEqual({ commandsOnly: true, query: "" });
    // Only a leading one: `a > b` is words.
    expect(readField("a > b")).toEqual({ commandsOnly: false, query: "a > b" });
  });

  it("never loses a word: the query is the text trimmed, without the leading > when there is one", () => {
    fc.assert(
      fc.property(fc.string(), fc.boolean(), (rest, prefixed) => {
        const text = prefixed ? `${COMMANDS_ONLY}${rest}` : rest;
        const read = readField(text);
        const start = text.trimStart();
        expect(read.commandsOnly).toBe(start.startsWith(COMMANDS_ONLY));
        expect(read.query).toBe((read.commandsOnly ? start.slice(1) : start).trim());
        if (!read.commandsOnly) expect(read.query).toBe(text.trim());
      }),
    );
  });
});
