// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.96: link chips: what each shows and says from its state, which links get one, and when
// their states are asked for (once per set of targets, never while typing prose, again on a new
// revision).
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import type { LinkQuery, LinkState, NotePath, ParsedNote } from "../../core/types";
import { intlFor } from "../../test/intl";
import en from "../../i18n/locales/en-US.json";
import deDE from "../../i18n/locales/de-DE.json";
import { coreParse } from "../../test/coreParse";
import { contrast, cssRule, schemeTokens, token } from "../../test/css";
import { SCHEMES } from "../../theme/theme";
import { parseField, setParse } from "./editorFormat";
import { chipLinks, chipView, linkKey, statusWords, linkStatesField, linkStatesSync, refreshLinkStates, type LinkSpecData } from "./linkChips";

const { t, list } = intlFor("en-US", en);
const note = (target: string, extra: Partial<LinkSpecData> = {}): LinkSpecData => ({ link: { kind: "note", syntax: "wiki", target }, heading: null, text: null, ...extra });
const task = (target: string, text: string | null = null): LinkSpecData => ({ link: { kind: "task", syntax: "wiki", target }, heading: null, text });

describe("R-3.6.96: what a chip shows and says", () => {
  it("a note by its title, or the link's own text, or `Title › Heading`", () => {
    const state: LinkState = { kind: "note", path: "Q3 plan.md" as NotePath, title: "Q3 plan", heading_found: null };
    expect(chipView(note("Q3"), state, t, list)).toMatchObject({ kind: "note", text: "Q3 plan", label: "Note: Q3 plan" });
    expect(chipView(note("Q3", { text: "the plan" }), state, t, list).text).toBe("the plan");
    expect(chipView(note("Q3", { heading: "Budget" }), state, t, list).text).toBe("Q3 plan › Budget");
  });

  // Regression: a section link whose heading was deleted or renamed still drew as a working
  // note chip; the core said `heading_found: false` and the chip didn't read it.
  it("a section link whose heading isn't in the note as a missing link, saying which", () => {
    const gone: LinkState = { kind: "note", path: "Q3 plan.md" as NotePath, title: "Q3 plan", heading_found: false };
    expect(chipView(note("Q3", { heading: "Budget" }), gone, t, list)).toMatchObject({ kind: "missing", text: "Q3 plan › Budget", label: "Missing link: “Budget” isn’t in “Q3 plan”" });
    expect(chipView(note("Q3", { heading: "Budget", text: "the budget" }), gone, t, list)).toMatchObject({ kind: "missing", text: "the budget" });
    expect(chipView(note("Q3", { heading: "Budget" }), { ...gone, heading_found: true }, t, list).kind).toBe("note");
  });

  // "Taken by", as the task's row says it (R-3.6.70; review question app-ui-core#1, assumed
  // 2026-11-30): it said "Held by", a second word for the same state.
  it("a task with its box, its state in words and in its name", () => {
    const state: LinkState = { kind: "task", path: "Inbox.md" as NotePath, line: 3, title: "Send invoice", status: "open", status_name: "In review", blocked: true, held_by: ["agent:claude"] };
    const view = chipView(task("t-aaaa"), state, t, list);
    expect(view).toMatchObject({ kind: "task", text: "Send invoice", check: "open", marks: ["Blocked", "In review", "Taken by claude"] });
    expect(view.label).toBe("Task: Send invoice, Blocked, In review, Taken by claude");
    const done = chipView(task("t-aaaa"), { ...state, status: "done", status_name: null, blocked: false, held_by: [] }, t, list);
    expect(done).toMatchObject({ check: "done", marks: [], label: "Task: Send invoice, done" });
  });

  it("names a task's holders as the locale lists names, as the hold chip does", () => {
    // Regression (review): the holders were joined with ", " in every language.
    const state: LinkState = { kind: "task", path: "Inbox.md" as NotePath, line: 3, title: "Send invoice", status: "open", status_name: null, blocked: false, held_by: ["sam", "agent:claude"] };
    expect(chipView(task("t-aaaa"), state, t, list).marks).toEqual(["Taken by sam and claude"]);
    const { t: deT, list: deList } = intlFor("de-DE", deDE);
    expect(chipView(task("t-aaaa"), state, deT, deList).marks).toEqual([deT("task.heldBy", { names: "sam und claude" })]);
  });

  it("says a closed task's state in words, an open one's not at all", () => {
    expect(statusWords("open", t)).toEqual([]);
    expect(statusWords("done", t)).toEqual([en["link.chip.done"]]);
    expect(statusWords("cancelled", t)).toEqual([en["link.chip.cancelled"]]);
  });

  it("a missing link as written, saying it isn't in this vault; a web link by its text", () => {
    expect(chipView(note("Foo", { heading: "Bar" }), { kind: "missing" }, t, list)).toMatchObject({ kind: "missing", text: "Foo#Bar", label: "Missing link: “Foo#Bar” isn’t in this vault" });
    const web: LinkSpecData = { link: { kind: "external", syntax: "markdown", target: "https://example.org" }, heading: null, text: "Example" };
    expect(chipView(web, undefined, t, list)).toMatchObject({ kind: "web", text: "Example", label: "Web link: Example" });
    // Before its state comes, a link shows its own text or its target, as a note.
    expect(chipView(note("Plan"), undefined, t, list)).toMatchObject({ kind: "note", text: "Plan" });
  });
});

describe("R-3.6.96: which links get chips, and when their states are asked for", () => {
  const parsed = (text: string): ParsedNote => coreParse("a.md", text);

  it("every link but files' embeds and images, each target once", () => {
    const links = chipLinks(parsed("[[Plan]] and [[Plan]] [[Plan#Budget]] [[@t-aaaa]] ![[pic.png]] ![x](https://e.org/x.png) [web](https://e.org)\n"));
    expect(links.map((l) => `${l.kind}:${l.target}${l.heading === null || l.heading === undefined ? "" : `#${l.heading}`}`)).toEqual(["note:Plan", "heading:Plan#Budget", "task:t-aaaa", "external:https://e.org"]);
  });

  it("asks once per set of targets, not while prose changes, and again when refreshed", async () => {
    const first = parsed("See [[Plan]].\n");
    const request = vi.fn((links: readonly LinkQuery[]) => Promise.resolve(links.map((): LinkState => ({ kind: "missing" }))));
    const view = new EditorView({ state: EditorState.create({ doc: "See [[Plan]].\n", extensions: [parseField, linkStatesSync(request, first)] }) });
    await vi.waitFor(() => {
      expect(view.state.field(linkStatesField).get(linkKey({ kind: "note", syntax: "wiki", target: "Plan" }))).toEqual({ kind: "missing" });
    });
    expect(request).toHaveBeenCalledTimes(1);
    // Prose typed: the same targets, nothing asked.
    view.dispatch({ effects: setParse.of(parsed("See [[Plan]] today.\n")) });
    expect(request).toHaveBeenCalledTimes(1);
    // A new target: asked again, for all of them.
    view.dispatch({ effects: setParse.of(parsed("See [[Plan]] and [[Budget]].\n")) });
    expect(request).toHaveBeenCalledTimes(2);
    expect(request.mock.calls[1]?.[0].map((l) => l.target)).toEqual(["Plan", "Budget"]);
    // A new revision of the vault: asked again though the targets are the same.
    view.dispatch({ effects: refreshLinkStates.of(null) });
    expect(request).toHaveBeenCalledTimes(3);
    view.destroy();
  });
});

describe("R-3.6.96: a chip's colours, from theme tokens, at 4.5:1 in both themes", () => {
  // In every colour scheme (R-3.6.155), whose tokens these are.
  for (const [scheme, theme] of SCHEMES.flatMap((s) => (["light", "dark"] as const).map((m) => [s, m] as const))) {
    it(`${scheme} ${theme}`, () => {
      const rule = schemeTokens(scheme, theme);
      const pairs: readonly (readonly [string, string, string])[] = [
        ["a chip's text", "text", "accent-soft"],
        ["a done or cancelled task's text", "muted", "accent-soft"],
        ["a mark", "muted", "surface"],
        ["a missing link on the page", "danger", "bg"],
        ["a missing link on a surface", "danger", "surface"],
      ];
      for (const [what, fg, bg] of pairs) expect(contrast(token(rule, fg), token(rule, bg)), what).toBeGreaterThanOrEqual(4.5);
      // The rules use those tokens and no colour of their own.
      expect(cssRule(".cm-link-chip")).toContain("background: var(--accent-soft)");
      expect(cssRule(".cm-link-chip--missing")).toContain("color: var(--danger)");
    });
  }
});
