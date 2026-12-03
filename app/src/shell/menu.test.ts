// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.107: the menu's label ids are the shell's (`Label::id` in app/src-tauri/src/menu.rs, whose
// Rust test pins them to the catalogue's `menu.*` keys); this pins the UI's side to the same keys,
// so no id the shell ignores leaves an item in English.
import { describe, expect, it } from "vitest";
import en from "../i18n/locales/en-US.json";
import { MENU_LABELS } from "./menu";

describe("R-3.6.107: the menu's labels", () => {
  it("name each label by its catalogue key's id, one for every menu.* key", () => {
    for (const [id, key] of Object.entries(MENU_LABELS)) expect(key).toBe(`menu.${id}`);
    const menuKeys = Object.keys(en).filter((key) => key.startsWith("menu."));
    expect(Object.values(MENU_LABELS).sort()).toEqual(menuKeys.sort());
  });
});
