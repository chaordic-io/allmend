// SPDX-License-Identifier: AGPL-3.0-or-later
// The in-page part of element lookup, sent as a string to both drivers. It finds visible
// elements by role and a simple accessible name (aria-label, aria-labelledby, label, an image's
// alt, or text), optionally only inside another element found the same way (`within`).

import type { Target } from "./app";

/**
 * Source of a function `(role, name, isRegex, flags, inRole, inName, inIsRegex, inFlags) =>
 * Element | null` evaluated in the page; `inRole` null searches the whole page.
 */
export const LOCATE_SOURCE = String.raw`(function (role, name, isRegex, flags, inRole, inName, inIsRegex, inFlags) {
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
      // ARIA: an input of type search is a searchbox, not a textbox (the search page's field).
      if (type === "search") return "searchbox";
      return "textbox";
    }
    if (tag === "a" && !el.hasAttribute("href")) return "";
    // ARIA: a section is a region only when it has an accessible name.
    if (tag === "section") return el.hasAttribute("aria-label") || el.hasAttribute("aria-labelledby") ? "region" : "";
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
  function find(scope, role, name, isRegex, flags) {
    var matcher = isRegex ? new RegExp(name, flags) : null;
    var all = [];
    (function walk(root) {
      var found = root.querySelectorAll("*");
      for (var j = 0; j < found.length; j++) {
        all.push(found[j]);
        if (found[j].shadowRoot) walk(found[j].shadowRoot);
      }
    })(scope);
    for (var i = 0; i < all.length; i++) {
      var el = all[i];
      if (roleOf(el) !== role || !visible(el)) continue;
      var n = nameOf(el);
      if (matcher ? matcher.test(n) : n === name) return el;
    }
    return null;
  }
  // Two elements of one role and name (a list's "Done" and the Projects filter's): the journey
  // names the one around it, as a user reads the control's group.
  var scope = document;
  if (inRole) {
    scope = find(document, inRole, inName, inIsRegex, inFlags);
    if (!scope) return null;
  }
  return find(scope, role, name, isRegex, flags);
})`;

/** A name's arguments for LOCATE_SOURCE and TEXT_SOURCE: the text, whether it is a pattern, its flags. */
export function locateArgs(name: string | RegExp): [string, boolean, string] {
  return typeof name === "string" ? [name, false, ""] : [name.source, true, name.flags];
}

/** All of LOCATE_SOURCE's arguments for a target, its `within` included (null when it has none). */
export function targetArgs(target: Target): [string, string, boolean, string, string | null, string, boolean, string] {
  const around: [string | null, string, boolean, string] = target.within === undefined ? [null, "", false, ""] : [target.within.role, ...locateArgs(target.within.name)];
  return [target.role, ...locateArgs(target.name), ...around];
}

/**
 * Source of a function `(text, isRegex, flags) => boolean` evaluated in the page: whether some
 * visible element's text, shadow roots included (the note editor and its find bar live in one,
 * R-3.6.27), matches. Each element's text is tested on its own, with its white space collapsed, as
 * Playwright's text search on the web does: an anchored pattern such as `/^1 match$/` matches the
 * element that says just that, not the whole page's text.
 */
export const TEXT_SOURCE = String.raw`(function (text, isRegex, flags) {
  var matcher = isRegex ? new RegExp(text, flags) : null;
  function shown(el) {
    return typeof el.checkVisibility === "function" ? el.checkVisibility() : true;
  }
  function matches(el) {
    var t = (el.innerText === undefined ? el.textContent : el.innerText) || "";
    t = t.replace(/\s+/g, " ").trim();
    return matcher ? matcher.test(t) : t.indexOf(text) >= 0;
  }
  return (function search(root) {
    var found = root.querySelectorAll("*");
    for (var i = 0; i < found.length; i++) {
      if (shown(found[i]) && matches(found[i])) return true;
      if (found[i].shadowRoot && search(found[i].shadowRoot)) return true;
    }
    return false;
  })(document);
})`;
