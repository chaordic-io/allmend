// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { LOCALES, type Locale } from "./locales";
import { loadMessages, SOURCE_MESSAGES } from "./messages";

describe("loadMessages", () => {
  it("loads each locale's catalogue", async () => {
    for (const locale of LOCALES) expect(Object.keys(await loadMessages(locale))).toEqual(Object.keys(SOURCE_MESSAGES));
  });

  it("fails loudly for a locale without a catalogue", async () => {
    await expect(loadMessages("xx" as Locale)).rejects.toThrow("no catalogue for xx");
  });
});
