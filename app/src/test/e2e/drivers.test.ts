// SPDX-License-Identifier: AGPL-3.0-or-later
// The desktop journeys' driver against a stand-in WebDriver endpoint (a real HTTP server, so the
// real client runs). Regression (2026-11-29, the archive-a-project journey): an element the app
// re-rendered between the driver's find and its use came back as "stale element reference" and
// failed `exists`; every probe and action now looks again, as Playwright's locators do.
// Regression (2026-12-09, the procedures journey): WebKitGTK's driver once could not parse a
// `location.hash` read's result; reads now ask again, scripts that may change the page never do.
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { AppDriver } from "./app";
import { SCROLL_INTO_VIEW_SOURCE, desktopApp } from "./drivers";

const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";
const element = (id: string) => ({ [ELEMENT]: id });
const stale = { status: 404, value: { error: "stale element reference", message: "Stale element found when trying to create the node handle" } };
const ok = (value: unknown) => ({ status: 200, value });

interface Request {
  readonly method: string;
  readonly path: string;
  readonly body: { script?: string; args?: unknown[] };
}
interface Reply {
  readonly status: number;
  readonly value: unknown;
}

let server: Server | undefined;

afterEach(async () => {
  const open = server;
  if (open !== undefined) await new Promise((resolve) => open.close(resolve));
  server = undefined;
});

/**
 * Starts a WebDriver stand-in whose session answers each request with `answer`'s reply, and opens
 * the desktop driver on it. `requests` records what the driver sent, session requests only.
 */
async function driver(answer: (request: Request) => Reply): Promise<{ app: AppDriver; requests: Request[] }> {
  const requests: Request[] = [];
  server = createServer((req: IncomingMessage, res: ServerResponse) => {
    let text = "";
    req.on("data", (chunk: Buffer) => (text += chunk.toString()));
    req.on("end", () => {
      const request: Request = { method: req.method ?? "", path: req.url ?? "", body: text === "" ? {} : (JSON.parse(text) as Request["body"]) };
      const reply = request.path === "/session" ? ok({ sessionId: "s" }) : (requests.push(request), answer(request));
      res.writeHead(reply.status, { "content-type": "application/json" });
      res.end(JSON.stringify({ value: reply.value }));
    });
  });
  await new Promise<void>((resolve) => server?.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  const app = await desktopApp({ url: `http://127.0.0.1:${String(port)}`, stop: () => Promise.resolve() }, "app", []);
  return { app, requests };
}

/** Whether the request runs the element lookup (as opposed to a script on an element). */
const isLookup = (request: Request) => request.path.endsWith("/execute/sync") && (request.body.args?.length ?? 0) > 0 && typeof request.body.args?.[0] === "string";

/** Replies from `replies` in turn, the last one repeating. */
function sequence(replies: readonly Reply[]): () => Reply {
  let next = 0;
  return () => replies[Math.min(next++, replies.length - 1)] ?? stale;
}

const link = { role: "link", name: "Website relaunch" } as const;

describe("the desktop driver and a stale element", () => {
  it("exists looks again when the element found went stale, and then answers", async () => {
    const lookups = sequence([stale, ok(element("e2")), stale, ok(null)]);
    const { app } = await driver((request) => (isLookup(request) ? lookups() : ok(null)));
    expect(await app.exists(link)).toBe(true);
    expect(await app.exists(link)).toBe(false);
  });

  it("a click on an element that went stale finds it again and clicks the one there now", async () => {
    // e1 twice: the click waits for two checks at one place (it stands still), then goes stale.
    const lookups = sequence([ok(element("e1")), ok(element("e1")), ok(element("e2"))]);
    const { app, requests } = await driver((request) => {
      if (isLookup(request)) return lookups();
      if (request.path.includes("/element/e1/")) return stale;
      // The view check answers the element's place, the same each time: it stands still.
      return request.body.script === SCROLL_INTO_VIEW_SOURCE ? ok("10,10,100,40") : ok(null);
    });
    await app.click(link);
    expect(requests.filter((r) => r.path.includes("/click")).map((r) => r.path)).toEqual(["/session/s/element/e1/click", "/session/s/element/e2/click"]);
  });

  it("waitFor reads the text of the element there now when the one found went stale", async () => {
    const lookups = sequence([ok(element("e1")), ok(element("e2"))]);
    const { app } = await driver((request) => {
      if (isLookup(request)) return lookups();
      const on = (request.body.args?.[0] as Record<string, string> | undefined)?.[ELEMENT];
      return on === "e1" ? stale : ok("Website relaunch");
    });
    expect(await app.waitFor(link)).toBe("Website relaunch");
  });

  it("hover and type look again too", async () => {
    const lookups = sequence([ok(element("e1")), ok(element("e2"))]);
    const { app, requests } = await driver((request) => {
      if (isLookup(request)) return lookups();
      const text = JSON.stringify(request.body);
      return request.path.includes("/element/e1/") || text.includes('"e1"') ? stale : ok(null);
    });
    await app.hover(link);
    await app.type(link, "x");
    expect(requests.some((r) => r.path === "/session/s/element/e2/value")).toBe(true);
  });

  it("any other WebDriver error still fails at once", async () => {
    const { app } = await driver(() => ({ status: 500, value: { error: "javascript error", message: "boom" } }));
    await expect(app.exists(link)).rejects.toThrow("javascript error: boom");
    await expect(app.click(link)).rejects.toThrow("javascript error: boom");
  });
});

describe("the desktop driver's click", () => {
  /**
   * Clicks `link` while the scroll-and-view check answers `answers` in turn, and names what the
   * driver sent after each lookup: "scroll" for a check, "click" for the click, the path otherwise.
   */
  async function clickActs(answers: Parameters<typeof sequence>[0]): Promise<string[]> {
    const hits = sequence(answers);
    const { app, requests } = await driver((request) => {
      if (isLookup(request)) return ok(element("e1"));
      return request.body.script === SCROLL_INTO_VIEW_SOURCE ? hits() : ok(null);
    });
    await app.click(link);
    return requests.filter((r) => !isLookup(r)).map((r) => (r.path.endsWith("/click") ? "click" : r.body.script === SCROLL_INTO_VIEW_SOURCE ? "scroll" : r.path));
  }

  // Regression (2026-12-09, the colour scheme journey): WebKitGTK's driver clicks without
  // scrolling, so a click on an element pushed out of view by content drawn late was lost.
  // Content drawn between the scroll and the check pushes it out again: it scrolls again.
  it("scrolls the element into view, then clicks it once it stands still", async () => {
    const { app, requests } = await driver((request) => (isLookup(request) ? ok(element("e1")) : ok("10,10,100,40")));
    await app.click(link);
    // Two checks at the same place, then the click (the stability check below).
    const [scroll, , click] = requests.filter((r) => !isLookup(r));
    expect(scroll?.path).toBe("/session/s/execute/sync");
    expect(scroll?.body.script).toBe(SCROLL_INTO_VIEW_SOURCE);
    expect(scroll?.body.script).toContain("scrollIntoView({ block: 'nearest', inline: 'nearest' })");
    expect(scroll?.body.args).toEqual([element("e1")]);
    expect(click?.path).toBe("/session/s/element/e1/click");
  });

  it("does not click while the element is out of the window, and scrolls again", async () => {
    const acts = await clickActs([ok(false), ok("10,10,100,40"), ok("10,10,100,40")]);
    expect(acts).toEqual(["scroll", "scroll", "scroll", "click"]);
  });

  it("does not click while the element still moves: only at the same place twice in a row", async () => {
    // Regression (2026-12-09): a section drawn above Appearance moved the radio between the check
    // and the click, and the click landed elsewhere.
    const acts = await clickActs([ok("10,10,100,40"), ok("10,90,100,120"), ok(false), ok("10,90,100,120"), ok("10,90,100,120")]);
    expect(acts).toEqual(["scroll", "scroll", "scroll", "scroll", "scroll", "click"]);
  });
});

describe("the desktop click's scroll and view check, in the test DOM", () => {
  type Check = (element: Element) => string | false;
  // eslint-disable-next-line @typescript-eslint/no-unsafe-assignment -- eval returns any: the driver sends this source to the page as a string; the test evaluates the same string
  const check: Check = (0, eval)(`(function () { ${SCROLL_INTO_VIEW_SOURCE} })`);

  let hitAt: { x: number; y: number }[] = [];
  /** What `document.elementFromPoint` answers in these tests (jsdom has no layout to hit-test). */
  let hitElement: () => Element | null = () => null;

  beforeEach(() => {
    hitAt = [];
    document.elementFromPoint = (x: number, y: number) => {
      hitAt.push({ x, y });
      return hitElement();
    };
  });

  afterEach(() => {
    document.body.innerHTML = "";
  });

  /** An element whose box is `rect` after it scrolls, recording how it was asked to scroll. */
  function box(
    rect: { top: number; bottom: number; left?: number; right?: number },
    html = "<div id='target'><span></span></div>",
  ): { el: HTMLElement; scrolled: unknown[] } {
    document.body.innerHTML = html;
    const el = document.getElementById("target");
    if (el === null) throw new Error("page not drawn");
    const scrolled: unknown[] = [];
    el.scrollIntoView = (options?: boolean | ScrollIntoViewOptions) => {
      scrolled.push(options);
    };
    el.getBoundingClientRect = () => ({ left: 10, right: 100, ...rect }) as DOMRect;
    hitElement = () => el;
    return { el, scrolled };
  }

  it("says in view for an element whose centre is it, scrolled to the nearest edge, with its place", () => {
    const { el, scrolled } = box({ top: 10, bottom: 40 });
    expect(check(el)).toBe("10,10,100,40");
    expect(scrolled).toEqual([{ block: "nearest", inline: "nearest" }]);
    expect(hitAt).toEqual([{ x: 55, y: 25 }]);
  });

  it("says in view when the point hits something inside the element", () => {
    const { el } = box({ top: 10, bottom: 40 });
    hitElement = () => el.querySelector("span");
    expect(check(el)).toBe("10,10,100,40");
  });

  it("says in view for an element inside a shadow root, hit-testing in that root (the note editor)", () => {
    document.body.innerHTML = "<div id='host'></div>";
    const host = document.getElementById("host");
    if (host === null) throw new Error("page not drawn");
    const shadow = host.attachShadow({ mode: "open" });
    shadow.innerHTML = "<div id='target'><span></span></div>";
    const el = shadow.getElementById("target");
    if (el === null) throw new Error("shadow not drawn");
    el.scrollIntoView = () => undefined;
    el.getBoundingClientRect = () => ({ left: 10, right: 100, top: 10, bottom: 40 }) as DOMRect;
    // The document retargets its hit to the host; the shadow root answers the element itself.
    hitElement = () => host;
    const shadowHits: { x: number; y: number }[] = [];
    Object.assign(shadow, {
      elementFromPoint: (x: number, y: number) => {
        shadowHits.push({ x, y });
        return el.querySelector("span");
      },
    });
    expect(check(el)).toBe("10,10,100,40");
    expect(shadowHits).toEqual([{ x: 55, y: 25 }]);
  });

  it("says in view when the point hits one of the element's labels (a radio drawn as its label)", () => {
    const { el } = box({ top: 10, bottom: 40 }, "<label for='target'><b>Heather</b></label><input type='radio' id='target'>");
    hitElement = () => document.querySelector("b");
    expect(check(el)).toBe("10,10,100,40");
  });

  it("says out of view when something else covers the element, a header or a toast", () => {
    const { el } = box({ top: 10, bottom: 40 }, "<div id='target'></div><div id='toast'></div>");
    hitElement = () => document.getElementById("toast");
    expect(check(el)).toBe(false);
    hitElement = () => null;
    expect(check(el)).toBe(false);
  });

  it("hit-tests the centre of the part in the window for an element partly below it", () => {
    const h = window.innerHeight;
    const { el } = box({ top: h - 10, bottom: h + 30 });
    expect(check(el)).toBe(`10,${String(h - 10)},100,${String(h + 30)}`);
    expect(hitAt).toEqual([{ x: 55, y: h - 5 }]);
  });

  it("says in view for an element taller than the window, its centre below it (the editor)", () => {
    const h = window.innerHeight;
    const { el } = box({ top: 50, bottom: h * 3 });
    expect(check(el)).toBe(`10,50,100,${String(h * 3)}`);
    expect(hitAt).toEqual([{ x: 55, y: (50 + h) / 2 }]);
  });

  it("says out of view for an element below, above or beside the window, without hit-testing", () => {
    expect(check(box({ top: window.innerHeight + 10, bottom: window.innerHeight + 40 }).el)).toBe(false);
    expect(check(box({ top: -40, bottom: -10 }).el)).toBe(false);
    expect(check(box({ top: 10, bottom: 40, left: window.innerWidth + 5, right: window.innerWidth + 50 }).el)).toBe(false);
    expect(hitAt).toEqual([]);
  });
});

const unread = { status: 500, value: { error: "unknown error", message: "Could not parse script result" } };

describe("the desktop driver and a result it could not read", () => {
  it("hash asks again and gives the route", async () => {
    const replies = sequence([unread, unread, ok("#/inbox")]);
    const { app, requests } = await driver(() => replies());
    expect(await app.hash()).toBe("#/inbox");
    expect(requests.length).toBe(3);
  });

  it("exists and waitForText ask again too", async () => {
    const lookups = sequence([unread, ok(element("e1"))]);
    const { app } = await driver((request) => (isLookup(request) ? lookups() : ok(null)));
    expect(await app.exists(link)).toBe(true);
    const texts = sequence([unread, ok(true)]);
    const { app: second } = await driver(() => texts());
    await second.waitForText("Inbox");
  });

  it("waitForText keeps to its own timeout and names the text it waited for", async () => {
    const { app } = await driver(() => unread);
    const started = Date.now();
    await expect(app.waitForText("Inbox", 300)).rejects.toThrow("timed out after 300 ms waiting for text Inbox");
    // Not a budget: the 300 ms timeout holds, not a much longer default, with a wide margin.
    expect(Date.now() - started).toBeLessThan(5_000);
  });

  it("a script that may change the page fails at once", async () => {
    const { app, requests } = await driver(() => unread);
    await expect(app.evaluate("document.title = 'x'; return 1;")).rejects.toThrow("Could not parse script result");
    expect(requests.length).toBe(1);
  });
});

describe("the desktop driver's screenshot", () => {
  it("takes the window as WebDriver's base64 PNG and gives its bytes", async () => {
    const png = Buffer.from([0x89, 0x50, 0x4e, 0x47]);
    const { app, requests } = await driver(() => ok(png.toString("base64")));
    expect(await app.screenshot()).toEqual(png);
    expect(requests.at(-1)).toMatchObject({ method: "GET", path: "/session/s/screenshot" });
  });
});

describe("the desktop driver's resize", () => {
  it("sets the window's size through WebDriver's window rect", async () => {
    const { app, requests } = await driver(() => ok(null));
    await app.resize(1440, 900);
    expect(requests.at(-1)).toMatchObject({ method: "POST", path: "/session/s/window/rect", body: { width: 1440, height: 900 } });
  });
});

describe("the desktop driver's drag", () => {
  it("presses at the first point, moves through the rest a step apart, and lets go (R-3.6.107)", async () => {
    const { app, requests } = await driver(() => ok(null));
    await app.drag([{ x: 10.4, y: 20 }, { x: 30, y: 20 }, { x: 50.6, y: 21 }], 16);
    const [perform, release] = requests.slice(-2);
    expect(perform).toMatchObject({ method: "POST", path: "/session/s/actions" });
    expect(perform?.body).toEqual({
      actions: [
        {
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            { type: "pointerMove", origin: "viewport", x: 10, y: 20 },
            { type: "pointerDown", button: 0 },
            { type: "pointerMove", origin: "viewport", x: 30, y: 20, duration: 16 },
            { type: "pointerMove", origin: "viewport", x: 51, y: 21, duration: 16 },
            { type: "pointerUp", button: 0 },
          ],
        },
      ],
    });
    expect(release).toMatchObject({ method: "DELETE", path: "/session/s/actions" });
    // No points, nothing sent.
    const sent = requests.length;
    await app.drag([], 16);
    expect(requests.length).toBe(sent);
  });
});
