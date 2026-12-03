// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { MemoryStorage } from "@vault-wasm/js/src/storage";
import { NEW_VAULT_STATUSES } from "../shell/useVaultState";
import { coreWasm } from "../test/coreParse";
import { LOCALES } from "./locales";
import { loadMessages } from "./messages";

// R-3.1.65 (docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md):
// a vault the app creates gets the catalogue's default status names in the user's language,
// written into its config by the real core; every catalogue's names are names a config holds.

interface Opened {
  summary(): { statuses: readonly string[] };
  flush(): Promise<unknown>;
}

const CONFIG = ".allmend/config.toml";

async function created(statuses: readonly string[] | undefined): Promise<{ summary: readonly string[]; config: string }> {
  const storage = new MemoryStorage();
  const init = { name: "V", timezone: "UTC", ...(statuses === undefined ? {} : { statuses }) };
  const vault = (await coreWasm().openVault("v", storage, { init })) as Opened;
  await vault.flush();
  const file = storage.files.get(CONFIG);
  return { summary: vault.summary().statuses, config: new TextDecoder().decode(file?.data) };
}

describe("R-3.1.65: a new vault's statuses", () => {
  it("are the German names in de-DE, written into the config", async () => {
    const messages = await loadMessages("de-DE");
    const names = NEW_VAULT_STATUSES.map((key) => messages[key]);
    expect(names).toEqual(["In Arbeit", "Blockiert", "Wartet"]);
    const { summary, config } = await created(names);
    expect(summary).toEqual(names);
    expect(config).toContain('statuses = ["In Arbeit", "Blockiert", "Wartet"]\n');
  });

  it("are names a config holds, read back as written, in every launch locale", async () => {
    for (const locale of LOCALES) {
      const messages = await loadMessages(locale);
      const names = NEW_VAULT_STATUSES.map((key) => messages[key]);
      const { summary, config } = await created(names);
      expect(summary, locale).toEqual(names);
      expect(config, locale).toContain("statuses = [");
    }
  });

  it("are the English defaults when the open gives none", async () => {
    const { summary, config } = await created(undefined);
    expect(summary).toEqual(["In progress", "Blocked", "Waiting"]);
    expect(config).toContain('statuses = ["In progress", "Blocked", "Waiting"]\n');
  });
});
