// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.150, R-3.6.151: the widths kept on this device are drawn as the code loads, before the
// app's first frame is painted and before any effect runs, so the panels never open at the
// stylesheet's default and then jump. Its own file: the module is loaded fresh, after storage is set.
import { afterEach, expect, it } from "vitest";

const variable = (name: string) => document.documentElement.style.getPropertyValue(name);

afterEach(() => {
  window.localStorage.clear();
  document.documentElement.style.removeProperty("--sidebar-width");
  document.documentElement.style.removeProperty("--note-side-width");
});

it("draws the kept widths on the root as the code loads", async () => {
  window.localStorage.setItem("sidebarWidth", "320");
  window.localStorage.setItem("noteSideWidth", "400");
  expect(variable("--sidebar-width")).toBe("");
  const panelWidths = await import("./panelWidths");
  expect(variable("--sidebar-width")).toBe("320px");
  expect(variable("--note-side-width")).toBe("400px");
  expect(panelWidths.keptWidth("sidebar")).toBe(320);
  expect(panelWidths.keptWidth("noteSide")).toBe(400);
});
