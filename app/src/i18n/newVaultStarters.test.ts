// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import { coreWasm } from "../test/coreParse";
import { LOCALES, type Locale } from "./locales";
import { loadMessages } from "./messages";

// R-3.3.3, R-3.1.88 (docs/proposals/starter-templates.md): a vault the app creates gets the eight
// starter templates in the app's language, written by the real core; every launch locale has its
// own set, and the templates folder is named in the summary.

interface Opened {
  summary(): { templates: string };
  flush(): Promise<unknown>;
}

async function created(locale: string | undefined, starters?: boolean): Promise<{ templates: string[]; folder: string; storage: MemoryStorage }> {
  const storage = new MemoryStorage();
  const init = { name: "V", timezone: "UTC", ...(locale === undefined ? {} : { locale }), ...(starters === undefined ? {} : { starters }) };
  const vault = (await coreWasm().openVault("v", storage, { init })) as Opened;
  await vault.flush();
  const templates = [...storage.files.keys()].filter((p) => p.startsWith("templates/")).sort();
  return { templates, folder: vault.summary().templates, storage };
}

describe("R-3.3.3: a new vault's starter templates", () => {
  it("are eight, in the app's language: de-CH's Sitzungsnotizen has Traktanden and no ß", async () => {
    const { templates, folder, storage } = await created("de-CH");
    expect(folder).toBe("templates");
    expect(templates).toHaveLength(8);
    expect(templates).toContain("templates/Sitzungsnotizen.md");
    const text = new TextDecoder().decode(storage.files.get("templates/Sitzungsnotizen.md")?.data);
    expect(text).toContain("## Traktanden\n");
    for (const path of templates) expect(new TextDecoder().decode(storage.files.get(path)?.data)).not.toContain("ß");
  });

  it("are a set of its own in every launch locale, en-US without one", async () => {
    const seen = new Set<string>();
    for (const locale of LOCALES) {
      const { templates } = await created(locale);
      expect(templates, locale).toHaveLength(8);
      seen.add(templates.join("|"));
    }
    // en-US and en-GB differ in one name; de-DE and de-CH in one; every other set is its own.
    expect(seen.size).toBe(LOCALES.length);
    expect((await created(undefined)).templates).toContain("templates/1-1 notes.md");
  });

  // R-3.6.149 (decision 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md):
  // "Add starter templates" unticked writes none and no templates folder; ticked is as before.
  it("are left out, with no templates folder, when the user unticked them", async () => {
    const { templates, storage } = await created("de-CH", false);
    expect(templates).toEqual([]);
    expect([...storage.files.keys(), ...storage.folders].some((p) => p.toLowerCase().startsWith("templates"))).toBe(false);
    expect(storage.files.has("AGENTS.md")).toBe(true);
    expect(storage.files.has("views/Today.md")).toBe(true);
    expect((await created("de-CH", true)).templates).toHaveLength(8);
  });

  // CLAUDE.md "Claims match the code": the make-vault dialog's hint (R-3.6.149) states how many
  // starters there are, names two of them and points to Settings → Vaults; all three are pinned
  // to the core's set and to the catalogue's own words for that place.
  it("are described truly by the make-vault dialog's hint in every locale", async () => {
    // The count as each catalogue spells it: number words, which Intl cannot produce.
    const spelled: Record<Locale, string> = {
      "en-US": "eight",
      "en-GB": "eight",
      "de-DE": "acht",
      "de-CH": "acht",
      "fr-FR": "huit",
      "it-IT": "otto",
      "es-ES": "ocho",
      "nl-NL": "acht",
      sv: "åtta",
      da: "otte",
      nb: "åtte",
      fi: "kahdeksan",
    };
    for (const locale of LOCALES) {
      const messages = await loadMessages(locale);
      const hint = messages["vaultMenu.makeStartersHint"];
      const { templates } = await created(locale);
      expect(templates, locale).toHaveLength(8);
      expect(hint.toLowerCase(), locale).toMatch(new RegExp(`(^|\\s)${spelled[locale]}\\s`, "u"));
      const titles = templates.map((p) => p.slice("templates/".length, -".md".length).toLowerCase());
      expect(titles.filter((title) => hint.toLowerCase().includes(title)), locale).toHaveLength(2);
      expect(hint, locale).toContain(`${messages["settings.title"]} → ${messages["settings.vaults"]}`);
    }
  });
});
