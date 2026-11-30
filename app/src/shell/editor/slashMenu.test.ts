// R-3.6.99: where a typed "/" opens the menu, which items match what follows it, and the diagram
// fence it writes. The menu only offers: prose with a "/" types as before.
import { EditorSelection, EditorState } from "@codemirror/state";
import fc from "fast-check";
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import type { MessageKey } from "../../i18n/messages";
import { coreParse } from "../../test/coreParse";
import { insertDiagram, SLASH_ITEMS, slashBlocked, slashMatches, slashStarts } from "./slashMenu";

const sayIn = (messages: Record<string, string>, locale: string) => {
  const intl = createIntl({ locale, messages });
  return (key: MessageKey) => intl.formatMessage({ id: key });
};

describe("R-3.6.99: where a \"/\" opens the menu", () => {
  it("at a line's start, after indentation, list, task or quote markers, or after a space or tab", () => {
    for (const before of ["", "  ", "\t", "- ", "1. ", "- [ ] ", "> ", ">", "> > ", "Some words "]) expect(slashStarts(before), JSON.stringify(before)).toBe(true);
  });

  it("never mid-word or in an address", () => {
    for (const before of ["and", "1", "https:", "https:/", "a.org", "x)"]) expect(slashStarts(before), before).toBe(false);
    fc.assert(
      fc.property(fc.string(), fc.constantFrom("a", "Z", "é", "9", ":", ".", "/", ")", "]", "_", "-"), (text, last) => {
        expect(slashStarts(text + last)).toBe(false);
      }),
    );
  });

  it("not in code, frontmatter or a link, by the core's parse", () => {
    const blocked = (text: string, marker = "/") => slashBlocked(coreParse("a.md", text), text, text.indexOf(marker));
    expect(blocked("---\ntitle: a /b\n---\n# T\n")).toBe(true);
    expect(blocked("```\nls /tmp\n```\n")).toBe(true);
    expect(blocked("    ls /tmp\n\nText\n")).toBe(true);
    expect(blocked("Run `cd /` now\n")).toBe(true);
    expect(blocked("See [[a /b]] here\n")).toBe(true);
    expect(blocked("See [x](https://e.org/a) /\n", " /")).toBe(false);
    expect(blocked("Plain /\n")).toBe(false);
  });
});

describe("R-3.6.99: the items", () => {
  const say = sayIn(en, "en-US");

  it("all thirteen with nothing typed, in order", () => {
    expect(slashMatches("", say, "en-US").map((i) => i.id)).toEqual(SLASH_ITEMS.map((i) => i.id));
    expect(SLASH_ITEMS).toHaveLength(13);
  });

  it("filtered by every word against the name and the locale's keywords, ignoring case and accents", () => {
    expect(slashMatches("tab", say, "en-US").map((i) => i.id)).toEqual(["table"]);
    expect(slashMatches("grid", say, "en-US").map((i) => i.id)).toEqual(["table"]);
    expect(slashMatches("mermaid", say, "en-US").map((i) => i.id)).toEqual(["diagram"]);
    expect(slashMatches("H2", say, "en-US").map((i) => i.id)).toEqual(["heading2"]);
    expect(slashMatches("zzz", say, "en-US")).toEqual([]);
    // German keywords, from its catalogue; "uberschrift" finds "Überschrift".
    const sayDe = sayIn(de, "de-DE");
    expect(slashMatches("raster", sayDe, "de-DE").map((i) => i.id)).toEqual(["table"]);
    expect(slashMatches("uberschrift h1", sayDe, "de-DE").map((i) => i.id)).toEqual(["heading1"]);
  });
});

describe("R-3.6.99: a diagram's fence", () => {
  const run = (doc: string, at: number) => {
    const state = EditorState.create({ doc, selection: EditorSelection.cursor(at) });
    const next = state.update(insertDiagram(state)).state;
    return { text: next.doc.toString(), cursor: next.selection.main.head };
  };

  it("takes a blank line's place, the cursor inside it", () => {
    expect(run("a\n\nb", 2)).toEqual({ text: "a\n```mermaid\n\n```\nb", cursor: 13 });
  });

  it("goes after a line with text", () => {
    const out = run("- item", 6);
    expect(out.text).toBe("- item\n```mermaid\n\n```");
    expect(out.text[out.cursor - 1]).toBe("\n");
    expect(out.text.slice(out.cursor)).toBe("\n```");
  });
});
