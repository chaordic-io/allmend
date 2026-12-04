// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { colourDistance, contrast, cssMedia, cssRule, schemeTokens, STYLES, token } from "./css";

describe("cssRule", () => {
  const css = ".a {\n  color: red;\n}\n\n.b,\n.c {\n  color: blue;\n}\n\n@media (x) {\n  .d {\n    color: green;\n  }\n}\n";

  it("returns a rule's declarations, the first rule of the text included", () => {
    expect(cssRule(".a", css)).toBe(".a {\n  color: red;\n");
    expect(cssRule(".c", css)).toContain("color: blue;");
  });

  it("throws for a selector that starts no line's rule: missing, indented in @media, or mid-word", () => {
    expect(() => cssRule(".missing", css)).toThrow('no rule starts a line with ".missing {"');
    expect(() => cssRule(".d", css)).toThrow(/no rule/);
    expect(() => cssRule("a", css)).toThrow(/no rule/);
  });

  it("throws for a rule left open", () => {
    expect(() => cssRule(".x", ".x {\n  color: red;\n")).toThrow("has no closing brace");
  });

  it("reads the app's stylesheet by default", () => {
    expect(STYLES).toContain(":root {");
    expect(cssRule(":root")).toContain("--sidebar-width");
  });
});

describe("cssMedia", () => {
  const css = "@media (x) {\n  .a {\n    color: red;\n  }\n}\n\n.b {\n  color: blue;\n}\n\n@media (x) {\n  .c {\n    color: green;\n  }\n\n  .d,\n  .e {\n    color: grey;\n  }\n}\n";

  it("returns the block of that query holding the selector's rule, dedented for cssRule", () => {
    expect(cssRule(".a", cssMedia("(x)", ".a", css))).toBe(".a {\n  color: red;\n");
    expect(cssRule(".c", cssMedia("(x)", ".c", css))).toContain("color: green;");
    expect(cssRule(".d,\n.e", cssMedia("(x)", ".e", css))).toContain("color: grey;");
  });

  it("throws when no block of that query holds the selector, or a block is left open", () => {
    expect(() => cssMedia("(x)", ".b", css)).toThrow('no "@media (x)" block holds a rule for ".b"');
    expect(() => cssMedia("(y)", ".a", css)).toThrow(/no "@media \(y\)" block/);
    expect(() => cssMedia("(x)", ".a", "@media (x) {\n  .a {\n")).toThrow("has no closing brace");
  });
});

describe("schemeTokens", () => {
  const css = [":root {", "  --a: #000001;", "  --b: #000002;", "}", "", ':root[data-theme="dark"] {', "  --b: #000003;", "}", "", '[data-scheme="x"] {', "  --c: #000004;", "}", "", '[data-scheme="x"][data-theme="dark"] {', "  --c: #000005;", "}", ""].join("\n");

  it("reads the scheme's own token first, then the mode's, then the light root's", () => {
    expect(token(schemeTokens("x", "light", css), "c")).toBe("#000004");
    expect(token(schemeTokens("x", "light", css), "b")).toBe("#000002");
    expect(token(schemeTokens("x", "dark", css), "c")).toBe("#000005");
    expect(token(schemeTokens("x", "dark", css), "b")).toBe("#000003");
    expect(token(schemeTokens("x", "dark", css), "a")).toBe("#000001");
  });

  it("throws for a scheme the stylesheet lacks", () => {
    expect(() => schemeTokens("y", "light", css)).toThrow(/no rule/);
  });
});

describe("contrast and colourDistance", () => {
  it("give the known values", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
    expect(colourDistance("#ffffff", "#ffffff")).toBe(0);
    expect(colourDistance("#000000", "#ffffff")).toBeCloseTo(100, 1);
    expect(colourDistance("#ff0000", "#00ff00")).toBeGreaterThan(150);
  });
});
