// SPDX-License-Identifier: AGPL-3.0-or-later
// whenParsed: a caller waiting on the core's parse always hears back, with the parse or without.
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { coreParse } from "../../test/coreParse";
import { parseField, setParse, whenParsed, type Parser } from "./editorFormat";

const editor = (doc: string) => new EditorView({ state: EditorState.create({ doc, extensions: [parseField] }) });

describe("whenParsed", () => {
  it("runs on the core's parse of the latest text", async () => {
    const view = editor("/\n");
    const parser: Parser = {
      parse: (text) => Promise.resolve(coreParse("a.md", text)),
      apply: (v, doc, parsed) => {
        if (v.state.doc === doc) v.dispatch({ effects: setParse.of(parsed) });
      },
    };
    const gaveUp = vi.fn();
    const ran = await new Promise<boolean>((resolve) => {
      whenParsed(
        view,
        parser,
        () => {
          resolve(true);
        },
        gaveUp,
      );
    });
    expect(ran).toBe(true);
    expect(gaveUp).not.toHaveBeenCalled();
  });

  it("gives up, and says so, when the core's parse keeps failing", async () => {
    // Regression (review): it went quiet, so the "/" menu's query never settled and the menu
    // stayed shut for that editor.
    const view = editor("/\n");
    const parse = vi.fn(() => Promise.reject(new Error("parse failed")));
    const parser: Parser = { parse, apply: () => undefined };
    const run = vi.fn();
    await new Promise<void>((resolve) => {
      whenParsed(view, parser, run, resolve);
    });
    expect(run).not.toHaveBeenCalled();
    expect(parse.mock.calls.length).toBeGreaterThan(1);
  });
});
