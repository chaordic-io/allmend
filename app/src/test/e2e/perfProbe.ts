// SPDX-License-Identifier: AGPL-3.0-or-later
// The in-page side of the timing harness (perf.e2e.ts, step 12k): measures one interaction from
// the input event the driver sends (its `timeStamp`, the browser's own clock) to the frame after
// the page stopped changing for it. Plain JavaScript in strings, as locate.ts's, so the same
// source runs in WebKitGTK (desktop, through WebDriver) and in Playwright's browsers.
//
// Per interaction it records:
// - `first`: input → the first frame after the first DOM change it caused (the first feedback);
// - `settled`: input → the first frame after the last DOM change (nothing more changed for
//   `quietMs`), the time until the interaction looks done;
// - `longest`: the longest frame between input and settled (a dropped frame shows here);
// - `mutations`: DOM mutation records in that time (document and every open shadow root);
// - `commits`, `rendered`: React commits and components rendered (web only: the hook below must
//   be there before React loads, which only Playwright's init script can do).
// A frame's time is taken after it: requestAnimationFrame, then a message (the task after the
// frame's paint), so a frame counts when the browser had the chance to put it on screen.

/**
 * Installed before React loads (web): React DOM reports each commit to a DevTools hook when one is
 * there, also in production builds. The hook counts the commit and walks only the fibers React
 * touched in it (the DevTools' own rule: a subtree whose child pointer did not change was not
 * visited), counting the components that rendered (PerformedWork) or mounted.
 */
export const REACT_HOOK_SOURCE = String.raw`(function () {
  if (window.__REACT_DEVTOOLS_GLOBAL_HOOK__) return;
  var counting = { on: false, commits: 0, rendered: 0, mounted: 0 };
  window.__perfReact = counting;
  var COMPONENT = { 0: true, 1: true, 11: true, 14: true, 15: true };
  function walk(next, prev) {
    // Children: untouched when the child pointer is the same as before.
    if (prev !== null && next.child === prev.child) return;
    for (var child = next.child; child !== null; child = child.sibling) {
      var before = child.alternate;
      if (COMPONENT[child.tag]) {
        if (before === null) counting.mounted++;
        else if ((child.flags & 1) !== 0) counting.rendered++;
      }
      walk(child, before);
    }
  }
  window.__REACT_DEVTOOLS_GLOBAL_HOOK__ = {
    supportsFiber: true,
    renderers: new Map(),
    inject: function (renderer) { var id = this.renderers.size + 1; this.renderers.set(id, renderer); return id; },
    onScheduleFiberRoot: function () {},
    onCommitFiberRoot: function (id, root) {
      if (!counting.on) return;
      counting.commits++;
      try { walk(root.current, root.current.alternate); } catch (e) { counting.error = String(e); }
    },
    onCommitFiberUnmount: function () {},
    onPostCommitFiberRoot: function () {},
    checkDCE: function () {},
  };
})();`;

/** Defines `window.__perf` (idempotent). */
export const PROBE_SOURCE = String.raw`
if (!window.__perf) {
  var roots = function () {
    var out = [document];
    var all = document.querySelectorAll("*");
    for (var i = 0; i < all.length; i++) if (all[i].shadowRoot) out.push(all[i].shadowRoot);
    return out;
  };
  var afterFrame = function (cb) {
    requestAnimationFrame(function () {
      var ch = new MessageChannel();
      ch.port1.onmessage = function () { cb(performance.now()); };
      ch.port2.postMessage(0);
    });
  };
  var current = null;
  window.__perf = {
    /** The centre of the n-th element matching the selector (in the document or shadow roots), in viewport pixels. */
    at: function (selector, n, dx) {
      var found = [];
      roots().forEach(function (r) { r.querySelectorAll(selector).forEach(function (e) { var b = e.getBoundingClientRect(); if (b.width > 0 && b.height > 0) found.push(e); }); });
      var el = found[n || 0];
      if (!el) return null;
      var b0 = el.getBoundingClientRect();
      if (b0.top < 0 || b0.bottom > window.innerHeight || b0.left < 0 || b0.right > window.innerWidth) el.scrollIntoView({ block: "center", inline: "nearest" });
      var r = el.getBoundingClientRect();
      // dx: pixels from the element's left edge (negative: from its right edge); else its centre, at most 40 px in.
      var x = typeof dx === "number" ? (dx >= 0 ? r.left + dx : r.right + dx) : r.left + Math.min(r.width / 2, 40);
      return { x: x, y: r.top + r.height / 2, w: r.width, h: r.height };
    },
    /** The same for the first visible element matching the selector whose text is exactly the text. */
    atText: function (selector, text) {
      var el = null;
      roots().forEach(function (r) {
        r.querySelectorAll(selector).forEach(function (e) {
          if (el === null && e.textContent.trim() === text && e.getBoundingClientRect().width > 0) el = e;
        });
      });
      if (!el) return null;
      var r = el.getBoundingClientRect();
      return { x: r.left + Math.min(r.width / 2, 40), y: r.top + r.height / 2, w: r.width, h: r.height };
    },
    count: function (selector) {
      var n = 0;
      roots().forEach(function (r) { n += r.querySelectorAll(selector).length; });
      return n;
    },
    /**
     * Starts watching for one interaction: the first event of one of the types starts the clock.
     * opts: { events: ["pointerdown"], quietMs, timeoutMs, done: a CSS selector that matches once the result is there, or null, react: bool }
     */
    arm: function (opts) {
      if (current !== null) current.stop();
      var s = { t0: null, firstMut: null, lastMut: null, mutations: 0, frames: [], doneAt: null, eventType: null, timedOut: false };
      var quiet = opts.quietMs || 150;
      var limit = opts.timeoutMs || 8000;
      var doneSel = opts.done || null;
      var doneFn = doneSel === null ? null : function () { return window.__perf.count(doneSel) > 0; };
      var onEvent = function (e) {
        if (s.t0 !== null) return;
        s.t0 = e.timeStamp;
        s.eventType = e.type;
        // event.timeStamp is on performance.now()'s clock in current engines; guard old ones.
        if (s.t0 > performance.now() + 1000 || s.t0 <= 0) s.t0 = performance.now();
        frameLoop();
      };
      var types = opts.events;
      types.forEach(function (t) { window.addEventListener(t, onEvent, { capture: true }); });
      var observers = roots().map(function (root) {
        var mo = new MutationObserver(function (list) {
          if (s.t0 === null) return;
          var now = performance.now();
          s.mutations += list.length;
          if (s.firstMut === null) s.firstMut = now;
          s.lastMut = now;
        });
        mo.observe(root, { subtree: true, childList: true, attributes: true, characterData: true });
        return mo;
      });
      var looping = true;
      var frameLoop = function () {
        if (!looping) return;
        afterFrame(function (t) { s.frames.push(t); frameLoop(); });
      };
      if (window.__perfReact) {
        window.__perfReact.commits = 0; window.__perfReact.rendered = 0; window.__perfReact.mounted = 0;
        window.__perfReact.on = !!opts.react;
      }
      var resolve;
      var result = new Promise(function (r) { resolve = r; });
      var stop = function () {
        looping = false;
        types.forEach(function (t) { window.removeEventListener(t, onEvent, { capture: true }); });
        observers.forEach(function (mo) { mo.disconnect(); });
        if (window.__perfReact) window.__perfReact.on = false;
      };
      var check = function () {
        var now = performance.now();
        if (s.t0 === null) {
          if (now - armedAt > limit) { stop(); resolve({ error: "no input event (" + types.join(",") + ")" }); return; }
          setTimeout(check, 20);
          return;
        }
        if (doneFn !== null && s.doneAt === null) {
          var ok = false;
          try { ok = !!doneFn(); } catch (e) { ok = false; }
          if (ok) s.doneAt = now;
        }
        var last = Math.max(s.lastMut === null ? s.t0 : s.lastMut, s.doneAt === null ? s.t0 : s.doneAt);
        var finished = (doneFn === null || s.doneAt !== null) && now - last >= quiet;
        if (!finished && now - s.t0 > limit) { s.timedOut = true; finished = true; }
        if (!finished) { setTimeout(check, 10); return; }
        // The frame after the last change: frames are recorded continuously from the input.
        var frameAfter = function (t) { for (var i = 0; i < s.frames.length; i++) if (s.frames[i] >= t) return s.frames[i]; return null; };
        var settledFrame = frameAfter(last);
        var firstFrame = s.firstMut === null ? null : frameAfter(s.firstMut);
        var longest = 0;
        var prev = s.t0;
        for (var i = 0; i < s.frames.length && s.frames[i] <= (settledFrame === null ? Infinity : settledFrame); i++) {
          longest = Math.max(longest, s.frames[i] - prev);
          prev = s.frames[i];
        }
        stop();
        var react = window.__perfReact;
        resolve({
          event: s.eventType,
          first: firstFrame === null ? null : firstFrame - s.t0,
          settled: settledFrame === null ? null : settledFrame - s.t0,
          longest: longest,
          mutations: s.mutations,
          timedOut: s.timedOut,
          commits: react && opts.react ? react.commits : null,
          rendered: react && opts.react ? react.rendered : null,
          mounted: react && opts.react ? react.mounted : null,
        });
      };
      var armedAt = performance.now();
      setTimeout(check, 0);
      current = { stop: stop, result: result };
      return true;
    },
    /** The armed interaction's numbers, once it settled. */
    collect: function () { return current === null ? Promise.resolve({ error: "not armed" }) : current.result; },
    /** Frame times (ms between frames) while something runs: start, then stop. */
    framesStart: function () {
      window.__perfFrames = []; window.__perfFraming = true;
      var last = null;
      var tick = function (now) {
        if (last !== null) window.__perfFrames.push(now - last);
        last = now;
        if (window.__perfFraming) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
      return true;
    },
    framesStop: function () { window.__perfFraming = false; return window.__perfFrames; },
    /** Resolves after n frames. */
    frames: function (n) {
      return new Promise(function (r) {
        var left = n;
        var step = function () { if (--left <= 0) r(true); else requestAnimationFrame(step); };
        requestAnimationFrame(step);
      });
    },
  };
}
return true;
`;
