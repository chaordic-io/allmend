// SPDX-License-Identifier: AGPL-3.0-or-later
// Whether the app runs as an iOS or iPadOS home-screen web app (R-3.6.52): there `window.print()`
// does nothing (a WebKit limit of standalone web apps), so Print and Save as PDF offer Safari
// instead. One function over what the browser reports, so the rule is data, not branches.

/** What the browser reports that decides it. */
export interface DisplayEnv {
  readonly userAgent: string;
  /** Touch points: iPadOS's Safari reports itself as a Mac, with touch. */
  readonly maxTouchPoints: number;
  /** `navigator.standalone`, Safari's own flag for a page opened from the Home Screen. */
  readonly standalone?: boolean | undefined;
  /** `matchMedia("(display-mode: standalone)")`. */
  readonly displayModeStandalone: boolean;
}

/** iPhone, iPod and iPad by name; an iPad on iPadOS 13 and later as a Mac with touch. */
const IOS_DEVICE = /\b(?:iPhone|iPod|iPad)\b/;
const MAC = /\bMacintosh\b/;
/** Every browser on iOS and iPadOS is WebKit (its own name in every user agent there). */
const WEBKIT = /\bAppleWebKit\//;

/** Whether `env` is a home-screen web app on iOS or iPadOS. */
export function isIosHomeScreenApp(env: DisplayEnv): boolean {
  const standalone = env.standalone === true || env.displayModeStandalone;
  if (!standalone || !WEBKIT.test(env.userAgent)) return false;
  return IOS_DEVICE.test(env.userAgent) || (MAC.test(env.userAgent) && env.maxTouchPoints > 1);
}

/** What this browser reports. */
export function displayEnv(): DisplayEnv {
  const nav: Navigator & { readonly standalone?: boolean } = navigator;
  return {
    userAgent: nav.userAgent,
    maxTouchPoints: nav.maxTouchPoints,
    standalone: nav.standalone,
    displayModeStandalone: typeof window.matchMedia === "function" && window.matchMedia("(display-mode: standalone)").matches,
  };
}
