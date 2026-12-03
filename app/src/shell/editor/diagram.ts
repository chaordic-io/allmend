// SPDX-License-Identifier: AGPL-3.0-or-later
// Mermaid diagrams in the live preview (R-3.6.48). The library is loaded only when a note shows a
// diagram. It draws in strict mode with SVG labels only, and its SVG is shown as an <img> from a
// blob: URL: an image runs no script, follows no link and needs no inline style in the page, so the
// content security policy stays `style-src 'self'` with no `unsafe-inline` or `unsafe-eval`
// (src/csp.test.ts); the inline styles Mermaid writes while it draws never meet the policy
// (diagramStyles.ts), so drawing logs no refusal. The diagram follows the app's theme and is drawn
// again when it changes.

import { captureStyles, STYLE_REF } from "./diagramStyles";
import { ELK_UNAVAILABLE } from "./elkStub";

/** What the editor needs from the `mermaid` module. */
export interface MermaidLike {
  initialize(config: Record<string, unknown>): void;
  render(id: string, code: string, container?: Element): Promise<{ readonly svg: string }>;
}

/** The drawn image, or why it can't be drawn: the library's message, or (`elk`) that the ELK layout isn't shipped. */
export type DiagramResult = { readonly svg: string } | { readonly error: string; readonly unavailable?: "elk" };

/** A failure as a result: the ELK stub's is known by its name (elkStub.ts), any other is the library's message. */
function failure(raw: unknown): DiagramResult {
  if (raw instanceof Error && raw.name === ELK_UNAVAILABLE) return { error: raw.message, unavailable: "elk" };
  return { error: raw instanceof Error ? raw.message : String(raw) };
}

/** The texts a diagram widget shows, worded for the UI's locale. */
export interface DiagramLabels {
  /** The image's alt text. */
  readonly image: string;
  /** Heads the parse error shown under the block. */
  readonly failed: string;
  /** Shown under that heading for a diagram that asks for the ELK layout, which isn't shipped (elkStub.ts). */
  readonly elkUnavailable: string;
}

/** Both themes measure and draw text in this font, so boxes fit their labels (in the page and in the image). */
export const DIAGRAM_FONT = "system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif";

/** Mermaid's own locked keys, and ours: a diagram's `%%{init}%%` can't turn on HTML labels or change the theme. */
const SECURE_KEYS = ["secure", "securityLevel", "startOnLoad", "maxTextSize", "suppressErrorRendering", "maxEdges", "htmlLabels", "flowchart", "theme", "darkMode", "fontFamily"];

const defaultLoader = async (): Promise<MermaidLike> => (await import("mermaid")).default;
let loader: () => Promise<MermaidLike> = defaultLoader;
let loaded: Promise<MermaidLike> | null = null;

/** Replaces how the library is loaded (tests); `null` restores the real import. */
export function setMermaidLoader(next: (() => Promise<MermaidLike>) | null): void {
  loader = next ?? defaultLoader;
  loaded = null;
}

/** The app's current theme, as ThemeProvider sets it on the page. */
export function currentTheme(): "light" | "dark" {
  return document.documentElement.dataset["theme"] === "dark" ? "dark" : "light";
}

/** The configuration every diagram is drawn with. */
export function mermaidConfig(theme: "light" | "dark"): Record<string, unknown> {
  return {
    startOnLoad: false,
    securityLevel: "strict",
    htmlLabels: false,
    flowchart: { htmlLabels: false },
    // Mermaid's default layout is ELK, which isn't shipped (elkStub.ts): the classic one, dagre.
    layout: "dagre",
    state: { layout: "dagre" },
    suppressErrorRendering: true,
    theme: theme === "dark" ? "dark" : "default",
    darkMode: theme === "dark",
    fontFamily: DIAGRAM_FONT,
    themeVariables: { fontFamily: DIAGRAM_FONT, fontSize: "16px" },
    secure: SECURE_KEYS,
  };
}

/** Renders run one at a time: the library keeps one configuration. */
let queue: Promise<unknown> = Promise.resolve();
let nextId = 0;

/**
 * An SVG an <img> shows at its drawn size: the library writes `width="100%"` and a max-width
 * style, which an image has nothing to resolve against; the width and height come from its viewBox.
 */
export function sizedSvg(svg: string): string {
  const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
  const root = doc.documentElement;
  if (root.nodeName !== "svg") return svg;
  const box = (root.getAttribute("viewBox") ?? "").trim().split(/[\s,]+/).map(Number);
  const [, , width, height] = box;
  if (box.length === 4 && width !== undefined && height !== undefined && width > 0 && height > 0) {
    root.setAttribute("width", String(width));
    root.setAttribute("height", String(height));
    root.removeAttribute("style");
    root.removeAttribute(STYLE_REF);
  }
  return new XMLSerializer().serializeToString(root);
}

/** Draws a diagram, or says why it can't be drawn. */
export function renderDiagram(code: string, theme: "light" | "dark"): Promise<DiagramResult> {
  const run = async (): Promise<DiagramResult> => {
    loaded ??= loader();
    let mermaid: MermaidLike;
    try {
      mermaid = await loaded;
    } catch (raw: unknown) {
      loaded = null;
      throw raw;
    }
    mermaid.initialize(mermaidConfig(theme));
    nextId += 1;
    // Drawn in the page (hidden), so text is measured in the font the image shows it in; its
    // inline styles go through the CSSOM, never to the policy's refusals (diagramStyles.ts).
    const host = document.createElement("div");
    host.className = "diagram-measure";
    host.setAttribute("aria-hidden", "true");
    document.body.append(host);
    const id = `allmend-diagram-${String(nextId)}`;
    // Mermaid draws into, and serialises, the div `d<id>` it makes in the host.
    const styles = captureStyles(host, `d${id}`);
    try {
      const { svg } = await mermaid.render(id, code, host);
      return { svg: styles.restore(sizedSvg(svg)) };
    } catch (raw: unknown) {
      return failure(raw);
    } finally {
      styles.release();
      host.remove();
    }
  };
  const result = queue.then(run, run);
  queue = result.catch(() => undefined);
  return result;
}

/**
 * Draws a diagram into a widget's container and keeps it in step with the theme; returns the
 * cleanup, which revokes the image's blob: URL.
 */
export function mountDiagram(container: HTMLElement, code: string, labels: DiagramLabels, fixed?: "light"): () => void {
  let url: string | null = null;
  let alive = true;
  let drawn = 0;
  const revoke = () => {
    if (url !== null) URL.revokeObjectURL(url);
    url = null;
  };
  // A print is on paper: always drawn light (R-3.6.52).
  const themeNow = (): "light" | "dark" => fixed ?? currentTheme();
  let theme = themeNow();
  const draw = () => {
    drawn += 1;
    const attempt = drawn;
    container.classList.add("cm-diagram--loading");
    void renderDiagram(code, theme).then(
      (result) => {
        if (!alive || attempt !== drawn) return;
        show(result);
      },
      (raw: unknown) => {
        if (!alive || attempt !== drawn) return;
        show(failure(raw));
      },
    );
  };
  const show = (result: DiagramResult) => {
    container.classList.remove("cm-diagram--loading");
    revoke();
    container.replaceChildren();
    if ("svg" in result) {
      url = URL.createObjectURL(new Blob([result.svg], { type: "image/svg+xml" }));
      const img = document.createElement("img");
      img.className = "cm-diagram__image";
      img.alt = labels.image;
      img.src = url;
      container.append(img);
      return;
    }
    // Never a blank block: the code shows, and under it why it can't be drawn.
    const error = document.createElement("div");
    error.className = "cm-diagram__error";
    error.setAttribute("role", "status");
    const title = document.createElement("p");
    title.className = "cm-diagram__error-title";
    title.textContent = labels.failed;
    const detail = document.createElement("pre");
    detail.className = "cm-diagram__error-detail";
    detail.textContent = result.unavailable === "elk" ? labels.elkUnavailable : result.error;
    error.append(title, detail);
    const source = document.createElement("pre");
    source.className = "cm-diagram__code";
    source.textContent = code;
    container.append(source, error);
  };
  const observer = new MutationObserver(() => {
    if (themeNow() === theme) return;
    theme = themeNow();
    draw();
  });
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  draw();
  return () => {
    alive = false;
    observer.disconnect();
    revoke();
  };
}
