// SPDX-License-Identifier: AGPL-3.0-or-later
// A minimal W3C WebDriver client (https://www.w3.org/TR/webdriver2/) for the desktop journeys:
// tauri-driver speaks WebDriver, not Playwright's protocol. Only what the journeys use.

const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

export interface ElementRef {
  readonly [ELEMENT]: string;
}

export class WebDriverError extends Error {
  readonly status: number;
  /** The W3C error code (`stale element reference`, `no such element`, …). */
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(`${code}: ${message}`);
    this.status = status;
    this.code = code;
  }
}

/**
 * The element found was replaced or removed before the driver used it (a re-render between
 * finding and using it, or between the script returning it and the driver making its handle).
 */
export const isStale = (error: unknown): boolean => error instanceof WebDriverError && error.code === "stale element reference";

/**
 * WebKitGTK's driver could not read back what a script returned. Seen once (2026-12-09, the
 * procedures journey's `location.hash` read right after the app changed route, in a full gate
 * run; not reproduced in 30 runs idle nor 30 with every core busy). A read changes nothing in
 * the page, so a read asks again; a script that may change the page never does.
 */
export const isUnreadResult = (error: unknown): boolean =>
  error instanceof WebDriverError && error.code === "unknown error" && error.message.endsWith("Could not parse script result");

/** W3C key codes for the keys the journeys press. */
const KEYS: Readonly<Record<string, string>> = {
  Enter: "",
  Escape: "",
  Tab: "",
  Backspace: "",
  ArrowDown: "",
  ArrowUp: "",
  Home: "",
  End: "",
  Control: "",
  Shift: "",
  Alt: "",
  Meta: "",
  ArrowLeft: "\uE012",
  ArrowRight: "\uE014",
  F2: "\uE032",
  F10: "\uE03A",
};

export function keyValue(key: string): string {
  const value = KEYS[key];
  if (value !== undefined) return value;
  // A single character is typed as itself; a key name the table lacks would reach the driver as
  // text and fail there with an unclear error ("Invalid 'pressedCharKey'").
  if (Array.from(new Intl.Segmenter().segment(key)).length === 1) return key;
  throw new Error(`no W3C key code for "${key}": add it to KEYS in webdriver.ts`);
}

export class WebDriverSession {
  readonly url: string;
  readonly id: string;

  private constructor(url: string, id: string) {
    this.url = url;
    this.id = id;
  }

  static async create(url: string, capabilities: Record<string, unknown>): Promise<WebDriverSession> {
    const value = await request<{ sessionId: string }>(`${url}/session`, "POST", { capabilities: { alwaysMatch: capabilities } });
    return new WebDriverSession(url, value.sessionId);
  }

  private call<T>(method: "GET" | "POST" | "DELETE", path: string, body?: unknown): Promise<T> {
    return request<T>(`${this.url}/session/${this.id}${path}`, method, body);
  }

  /** The window as a PNG (WebDriver "Take Screenshot": base64). */
  async screenshot(): Promise<Buffer> {
    return Buffer.from(await this.call<string>("GET", "/screenshot"), "base64");
  }

  /** Sets the window's outer size (WebDriver "Set Window Rect"). */
  async setWindowSize(width: number, height: number): Promise<void> {
    await this.call("POST", "/window/rect", { width, height });
  }

  /** Runs a script in the page; `arguments` are passed through. */
  execute<T>(script: string, args: readonly unknown[] = []): Promise<T> {
    return this.call<T>("POST", "/execute/sync", { script, args });
  }

  click(element: ElementRef): Promise<unknown> {
    return this.call("POST", `/element/${element[ELEMENT]}/click`, {});
  }

  /** Moves the mouse pointer to the element's centre. */
  async moveTo(element: ElementRef): Promise<void> {
    await this.call("POST", "/actions", {
      actions: [{ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions: [{ type: "pointerMove", origin: element, x: 0, y: 0 }] }],
    });
  }

  /** Moves the pointer to a point of the viewport, no button down. */
  async moveAt(x: number, y: number): Promise<void> {
    await this.call("POST", "/actions", {
      actions: [{ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions: [{ type: "pointerMove", origin: "viewport", x: Math.round(x), y: Math.round(y) }] }],
    });
  }

  /** Clicks the left mouse button at a point of the viewport. */
  async clickAt(x: number, y: number): Promise<void> {
    await this.call("POST", "/actions", {
      actions: [
        {
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            { type: "pointerMove", origin: "viewport", x: Math.round(x), y: Math.round(y) },
            { type: "pointerDown", button: 0 },
            { type: "pointerUp", button: 0 },
          ],
        },
      ],
    });
    await this.call("DELETE", "/actions");
  }

  /** Drags with the left mouse button through `points` of the viewport, `stepMs` between moves. */
  async drag(points: readonly { readonly x: number; readonly y: number }[], stepMs: number): Promise<void> {
    const [first, ...rest] = points;
    if (first === undefined) return;
    await this.call("POST", "/actions", {
      actions: [
        {
          type: "pointer",
          id: "mouse",
          parameters: { pointerType: "mouse" },
          actions: [
            { type: "pointerMove", origin: "viewport", x: Math.round(first.x), y: Math.round(first.y) },
            { type: "pointerDown", button: 0 },
            ...rest.map((p) => ({ type: "pointerMove", origin: "viewport", x: Math.round(p.x), y: Math.round(p.y), duration: stepMs })),
            { type: "pointerUp", button: 0 },
          ],
        },
      ],
    });
    await this.call("DELETE", "/actions");
  }

  /** Reloads the page; the driver answers once the new one has loaded. */
  async refresh(): Promise<void> {
    await this.call("POST", "/refresh", {});
  }

  sendKeys(element: ElementRef, text: string): Promise<unknown> {
    return this.call("POST", `/element/${element[ELEMENT]}/value`, { text });
  }

  /** Presses a chord like `Control+k`: the modifiers down, the key, then all up. */
  async press(chord: string): Promise<void> {
    const parts = chord.split("+").map(keyValue);
    const down = parts.map((value) => ({ type: "keyDown", value }));
    const up = [...parts].reverse().map((value) => ({ type: "keyUp", value }));
    await this.call("POST", "/actions", { actions: [{ type: "key", id: "keyboard", actions: [...down, ...up] }] });
    await this.call("DELETE", "/actions");
  }

  async delete(): Promise<void> {
    await this.call("DELETE", "");
  }
}

async function request<T>(url: string, method: string, body?: unknown): Promise<T> {
  const response = await fetch(url, {
    method,
    headers: { "content-type": "application/json" },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  const json = (await response.json()) as { value: T & { error?: string; message?: string } };
  if (!response.ok) throw new WebDriverError(response.status, json.value.error ?? "error", json.value.message ?? "");
  return json.value;
}
