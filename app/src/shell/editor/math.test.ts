// SPDX-License-Identifier: AGPL-3.0-or-later
import katex from "katex";
import { afterEach, describe, expect, it } from "vitest";
import { present } from "../../test/render";
import { drawMath, KATEX_OPTIONS, mountMath, setKatexLoader, type KatexLike } from "./math";

const failed = (reason: string) => `This formula can’t be drawn: ${reason}`;

function draw(tex: string, display = false): HTMLElement {
  const box = document.createElement("span");
  drawMath(katex, box, tex, `$${tex}$`, display, failed);
  return box;
}

afterEach(() => {
  setKatexLoader(null);
});

describe("R-3.6.102: formulas drawn by KaTeX as MathML", () => {
  it("draws MathML with its TeX source kept as the annotation, a block as display math", () => {
    const box = draw("e^{i\\pi} + 1 = 0");
    const math = present(box.querySelector("math"));
    expect(math.namespaceURI).toBe("http://www.w3.org/1998/Math/MathML");
    expect(box.querySelector('annotation[encoding="application/x-tex"]')?.textContent).toBe("e^{i\\pi} + 1 = 0");
    expect(math.getAttribute("display")).not.toBe("block");
    expect(draw("\\int_0^1 x\\,dx", true).querySelector("math")?.getAttribute("display")).toBe("block");
    expect(box.classList.contains("cm-math--error")).toBe(false);
    expect(box.hasAttribute("title")).toBe(false);
  });

  it("runs untrusted, as MathML only: no links, pictures, stylesheet or inline style (the policy stays style-src 'self')", () => {
    expect(KATEX_OPTIONS).toEqual({ output: "mathml", trust: false, throwOnError: true, maxExpand: 1000, strict: "ignore" });
    for (const tex of ["\\href{https://example.com}{x}", "\\url{https://example.com}", "\\includegraphics{a.png}", "\\htmlStyle{color:red}{x}", "\\color{red} x \\textcolor{blue}{y}", "a \\quad b \\hspace{1em} c", "\\frac{a}{b} \\sqrt[3]{x} \\overbrace{x+y}"]) {
      const box = draw(tex);
      expect(box.querySelector("a, img, style, link, [href], [src]"), tex).toBeNull();
      expect(box.querySelector("[style]"), tex).toBeNull();
    }
  });

  it("shows a formula it can't read as its source, in the error style, the reason as its tooltip", () => {
    const box = draw("\\frac{1}{");
    expect(box.textContent).toBe("$\\frac{1}{$");
    expect(box.classList.contains("cm-math--error")).toBe(true);
    expect(box.title).toMatch(/^This formula can’t be drawn: KaTeX parse error/u);
    expect(box.querySelector("math")).toBeNull();
    // Drawn again with good TeX, the error goes.
    drawMath(katex, box, "x", "$x$", false, failed);
    expect(box.classList.contains("cm-math--error")).toBe(false);
    expect(box.hasAttribute("title")).toBe(false);
    // An expansion past maxExpand is an error, not a hang.
    const bomb = draw("\\def\\a{\\a\\a}\\a");
    expect(bomb.classList.contains("cm-math--error")).toBe(true);
  });

  it("never throws, whatever the library does", () => {
    const broken: KatexLike = {
      render: () => {
        throw new TypeError("boom");
      },
    };
    const box = document.createElement("span");
    expect(() => {
      drawMath(broken, box, "x", "$x$", false, failed);
    }).not.toThrow();
    expect(box.textContent).toBe("$x$");
    expect(box.title).toBe(failed("boom"));
  });

  it("is loaded once, when a formula is first shown: until then the source shows, marked loading", async () => {
    let loads = 0;
    let resolve: (k: KatexLike) => void = () => undefined;
    setKatexLoader(() => {
      loads += 1;
      return new Promise((r) => {
        resolve = r;
      });
    });
    const a = document.createElement("span");
    const b = document.createElement("span");
    const gone = document.createElement("span");
    mountMath(a, "x^2", "$x^2$", false, { failed });
    mountMath(b, "y", "$y$", false, { failed });
    const stop = mountMath(gone, "z", "$z$", false, { failed });
    stop();
    expect(a.textContent).toBe("$x^2$");
    expect(a.classList.contains("cm-math--loading")).toBe(true);
    resolve(katex);
    await Promise.resolve();
    await Promise.resolve();
    expect(loads).toBe(1);
    expect(a.classList.contains("cm-math--loading")).toBe(false);
    expect(a.querySelector("math")).not.toBeNull();
    expect(b.querySelector("math")).not.toBeNull();
    // A widget gone before the library came draws nothing.
    expect(gone.querySelector("math")).toBeNull();
    // Loaded: the next draws at once.
    const c = document.createElement("span");
    mountMath(c, "z", "$z$", true, { failed });
    expect(c.querySelector("math")?.getAttribute("display")).toBe("block");
  });

  it("shows the source with the reason when the library can't be loaded, and tries again for the next formula", async () => {
    let attempt = 0;
    setKatexLoader(() => {
      attempt += 1;
      return attempt === 1 ? Promise.reject(new Error("chunk failed")) : Promise.resolve(katex);
    });
    const a = document.createElement("span");
    mountMath(a, "x", "$x$", false, { failed });
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(a.textContent).toBe("$x$");
    expect(a.classList.contains("cm-math--error")).toBe(true);
    expect(a.classList.contains("cm-math--loading")).toBe(false);
    expect(a.title).toBe(failed("chunk failed"));
    const b = document.createElement("span");
    mountMath(b, "x", "$x$", false, { failed });
    await Promise.resolve();
    await Promise.resolve();
    expect(b.querySelector("math")).not.toBeNull();
  });

  // The timing claim (500 formulas within 100 ms) is in math.timing.test.ts (src/test/timing.ts).
});
