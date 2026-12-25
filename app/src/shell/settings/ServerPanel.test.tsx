// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.175: the Server page under a signed-in server in Settings → Accounts, where the platform
// can ask its server (the web app, and the desktop app through its shell): what the server offers,
// every account for its operator (R-3.8.23), and the vaults this account owns there with Export
// with history, and Import a vault with history (R-3.8.24), the desktop app's through the system's
// file dialogs.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import userEvent from "@testing-library/user-event";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import en from "../../i18n/locales/en-US.json";
import type { ServerInfo } from "../../core/hosting";
import { ACCOUNT_COMMANDS, AccountsFailure, type ImportedVault, type ServerAccount, type ServerPage, type SignupChoice } from "../../platform/accounts";
import type * as AttachmentsModule from "../attachments/Attachments";
import { createDemoCore } from "../../test/demoData";
import { createFakeAccounts, signedIn } from "../../test/fakeAccounts";
import { createFakePlatform, renderApp } from "../../test/render";
import { createTauriAccounts } from "../../platform/tauri";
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
  userId: "u1",
  accounts: [
    { id: "u1", email: "op@example.org", createdAt: "2026-12-01T10:00:00Z", vaultsOwned: 1, devices: 2, lastUsedAt: "2026-12-20T10:00:00Z" },
    { id: "u2", email: "sam@example.org", createdAt: "2026-12-02T10:00:00Z", vaultsOwned: 0, devices: 1, lastUsedAt: null },
  ],
  ownVaults: [{ id: "sv1", name: "Work", role: "owner" }],
};

interface Setup {
  page?: ServerPage;
  /** The page as it is at each ask, where it changes (over `page`). */
  serve?: () => ServerPage;
  /** The platform's role change (R-3.8.23); absent, none is offered. */
  setOperator?: (userId: string, operator: boolean) => Promise<void>;
  /** Who may sign up as the server says it at each ask (`GET /info`); "invite" when absent. */
  signup?: () => ServerInfo["signup"];
  /** The platform's account management (R-3.8.23); absent, none is offered. */
  manage?: {
    readonly setSignup: (mode: SignupChoice) => Promise<void>;
    readonly setDisabled: (userId: string, disabled: boolean) => Promise<void>;
    readonly remove: (userId: string) => Promise<void>;
  };
  importing?: () => Promise<ImportedVault>;
  exporting?: (id: string) => Promise<string>;
  /** The desktop app: the archive goes through the system's file dialogs, answered by these. */
  desktop?: { readonly saved: (fileName: string) => Promise<boolean>; readonly picked: () => Promise<ImportedVault | null> };
}

async function openServer({ page = OPERATOR, serve, setOperator, signup, manage, importing, exporting, desktop }: Setup = {}) {
  window.location.hash = "#/settings";
  const accounts = createFakeAccounts();
  accounts.accountsData = [signedIn(SERVER, "op@example.org", "Firefox on Linux")];
  const imports: { archive: Blob; name: string | undefined }[] = [];
  const exports: string[] = [];
  Object.assign(accounts, {
    info: () => Promise.resolve({ name: "Home", url: SERVER, signup: signup?.() ?? "invite", signIn: ["password"], vaultsPerAccount: 3, membersPerVault: null, storagePerAccount: null, fileBytes: 1 }),
    serverPage: () => Promise.resolve(serve?.() ?? page),
    setOperator: setOperator === undefined ? undefined : (_server: string, userId: string, operator: boolean) => setOperator(userId, operator),
    exportVault: (_server: string, id: string) => {
      exports.push(id);
      return exporting?.(id) ?? Promise.resolve(`/vaults/${id}/export`);
    },
    importVault: (_server: string, archive: Blob, name?: string) => {
      imports.push({ archive, name });
      return importing?.() ?? Promise.resolve({ vault: { id: "sv9", name: "Moved", role: "owner" }, head: 4, squashed: 0 });
    },
  });
  if (manage !== undefined) {
    Object.assign(accounts, {
      setSignup: (_server: string, mode: SignupChoice) => manage.setSignup(mode),
      setAccountDisabled: (_server: string, userId: string, disabled: boolean) => manage.setDisabled(userId, disabled),
      removeAccount: (_server: string, userId: string) => manage.remove(userId),
    });
  }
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
  const { panel, section } = await showPanel(desktop === undefined ? "web" : "desktop", accounts);
  return { panel, imports, exports, section };
}

/** Settings shown with `accounts` on `kind`'s platform, and the signed-in server's Server page opened. */
async function showPanel(kind: "web" | "desktop", accounts: ReturnType<typeof createFakeAccounts>) {
  const platform = createFakePlatform(kind);
  platform.accounts = accounts;
  renderApp({ core: createDemoCore({ conflicts: false }), platform });
  const section = await screen.findByRole("region", { name: en["accounts.title"] });
  await userEvent.click(await within(section).findByRole("button", { name: en["server.title"] }));
  const panel = await screen.findByRole("region", { name: en["server.title"] });
  return { panel, section };
}

/** Make operator on Sam's row, confirmed in the dialog that asks first, until the row says Sam is one. */
async function makeSamOperator(panel: HTMLElement) {
  await userEvent.click(within(panel).getByRole("button", { name: "Make sam@example.org an operator" }));
  // Make operator asks first (assumed 2026-12-25, not confirmed; docs/assumptions/).
  const ask = await screen.findByRole("dialog", { name: "Make sam@example.org an operator?" });
  await userEvent.click(within(ask).getByRole("button", { name: en["server.operator.make"] }));
  await waitFor(() => {
    expect(within(panel).getByRole("listitem", { name: "sam@example.org" })).toHaveTextContent(en["server.operator.badge"]);
  });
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
    // No limit on members or storage: nothing said of one.
    expect(panel).not.toHaveTextContent("Each vault can have");
    expect(panel).not.toHaveTextContent("can store");
    const accounts = await within(panel).findByRole("list", { name: en["server.accounts"] });
    const rows = within(accounts).getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("aria-label"))).toEqual(["op@example.org", "sam@example.org"]);
    expect(rows[0]).toHaveTextContent("1 vault, 2 devices signed in");
    expect(rows[1]).toHaveTextContent("0 vaults, 1 device signed in");
    expect(rows[1]).toHaveTextContent(en["accounts.neverUsed"]);
  });

  it("R-3.8.23: an operator shares the role, steps down only once another has it, and the platform without the change offers none", async () => {
    const changes: string[] = [];
    let operators = new Set(["u1"]);
    const serve = (): ServerPage => ({
      operator: operators.has("u1"),
      userId: "u1",
      accounts: operators.has("u1") ? OPERATOR.accounts.map((a) => ({ ...a, operator: operators.has(a.id) })) : [],
      ownVaults: [],
    });
    const { panel } = await openServer({
      serve,
      setOperator: (userId, operator) => {
        changes.push(`${userId} ${String(operator)}`);
        operators = new Set(operator ? [...operators, userId] : [...operators].filter((o) => o !== userId));
        return Promise.resolve();
      },
    });
    const own = await within(panel).findByRole("listitem", { name: "op@example.org" });
    expect(own).toHaveTextContent(en["server.operator.badge"]);
    // Alone, the operator can't step down, and is told why.
    const stop = within(own).getByRole("button", { name: en["server.operator.stop"] });
    expect(stop).toBeDisabled();
    expect(stop).toHaveAccessibleDescription(en["server.operator.last"]);
    const sam = within(panel).getByRole("listitem", { name: "sam@example.org" });
    expect(sam).not.toHaveTextContent(en["server.operator.badge"]);
    await makeSamOperator(panel);
    // Another operator's row offers no step-down: each steps down only themselves.
    expect(within(within(panel).getByRole("listitem", { name: "sam@example.org" })).queryByRole("button")).toBeNull();
    const enabled = within(within(panel).getByRole("listitem", { name: "op@example.org" })).getByRole("button", { name: en["server.operator.stop"] });
    expect(enabled).toBeEnabled();
    await userEvent.click(enabled);
    await within(panel).findByText(en["server.noVaults"]);
    expect(within(panel).queryByRole("list", { name: en["server.accounts"] })).toBeNull();
    expect(changes).toEqual(["u2 true", "u1 false"]);
  });

  it("R-3.8.23: a disabled operator doesn't count, so the last operator who can sign in can't step down", async () => {
    // The server counts only enabled operators (crates/allmend-server/src/db/operator.rs).
    const serve = (): ServerPage => ({ ...OPERATOR, userId: "u1", accounts: OPERATOR.accounts.map((a) => ({ ...a, operator: true, disabled: a.id === "u2" })) });
    const { panel } = await openServer({ serve, setOperator: () => Promise.resolve() });
    const own = await within(panel).findByRole("listitem", { name: "op@example.org" });
    const stop = within(own).getByRole("button", { name: en["server.operator.stop"] });
    expect(stop).toBeDisabled();
    expect(stop).toHaveAccessibleDescription(en["server.operator.last"]);
  });

  it("R-3.8.23: says why a step-down was refused when another operator stepped down first, and lists the accounts as they now are", async () => {
    // Both operators when the page was opened; the other one stepped down before this one did.
    let operators = ["u1", "u2"];
    const serve = (): ServerPage => ({ ...OPERATOR, userId: "u1", accounts: OPERATOR.accounts.map((a) => ({ ...a, operator: operators.includes(a.id) })) });
    const { panel } = await openServer({
      serve,
      setOperator: () => {
        operators = ["u1"];
        return Promise.reject(new AccountsFailure("invalid", "last", { serverCode: "last_operator" }));
      },
    });
    const own = await within(panel).findByRole("listitem", { name: "op@example.org" });
    await userEvent.click(within(own).getByRole("button", { name: en["server.operator.stop"] }));
    expect(await within(panel).findByRole("alert")).toHaveTextContent(en["server.operator.last"]);
    // The list is asked again: the other account is no operator now and can be made one again.
    const sam = await within(panel).findByRole("button", { name: "Make sam@example.org an operator" });
    expect(within(panel).getByRole("listitem", { name: "sam@example.org" })).not.toHaveTextContent(en["server.operator.badge"]);
    expect(within(within(panel).getByRole("listitem", { name: "op@example.org" })).getByRole("button", { name: en["server.operator.stop"] })).toBeDisabled();
    expect(sam).toBeEnabled();
    expect(within(panel).getByRole("alert")).toHaveTextContent(en["server.operator.last"]);
  });

  it("R-3.8.23: Make operator asks first, naming the account, and Cancel changes nothing (assumed 2026-12-25, not confirmed)", async () => {
    const changes: string[] = [];
    const { panel } = await openServer({
      page: { ...OPERATOR, userId: "u1", accounts: OPERATOR.accounts.map((a) => ({ ...a, operator: a.id === "u1" })) },
      setOperator: (userId, operator) => {
        changes.push(`${userId} ${String(operator)}`);
        return Promise.resolve();
      },
    });
    await userEvent.click(await within(panel).findByRole("button", { name: "Make sam@example.org an operator" }));
    const ask = await screen.findByRole("dialog", { name: "Make sam@example.org an operator?" });
    expect(ask).toHaveTextContent(en["server.operator.confirmBody"]);
    await userEvent.click(within(ask).getByRole("button", { name: en["accounts.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(changes).toEqual([]);
  });

  it("R-3.8.23: offers no role change where the platform doesn't say who runs the server", async () => {
    const { panel } = await openServer({ setOperator: () => Promise.resolve() });
    const sam = await within(panel).findByRole("listitem", { name: "sam@example.org" });
    expect(within(sam).queryByRole("button")).toBeNull();
  });

  it("R-3.8.23: offers no role change where the platform can't make one", async () => {
    const { panel } = await openServer({ page: { ...OPERATOR, accounts: OPERATOR.accounts.map((a) => ({ ...a, operator: false })) } });
    const sam = await within(panel).findByRole("listitem", { name: "sam@example.org" });
    expect(within(sam).queryByRole("button")).toBeNull();
  });

  it("R-3.8.23: an operator chooses who may sign up, and the page says it as the server now does", async () => {
    let mode: ServerInfo["signup"] = "invite";
    const chosen: string[] = [];
    const { panel } = await openServer({
      page: { ...OPERATOR, userId: "u1" },
      signup: () => mode,
      manage: {
        setSignup: (next) => {
          chosen.push(next);
          mode = next;
          return Promise.resolve();
        },
        setDisabled: () => Promise.resolve(),
        remove: () => Promise.resolve(),
      },
    });
    const select = await within(panel).findByRole("combobox", { name: en["server.signup.choose"] });
    expect(select).toHaveValue("invite");
    await userEvent.selectOptions(select, en["server.signup.chooseOpen"]);
    await waitFor(() => {
      expect(chosen).toEqual(["open"]);
    });
    await waitFor(() => {
      expect(within(panel).getByRole("combobox", { name: en["server.signup.choose"] })).toHaveValue("open");
    });
  });

  it("R-3.8.23: anyone but an operator, or where the platform can't set it, is told who may sign up and chooses nothing", async () => {
    const manage = { setSignup: () => Promise.resolve(), setDisabled: () => Promise.resolve(), remove: () => Promise.resolve() };
    const member = await openServer({ page: { operator: false, userId: "u2", accounts: [], ownVaults: [] }, manage });
    await within(member.panel).findByText(en["server.signup.invite"]);
    expect(within(member.panel).queryByRole("combobox")).toBeNull();
  });

  it("R-3.8.23: an operator disables and enables another account, never their own", async () => {
    const changes: string[] = [];
    const off = new Set<string>();
    const serve = (): ServerPage => ({ ...OPERATOR, userId: "u1", accounts: OPERATOR.accounts.map((a) => ({ ...a, operator: a.id === "u1", disabled: off.has(a.id) })) });
    const { panel } = await openServer({
      serve,
      manage: {
        setSignup: () => Promise.resolve(),
        setDisabled: (userId, disabled) => {
          changes.push(`${userId} ${String(disabled)}`);
          if (disabled) off.add(userId);
          else off.delete(userId);
          return Promise.resolve();
        },
        remove: () => Promise.resolve(),
      },
    });
    const own = await within(panel).findByRole("listitem", { name: "op@example.org" });
    expect(within(own).queryByRole("button", { name: "Disable op@example.org" })).toBeNull();
    expect(within(own).queryByRole("button", { name: "Remove op@example.org" })).toBeNull();
    const sam = within(panel).getByRole("listitem", { name: "sam@example.org" });
    expect(sam).not.toHaveTextContent(en["server.account.disabledBadge"]);
    await userEvent.click(within(sam).getByRole("button", { name: "Disable sam@example.org" }));
    const enable = await within(panel).findByRole("button", { name: "Enable sam@example.org" });
    expect(within(panel).getByRole("listitem", { name: "sam@example.org" })).toHaveTextContent(en["server.account.disabledBadge"]);
    await userEvent.click(enable);
    await within(panel).findByRole("button", { name: "Disable sam@example.org" });
    expect(within(panel).getByRole("listitem", { name: "sam@example.org" })).not.toHaveTextContent(en["server.account.disabledBadge"]);
    expect(changes).toEqual(["u2 true", "u2 false"]);
  });

  it("R-3.8.23: Remove asks first, naming the account and what goes, and Cancel changes nothing", async () => {
    const removed: string[] = [];
    let accounts: readonly ServerAccount[] = OPERATOR.accounts;
    const { panel } = await openServer({
      serve: () => ({ ...OPERATOR, userId: "u1", accounts }),
      manage: {
        setSignup: () => Promise.resolve(),
        setDisabled: () => Promise.resolve(),
        remove: (userId) => {
          removed.push(userId);
          accounts = accounts.filter((a) => a.id !== userId);
          return Promise.resolve();
        },
      },
    });
    await userEvent.click(await within(panel).findByRole("button", { name: "Remove sam@example.org" }));
    const ask = await screen.findByRole("dialog", { name: "Remove sam@example.org?" });
    expect(ask).toHaveTextContent(en["server.account.removeBody"]);
    await userEvent.click(within(ask).getByRole("button", { name: en["accounts.cancel"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(removed).toEqual([]);
    await userEvent.click(within(panel).getByRole("button", { name: "Remove sam@example.org" }));
    const again = await screen.findByRole("dialog", { name: "Remove sam@example.org?" });
    await userEvent.click(within(again).getByRole("button", { name: en["server.account.removeConfirm"] }));
    await waitFor(() => {
      expect(within(panel).queryByRole("listitem", { name: "sam@example.org" })).toBeNull();
    });
    expect(removed).toEqual(["u2"]);
  });

  it("R-3.8.23: a removal refused while the account owns vaults says so, and the account stays", async () => {
    const { panel } = await openServer({
      page: { ...OPERATOR, userId: "u1" },
      manage: {
        setSignup: () => Promise.resolve(),
        setDisabled: () => Promise.resolve(),
        remove: () => Promise.reject(new AccountsFailure("invalid", "owns", { serverCode: "account_owner" })),
      },
    });
    await userEvent.click(await within(panel).findByRole("button", { name: "Remove sam@example.org" }));
    const ask = await screen.findByRole("dialog", { name: "Remove sam@example.org?" });
    await userEvent.click(within(ask).getByRole("button", { name: en["server.account.removeConfirm"] }));
    expect(await within(panel).findByRole("alert")).toHaveTextContent(en["server.account.ownsVaults"]);
    expect(within(panel).getByRole("listitem", { name: "sam@example.org" })).toBeInTheDocument();
  });

  it("shows no accounts to anyone but the operator", async () => {
    const { panel } = await openServer({ page: { operator: false, userId: "u3", accounts: [], ownVaults: [] } });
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

/**
 * The desktop app's Server page through its real adapter (app/src/platform/tauri.ts), the shell
 * answered as accounts::server answers (task app-sync/41): the shell's page, its `/info` in the
 * server's shape, and each operator's command with the shell's argument names.
 */
/** A removal refused as the shell's IPC rejects it (R-3.8.23: 409 `account_owner`). */
const SHELL_REFUSAL: unknown = { code: "refused", message: "the account owns a vault", serverCode: "account_owner" };

describe("R-3.6.175: the operator's controls in the desktop app, through the shell", () => {
  afterEach(() => {
    clearMocks();
  });

  async function openDesktop() {
    const calls: { cmd: string; args: unknown }[] = [];
    let mode = "invite";
    let operators = new Set(["u1"]);
    const off = new Set<string>();
    const account = (id: string, email: string) => ({ id, email, createdAt: "2026-12-01T10:00:00Z", vaultsOwned: 1, devices: 1, lastUsedAt: null, operator: operators.has(id), disabled: off.has(id) });
    mockIPC((cmd, args) => {
      const asked = args as Record<string, unknown>;
      switch (cmd) {
        case ACCOUNT_COMMANDS.list:
          return [{ server: SERVER, email: "op@example.org", deviceId: "d1", deviceName: "Laptop", signedIn: true, storedIn: "keychain", certificate: null }];
        case ACCOUNT_COMMANDS.info:
          return { name: "Home", url: SERVER, signup: mode, sign_in: ["password"], limits: { vaults_per_account: null, members_per_vault: null, storage_per_account: 1073741824, file_bytes: 1 } };
        case ACCOUNT_COMMANDS.serverPage:
          return { userId: "u1", operator: true, accounts: [account("u1", "op@example.org"), account("u2", "sam@example.org")], ownVaults: [] };
        case ACCOUNT_COMMANDS.setSignup:
          calls.push({ cmd, args });
          mode = String(asked["mode"]);
          return null;
        case ACCOUNT_COMMANDS.setOperator: {
          calls.push({ cmd, args });
          const id = String(asked["userId"]);
          operators = new Set(asked["operator"] === true ? [...operators, id] : [...operators].filter((o) => o !== id));
          return null;
        }
        case ACCOUNT_COMMANDS.setAccountDisabled: {
          calls.push({ cmd, args });
          const id = String(asked["userId"]);
          if (asked["disabled"] === true) off.add(id);
          else off.delete(id);
          return null;
        }
        case ACCOUNT_COMMANDS.removeAccount:
          calls.push({ cmd, args });
          // As the shell refuses it: an object, not an Error, the server's code kept (accounts::api_error).
          throw SHELL_REFUSAL;
        case ACCOUNT_COMMANDS.devices:
        case ACCOUNT_COMMANDS.agentTokens:
          return [];
        default:
          return null;
      }
    });
    window.location.hash = "#/settings";
    // Every call the page makes goes through the real adapter; only the fake's data stays.
    const { panel } = await showPanel("desktop", Object.assign(createFakeAccounts(), createTauriAccounts(() => undefined)));
    return { panel, calls };
  }

  it("says the storage limit, and offers who may sign up, Make and Stop being operator, Disable, Enable and Remove as the web app does", async () => {
    const { panel, calls } = await openDesktop();
    expect(await within(panel).findByText(/Each account can store up to 1\sGB\./)).toBeInTheDocument();
    const select = await within(panel).findByRole("combobox", { name: en["server.signup.choose"] });
    await userEvent.selectOptions(select, en["server.signup.chooseOpen"]);
    await waitFor(() => {
      expect(within(panel).getByRole("combobox", { name: en["server.signup.choose"] })).toHaveValue("open");
    });

    // Alone, the operator can't step down; Make operator asks first.
    const own = await within(panel).findByRole("listitem", { name: "op@example.org" });
    expect(within(own).getByRole("button", { name: en["server.operator.stop"] })).toBeDisabled();
    expect(within(own).queryByRole("button", { name: "Disable op@example.org" })).toBeNull();
    await makeSamOperator(panel);

    await userEvent.click(within(panel).getByRole("button", { name: "Disable sam@example.org" }));
    await userEvent.click(await within(panel).findByRole("button", { name: "Enable sam@example.org" }));
    await within(panel).findByRole("button", { name: "Disable sam@example.org" });

    // Remove asks first; the shell's refusal is said in the page's words, and the account stays.
    await userEvent.click(within(panel).getByRole("button", { name: "Remove sam@example.org" }));
    const remove = await screen.findByRole("dialog", { name: "Remove sam@example.org?" });
    await userEvent.click(within(remove).getByRole("button", { name: en["server.account.removeConfirm"] }));
    expect(await within(panel).findByRole("alert")).toHaveTextContent(en["server.account.ownsVaults"]);
    expect(within(panel).getByRole("listitem", { name: "sam@example.org" })).toBeInTheDocument();

    // With another operator, this one steps down.
    await userEvent.click(within(within(panel).getByRole("listitem", { name: "op@example.org" })).getByRole("button", { name: en["server.operator.stop"] }));
    await waitFor(() => {
      expect(calls).toHaveLength(6);
    });
    expect(calls).toEqual([
      { cmd: ACCOUNT_COMMANDS.setSignup, args: { server: SERVER, mode: "open" } },
      { cmd: ACCOUNT_COMMANDS.setOperator, args: { server: SERVER, userId: "u2", operator: true } },
      { cmd: ACCOUNT_COMMANDS.setAccountDisabled, args: { server: SERVER, userId: "u2", disabled: true } },
      { cmd: ACCOUNT_COMMANDS.setAccountDisabled, args: { server: SERVER, userId: "u2", disabled: false } },
      { cmd: ACCOUNT_COMMANDS.removeAccount, args: { server: SERVER, userId: "u2" } },
      { cmd: ACCOUNT_COMMANDS.setOperator, args: { server: SERVER, userId: "u1", operator: false } },
    ]);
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
