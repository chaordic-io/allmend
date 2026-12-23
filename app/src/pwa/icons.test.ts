// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.14: the web app installs to a home screen: the manifest, its icons, and what iOS Safari
// reads from the page. The icons are drawn as the build draws them (vite.config.ts `drawIcon`).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createCanvas, loadImage } from "@napi-rs/canvas";
import { describe, expect, it } from "vitest";
import { APPLE_TOUCH_ICON, ICONS, iconSvg, type IconShape } from "./icons";
import { PRODUCT_NAME } from "../product";

const app = join(import.meta.dirname, "..", "..");
const svg = readFileSync(join(app, "public", "icon.svg"), "utf8");

interface Manifest {
  readonly id: string;
  readonly name: string;
  readonly short_name: string;
  readonly start_url: string;
  readonly scope: string;
  readonly display: string;
  readonly icons: readonly { src: string; sizes: string; type: string; purpose: string }[];
}
const manifest = JSON.parse(readFileSync(join(app, "public", "manifest.webmanifest"), "utf8")) as Manifest;
const page = readFileSync(join(app, "index.html"), "utf8");

/** The alpha of the drawn icon's top-left corner pixel. */
async function cornerAlpha(shape: IconShape, size = 64): Promise<number> {
  const canvas = createCanvas(size, size);
  canvas.getContext("2d").drawImage(await loadImage(Buffer.from(iconSvg(svg, shape))), 0, 0, size, size);
  return canvas.getContext("2d").getImageData(0, 0, 1, 1).data[3] ?? -1;
}

describe("R-3.12.14: installable", () => {
  it("the manifest opens the app at its root, standalone, under the product's name", () => {
    expect(manifest).toMatchObject({ id: "/", name: PRODUCT_NAME, short_name: PRODUCT_NAME, start_url: "/", scope: "/", display: "standalone" });
  });

  it("the manifest names every icon the build draws, at its size and purpose, and the SVG", () => {
    const drawn = ICONS.filter((icon) => icon.purpose !== undefined).map((icon) => ({ src: `/${icon.file}`, sizes: `${String(icon.size)}x${String(icon.size)}`, type: "image/png", purpose: icon.purpose }));
    expect(manifest.icons).toEqual([...drawn, { src: "/icon.svg", sizes: "any", type: "image/svg+xml", purpose: "any" }]);
    // Android's launchers need a 192 and a 512 icon, and a maskable one to cut to their shape.
    expect(manifest.icons.map((i) => i.sizes)).toEqual(expect.arrayContaining(["192x192", "512x512"]));
    expect(manifest.icons.some((i) => i.purpose === "maskable")).toBe(true);
  });

  it("the page links the manifest, and iOS's home-screen icon, title and standalone mode", () => {
    expect(page).toContain('<link rel="manifest" href="/manifest.webmanifest" />');
    expect(page).toContain(`<link rel="apple-touch-icon" href="/${APPLE_TOUCH_ICON.file}" />`);
    expect(APPLE_TOUCH_ICON.size).toBe(180);
    expect(page).toContain(`<meta name="apple-mobile-web-app-title" content="${PRODUCT_NAME}" />`);
    expect(page).toContain('<meta name="apple-mobile-web-app-capable" content="yes" />');
  });

  it("draws a square icon to its edges, with no transparency, and the rounded one as the SVG is", async () => {
    // iOS fills an icon's transparent corners with black, and a maskable icon is cut by the launcher.
    expect(APPLE_TOUCH_ICON.shape).toBe("square");
    expect(ICONS.find((i) => i.purpose === "maskable")?.shape).toBe("square");
    expect(await cornerAlpha("square")).toBe(255);
    expect(await cornerAlpha("rounded")).toBe(0);
    expect(iconSvg(svg, "rounded")).toBe(svg);
  });

  it("refuses to square an icon without a rounded background", () => {
    expect(() => iconSvg('<svg><circle r="3"/></svg>', "square")).toThrow("no rounded background");
  });
});
