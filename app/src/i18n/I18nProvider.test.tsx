// SPDX-License-Identifier: AGPL-3.0-or-later
import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import de from "./locales/de-DE.json";
import deCH from "./locales/de-CH.json";
import fi from "./locales/fi.json";
import { VAULT, createFakeCore } from "../test/fakeCore";
import { renderApp } from "../test/render";

const paletteButton = () => document.querySelector(".sidebar__palette");

describe("R-3.6.5: the app speaks the user's language", () => {
  it("renders German with German key names", async () => {
    renderApp({ core: createFakeCore({ vaults: [VAULT] }), languages: ["de-DE", "en-US"] });
    expect(await screen.findByRole("link", { name: de["nav.inbox"] })).toBeInTheDocument();
    expect(paletteButton()).toHaveAttribute("title", "Strg+K");
    // The page's language is set in an effect after the catalogue renders.
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("de-DE");
    });
  });

  it("renders Swiss Standard German with Swiss key names", async () => {
    renderApp({ core: createFakeCore({ vaults: [VAULT] }), languages: ["de-CH"] });
    expect(await screen.findByRole("button", { name: deCH["nav.openMenu"] })).toBeInTheDocument();
    expect(paletteButton()).toHaveAttribute("title", "Ctrl+K");
    await waitFor(() => {
      expect(document.documentElement.lang).toBe("de-CH");
    });
  });

  it("falls back by language and then to English", async () => {
    const first = renderApp({ languages: ["fi-FI"] });
    expect(await screen.findByText(fi["vault.none.title"])).toBeInTheDocument();
    first.unmount();
    renderApp({ languages: ["ja-JP"] });
    expect(await screen.findByText("No vault open")).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("en-US");
  });

  it("formats plurals per locale", async () => {
    renderApp({ core: createFakeCore({ vaults: [VAULT], sync: { state: "offline", pending: 2 } }), languages: ["fi"] });
    expect(await screen.findByText("Offline-tilassa · 2 muutosta odottaa")).toBeInTheDocument();
  });
});
