// SPDX-License-Identifier: AGPL-3.0-or-later
// The in-page text search the desktop journeys wait with (drivers.ts `waitForText`), run here in
// the test DOM. Regression: it tested a pattern against the whole page's text at once, so an
// anchored one (`/^1 match$/`, the note's find bar, R-3.6.56) never matched on the desktop, where
// the web's Playwright search, element by element, found it. And the element lookup both drivers
// use, with `within` for a name that is on the page twice.
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Target } from "./app";
import { LOCATE_SOURCE, locateArgs, targetArgs, TEXT_SOURCE } from "./locate";

type TextSearch = (text: string, isRegex: boolean, flags: string) => boolean;
// eslint-disable-next-line @typescript-eslint/no-unsafe-assignment -- eval returns any: the journeys send this source to the page as a string; the test evaluates the same string
const search: TextSearch = (0, eval)(TEXT_SOURCE);
const hasText = (text: string | RegExp) => search(...locateArgs(text));

/** A page like the note's: text outside, and a find bar's count inside an open shadow root. */
function page(): void {
  document.body.innerHTML = `<main><h1>Landing page</h1><p>Linked from</p><div class="note__editor"></div></main>`;
  const host = document.querySelector(".note__editor");
  if (host === null) throw new Error("no host");
  const root = host.attachShadow({ mode: "open" });
  root.innerHTML = `<div class="cm-editor"><div class="cm-content">Design notes for the new landing page.</div><div class="cm-panel"><span class="count">1   match</span></div></div>`;
}

type Locate = (...args: ReturnType<typeof targetArgs>) => Element | null;
// eslint-disable-next-line @typescript-eslint/no-unsafe-assignment -- eval returns any, as for the text search above
const locate: Locate = (0, eval)(LOCATE_SOURCE);
const find = (target: Target) => locate(...targetArgs(target));

afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

describe("the desktop journeys' text search", () => {
  it("matches an anchored pattern against one element's text inside a shadow root", () => {
    page();
    expect(hasText(/^1 match$|^1 of 1$/)).toBe(true);
    expect(hasText(/^2 matches$/)).toBe(false);
  });

  it("finds plain text in the page and in the shadow root, and not text that isn't there", () => {
    page();
    expect(hasText("Linked from")).toBe(true);
    expect(hasText("new landing page")).toBe(true);
    expect(hasText(/Landing/)).toBe(true);
    expect(hasText("Renew passport")).toBe(false);
  });
});

describe("the journeys' element lookup", () => {
  /** The sidebar's Projects filter before a task list's status toggle, both with a Done (R-3.6.45, R-3.6.60). */
  function twoGroups(): void {
    document.body.innerHTML =
      `<aside><div role="radiogroup" aria-label="Show projects"><label><input type="radio" name="a" value="active">Active</label><label><input type="radio" name="a" value="done">Done</label></div></aside>` +
      `<main><div role="radiogroup" aria-label="Show"><label><input type="radio" name="b" value="open">To do</label><label><input type="radio" name="b" value="done">Done</label></div></main>`;
    // jsdom lays nothing out: every element is given a size, so it counts as visible.
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue({ x: 0, y: 0, width: 10, height: 10, top: 0, left: 0, right: 10, bottom: 10, toJSON: () => ({}) });
  }

  it("takes the first element of the role and name on the page", () => {
    twoGroups();
    expect(find({ role: "radio", name: "Done" })?.closest("aside")).not.toBeNull();
  });

  it("looks only inside the element `within` names, by string or pattern", () => {
    twoGroups();
    expect(find({ role: "radio", name: "Done", within: { role: "radiogroup", name: "Show" } })?.closest("main")).not.toBeNull();
    expect(find({ role: "radio", name: /^Done$/, within: { role: "radiogroup", name: /projects/ } })?.closest("aside")).not.toBeNull();
  });

  it("finds nothing when the element `within` names isn't there, or holds no such element", () => {
    twoGroups();
    expect(find({ role: "radio", name: "Done", within: { role: "radiogroup", name: "Show views" } })).toBeNull();
    expect(find({ role: "radio", name: "Archived", within: { role: "radiogroup", name: "Show" } })).toBeNull();
  });
});
