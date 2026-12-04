// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.107: the menu's label ids are the shell's (`Label::id` in app/src-tauri/src/menu.rs, whose
// Rust test pins them to the catalogue's keys); this pins the UI's side to the same keys, so no id
// the shell ignores leaves an item in English.
import { describe, expect, it } from "vitest";
import en from "../i18n/locales/en-US.json";
import { MENU_LABELS } from "./appMenu";

/** The About box's credits (R-3.6.145): Settings → About's own texts, not `menu.*` keys. */
const CREDITS = { aboutLicence: "about.licence", aboutSource: "about.sourceAt", aboutNotices: "about.noticesInSettings" };

describe("R-3.6.107: the menu's labels", () => {
  it("name each label by its catalogue key's id, one for every menu.* key", () => {
    const items = Object.entries(MENU_LABELS).filter(([id]) => !(id in CREDITS));
    for (const [id, key] of items) expect(key).toBe(`menu.${id}`);
    const menuKeys = Object.keys(en).filter((key) => key.startsWith("menu."));
    expect(items.map(([, key]) => key).sort()).toEqual(menuKeys.sort());
  });

  it("R-3.6.145: send the About box's licence, source and notices lines", () => {
    for (const [id, key] of Object.entries(CREDITS)) expect(MENU_LABELS[id as keyof typeof MENU_LABELS]).toBe(key);
  });
});
