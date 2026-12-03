// SPDX-License-Identifier: AGPL-3.0-or-later
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mermaidConfig, mountDiagram, renderDiagram, setMermaidLoader, sizedSvg, type MermaidLike } from "./diagram";
import { STYLE_REF } from "./diagramStyles";
import ElkUnavailable from "./elkStub";

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="100%" style="max-width: 120px;" viewBox="0 0 120 40"><text>A</text></svg>';
const labels = { image: "Diagram", failed: "Can't draw:", elkUnavailable: "No ELK here." };

/** A stand-in library: records each render's code and theme; fails on code containing `boom`. */
function fakeMermaid() {
  const renders: { code: string; theme: unknown }[] = [];
  let config: Record<string, unknown> = {};
  const mermaid: MermaidLike = {
    initialize: (next) => {
      config = next;
    },
    render: (_id, code) => {
      renders.push({ code, theme: config["theme"] });
      return code.includes("boom") ? Promise.reject(new Error("Parse error on line 2")) : Promise.resolve({ svg: SVG });
    },
  };
  return { mermaid, renders };
}

/** Lets pending renders settle. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

let urls: string[];
beforeEach(() => {
  urls = [];
  let n = 0;
  vi.spyOn(URL, "createObjectURL").mockImplementation(() => {
    n += 1;
    const url = `blob:diagram-${String(n)}`;
    urls.push(url);
    return url;
  });
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
    urls = urls.filter((u) => u !== url);
  });
});

afterEach(() => {
  setMermaidLoader(null);
  delete document.documentElement.dataset["theme"];
});

describe("R-3.6.48: Mermaid diagrams", () => {
  it("loads the library only when a diagram is drawn, and only once", async () => {
    const fake = fakeMermaid();
    const loader = vi.fn(() => Promise.resolve(fake.mermaid));
    setMermaidLoader(loader);
    expect(loader).not.toHaveBeenCalled();
    const a = document.createElement("div");
    const b = document.createElement("div");
    const cleanups = [mountDiagram(a, "graph TD\nA-->B", labels), mountDiagram(b, "graph TD\nC-->D", labels)];
    await settle();
    expect(loader).toHaveBeenCalledTimes(1);
    expect(fake.renders.map((r) => r.code)).toEqual(["graph TD\nA-->B", "graph TD\nC-->D"]);
    for (const cleanup of cleanups) cleanup();
  });

  it("shows the diagram as an image from a blob: URL, revoked when the widget goes", async () => {
    setMermaidLoader(() => Promise.resolve(fakeMermaid().mermaid));
    const container = document.createElement("div");
    const cleanup = mountDiagram(container, "graph TD\nA-->B", labels);
    expect(container.classList.contains("cm-diagram--loading")).toBe(true);
    await settle();
    const img = container.querySelector("img");
    expect(img?.getAttribute("src")).toBe("blob:diagram-1");
    expect(img?.alt).toBe("Diagram");
    expect(container.classList.contains("cm-diagram--loading")).toBe(false);
    cleanup();
    expect(urls).toEqual([]);
  });

  it("shows the code and the parse error under it, never a blank block", async () => {
    setMermaidLoader(() => Promise.resolve(fakeMermaid().mermaid));
    const container = document.createElement("div");
    const cleanup = mountDiagram(container, "graph TD\nboom", labels);
    await settle();
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector(".cm-diagram__code")?.textContent).toBe("graph TD\nboom");
    expect(container.querySelector(".cm-diagram__error-title")?.textContent).toBe("Can't draw:");
    expect(container.querySelector(".cm-diagram__error-detail")?.textContent).toBe("Parse error on line 2");
    cleanup();
  });

  it("says why when the library can't be loaded, and tries again for the next diagram", async () => {
    const fake = fakeMermaid();
    const loader = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue(fake.mermaid);
    setMermaidLoader(loader as () => Promise<MermaidLike>);
    const first = document.createElement("div");
    const cleanFirst = mountDiagram(first, "graph TD\nA-->B", labels);
    await settle();
    expect(first.querySelector(".cm-diagram__error-detail")?.textContent).toBe("offline");
    const second = document.createElement("div");
    const cleanSecond = mountDiagram(second, "graph TD\nA-->B", labels);
    await settle();
    expect(second.querySelector("img")).not.toBeNull();
    expect(loader).toHaveBeenCalledTimes(2);
    cleanFirst();
    cleanSecond();
  });

  it("follows the app's theme and is drawn again when it changes", async () => {
    const fake = fakeMermaid();
    setMermaidLoader(() => Promise.resolve(fake.mermaid));
    document.documentElement.dataset["theme"] = "light";
    const container = document.createElement("div");
    const cleanup = mountDiagram(container, "graph TD\nA-->B", labels);
    await settle();
    // Another attribute change that leaves the theme as it was draws nothing again.
    document.documentElement.dataset["theme"] = "light";
    await settle();
    document.documentElement.dataset["theme"] = "dark";
    await settle();
    await settle();
    expect(fake.renders.map((r) => r.theme)).toEqual(["default", "dark"]);
    // The first image's URL is revoked when the dark one replaces it.
    expect(urls).toEqual(["blob:diagram-2"]);
    expect(container.querySelectorAll("img")).toHaveLength(1);
    cleanup();
    document.documentElement.dataset["theme"] = "light";
    await settle();
    expect(fake.renders).toHaveLength(2);
  });

  it("R-3.6.52: a print's diagram is drawn light whatever the app's theme", async () => {
    const fake = fakeMermaid();
    setMermaidLoader(() => Promise.resolve(fake.mermaid));
    document.documentElement.dataset["theme"] = "dark";
    const container = document.createElement("div");
    const cleanup = mountDiagram(container, "graph TD\nA-->B", labels, "light");
    await settle();
    document.documentElement.dataset["theme"] = "light";
    await settle();
    expect(fake.renders.map((r) => r.theme)).toEqual(["default"]);
    cleanup();
  });

  it("draws in strict mode with SVG labels only, and a diagram can't unlock either", () => {
    const config = mermaidConfig("dark");
    expect(config).toMatchObject({ securityLevel: "strict", htmlLabels: false, flowchart: { htmlLabels: false }, startOnLoad: false, theme: "dark", darkMode: true });
    expect(config["secure"]).toEqual(expect.arrayContaining(["securityLevel", "htmlLabels", "flowchart", "theme", "secure"]));
    expect(mermaidConfig("light")["theme"]).toBe("default");
  });

  it("sizes the image from the SVG's viewBox", () => {
    const sized = sizedSvg(SVG);
    expect(sized).toContain('width="120"');
    expect(sized).toContain('height="40"');
    expect(sized).not.toContain("max-width");
    // Not an SVG, or no usable viewBox: left as it is.
    expect(sizedSvg("<p>x</p>")).toBe("<p>x</p>");
    expect(sizedSvg('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0 0"/>')).toContain('viewBox="0 0 0 0"');
  });

  it("measures text in a hidden element in the page, removed afterwards", async () => {
    let host: Element | undefined;
    setMermaidLoader(() =>
      Promise.resolve({
        initialize: () => undefined,
        render: (_id: string, _code: string, container?: Element) => {
          host = container;
          expect(container?.isConnected).toBe(true);
          return Promise.resolve({ svg: SVG });
        },
      }),
    );
    expect(await renderDiagram("graph TD\nA-->B", "light")).toHaveProperty("svg");
    expect(host?.className).toBe("diagram-measure");
    expect(host?.isConnected).toBe(false);
  });

  it("ships without the ELK layout: a diagram asking for it gets an error", async () => {
    await expect(new ElkUnavailable().layout()).rejects.toThrow(/ELK layout/);
  });

  it("says in the UI's words that the ELK layout isn't there", async () => {
    setMermaidLoader(() =>
      Promise.resolve({
        initialize: () => undefined,
        render: () => new ElkUnavailable().layout(),
      }),
    );
    const container = document.createElement("div");
    const cleanup = mountDiagram(container, "flowchart LR\n  A --> B", labels);
    await settle();
    expect(container.querySelector(".cm-diagram__error-title")?.textContent).toBe("Can't draw:");
    expect(container.querySelector(".cm-diagram__error-detail")?.textContent).toBe("No ELK here.");
    cleanup();
  });
});

/** jsdom has no layout: Mermaid's text measurement gets fixed boxes. */
function fixedTextBoxes() {
  const proto = SVGElement.prototype as unknown as Record<string, unknown>;
  proto["getBBox"] = () => ({ x: 0, y: 0, width: 40, height: 16 });
  proto["getComputedTextLength"] = () => 40;
}

describe("R-3.6.48: a diagram can't run script (security fixture, the real library)", () => {
  beforeEach(fixedTextBoxes);

  it("drops script, javascript: links and click callbacks from what it draws", async () => {
    const win = window as unknown as Record<string, unknown>;
    win["evil"] = () => {
      win["pwned"] = true;
    };
    const code = [
      "graph TD",
      '  A["<script>window.pwned=true</script>"] --> B["<img src=x onerror=window.pwned=true>"]',
      '  click A "javascript:window.pwned=true"',
      "  click B call evil()",
      "  C[<a href='javascript:window.pwned=true'>x</a>]",
    ].join("\n");
    const result = await renderDiagram(code, "light");
    if (!("svg" in result)) throw new Error(`not drawn: ${result.error}`);
    expect(result.svg).not.toMatch(/<script|javascript:|\son\w+=|<foreignObject|<img/i);
    await settle();
    expect(win["pwned"]).toBeUndefined();
    delete win["evil"];
  }, 30_000);

  it("refuses an init directive that turns the security level down or HTML labels on", async () => {
    const code = '%%{init: {"securityLevel": "loose", "htmlLabels": true, "flowchart": {"htmlLabels": true}}}%%\ngraph TD\n  A["<b>bold</b>"] --> B\n  click A call evil()';
    const result = await renderDiagram(code, "light");
    if (!("svg" in result)) throw new Error(`not drawn: ${result.error}`);
    expect(result.svg).not.toMatch(/<foreignObject|<script|\son\w+=/i);
  }, 30_000);

  it("refuses frontmatter config that turns the security level down or HTML labels on", async () => {
    const code = ["---", "config:", "  securityLevel: loose", "  htmlLabels: true", "  flowchart:", "    htmlLabels: true", "---", "graph TD", '  A["<b>bold</b>"] --> B', "  click A call evil()"].join("\n");
    const result = await renderDiagram(code, "light");
    if (!("svg" in result)) throw new Error(`not drawn: ${result.error}`);
    expect(result.svg).not.toMatch(/<foreignObject|<script|\son\w+=/i);
  }, 30_000);

  it("keeps the app's theme against an init directive or frontmatter that sets another", async () => {
    // The default theme's node fill, and the forest theme's, which the diagram asks for.
    const ownFill = /#ECECFF/i;
    const forestFill = /#cde498/i;
    for (const code of [
      '%%{init: {"theme": "forest", "darkMode": true}}%%\ngraph TD\n  A --> B',
      "---\nconfig:\n  theme: forest\n  darkMode: true\n---\ngraph TD\n  A --> B",
    ]) {
      const result = await renderDiagram(code, "light");
      if (!("svg" in result)) throw new Error(`not drawn: ${result.error}`);
      expect(result.svg).toMatch(ownFill);
      expect(result.svg).not.toMatch(forestFill);
    }
  }, 30_000);

  // Architecture diagrams are Mermaid's C4 diagrams: LikeC4 is not built (product owner,
  // 2026-12-01: "skip likeC4, rely on Mermaid"; decision 2026-12-01-architecture-diagrams-are-mermaid-s-c4-…).
  it("R-3.6.48: draws Mermaid's C4 diagrams, the way architecture is drawn", async () => {
    for (const [code, label] of [
      ['C4Context\n  title Allmend\n  Person(owner, "Owner")\n  System(app, "Allmend")\n  Rel(owner, app, "Uses")', "Allmend"],
      ['C4Container\n  Container(core, "vault-core", "Rust")\n  Container(ui, "App", "React")\n  Rel(ui, core, "Calls")', "vault-core"],
    ] as const) {
      const result = await renderDiagram(code, "light");
      if (!("svg" in result)) throw new Error(`not drawn: ${result.error}`);
      expect(result.svg).toContain(label);
    }
  }, 30_000);

  it("draws a diagram that asks for the ELK layout with the stub that ships, so it says why it can't", async () => {
    const result = await renderDiagram("---\nconfig:\n  layout: elk\n---\nflowchart LR\n  A --> B", "light");
    expect(result).toMatchObject({ unavailable: "elk", error: expect.stringMatching(/ELK layout/) as unknown });
  }, 30_000);
});

/**
 * What the page's `style-src 'self'` would refuse, recorded in jsdom (which has no policy): a
 * `style` attribute set as an attribute, a <style> element added to the page, and markup with
 * inline style parsed in the page (WebKit refuses even that, as Mermaid's DOMPurify pass does it).
 * The e2e journey checks the real policies (src/test/e2e/diagrams.e2e.ts).
 */
function watchInlineStyle() {
  const refused: string[] = [];
  /* eslint-disable @typescript-eslint/unbound-method -- the browser's own methods, called with their element */
  const setAttribute = Element.prototype.setAttribute;
  const parse = DOMParser.prototype.parseFromString;
  /* eslint-enable @typescript-eslint/unbound-method */
  const attributes = vi.spyOn(Element.prototype, "setAttribute").mockImplementation(function (this: Element, name: string, value: string) {
    if (name.toLowerCase() === "style") refused.push(`style attribute on <${this.nodeName}>: ${value}`);
    setAttribute.call(this, name, value);
  });
  const parses = vi.spyOn(DOMParser.prototype, "parseFromString").mockImplementation(function (this: DOMParser, markup: string, type: DOMParserSupportedType) {
    if (/\sstyle=|<style/i.test(markup)) refused.push(`parsed markup with inline style: ${markup.slice(0, 80)}`);
    return parse.call(this, markup, type);
  });
  const styles = (records: MutationRecord[]) => {
    for (const record of records)
      for (const node of record.addedNodes)
        if (node instanceof Element && (node.localName === "style" || node.querySelector("style") !== null)) refused.push("<style> element added to the page");
  };
  const observer = new MutationObserver(styles);
  observer.observe(document, { childList: true, subtree: true });
  return {
    refused,
    stop() {
      styles(observer.takeRecords());
      observer.disconnect();
      attributes.mockRestore();
      parses.mockRestore();
    },
  };
}

describe("R-3.6.48: drawing meets no content security policy refusal (the real library)", () => {
  beforeEach(fixedTextBoxes);

  it("writes no inline style into the page while it draws, and the image keeps Mermaid's styles", async () => {
    const watch = watchInlineStyle();
    const code = 'graph TD\n  A["Write the copy"] --> B["Ship it"]\n  style A stroke-width:4px\n  classDef big font-size:20px\n  class B big';
    let result: Awaited<ReturnType<typeof renderDiagram>>;
    try {
      result = await renderDiagram(code, "light");
    } finally {
      watch.stop();
    }
    if (!("svg" in result)) throw new Error(`not drawn: ${result.error}`);
    expect(watch.refused).toEqual([]);
    // The styles are back in the image, as Mermaid drew them: the theme's rules and each element's own.
    expect(result.svg).toMatch(/^<svg[^>]*><style>#allmend-diagram-\d+\{/);
    expect(result.svg).toMatch(/<rect [^>]*style="stroke-width: 4px !important;?"/);
    expect(result.svg).not.toContain(STYLE_REF);
    // Nothing is left patched once it is drawn.
    const probe = document.createElement("div");
    document.body.append(probe);
    probe.setAttribute("style", "color: red");
    expect(probe.getAttribute("style")).toBe("color: red");
    probe.remove();
  }, 30_000);
});
