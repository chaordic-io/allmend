// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor lives in a shadow root so CodeMirror's own styles go into a constructable
// stylesheet, which the content security policy's `style-src 'self'` allows; in the page itself
// CodeMirror would add a <style> element, which the policy blocks (E7: no inline styles).
import appCss from "../../styles.css?inline";

/** Gives a shadow root the app's stylesheet; returns the element to mount the editor in. */
export function editorShadow(host: HTMLElement): { root: ShadowRoot; mount: HTMLElement } {
  const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
  const supportsAdopted = "adoptedStyleSheets" in root && typeof CSSStyleSheet !== "undefined" && "replaceSync" in CSSStyleSheet.prototype;
  if (supportsAdopted) {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(appCss);
    root.adoptedStyleSheets = [sheet];
  } else {
    // Older engines and test DOMs: a <style> element (no policy applies in those).
    const style = document.createElement("style");
    style.textContent = appCss;
    root.append(style);
  }
  const mount = document.createElement("div");
  mount.className = "note__editor-inner";
  root.append(mount);
  return { root, mount };
}
