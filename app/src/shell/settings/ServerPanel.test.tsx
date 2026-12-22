// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.175: the Server page under a signed-in server in Settings → Accounts, where the platform
// can ask its server (the web app, and the desktop app through its shell): what the server offers,
// every account for its operator (R-3.8.23), and the vaults this account owns there with Export
// with history, and Import a vault with history (R-3.8.24), the desktop app's through the system's
// file dialogs.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { AccountsFailure, type ImportedVault, type ServerPage } from "../../platform/accounts";
import type * as AttachmentsModule from "../attachments/Attachments";
import { createDemoCore } from "../../test/demoData";
import { createFakeAccounts, signedIn } from "../../test/fakeAccounts";
import { createFakePlatform, renderApp } from "../../test/render";
import { archiveFileName } from "./ServerPanel";

const saved = vi.hoisted(() => ({ calls: [] as { url: string; name: string }[] }));
vi.mock("../attachments/Attachments", async (original) => ({
  ...(await original<typeof AttachmentsModule>()),
  downloadUrl: (url: string, name: string) => {
    saved.calls.push({ url, name });
  },
}));

const SERVER = "https://sync.example.org";
const OPERATOR: ServerPage = {
  operator: true,
  accounts: [
    { id: "u1", email: "op@example.org", createdAt: "2026-12-01T10:00:00Z", vaultsOwned: 1, devices: 2, lastUsedAt: "2026-12-20T10:00:00Z" },
    { id: "u2", email: "sam@example.org", createdAt: "2026-12-02T10:00:00Z", vaultsOwned: 0, devices: 1, lastUsedAt: null },
  ],
  ownVaults: [{ id: "sv1", name: "Work", role: "owner" }],
};

interface Setup {
  page?: ServerPage;
  importing?: () => Promise<ImportedVault>;
  exporting?: (id: string) => Promise<string>;
  /** The desktop app: the archive goes through the system's file dialogs, answered by these. */
  desktop?: { readonly saved: (fileName: string) => Promise<boolean>; readonly picked: () => Promise<ImportedVault | null> };
}

async function openServer({ page = OPERATOR, importing, exporting, desktop }: Setup = {}) {
  window.location.hash = "#/settings";
  const accounts = createFakeAccounts();
  accounts.accountsData = [signedIn(SERVER, "op@example.org", "Firefox on Linux")];
  const imports: { archive: Blob; name: string | undefined }[] = [];
  const exports: string[] = [];
  Object.assign(accounts, {
    info: () => Promise.resolve({ name: "Home", url: SERVER, signup: "invite", signIn: ["password"], vaultsPerAccount: 3, membersPerVault: null, fileBytes: 1 }),
    serverPage: () => Promise.resolve(page),
    exportVault: (_server: string, id: string) => {
      exports.push(id);
      return exporting?.(id) ?? Promise.resolve(`/vaults/${id}/export`);
    },
    importVault: (_server: string, archive: Blob, name?: string) => {
      imports.push({ archive, name });
      return importing?.() ?? Promise.resolve({ vault: { id: "sv9", name: "Moved", role: "owner" }, head: 4, squashed: 0 });
    },
  });
  if (desktop !== undefined) {
    Object.assign(accounts, {
      exportVault: undefined,
      importVault: undefined,
      exportVaultFile: (_server: string, id: string, fileName: string) => {
        exports.push(id);
        return desktop.saved(fileName);
      },
      importVaultFile: () => desktop.picked(),
    });
  }
  const platform = createFakePlatform(desktop === undefined ? "web" : "desktop");
  platform.accounts = accounts;
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  const section = await screen.findByRole("region", { name: en["accounts.title"] });
  await userEvent.click(await within(section).findByRole("button", { name: en["server.title"] }));
  const panel = await screen.findByRole("region", { name: en["server.title"] });
  return { panel, imports, exports, section };
}

function pick(panel: HTMLElement, file: File) {
  const input = within(panel).getByTestId("server-import-input");
  fireEvent.change(input, { target: { files: [file] } });
}

describe("R-3.6.175: the Server page", () => {
  // Was "(the desktop app, for now)": the desktop app asks through its shell since task
  // app-sync/20 (R-3.6.175); a platform without the Server page still offers none.
  it("is not offered where the platform can't ask its server", async () => {
    window.location.hash = "#/settings";
    const accounts = createFakeAccounts();
    accounts.accountsData = [signedIn(SERVER, "op@example.org", "Laptop")];
    const platform = createFakePlatform("desktop");
    platform.accounts = accounts;
    renderApp({ core: createDemoCore({ conflicts: false }), platform });
    const section = await screen.findByRole("region", { name: en["accounts.title"] });
    await within(section).findByRole("button", { name: en["accounts.devices"] });
    expect(within(section).queryByRole("button", { name: en["server.title"] })).toBeNull();
  });

  it("says what the server offers, and lists every account for its operator", async () => {
    const { panel } = await openServer();
    expect(panel).toHaveTextContent(`Home (${SERVER})`);
    expect(panel).toHaveTextContent(en["server.signup.invite"]);
    expect(panel).toHaveTextContent("Each account can own up to 3 vaults.");
    // No limit on members: nothing said of one.
    expect(panel).not.toHaveTextContent("Each vault can have");
    const accounts = await within(panel).findByRole("list", { name: en["server.accounts"] });
    const rows = within(accounts).getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("aria-label"))).toEqual(["op@example.org", "sam@example.org"]);
    expect(rows[0]).toHaveTextContent("1 vault, 2 devices signed in");
    expect(rows[1]).toHaveTextContent("0 vaults, 1 device signed in");
    expect(rows[1]).toHaveTextContent(en["accounts.neverUsed"]);
  });

  it("shows no accounts to anyone but the operator", async () => {
    const { panel } = await openServer({ page: { operator: false, accounts: [], ownVaults: [] } });
    await within(panel).findByText(en["server.noVaults"]);
    expect(within(panel).queryByRole("list", { name: en["server.accounts"] })).toBeNull();
  });

  it("R-3.8.24: exports a vault this account owns as a file named after it", async () => {
    saved.calls.length = 0;
    const { panel, exports } = await openServer();
    await userEvent.click(await within(panel).findByRole("button", { name: "Export Work with its history" }));
    await waitFor(() => {
      expect(saved.calls.map((c) => c.name)).toEqual(["Work.allmend-history.jsonl"]);
    });
    expect(exports).toEqual(["sv1"]);
    // The browser downloads it to disk from the server; the page never holds the archive.
    expect(saved.calls[0]?.url).toBe("/vaults/sv1/export");
  });

  it("R-3.8.24: a refused export is said, and the buttons work again", async () => {
    saved.calls.length = 0;
    const { panel } = await openServer({ exporting: () => Promise.reject(new AccountsFailure("notFound", "gone")) });
    const exportButton = await within(panel).findByRole("button", { name: "Export Work with its history" });
    await userEvent.click(exportButton);
    expect(await within(panel).findByRole("alert")).toHaveTextContent(en["accounts.error.notFound"]);
    expect(exportButton).toBeEnabled();
    expect(within(panel).getByRole("button", { name: en["server.import"] })).toBeEnabled();
    expect(saved.calls).toEqual([]);
  });

  it("R-3.8.24: the panel stays open, and the account signed in, while an import is under way", async () => {
    let finish: (done: ImportedVault) => void = () => undefined;
    const { panel, section } = await openServer({
      importing: () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    });
    pick(panel, new File(["x"], "x.jsonl"));
    const toggle = within(section).getByRole("button", { name: en["server.title"] });
    await waitFor(() => {
      expect(toggle).toBeDisabled();
    });
    expect(within(section).getByRole("button", { name: en["accounts.signOut"] })).toBeDisabled();
    finish({ vault: { id: "sv9", name: "Moved", role: "owner" }, head: 4, squashed: 0 });
    expect(await within(panel).findByRole("status")).toHaveTextContent(en["server.imported"].replace("{vault}", "Moved"));
    expect(toggle).toBeEnabled();
    expect(within(section).getByRole("button", { name: en["accounts.signOut"] })).toBeEnabled();
  });

  it("R-3.8.24: imports a file as a new vault and says how to open it here; folded history is said so", async () => {
    let squashed = 0;
    const { panel, imports } = await openServer({ importing: () => Promise.resolve({ vault: { id: "sv9", name: "Moved", role: "owner" }, head: 4, squashed }) });
    const file = new File(['{"kind":"header"}\n'], "Moved.allmend-history.jsonl", { type: "application/x-ndjson" });
    pick(panel, file);
    expect(await within(panel).findByRole("status")).toHaveTextContent(en["server.imported"].replace("{vault}", "Moved"));
    expect(imports).toEqual([{ archive: file, name: undefined }]);
    squashed = 2;
    pick(panel, file);
    await waitFor(() => {
      expect(within(panel).getByRole("status")).toHaveTextContent(en["server.importedFolded"].replace("{vault}", "Moved"));
    });
  });

  it("R-3.8.24: a refused import names the missing files, or says the file isn't an archive", async () => {
    let refusal = new AccountsFailure("refused", "lacks", { serverCode: "archive_incomplete", paths: ["a.md", "notes/b.md"] });
    const { panel } = await openServer({ importing: () => Promise.reject(refusal) });
    const file = new File(["x"], "x.jsonl");
    pick(panel, file);
    // In the locale's own list form, counted for the plural (CLAUDE.md: formats are per-locale
    // data through Intl; translations read as written for the market), not joined with ", ".
    expect(await within(panel).findByRole("alert")).toHaveTextContent("This file doesn’t have the current version of 2 files: a.md and notes/b.md.");
    refusal = new AccountsFailure("refused", "lacks", { serverCode: "archive_incomplete", paths: ["a.md"] });
    pick(panel, file);
    await waitFor(() => {
      expect(within(panel).getByRole("alert")).toHaveTextContent("This file doesn’t have the current version of a.md.");
    });
    // Many files: the first ones named, the rest counted.
    refusal = new AccountsFailure("refused", "lacks", { serverCode: "archive_incomplete", paths: Array.from({ length: 40 }, (_, i) => `n${String(i)}.md`) });
    pick(panel, file);
    await waitFor(() => {
      expect(within(panel).getByRole("alert")).toHaveTextContent("of 40 files: n0.md, n1.md, n2.md, n3.md, n4.md, and 35 others.");
    });
    refusal = new AccountsFailure("refused", "line 1", { serverCode: "invalid_archive" });
    pick(panel, file);
    await waitFor(() => {
      expect(within(panel).getByRole("alert")).toHaveTextContent(en["server.error.invalidArchive"]);
    });
    refusal = new AccountsFailure("refused", "quota", { field: "quota", serverCode: "quota_exceeded" });
    pick(panel, file);
    await waitFor(() => {
      expect(within(panel).getByRole("alert")).toHaveTextContent(en["accounts.error.quota"]);
    });
  });
});

describe("R-3.6.175: the Server page in the desktop app", () => {
  it("R-3.8.24: exports through the save dialog, the vault's file name suggested, and nothing is downloaded", async () => {
    saved.calls.length = 0;
    const names: string[] = [];
    let answer = false;
    const { panel, exports } = await openServer({
      desktop: {
        saved: (fileName) => {
          names.push(fileName);
          return Promise.resolve(answer);
        },
        picked: () => Promise.resolve(null),
      },
    });
    const exportButton = await within(panel).findByRole("button", { name: "Export Work with its history" });
    // Cancelled in the dialog: nothing is said.
    await userEvent.click(exportButton);
    await waitFor(() => {
      expect(exportButton).toBeEnabled();
    });
    answer = true;
    await userEvent.click(exportButton);
    await waitFor(() => {
      expect(names).toEqual(["Work.allmend-history.jsonl", "Work.allmend-history.jsonl"]);
    });
    expect(exports).toEqual(["sv1", "sv1"]);
    expect(saved.calls).toEqual([]);
    expect(within(panel).queryByRole("alert")).toBeNull();
  });

  it("R-3.8.24: imports the archive the open dialog picks, says how to open it here, and says nothing when cancelled", async () => {
    let picked: ImportedVault | null = null;
    const { panel } = await openServer({ desktop: { saved: () => Promise.resolve(true), picked: () => Promise.resolve(picked) } });
    // No file input: the shell's dialog picks the file and streams it to the server.
    expect(within(panel).queryByTestId("server-import-input")).toBeNull();
    const importButton = await within(panel).findByRole("button", { name: en["server.import"] });
    await userEvent.click(importButton);
    await waitFor(() => {
      expect(importButton).toBeEnabled();
    });
    expect(within(panel).queryByRole("status")).toBeNull();
    picked = { vault: { id: "sv9", name: "Moved", role: "owner" }, head: 4, squashed: 0 };
    await userEvent.click(importButton);
    expect(await within(panel).findByRole("status")).toHaveTextContent(en["server.imported"].replace("{vault}", "Moved"));
  });

  it("R-3.8.21: an import past the server's vault quota is said as the quota", async () => {
    const { panel } = await openServer({
      desktop: { saved: () => Promise.resolve(true), picked: () => Promise.reject(new AccountsFailure("refused", "quota", { field: "quota", serverCode: "quota_exceeded" })) },
    });
    await userEvent.click(await within(panel).findByRole("button", { name: en["server.import"] }));
    expect(await within(panel).findByRole("alert")).toHaveTextContent(en["accounts.error.quota"]);
  });
});

describe("archiveFileName", () => {
  it("keeps the vault's name, without what file systems refuse, and always names a history archive", () => {
    expect(archiveFileName("Work")).toBe("Work.allmend-history.jsonl");
    expect(archiveFileName('a/b:c*?"<>|\\')).toBe("a-b-c-------.allmend-history.jsonl");
    expect(archiveFileName("  ")).toBe("vault.allmend-history.jsonl");
    fc.assert(
      fc.property(fc.string(), (name) => {
        const file = archiveFileName(name);
        expect(file.endsWith(".allmend-history.jsonl")).toBe(true);
        // eslint-disable-next-line no-control-regex -- control characters are what must be absent
        expect(file).not.toMatch(/[\u0000-\u001f\\/:*?"<>|]/u);
        expect(file.length).toBeGreaterThan(".allmend-history.jsonl".length);
      }),
    );
  });
});
