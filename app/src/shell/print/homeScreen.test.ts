// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.52: printing is not offered in an iOS or iPadOS home-screen web app, where window.print()
// does nothing; everywhere else it is.
import { describe, expect, it } from "vitest";
import { isIosHomeScreenApp, type DisplayEnv } from "./homeScreen";

const UA = {
  iPhoneSafari: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1",
  iPadOld: "Mozilla/5.0 (iPad; CPU OS 12_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/12.1 Mobile/15E148 Safari/604.1",
  // iPadOS 13 and later: Safari says it is a Mac; only the touch points tell.
  iPadAsMac: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15",
  iPhoneChrome: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1",
  macSafari: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15",
  macChrome: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
  // The macOS desktop shell's WKWebView: a Mac without touch.
  tauriMac: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
  androidChrome: "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
  windowsEdge: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
  linuxFirefox: "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
} as const;

const cases: readonly { readonly name: string; readonly env: DisplayEnv; readonly homeScreen: boolean }[] = [
  { name: "iPhone, from the Home Screen (navigator.standalone)", env: { userAgent: UA.iPhoneSafari, maxTouchPoints: 5, standalone: true, displayModeStandalone: true }, homeScreen: true },
  { name: "iPhone, display mode standalone only", env: { userAgent: UA.iPhoneSafari, maxTouchPoints: 5, displayModeStandalone: true }, homeScreen: true },
  { name: "iPhone, in Safari", env: { userAgent: UA.iPhoneSafari, maxTouchPoints: 5, standalone: false, displayModeStandalone: false }, homeScreen: false },
  { name: "iPad on iPadOS, reported as a Mac with touch, from the Home Screen", env: { userAgent: UA.iPadAsMac, maxTouchPoints: 5, standalone: true, displayModeStandalone: true }, homeScreen: true },
  { name: "iPad on iPadOS, in Safari", env: { userAgent: UA.iPadAsMac, maxTouchPoints: 5, standalone: false, displayModeStandalone: false }, homeScreen: false },
  { name: "iPad on iOS 12, from the Home Screen", env: { userAgent: UA.iPadOld, maxTouchPoints: 5, standalone: true, displayModeStandalone: false }, homeScreen: true },
  { name: "iPhone, a home-screen app added from Chrome", env: { userAgent: UA.iPhoneChrome, maxTouchPoints: 5, displayModeStandalone: true }, homeScreen: true },
  { name: "Mac, Safari web app (Dock)", env: { userAgent: UA.macSafari, maxTouchPoints: 0, displayModeStandalone: true }, homeScreen: false },
  { name: "Mac, Chrome installed app", env: { userAgent: UA.macChrome, maxTouchPoints: 0, displayModeStandalone: true }, homeScreen: false },
  { name: "Mac, the desktop shell", env: { userAgent: UA.tauriMac, maxTouchPoints: 0, displayModeStandalone: false }, homeScreen: false },
  { name: "Android, installed app", env: { userAgent: UA.androidChrome, maxTouchPoints: 5, displayModeStandalone: true }, homeScreen: false },
  { name: "Windows, Edge installed app", env: { userAgent: UA.windowsEdge, maxTouchPoints: 10, displayModeStandalone: true }, homeScreen: false },
  { name: "Linux, Firefox", env: { userAgent: UA.linuxFirefox, maxTouchPoints: 0, displayModeStandalone: false }, homeScreen: false },
];

describe("R-3.6.52: isIosHomeScreenApp", () => {
  it.each(cases)("$name: $homeScreen", ({ env, homeScreen }) => {
    expect(isIosHomeScreenApp(env)).toBe(homeScreen);
  });
});
