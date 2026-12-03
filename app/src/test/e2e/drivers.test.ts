// SPDX-License-Identifier: AGPL-3.0-or-later
// The desktop journeys' driver against a stand-in WebDriver endpoint (a real HTTP server, so the
// real client runs). Regression (2026-11-29, the archive-a-project journey): an element the app
// re-rendered between the driver's find and its use came back as "stale element reference" and
// failed `exists`; every probe and action now looks again, as Playwright's locators do.
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { afterEach, describe, expect, it } from "vitest";
import type { AppDriver } from "./app";
import { desktopApp } from "./drivers";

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
  await new Promise((resolve) => server?.close(resolve));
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
    const lookups = sequence([ok(element("e1")), ok(element("e2"))]);
    const { app, requests } = await driver((request) => {
      if (isLookup(request)) return lookups();
      return request.path.includes("/element/e1/") ? stale : ok(null);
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
