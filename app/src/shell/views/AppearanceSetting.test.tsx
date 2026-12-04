// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.155: Settings → Appearance offers the colour schemes beside the mode; the scheme applies at
// once, is remembered on the device like the theme, and keeps following the mode (System included).
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { ready, renderApp } from "../../test/render";
import { media } from "../../test/setup";
import { DEFAULT_SCHEME, SCHEME_STORAGE_KEY, SCHEMES } from "../../theme/theme";

const SCHEME_NAMES = SCHEMES.map((scheme) => en[`scheme.${scheme}`]);

async function openSettings(languages?: string[]) {
  const view = renderApp({ core: createDemoCore({ conflicts: false }), ...(languages === undefined ? {} : { languages }) });
  await ready();
  await userEvent.click(await screen.findByRole("link", { name: (languages === undefined ? en : de)["settings.title"] }));
  return view;
}

const root = () => document.documentElement.dataset;
const schemes = (t: typeof en = en) => screen.getByRole("radiogroup", { name: t["scheme.label"] });

describe("R-3.6.155: the colour scheme", () => {
  it("lists the six schemes by name under Appearance, with the default picked on a new device", async () => {
    await openSettings();
    expect(screen.getByRole("heading", { level: 2, name: en["theme.label"] })).toBeInTheDocument();
    const options = within(schemes()).getAllByRole("radio");
    expect(options.map((o) => o.getAttribute("value"))).toEqual([...SCHEMES]);
    expect(within(schemes()).getAllByRole("radio").map((o) => o.closest("label")?.textContent)).toEqual(SCHEME_NAMES);
    expect(within(schemes()).getByRole("radio", { name: en[`scheme.${DEFAULT_SCHEME}`] })).toBeChecked();
    expect(root()["scheme"]).toBe(DEFAULT_SCHEME);
    // The mode is its own group beside it.
    expect(within(screen.getByRole("radiogroup", { name: en["theme.mode"] })).getByRole("radio", { name: en["theme.system"] })).toBeChecked();
  });

  it("draws each swatch in its own scheme and in the mode shown now", async () => {
    media.dark = true;
    await openSettings();
    for (const scheme of SCHEMES) {
      const swatch = within(schemes()).getByRole("radio", { name: en[`scheme.${scheme}`] }).closest("label")?.querySelector(".schemes__swatch");
      expect(swatch?.getAttribute("data-scheme")).toBe(scheme);
      expect(swatch?.getAttribute("data-theme")).toBe("dark");
    }
  });

  it("applies a picked scheme at once and remembers it on the device", async () => {
    const first = await openSettings();
    await userEvent.click(within(schemes()).getByRole("radio", { name: en["scheme.heather"] }));
    expect(root()["scheme"]).toBe("heather");
    expect(window.localStorage.getItem(SCHEME_STORAGE_KEY)).toBe("heather");
    first.unmount();
    await openSettings();
    expect(within(schemes()).getByRole("radio", { name: en["scheme.heather"] })).toBeChecked();
    expect(root()["scheme"]).toBe("heather");
  });

  it("falls back to the default for a stored value it doesn't know", async () => {
    window.localStorage.setItem(SCHEME_STORAGE_KEY, "neon");
    await openSettings();
    expect(root()["scheme"]).toBe(DEFAULT_SCHEME);
  });

  it("keeps the scheme when the mode changes, and follows the system with System", async () => {
    await openSettings();
    await userEvent.click(within(schemes()).getByRole("radio", { name: en["scheme.clay"] }));
    expect(root()["theme"]).toBe("light");
    act(() => {
      media.dark = true;
      for (const listener of media.listeners) listener();
    });
    expect(root()).toMatchObject({ scheme: "clay", theme: "dark" });
    await userEvent.click(screen.getByRole("radio", { name: en["theme.light"] }));
    expect(root()).toMatchObject({ scheme: "clay", theme: "light" });
  });

  it("names the schemes in the UI's language", async () => {
    await openSettings(["de-DE"]);
    expect(within(schemes(de)).getAllByRole("radio").map((o) => o.closest("label")?.textContent)).toEqual(SCHEMES.map((scheme) => de[`scheme.${scheme}`]));
  });
});
