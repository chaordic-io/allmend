import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { ariaChord, detectPlatform, formatChord, isEditableTarget, matchShortcut, SHORTCUTS, type KeyInput, type Platform } from "./keymap";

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

  it("matches the physical key on layouts whose letters aren't Latin", () => {
    expect(matchShortcut(press({ key: "л", code: "KeyK", ctrlKey: true }), "other")).toBe("commandPalette");
  });

  it("never fires with the other platform's modifier, Alt or Shift held", () => {
    fc.assert(
      fc.property(platform, fc.string({ maxLength: 2 }), fc.boolean(), fc.boolean(), (p, key, alt, shift) => {
        const other = p === "mac" ? { ctrlKey: true } : { metaKey: true };
        expect(matchShortcut(press({ key, ...other }), p)).toBeNull();
        if (alt || shift) expect(matchShortcut(press({ key, altKey: alt, shiftKey: shift }), p)).toBeNull();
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
