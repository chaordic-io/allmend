// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.5, R-3.6.25: the language setting in Settings
// (docs/decisions/2026-11-27-an-in-app-language-setting-per-device.md).
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import fi from "../../i18n/locales/fi.json";
import fr from "../../i18n/locales/fr-FR.json";
import { LANGUAGE_STORAGE_KEY, LOCALE_NAMES, LOCALES } from "../../i18n/locales";
import { createDemoCore } from "../../test/demoData";
import { createFakePlatform, ready, renderApp } from "../../test/render";

const TODAY = { weekday: "long", day: "numeric", month: "long" } as const;

async function openSettings(languages?: string[], name = en["settings.title"]) {
  const core = createDemoCore({ conflicts: false });
  const view = renderApp({ core, ...(languages === undefined ? {} : { languages }) });
  await ready();
  await userEvent.click(await screen.findByRole("link", { name }));
  return view;
}

const languageSelect = (label: string) => screen.getByRole("combobox", { name: label });

describe("R-3.6.25: Settings offers the language", () => {
  it("lists System and the twelve locales, each named in its own language, before the theme", async () => {
    await openSettings();
    const select = languageSelect(en["language.label"]);
    const options = within(select).getAllByRole("option");
    expect(options.map((o) => o.textContent)).toEqual([en["language.system"], ...LOCALES.map((l) => LOCALE_NAMES[l])]);
    expect(options.slice(1).map((o) => o.getAttribute("lang"))).toEqual([...LOCALES]);
    expect(select).toHaveValue("system");
    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    // Date format sits after the language (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md);
    // the agents come right after the vaults (R-3.6.25, R-3.6.78), which this expected before them;
    // the vaults' version history after the agents (R-3.6.113, docs/spec/06-ux.md "Settings"), and
    // People between them since R-3.6.123 (docs/proposals/people-and-agents-list.md §3.6).
    // Search after the agents (R-3.6.135). About last (R-3.6.145).
    expect(headings).toEqual([en["settings.vaults"], en["agents.title"], en["settings.search"], en["settings.people"], en["settings.history"], en["language.label"], en["dateFormat.label"], en["theme.label"], en["settings.server"], en["menu.about"]]);
  });

  it("names System in the UI's current language", async () => {
    await openSettings(["fr-FR"], fr["settings.title"]);
    expect(within(languageSelect(fr["language.label"])).getAllByRole("option")[0]).toHaveTextContent(fr["language.system"]);
  });
});

describe("R-3.6.5: changing the language applies at once", () => {
  it("switches strings, dates and the page's language without a restart, and remembers it on the device", async () => {
    await openSettings();
    await userEvent.selectOptions(languageSelect(en["language.label"]), LOCALE_NAMES["de-DE"]);
    // Strings: the sidebar and the Settings page itself.
    expect(await screen.findByRole("link", { name: de["nav.inbox"] })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: de["language.label"] })).toBeInTheDocument();
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("de-DE");
    });
    expect(window.localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe("de-DE");
    // Dates: Today's subtitle is formatted with Intl in German.
    await userEvent.click(screen.getByRole("link", { name: de["nav.today"] }));
    expect(await screen.findByText(new Intl.DateTimeFormat("de-DE", TODAY).format(new Date()))).toBeInTheDocument();
  });

  it("keeps the picked language after a restart, whatever the system's languages", async () => {
    window.localStorage.setItem(LANGUAGE_STORAGE_KEY, "fi");
    renderApp({ core: createDemoCore({ conflicts: false }), languages: ["de-DE"] });
    expect(await screen.findByRole("link", { name: fi["nav.inbox"] })).toBeInTheDocument();
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("fi");
    });
  });

  it("reads an unknown stored value as System", async () => {
    window.localStorage.setItem(LANGUAGE_STORAGE_KEY, "tlh");
    renderApp({ core: createDemoCore({ conflicts: false }), languages: ["fr-FR"] });
    expect(await screen.findByRole("link", { name: fr["nav.inbox"] })).toBeInTheDocument();
  });

  it("follows the system's languages again when System is picked back", async () => {
    await openSettings(["fr-FR"], fr["settings.title"]);
    await userEvent.selectOptions(languageSelect(fr["language.label"]), LOCALE_NAMES["de-DE"]);
    expect(await screen.findByRole("link", { name: de["nav.inbox"] })).toBeInTheDocument();
    await userEvent.selectOptions(languageSelect(de["language.label"]), de["language.system"]);
    expect(await screen.findByRole("link", { name: fr["nav.inbox"] })).toBeInTheDocument();
    expect(window.localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe("system");
  });

  it("parses quick capture with the grammar of the picked locale (R-3.7.12)", async () => {
    const { core } = await openSettings();
    await userEvent.selectOptions(languageSelect(en["language.label"]), LOCALE_NAMES["en-GB"]);
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("en-GB");
    });
    // Single-key shortcuts don't fire in a field (R-3.6.3): leave the select first.
    act(() => {
      (document.activeElement as HTMLElement).blur();
    });
    await userEvent.keyboard("q");
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getAllByRole("combobox")[0] as HTMLInputElement, "Call Bob");
    await waitFor(() => {
      expect(core.previews.at(-1)?.locale).toBe("en-GB");
    });
  });
});

describe("R-3.6.5: System follows the system while the app runs", () => {
  const original = Object.getOwnPropertyDescriptor(Navigator.prototype, "languages");
  afterEach(() => {
    if (original !== undefined) Object.defineProperty(Navigator.prototype, "languages", original);
  });

  it("switches when the system's languages change", async () => {
    let languages = ["en-US"];
    Object.defineProperty(Navigator.prototype, "languages", { configurable: true, get: () => languages });
    render(<App core={createDemoCore({ conflicts: false })} platform={createFakePlatform()} keyboard="other" />);
    expect(await screen.findByRole("link", { name: en["nav.inbox"] })).toBeInTheDocument();
    act(() => {
      languages = ["de-CH", "en-US"];
      window.dispatchEvent(new Event("languagechange"));
    });
    expect(await screen.findByRole("link", { name: de["nav.inbox"] })).toBeInTheDocument();
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("de-CH");
    });
  });
});
