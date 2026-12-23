// SPDX-License-Identifier: AGPL-3.0-or-later
// The home-screen icons (R-3.12.14), drawn at build time from the one icon, public/icon.svg
// (vite.config.ts `installableWeb`): the manifest's for Android and desktop browsers, and the
// Apple touch icon iOS Safari takes for its home screen. Pure, shared by the build and the tests.

/**
 * How an icon is drawn:
 * - `rounded`: as the SVG is, its corners transparent (the manifest's `any` icons);
 * - `square`: the background to the edges, no transparency, for a platform that cuts its own
 *   shape (iOS rounds the Apple touch icon and fills transparency with black; a `maskable` icon
 *   is cut to the launcher's shape, its check mark inside the safe circle).
 */
export type IconShape = "rounded" | "square";

export interface IconSpec {
  /** Its path in the build, from the origin's root without the leading slash. */
  readonly file: string;
  readonly size: number;
  readonly shape: IconShape;
  /** The manifest's `purpose`; absent for the Apple touch icon, which the manifest doesn't name. */
  readonly purpose?: "any" | "maskable";
}

export const APPLE_TOUCH_ICON: IconSpec = { file: "icons/apple-touch-icon.png", size: 180, shape: "square" };

/** Every icon the build draws: the manifest's, then the Apple touch icon (index.html links it). */
export const ICONS: readonly IconSpec[] = [
  { file: "icons/icon-192.png", size: 192, shape: "rounded", purpose: "any" },
  { file: "icons/icon-512.png", size: 512, shape: "rounded", purpose: "any" },
  { file: "icons/maskable-512.png", size: 512, shape: "square", purpose: "maskable" },
  APPLE_TOUCH_ICON,
];

/**
 * The SVG to draw for `shape`: `square` takes the rounding off the icon's background (the first
 * `rx` of its root `<rect>`). Fails when the icon has no such rect, so a redrawn icon is looked at.
 */
export function iconSvg(svg: string, shape: IconShape): string {
  if (shape === "rounded") return svg;
  const rounded = /(<rect\b[^>]*?\s)rx="[^"]*"/;
  if (!rounded.test(svg)) throw new Error("the icon has no rounded background rect to square");
  return svg.replace(rounded, '$1rx="0"');
}
