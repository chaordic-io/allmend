// SPDX-License-Identifier: AGPL-3.0-or-later
import { completionKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, historyKeymap } from "@codemirror/commands";
import { searchKeymap } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import { keymap } from "@codemirror/view";
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { formatKeymap } from "../shell/editor/editorFormat";
import { findInNote, findLabels } from "../shell/editor/findPanel";
import { ariaChord, detectPlatform, formatChord, isEditableTarget, matchesChord, matchShortcut, SHORTCUTS, type Chord, type KeyInput, type Platform } from "./keymap";

const base: KeyInput = { key: "", code: "", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, inEditable: false };
const press = (overrides: Partial<KeyInput>): KeyInput => ({ ...base, ...overrides });
const platform = fc.constantFrom<Platform>("mac", "other");

describe("R-3.6.3: the shortcut map", () => {
  it("opens the command palette with Cmd-K on macOS and Ctrl-K elsewhere", () => {
    expect(matchShortcut(press({ key: "k", metaKey: true }), "mac")).toBe("commandPalette");
    expect(matchShortcut(press({ key: "k", ctrlKey: true }), "other")).toBe("commandPalette");
    expect(matchShortcut(press({ key: "k", ctrlKey: true }), "mac")).toBeNull();
    expect(matchShortcut(press({ key: "k", metaKey: true }), "other")).toBeNull();
  });

  it("opens quick capture with q, but not while typing in a field", () => {
    expect(matchShortcut(press({ key: "q" }), "other")).toBe("quickCapture");
    expect(matchShortcut(press({ key: "q", inEditable: true }), "other")).toBeNull();
  });

  it("still opens the palette from inside a field", () => {
    expect(matchShortcut(press({ key: "k", ctrlKey: true, inEditable: true }), "other")).toBe("commandPalette");
  });

  it("R-3.6.1: switches the sidebar's tabs with Mod-1 and Mod-2, also from a field and on AZERTY", () => {
    expect(matchShortcut(press({ key: "1", metaKey: true }), "mac")).toBe("tasksTab");
    expect(matchShortcut(press({ key: "2", ctrlKey: true, inEditable: true }), "other")).toBe("notesTab");
    expect(matchShortcut(press({ key: "&", code: "Digit1", ctrlKey: true }), "other")).toBe("tasksTab");
    expect(matchShortcut(press({ key: "2" }), "other")).toBeNull();
    expect(formatChord(SHORTCUTS.notesTab, "other", "Strg")).toBe("Strg+2");
    expect(ariaChord(SHORTCUTS.tasksTab, "mac")).toBe("Meta+1");
  });

  it("R-3.6.52: prints with Mod-P, also from a field and on a Cyrillic layout; P alone types", () => {
    expect(matchShortcut(press({ key: "p", metaKey: true }), "mac")).toBe("print");
    expect(matchShortcut(press({ key: "p", ctrlKey: true, inEditable: true }), "other")).toBe("print");
    expect(matchShortcut(press({ key: "з", code: "KeyP", ctrlKey: true }), "other")).toBe("print");
    expect(matchShortcut(press({ key: "p" }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "p", ctrlKey: true, shiftKey: true }), "other")).toBeNull();
    expect(formatChord(SHORTCUTS.print, "mac", "Ctrl")).toBe("⌘P");
  });

  it("R-3.6.14: opens a task's first title link with Mod+Enter; Enter alone and the other modifier don't", () => {
    expect(matchShortcut(press({ key: "Enter", code: "Enter", metaKey: true }), "mac")).toBe("openTitleLink");
    expect(matchShortcut(press({ key: "Enter", code: "NumpadEnter", ctrlKey: true }), "other")).toBe("openTitleLink");
    expect(matchShortcut(press({ key: "Enter", code: "Enter", ctrlKey: true }), "mac")).toBeNull();
    expect(matchShortcut(press({ key: "Enter", code: "Enter" }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "Enter", code: "Enter", ctrlKey: true, shiftKey: true }), "other")).toBeNull();
  });

  it("R-3.6.54: opens quick open with Mod-O, also from a field; O alone and Mod-Shift-O don't", () => {
    // Mod-Shift-O is the vault menu since R-3.6.149; it still never opens quick open.
    expect(matchShortcut(press({ key: "o", metaKey: true }), "mac")).toBe("quickOpen");
    expect(matchShortcut(press({ key: "o", ctrlKey: true, inEditable: true }), "other")).toBe("quickOpen");
    expect(matchShortcut(press({ key: "щ", code: "KeyO", ctrlKey: true }), "other")).toBe("quickOpen");
    expect(matchShortcut(press({ key: "o" }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "O", ctrlKey: true, shiftKey: true }), "other")).toBe("vaultMenu");
    expect(formatChord(SHORTCUTS.quickOpen, "other", "Strg")).toBe("Strg+O");
  });

  it("R-3.6.55: opens search with Mod-Shift-F; Mod-F alone is left to the editor and the browser", () => {
    expect(matchShortcut(press({ key: "F", code: "KeyF", metaKey: true, shiftKey: true }), "mac")).toBe("search");
    expect(matchShortcut(press({ key: "F", code: "KeyF", ctrlKey: true, shiftKey: true, inEditable: true }), "other")).toBe("search");
    expect(matchShortcut(press({ key: "f", ctrlKey: true }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "F", shiftKey: true }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "F", ctrlKey: true, shiftKey: true, altKey: true }), "other")).toBeNull();
  });

  it("R-3.6.103: opens today's note with Mod-Shift-D, also from a field; Mod-D and D alone don't", () => {
    expect(matchShortcut(press({ key: "D", code: "KeyD", metaKey: true, shiftKey: true }), "mac")).toBe("dailyNote");
    expect(matchShortcut(press({ key: "D", code: "KeyD", ctrlKey: true, shiftKey: true, inEditable: true }), "other")).toBe("dailyNote");
    // A Cyrillic layout: the physical key.
    expect(matchShortcut(press({ key: "В", code: "KeyD", ctrlKey: true, shiftKey: true }), "other")).toBe("dailyNote");
    expect(matchShortcut(press({ key: "d", ctrlKey: true }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "D", shiftKey: true }), "other")).toBeNull();
    expect(formatChord(SHORTCUTS.dailyNote, "mac", "Cmd")).toBe("⇧⌘D");
    expect(ariaChord(SHORTCUTS.dailyNote, "other")).toBe("Control+Shift+D");
  });

  it("R-3.6.55: labels a Shift chord per platform, with Shift's name from the catalogue", () => {
    expect(formatChord(SHORTCUTS.search, "mac", "Ctrl")).toBe("⇧⌘F");
    expect(formatChord(SHORTCUTS.search, "other", "Strg", "Umschalt")).toBe("Strg+Umschalt+F");
    expect(formatChord(SHORTCUTS.search, "other", "Ctrl")).toBe("Ctrl+Shift+F");
    expect(formatChord({ key: "x", mod: false, shift: true }, "other", "Ctrl", "Maj")).toBe("Maj+X");
    expect(formatChord({ key: "x", mod: false, shift: true }, "mac", "Ctrl")).toBe("⇧X");
    expect(ariaChord(SHORTCUTS.search, "mac")).toBe("Meta+Shift+F");
    expect(ariaChord(SHORTCUTS.search, "other")).toBe("Control+Shift+F");
  });

  it("R-3.6.107: Mod-W closes a tab, Ctrl-Tab and Ctrl-Shift-Tab move between tabs on every platform, Mod-\\ splits", () => {
    expect(matchShortcut(press({ key: "w", code: "KeyW", metaKey: true }), "mac")).toBe("closeTab");
    expect(matchShortcut(press({ key: "w", code: "KeyW", ctrlKey: true, inEditable: true }), "other")).toBe("closeTab");
    // Control itself on macOS too: Cmd-Tab is the system's.
    expect(matchShortcut(press({ key: "Tab", code: "Tab", ctrlKey: true }), "mac")).toBe("nextTab");
    expect(matchShortcut(press({ key: "Tab", code: "Tab", metaKey: true }), "mac")).toBeNull();
    expect(matchShortcut(press({ key: "Tab", code: "Tab", ctrlKey: true, shiftKey: true, inEditable: true }), "other")).toBe("previousTab");
    expect(matchShortcut(press({ key: "Tab", code: "Tab" }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "Tab", code: "Tab", ctrlKey: true, altKey: true }), "other")).toBeNull();
    expect(matchShortcut(press({ key: "\\", code: "Backslash", ctrlKey: true }), "other")).toBe("split");
    expect(matchShortcut(press({ key: "\\", code: "Backslash", metaKey: true }), "mac")).toBe("split");
    // The key by its place where the layout gives it another character (German `#`); AltGr's
    // backslash (German AltGr+ß) holds Alt, which never matches.
    expect(matchShortcut(press({ key: "#", code: "Backslash", ctrlKey: true }), "other")).toBe("split");
    expect(matchShortcut(press({ key: "\\", code: "Minus", ctrlKey: true, altKey: true }), "other")).toBeNull();
    expect(formatChord(SHORTCUTS.nextTab, "mac", "Ctrl")).toBe("⌃Tab");
    expect(formatChord(SHORTCUTS.previousTab, "other", "Strg", "Umschalt")).toBe("Strg+Umschalt+Tab");
    expect(formatChord(SHORTCUTS.split, "mac", "Ctrl")).toBe("⌘\\");
    expect(ariaChord(SHORTCUTS.nextTab, "mac")).toBe("Control+Tab");
    expect(ariaChord(SHORTCUTS.split, "other")).toBe("Control+\\");
  });

  it("R-3.6.107: no two shortcuts share a chord on either platform (Mod-O, Mod-Shift-F beside Mod-P and Mod-K)", () => {
    /** The keys a chord holds on `p`, as matchesChord reads them: Mod is Cmd on macOS and Ctrl elsewhere. */
    const held = (c: Chord, p: Platform) => {
      const ctrl = c.ctrl === true || (p === "other" && c.mod);
      const cmd = p === "mac" && c.mod && c.ctrl !== true;
      return `${c.key}|cmd:${String(cmd)}|ctrl:${String(ctrl)}|shift:${String(c.shift ?? false)}`;
    };
    for (const p of ["mac", "other"] as const) {
      const chords = Object.values(SHORTCUTS).map((c: Chord) => held(c, p));
      expect(new Set(chords).size, p).toBe(chords.length);
    }
    // On Windows and Linux a Ctrl chord and the same Mod chord are one key press.
    expect(held({ key: "tab", mod: true }, "other")).toBe(held({ key: "tab", mod: false, ctrl: true }, "other"));
    expect(held({ key: "tab", mod: true }, "mac")).not.toBe(held({ key: "tab", mod: false, ctrl: true }, "mac"));
  });

  it("R-3.6.107: the tab and split chords are free in the note editor's own keymaps (CodeMirror's and ours)", () => {
    const state = EditorState.create({
      extensions: [
        keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, ...completionKeymap]),
        findInNote(findLabels((key) => key)),
        formatKeymap({ parse: () => Promise.reject(new Error("unused")), apply: () => undefined }),
      ],
    });
    /** A binding as `mod|ctrl|shift|alt|key`, per platform (`Mod` is Cmd on macOS, Ctrl elsewhere). */
    const norm = (spec: string, p: Platform): string => {
      const parts = spec.split(/-(?!$)/);
      const key = (parts.pop() ?? "").toLowerCase();
      const has = (name: string) => parts.some((m) => m.toLowerCase() === name);
      const mod = has("mod") || (p === "mac" ? has("cmd") || has("meta") : has("ctrl") || has("control"));
      const ctrl = p === "mac" ? has("ctrl") || has("control") : false;
      return [mod, ctrl, has("shift"), has("alt"), key].join("|");
    };
    const bindings = state.facet(keymap).flat();
    for (const p of ["mac", "other"] as const) {
      const taken = new Set(bindings.flatMap((b) => [b.key, p === "mac" ? b.mac : b.win, p === "mac" ? undefined : b.linux].filter((k): k is string => k !== undefined).flatMap((k) => [norm(k, p), ...(b.shift === undefined ? [] : [norm(`Shift-${k}`, p)])])));
      for (const action of ["closeTab", "nextTab", "previousTab", "split"] as const) {
        const chord: Chord = SHORTCUTS[action];
        const spec = [...(chord.mod ? ["Mod"] : []), ...(chord.ctrl === true ? ["Ctrl"] : []), ...(chord.shift === true ? ["Shift"] : []), chord.key === "tab" ? "Tab" : chord.key].join("-");
        expect(taken.has(norm(spec, p)), `${action} on ${p}`).toBe(false);
      }
      // The check itself finds a chord the editor takes.
      expect(taken.has(norm("Mod-f", p))).toBe(true);
    }
  });

  it("matches the physical key on layouts whose letters aren't Latin", () => {
    expect(matchShortcut(press({ key: "л", code: "KeyK", ctrlKey: true }), "other")).toBe("commandPalette");
  });

  it("never fires with the other platform's modifier or Alt held, nor with Shift for a chord without it", () => {
    fc.assert(
      fc.property(platform, fc.string({ maxLength: 2 }), fc.boolean(), fc.boolean(), (p, key, alt, shift) => {
        const other = p === "mac" ? { ctrlKey: true } : { metaKey: true };
        expect(matchShortcut(press({ key, ...other }), p)).toBeNull();
        if (alt || shift) expect(matchShortcut(press({ key, altKey: alt, shiftKey: shift }), p)).toBeNull();
        // Only Mod-Shift-F has Shift; Alt never matches.
        if (alt) expect(matchShortcut(press({ key, altKey: true, shiftKey: shift, ...(p === "mac" ? { metaKey: true } : { ctrlKey: true }) }), p)).toBeNull();
      }),
    );
  });

  it("matches a chord outside the map as matchShortcut matches the map's (R-3.6.56's Mod+F)", () => {
    const find: Chord = { key: "f", mod: true };
    expect(matchesChord(press({ key: "f", code: "KeyF", ctrlKey: true }), find, "other")).toBe(true);
    expect(matchesChord(press({ key: "f", code: "KeyF", metaKey: true }), find, "mac")).toBe(true);
    expect(matchesChord(press({ key: "а", code: "KeyF", ctrlKey: true }), find, "other")).toBe(true);
    // Dvorak's U on the F key is U.
    expect(matchesChord(press({ key: "u", code: "KeyF", ctrlKey: true }), find, "other")).toBe(false);
    expect(matchesChord(press({ key: "f", code: "KeyF", ctrlKey: true, metaKey: true }), find, "mac")).toBe(false);
    expect(matchesChord(press({ key: "F", code: "KeyF", ctrlKey: true, shiftKey: true }), find, "other")).toBe(false);
    fc.assert(
      fc.property(platform, fc.string({ maxLength: 2 }), fc.string({ maxLength: 8 }), fc.boolean(), fc.boolean(), fc.boolean(), fc.boolean(), (p, key, code, meta, ctrl, alt, shift) => {
        const input = press({ key, code, metaKey: meta, ctrlKey: ctrl, altKey: alt, shiftKey: shift });
        for (const [action, chord] of Object.entries(SHORTCUTS) as [keyof typeof SHORTCUTS, Chord][])
          if (matchesChord(input, chord, p)) expect(matchShortcut(input, p)).toBe(action);
      }),
    );
  });

  it("labels chords per platform, with the modifier's name from the catalogue", () => {
    expect(formatChord(SHORTCUTS.commandPalette, "mac", "Ctrl")).toBe("⌘K");
    expect(formatChord(SHORTCUTS.commandPalette, "other", "Strg")).toBe("Strg+K");
    expect(formatChord(SHORTCUTS.quickCapture, "other", "Ctrl")).toBe("Q");
    expect(ariaChord(SHORTCUTS.commandPalette, "mac")).toBe("Meta+K");
    expect(ariaChord(SHORTCUTS.commandPalette, "other")).toBe("Control+K");
    expect(ariaChord(SHORTCUTS.quickCapture, "mac")).toBe("Q");
  });

  it("detects Apple platforms", () => {
    expect(detectPlatform({ platform: "MacIntel" })).toBe("mac");
    expect(detectPlatform({ userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)" })).toBe("mac");
    expect(detectPlatform({ platform: "Linux x86_64" })).toBe("other");
    expect(detectPlatform({ platform: "Win32" })).toBe("other");
    expect(detectPlatform({})).toBe("other");
    expect(detectPlatform({ userAgentData: { platform: "macOS" }, platform: "" })).toBe("mac");
  });

  it("regression: Linux WebKit's macOS user agent doesn't make it a Mac", () => {
    // Playwright's WebKit on Linux, as probed in the end-to-end harness (2026-11-25).
    const linuxWebKit = {
      platform: "Linux x86_64",
      userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.2 Safari/605.1.15",
    };
    expect(detectPlatform(linuxWebKit)).toBe("other");
  });

  it("knows which targets take typing", () => {
    expect(isEditableTarget(document.createElement("input"))).toBe(true);
    expect(isEditableTarget(document.createElement("textarea"))).toBe(true);
    const editable = document.createElement("div");
    editable.contentEditable = "true";
    Object.defineProperty(editable, "isContentEditable", { value: true });
    expect(isEditableTarget(editable)).toBe(true);
    expect(isEditableTarget(document.createElement("button"))).toBe(false);
    expect(isEditableTarget(null)).toBe(false);
    expect(isEditableTarget(window)).toBe(false);
  });
});
