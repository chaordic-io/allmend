// SPDX-License-Identifier: AGPL-3.0-or-later
// Mermaid's inline styles, kept off the page's content security policy (R-3.6.48). While it draws,
// Mermaid sets `style` attributes (d3's `attr("style", …)`) and adds a <style> element to the SVG,
// both "inline style" that `style-src 'self'` refuses, each refusal a console error. And on WebKit
// even parsing markup that carries them (Mermaid's DOMPurify pass, our own DOMParser) is refused.
// So, only inside the measuring host and only while one diagram draws:
// - a `style` attribute is applied through the CSSOM (`style.cssText`), which the policy allows, so
//   text is measured with the same styles;
// - the <style> element is not inserted; its rules go into a constructed stylesheet adopted by the
//   page (R-3.6.27 does the same for the editor), so measuring sees the theme's CSS too;
// - just before Mermaid serialises the drawing, each element's inline style is moved to a numbered
//   data attribute, so the markup Mermaid and we parse has no inline style at all.
// `restore` then writes the styles and the rules back into the SVG text, as text: the image, which
// runs under no page policy, draws exactly what Mermaid drew.

/** The data attribute an element's inline style waits in while the SVG text is parsed. */
export const STYLE_REF = "data-allmend-style";

export interface StyleCapture {
  /** `svg` with the captured inline styles and <style> rules written back in. */
  restore(svg: string): string;
  /** Ends the capture: the DOM methods are the browser's own again. */
  release(): void;
}

const escapeAttribute = (value: string) => value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const escapeText = (value: string) => value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** A <style> element, HTML or SVG. */
const isStyleElement = (node: Node) => node instanceof Element && node.localName === "style";

/**
 * Captures the inline styles Mermaid writes inside `host` while it draws the diagram whose
 * enclosing element (Mermaid's `d<id>` div, the one it serialises) has the id `enclosingId`.
 */
export function captureStyles(host: HTMLElement, enclosingId: string): StyleCapture {
  const rules: string[] = [];
  const inline: string[] = [];
  // Test DOMs have no constructed stylesheets: there the rules are only collected.
  const sheet = "adoptedStyleSheets" in document && typeof CSSStyleSheet !== "undefined" && "replaceSync" in CSSStyleSheet.prototype ? new CSSStyleSheet() : null;
  if (sheet !== null) document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  /* eslint-disable @typescript-eslint/unbound-method -- the browser's own methods, called with the element they were called on */
  const setAttribute = Element.prototype.setAttribute;
  const insertBefore = Node.prototype.insertBefore;
  const appendChild = Node.prototype.appendChild;
  const innerHTML = Object.getOwnPropertyDescriptor(Element.prototype, "innerHTML");
  const readInner = innerHTML?.get;
  /* eslint-enable @typescript-eslint/unbound-method */
  const inside = (node: Node) => host.contains(node);

  /** Takes a <style> Mermaid adds inside the host: its rules go to the adopted sheet. */
  const took = (parent: Node, node: Node) => {
    if (!isStyleElement(node) || !inside(parent)) return false;
    rules.push(node.textContent ?? "");
    sheet?.replaceSync(rules.join("\n"));
    return true;
  };

  Element.prototype.setAttribute = function (this: Element, name: string, value: string) {
    if (name.toLowerCase() === "style" && (this instanceof HTMLElement || this instanceof SVGElement) && inside(this)) {
      this.style.cssText = value;
      return;
    }
    setAttribute.call(this, name, value);
  };
  Node.prototype.insertBefore = function <T extends Node>(this: Node, node: T, child: Node | null): T {
    return took(this, node) ? node : (insertBefore.call(this, node, child) as T);
  };
  Node.prototype.appendChild = function <T extends Node>(this: Node, node: T): T {
    return took(this, node) ? node : (appendChild.call(this, node) as T);
  };
  if (innerHTML !== undefined && readInner !== undefined) {
    Object.defineProperty(Element.prototype, "innerHTML", {
      ...innerHTML,
      get(this: Element): string {
        if (this.id === enclosingId && inside(this)) {
          for (const element of this.querySelectorAll("[style]")) {
            setAttribute.call(element, STYLE_REF, String(inline.length));
            inline.push(element.getAttribute("style") ?? "");
            element.removeAttribute("style");
          }
        }
        return readInner.call(this) as string;
      },
    });
  }

  return {
    restore(svg) {
      const styled = svg.replace(new RegExp(` ${STYLE_REF}="(\\d+)"`, "g"), (_whole, at: string) => {
        const style = inline[Number(at)] ?? "";
        return style === "" ? "" : ` style="${escapeAttribute(style)}"`;
      });
      if (rules.length === 0) return styled;
      return styled.replace(/^<svg\b[^>]*>/, (open) => `${open}<style>${escapeText(rules.join("\n"))}</style>`);
    },
    release() {
      Element.prototype.setAttribute = setAttribute;
      Node.prototype.insertBefore = insertBefore;
      Node.prototype.appendChild = appendChild;
      if (innerHTML !== undefined) Object.defineProperty(Element.prototype, "innerHTML", innerHTML);
      if (sheet !== null) document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
    },
  };
}
