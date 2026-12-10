// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.99: where a typed "/" opens the menu, which items match what follows it, and the diagram
// fence it writes. The menu only offers: prose with a "/" types as before.
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import fc from "fast-check";
import { createIntl } from "react-intl";
import { describe, expect, it } from "vitest";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import type { MessageKey } from "../../i18n/messages";
import { coreParse } from "../../test/coreParse";
import { asEditorText } from "./sharedNote";
import { insertDiagram, insertMath, insertTemplate, procedureChange, runProcedureItem, SLASH_ITEMS, slashBlocked, slashMatches, slashStarts, utf8Column } from "./slashMenu";
import { coreEditProcedure } from "../../test/coreParse";
import type { ProcedureOp } from "../../core/types";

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

  it("all fifteen with nothing typed, in order", () => {
    // R-3.10.53 amends R-3.6.99: Decision, Section and Input are offered in a procedure note only.
    expect(slashMatches("", say, "en-US").map((i) => i.id)).toEqual(SLASH_ITEMS.filter((i) => i.procedure !== true).map((i) => i.id));
    // R-3.6.99 as amended by R-3.6.102 (docs/proposals/notes-round.md step 2): Math is the fourteenth.
    // R-3.6.104 (docs/proposals/notes-round.md step 5): Template is the fifteenth, last.
    expect(slashMatches("", say, "en-US")).toHaveLength(15);
    expect(SLASH_ITEMS.at(-1)?.id).toBe("template");
  });

  it("in a procedure note, Decision, Section and Input after Task, named as the cheat sheet names them (R-3.10.53)", () => {
    const ids = slashMatches("", say, "en-US", true).map((i) => i.id);
    expect(ids).toHaveLength(18);
    expect(ids.slice(0, 6)).toEqual(["link", "taskLink", "task", "decision", "section", "input"]);
    expect(ids.slice(6)).toEqual(slashMatches("", say, "en-US").slice(3).map((i) => i.id));
    expect(SLASH_ITEMS.filter((i) => i.procedure === true).map((i) => i.name)).toEqual(["procedure.helpDecision", "procedure.helpSection", "procedure.helpInput"]);
  });

  it("finds the procedure items by their names and the locale's keywords, never outside a procedure (R-3.10.53)", () => {
    const ids = (filter: string, procedure: boolean, s = say, locale = "en-US") => slashMatches(filter, s, locale, procedure).map((i) => i.id);
    expect(ids("decision", true)).toEqual(["decision"]);
    expect(ids("branch", true)).toEqual(["decision", "section"]);
    expect(ids("variable", true)).toEqual(["input"]);
    expect(ids("sect", true)).toEqual(["section"]);
    expect(ids("decision", false)).toEqual([]);
    expect(ids("variable", false)).toEqual([]);
    const sayDe = sayIn(de, "de-DE");
    expect(ids("verzweigung", true, sayDe, "de-DE")).toEqual(["decision", "section"]);
    expect(ids("angabe", true, sayDe, "de-DE")).toEqual(["input"]);
    expect(ids("platzhalter", false, sayDe, "de-DE")).toEqual([]);
  });

  it("finds Template by its name and keywords, and Date alone still by \"date\" (R-3.6.104)", () => {
    expect(slashMatches("templ", say, "en-US").map((i) => i.id)).toEqual(["template"]);
    expect(slashMatches("boilerplate", say, "en-US").map((i) => i.id)).toEqual(["template"]);
    expect(slashMatches("date", say, "en-US").map((i) => i.id)).toEqual(["date"]);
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

describe("R-3.6.102: Math in the \"/\" menu", () => {
  const say = sayIn(en, "en-US");
  const run = (doc: string, at: number) => {
    const state = EditorState.create({ doc, selection: EditorSelection.cursor(at) });
    const next = state.update(insertMath(state)).state;
    return { text: next.doc.toString(), cursor: next.selection.main.head };
  };

  it("is found by its name and the locale's words for a formula", () => {
    expect(slashMatches("math", say, "en-US").map((i) => i.id)).toEqual(["math"]);
    expect(slashMatches("equation", say, "en-US").map((i) => i.id)).toEqual(["math"]);
    expect(slashMatches("gleichung", sayIn(de, "de-DE"), "de-DE").map((i) => i.id)).toEqual(["math"]);
    expect(slashMatches("formel", sayIn(de, "de-DE"), "de-DE").map((i) => i.id)).toEqual(["math"]);
  });

  it("writes `$$`, an empty line with the cursor on it, `$$`: in a blank line's place, else after the line", () => {
    expect(run("a\n\nb", 2)).toEqual({ text: "a\n$$\n\n$$\nb", cursor: 5 });
    expect(run("Text", 4)).toEqual({ text: "Text\n$$\n\n$$", cursor: 8 });
  });
});

describe("R-3.6.104: \"/\" Template inserts the core's text (R-3.10.39)", () => {
  const run = (doc: string, at: number, text: string, cursor: number | null) => {
    const state = EditorState.create({ doc, selection: EditorSelection.cursor(Math.min(at, doc.length)) });
    const next = state.update(insertTemplate(state, at, text, cursor)).state;
    return { doc: next.doc.toString(), head: next.selection.main.head };
  };

  it("puts the text at the \"/\" and the cursor where `{{cursor}}` was, its byte offset read as UTF-16", () => {
    // "Café 🎉 " is 11 bytes in UTF-8 and 8 UTF-16 units: the cursor lands after the space.
    const text = "Café 🎉 \nmore";
    const bytes = new TextEncoder().encode("Café 🎉 ").length;
    expect(bytes).toBe(11);
    const { doc, head } = run("Top\n\nEnd", 4, text, bytes);
    expect(doc).toBe(`Top\n${text}\nEnd`);
    expect(head).toBe(4 + "Café 🎉 ".length);
  });

  it("puts the cursor after the text without a `{{cursor}}`, and keeps an \"at\" past the end in the note", () => {
    expect(run("ab", 1, "XYZ", null)).toEqual({ doc: "aXYZb", head: 4 });
    expect(run("ab", 9, "XY", null)).toEqual({ doc: "abXY", head: 4 });
  });

  it("is one change that leaves the text around it as it was, for any text and cursor", () => {
    fc.assert(
      fc.property(fc.string(), fc.string(), fc.nat(), (doc, text, pick) => {
        const at = pick % (doc.length + 1);
        const cursor = pick % (new TextEncoder().encode(text).length + 1);
        const { doc: out, head } = run(doc, at, text, cursor);
        expect(out).toBe(doc.slice(0, at) + text + doc.slice(at));
        expect(head).toBeGreaterThanOrEqual(at);
        expect(head).toBeLessThanOrEqual(at + text.length);
      }),
    );
  });

  it("keeps the cursor at `{{cursor}}` in a template with CRLF line breaks, and in the note without one", () => {
    // "A\r\nB\r\n" before the cursor: two `\r` the editor drops.
    expect(run("Top\n", 4, "A\r\nB\r\nC", 6)).toEqual({ doc: "Top\nA\nB\nC", head: 8 });
    // No `{{cursor}}` near the end of the note: after the text, inside the note.
    expect(run("ab", 2, "X\r\nY\r\n", null)).toEqual({ doc: "abX\nY\n", head: 6 });
  });

  it("puts the cursor where `{{cursor}}` was in the text the editor holds, whatever its line breaks", () => {
    const chars = fc.constantFrom("a", "\r", "\n", "é", "🎉");
    fc.assert(
      fc.property(fc.string({ unit: fc.constantFrom("a", "\n") }), fc.string({ unit: chars }), fc.string({ unit: chars }), fc.nat(), (doc, before, after, pick) => {
        const at = pick % (doc.length + 1);
        const cursor = new TextEncoder().encode(before).length;
        const { doc: out, head } = run(doc, at, before + after, cursor);
        expect(out).toBe(doc.slice(0, at) + asEditorText(before + after) + doc.slice(at));
        // Where `before` ends, unless it ends in a CRLF's `\r`: then at that line break.
        const kept = asEditorText(before.endsWith("\r") && after.startsWith("\n") ? before.slice(0, -1) : before);
        expect(head).toBe(at + kept.length);
      }),
    );
  });
});

describe("R-3.10.53: the core's procedure edit as one editor change", () => {
  it("counts the cursor's column in UTF-8 bytes, as the core does", () => {
    expect(utf8Column("- [ ] Café 🎉 x", 0)).toBe(0);
    expect(utf8Column("- [ ] Café 🎉 x", "- [ ] Café".length)).toBe(11);
    expect(utf8Column("- [ ] Café 🎉 x", "- [ ] Café 🎉 ".length)).toBe(17);
  });

  it("applies the core's byte spans and selection at the editor's positions, in a history step of its own", () => {
    // Non-ASCII before and between the changes: bytes and UTF-16 units differ.
    const text = "---\ntype: procedure\ninputs: [Kunde]\n---\n# Übergabe\n- [ ] Grüße an 🎉 ";
    const op: ProcedureOp = { kind: "input", name: "Größe", column: new TextEncoder().encode("- [ ] Grüße an 🎉 ").length };
    const edit = coreEditProcedure(text, 6, op);
    const state = EditorState.create({ doc: text });
    const tr = state.update(procedureChange(text, edit));
    expect(tr.state.doc.toString()).toBe("---\ntype: procedure\ninputs: [Kunde, Größe]\n---\n# Übergabe\n- [ ] Grüße an 🎉 {{Größe}}");
    expect(tr.state.selection.main.head).toBe(tr.state.doc.length);
    expect(tr.isUserEvent("input.format")).toBe(true);
    const decision = coreEditProcedure("---\ntype: procedure\n---\n# Ä\n\n", 5, { kind: "decision", question: "Frage?", yes: "Ja", no: "Nein", section: "Neuer Abschnitt" });
    const next = EditorState.create({ doc: "---\ntype: procedure\n---\n# Ä\n\n" }).update(procedureChange("---\ntype: procedure\n---\n# Ä\n\n", decision)).state;
    expect(next.sliceDoc(next.selection.main.from, next.selection.main.to)).toBe("Frage?");
  });

  it("gives the text the core's changes make, for any procedure body and cursor", () => {
    const chars = fc.constantFrom("a", " ", "\n", "é", "🎉", "- [ ] ", "## ");
    fc.assert(
      fc.property(fc.string({ unit: chars, maxLength: 40 }), fc.nat(), fc.constantFrom<ProcedureOp>({ kind: "section" }, { kind: "decision", question: "Q?", yes: "Y", no: "N", section: "S" }), (body, pick, op) => {
        const text = `---\ntype: procedure\n---\n# P\n${body}`;
        const lines = text.split("\n").length;
        const line = 5 + (pick % (lines - 4));
        let edit;
        try {
          edit = coreEditProcedure(text, line, op);
        } catch {
          return;
        }
        const bytes = new TextEncoder().encode(text);
        const decoder = new TextDecoder();
        let want = "";
        let from = 0;
        for (const c of edit.changes) {
          want += decoder.decode(bytes.slice(from, c.span.start)) + c.insert;
          from = c.span.end;
        }
        want += decoder.decode(bytes.slice(from));
        expect(EditorState.create({ doc: text }).update(procedureChange(text, edit)).state.doc.toString()).toBe(want);
      }),
    );
  });
});

describe("R-3.10.53: a procedure item asks again when the text changed while the core answered", () => {
  const head = "---\ntype: procedure\n---\n# P\n- [ ] Call ";
  const op: ProcedureOp = { kind: "input", name: "client", column: 0 };
  const view = (doc: string) => new EditorView({ state: EditorState.create({ doc, selection: EditorSelection.cursor(doc.length) }) });

  it("applies the core's edit of the text as it is now, never one of the text it asked about before", async () => {
    const editor = view(head);
    const asked: string[] = [];
    const ran = await runProcedureItem(editor, (text, line, column) => {
      asked.push(text);
      const edit = coreEditProcedure(text, line, { ...op, column });
      // Typed while the first answer was on its way.
      if (asked.length === 1) editor.dispatch({ changes: { from: editor.state.doc.length, insert: "x" }, selection: EditorSelection.cursor(editor.state.doc.length + 1) });
      return Promise.resolve(edit);
    });
    expect(ran).toBe(true);
    expect(asked).toEqual([head, `${head}x`]);
    expect(editor.state.doc.toString()).toBe("---\ntype: procedure\ninputs: [client]\n---\n# P\n- [ ] Call x{{client}}");
    editor.destroy();
  });

  it("gives up after three tries when the text never stays still, and writes nothing", async () => {
    const editor = view(head);
    let asks = 0;
    const ran = await runProcedureItem(editor, (text, line, column) => {
      asks++;
      const edit = coreEditProcedure(text, line, { ...op, column });
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: "x" } });
      return Promise.resolve(edit);
    });
    expect(ran).toBe(false);
    expect(asks).toBe(3);
    expect(editor.state.doc.toString()).toBe(`${head}xxx`);
    editor.destroy();
  });
});
