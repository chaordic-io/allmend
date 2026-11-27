import { act, render, screen } from "@testing-library/react";
import { App } from "../App";
import type { NotePath, VaultId } from "../core/types";
import type { PlatformApi } from "../platform/api";
import type { Platform } from "../shortcuts/keymap";
import { createFakeCore, type FakeCore } from "./fakeCore";

export interface FakePlatform extends Omit<PlatformApi, "openFile" | "loadRemoteImage"> {
  picked: string | null;
  /** Desktop only: a test sets it to see which files were opened in the system app. */
  openFile?: (vault: VaultId, path: NotePath) => Promise<void>;
  /** Desktop only: a test sets it to answer remote image loads as the shell would. */
  loadRemoteImage?: (url: string) => Promise<Blob>;
  /** The errors reported through `reportError`, with their operation. */
  readonly reported: { readonly code: string; readonly operation: string }[];
  fireQuickCapture(): void;
}

export function createFakePlatform(kind: "desktop" | "web" = "desktop"): FakePlatform {
  const listeners = new Set<() => void>();
  const platform: FakePlatform = {
    kind,
    canPickFolder: kind === "desktop",
    browserStorage: kind === "web",
    privateWindow: false,
    picked: "/home/me/Personal",
    appInfo: () => Promise.resolve(null),
    pickFolder: () => Promise.resolve(platform.picked),
    reported: [],
    reportError: (error, operation) => {
      platform.reported.push({ code: error.code, operation });
    },
    onQuickCapture: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    fireQuickCapture: () => {
      for (const listener of listeners) listener();
    },
  };
  return platform;
}

export function renderApp({
  core = createFakeCore(),
  platform = createFakePlatform(),
  keyboard = "other",
  languages = ["en-US"],
}: { core?: FakeCore; platform?: FakePlatform; keyboard?: Platform; languages?: string[] } = {}) {
  const view = render(<App core={core} platform={platform} keyboard={keyboard} languages={languages} />);
  return { ...view, core, platform };
}

/** Waits until the app has asked the core for its vaults and rendered the main area, then lets
 * the loads that rendering started (the sidebar's lists, the notes tree) finish inside act, so
 * none of them updates the app after a short test has ended (a flaky act warning otherwise). */
export async function ready(): Promise<void> {
  await screen.findByRole("heading", { level: 1 });
  await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
}

/** The value, or a test failure when it is missing. */
export function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("expected a value");
  return value;
}
