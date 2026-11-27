// The in-page part of element lookup, sent as a string to both drivers. It finds visible
// elements by role and a simple accessible name (aria-label, aria-labelledby, label, an image's
// alt, or text).

/** Source of a function `(role, name, isRegex, flags) => Element | null` evaluated in the page. */
export const LOCATE_SOURCE = String.raw`(function (role, name, isRegex, flags) {
  var implicit = {
    button: "button", a: "link", h1: "heading", h2: "heading", h3: "heading", nav: "navigation",
    main: "main", aside: "complementary", dialog: "dialog", ul: "list", li: "listitem", select: "combobox",
    textarea: "textbox", article: "article", mark: "mark", img: "img"
  };
  function roleOf(el) {
    var explicit = el.getAttribute("role");
    if (explicit) return explicit;
    var tag = el.tagName.toLowerCase();
    if (tag === "input") {
      var type = (el.getAttribute("type") || "text").toLowerCase();
      if (type === "checkbox") return "checkbox";
      if (type === "radio") return "radio";
      return "textbox";
    }
    if (tag === "a" && !el.hasAttribute("href")) return "";
    return implicit[tag] || "";
  }
  // The text as written, not as rendered: innerText applies CSS text-transform (a heading styled
  // in capitals reads "LANGUAGE"), which an accessible name does not. Hidden parts are left out,
  // and so is what is aria-hidden (an icon glyph such as Add task's "+"), as in an accessible name;
  // block-level children are separated by a space, as innerText does.
  function rawText(node) {
    if (node.nodeType === 3) return node.nodeValue;
    if (node.nodeType !== 1) return "";
    if (node.getAttribute("aria-hidden") === "true") return "";
    var s = getComputedStyle(node);
    if (s.display === "none" || s.visibility === "hidden") return "";
    if (node.tagName.toLowerCase() === "img") return node.getAttribute("alt") || "";
    var t = "";
    for (var c = node.firstChild; c; c = c.nextSibling) t += rawText(c);
    return s.display === "inline" || s.display === "contents" ? t : " " + t + " ";
  }
  function textOf(el) {
    var t = "";
    for (var c = el.firstChild; c; c = c.nextSibling) t += rawText(c);
    return t.replace(/\s+/g, " ").trim();
  }
  function nameOf(el) {
    var label = el.getAttribute("aria-label");
    if (label) return label.trim();
    if (el.tagName.toLowerCase() === "img") return (el.getAttribute("alt") || "").trim();
    var by = el.getAttribute("aria-labelledby");
    if (by) return by.split(" ").map(function (id) { var t = document.getElementById(id); return t ? textOf(t) : ""; }).join(" ").trim();
    if (el.id) { var l = document.querySelector('label[for="' + el.id + '"]'); if (l) return textOf(l); }
    var wrap = el.closest("label");
    if (wrap && wrap !== el) return textOf(wrap);
    return textOf(el);
  }
  function visible(el) {
    var r = el.getBoundingClientRect();
    var s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && s.display !== "none";
  }
  var matcher = isRegex ? new RegExp(name, flags) : null;
  var all = [];
  (function walk(root) {
    var found = root.querySelectorAll("*");
    for (var j = 0; j < found.length; j++) {
      all.push(found[j]);
      if (found[j].shadowRoot) walk(found[j].shadowRoot);
    }
  })(document);
  for (var i = 0; i < all.length; i++) {
    var el = all[i];
    if (roleOf(el) !== role || !visible(el)) continue;
    var n = nameOf(el);
    if (matcher ? matcher.test(n) : n === name) return el;
  }
  return null;
})`;

/** The arguments for LOCATE_SOURCE. */
export function locateArgs(name: string | RegExp): [string, boolean, string] {
  return typeof name === "string" ? [name, false, ""] : [name.source, true, name.flags];
}
