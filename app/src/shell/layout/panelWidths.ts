// SPDX-License-Identifier: AGPL-3.0-or-later
// The widths of the sidebar (R-3.6.150) and of the note's side panel (R-3.6.151), as their resize
// handles set them: kept per device in app storage, as the tab layout is (R-3.6.108;
// docs/decisions/2026-11-30-the-tab-layout-is-per-device-ui-state-in-local-storage.md), and drawn
// through a CSS variable on the root element, which the stylesheet keeps within each panel's
// limits as the window changes. No width kept means the stylesheet's default.
import { useMemo, useSyncExternalStore } from "react";
import { readDeviceSetting, removeDeviceSetting, writeDeviceSetting } from "../../platform/deviceSettings";
import { cancelWhenResized, whenResized } from "./resizing";

export type Panel = "sidebar" | "noteSide";

export interface PanelLimits {
  /** The narrowest, in CSS pixels. */
  readonly min: number;
  /** The widest, in CSS pixels, however wide the window. */
  readonly max: number;
  /** The widest as a share of the window's width, when that is less than `max`. */
  readonly share: number;
  /** One arrow key press, in CSS pixels. */
  readonly step: number;
}

/** Each panel's limits; styles.css draws the same ones (`clamp(…)` on the variable). */
export const PANEL_LIMITS: Readonly<Record<Panel, PanelLimits>> = {
  sidebar: { min: 200, max: 480, share: 0.4, step: 16 },
  noteSide: { min: 200, max: 600, share: 0.35, step: 16 },
};

/** Where each width is kept on the device. */
export const PANEL_KEYS: Readonly<Record<Panel, string>> = { sidebar: "sidebarWidth", noteSide: "noteSideWidth" };

/** The CSS variable each width is drawn through. */
export const PANEL_VARIABLES: Readonly<Record<Panel, string>> = { sidebar: "--sidebar-width", noteSide: "--note-side-width" };

/** The width a panel has when none is kept: the stylesheet's default (a tablet's sidebar is narrower). */
export function defaultWidth(panel: Panel, windowWidth: number): number {
  return panel === "sidebar" && windowWidth < 1100 ? 220 : 260;
}

/** The gap between the note and its side panel, which the side panel's handle fills (styles.css `.note__resize`). */
export const NOTE_GAP = 32;

/**
 * The least width the note's text keeps beside its side panel: the panel's widest shrinks to leave
 * it, down to the panel's narrowest (R-3.6.151, review question app-ui#1; assumed 2026-12-03, not
 * confirmed). styles.css draws the same (`100% - 392px` in `.note`).
 */
export const NOTE_TEXT_MIN = 360;

/**
 * A panel's narrowest and widest in a window `windowWidth` wide. For the side panel, `room` is the
 * note's width (`.note`, the panel and the gap included) when it is laid out: the panel's widest
 * then leaves the note's text at least NOTE_TEXT_MIN, though never below the panel's narrowest.
 */
export function panelBounds(panel: Panel, windowWidth: number, room: number | null = null): { readonly min: number; readonly max: number } {
  const { min, max, share } = PANEL_LIMITS[panel];
  const left = panel === "noteSide" && room !== null ? Math.floor(room - NOTE_GAP - NOTE_TEXT_MIN) : Infinity;
  return { min, max: Math.max(min, Math.min(max, Math.round(windowWidth * share), left)) };
}

/** A width kept within a panel's limits, in whole pixels (the default for a non-number). */
export function clampWidth(panel: Panel, value: number, windowWidth: number, room: number | null = null): number {
  const { min, max } = panelBounds(panel, windowWidth, room);
  const width = Number.isFinite(value) ? value : defaultWidth(panel, windowWidth);
  return Math.round(Math.min(max, Math.max(min, width)));
}

/** A kept width as read back: a whole number of pixels within the absolute limits, else none. */
export function parseWidth(panel: Panel, stored: string | null): number | null {
  if (stored === null || !/^\d{1,4}$/.test(stored)) return null;
  const value = Number(stored);
  const { min, max } = PANEL_LIMITS[panel];
  return value >= min && value <= max ? value : null;
}

const listeners = new Set<() => void>();
const kept: Record<Panel, number | null> = {
  sidebar: parseWidth("sidebar", readDeviceSetting(PANEL_KEYS.sidebar)),
  noteSide: parseWidth("noteSide", readDeviceSetting(PANEL_KEYS.noteSide)),
};

/** The width kept for `panel`, or null for the default. */
export function keptWidth(panel: Panel): number | null {
  return kept[panel];
}

/** Draws `panel` at `width` (null: the default) through its CSS variable. */
export function drawWidth(panel: Panel, width: number | null): void {
  const style = document.documentElement.style;
  if (width === null) style.removeProperty(PANEL_VARIABLES[panel]);
  else style.setProperty(PANEL_VARIABLES[panel], `${String(width)}px`);
}

// Drawn as soon as the app's code loads, before its first frame is painted, so the panels open at
// their kept widths rather than at the stylesheet's default and then jump.
drawWidth("sidebar", kept.sidebar);
drawWidth("noteSide", kept.noteSide);

/** Keeps `width` for `panel` on the device (null: back to the default) and draws it. */
export function setWidth(panel: Panel, width: number | null): void {
  kept[panel] = width;
  if (width === null) removeDeviceSetting(PANEL_KEYS[panel]);
  else writeDeviceSetting(PANEL_KEYS[panel], String(width));
  drawWidth(panel, width);
  for (const listener of listeners) listener();
}

/** Reads the kept widths again from the device and draws them: at the app's start. */
export function restoreWidths(): void {
  for (const panel of ["sidebar", "noteSide"] as const) {
    kept[panel] = parseWidth(panel, readDeviceSetting(PANEL_KEYS[panel]));
    drawWidth(panel, kept[panel]);
  }
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function subscribeToWindow(listener: () => void): () => void {
  window.addEventListener("resize", listener);
  return () => {
    window.removeEventListener("resize", listener);
  };
}

/** The window's width in CSS pixels, following its changes (a panel's limits depend on it). */
export function useWindowWidth(): number {
  return useSyncExternalStore(subscribeToWindow, () => window.innerWidth);
}

/**
 * The width of `element` in CSS pixels, following its changes (the side panel's limits depend on
 * the note's), or null where it is not laid out. A change during a handle's drag is taken once, at
 * its end (./resizing.ts).
 */
export function useElementWidth(element: HTMLElement | null): number | null {
  const subscribeToElement = useMemo(() => observeWidth(element), [element]);
  return useSyncExternalStore(subscribeToElement, () => laidOutWidth(element));
}

/** The width of `element` now in CSS pixels, or null where it is not laid out. */
export function laidOutWidth(element: HTMLElement | null): number | null {
  const width = element?.getBoundingClientRect().width ?? 0;
  return width > 0 ? width : null;
}

function observeWidth(element: HTMLElement | null): (listener: () => void) => () => void {
  return (listener) => {
    if (element === null || typeof ResizeObserver === "undefined") return () => undefined;
    const observer = new ResizeObserver(() => {
      if (!whenResized(listener)) listener();
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
      cancelWhenResized(listener);
    };
  };
}

/** The width kept for `panel` (null for the default), following changes. */
export function useKeptWidth(panel: Panel): number | null {
  return useSyncExternalStore(subscribe, () => kept[panel]);
}
