// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.112: a note's History panel (docs/proposals/version-history.md step 2): its entries, the
// read-only version, Compare with current, Restore's confirmation and its undo, and its keyboard
// and screen-reader behaviour.
import { act, screen, waitFor, within } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type { NotePath, NoteVersion, NoteVersions, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { VAULT } from "../../test/fakeCore";
import { VERSIONS_PAGE } from "./HistoryPanel";
import { present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";

const version = (change: string, at: string, actor: string, extra: Partial<NoteVersion> = {}): NoteVersion => ({
  change,
  actor,
  at,
  op: "modify",
  path: PROJECT_PATH,
  from: null,
  hash: null,
  merged: 0,
  undoes: null,
  restores: null,
  restores_at: null,
  available: true,
  current: false,
  events: [],
  ...extra,
});

/** Claude's edit (the current text), after the app's sitting of two saves, the first of which made the note. */
const VERSIONS: NoteVersions = {
  vault: VAULT.id,
  path: PROJECT_PATH,
  more: false,
  groups: [
    { actor: "agent:claude", start: "2026-11-25T11:00:00Z", end: "2026-11-25T11:00:00Z", versions: [version("c-3", "2026-11-25T11:00:00Z", "agent:claude", { current: true })] },
    {
      actor: "app",
      start: "2026-11-25T10:00:00Z",
      end: "2026-11-25T10:05:00Z",
      versions: [version("c-2", "2026-11-25T10:05:00Z", "app"), version("c-1", "2026-11-25T10:00:00Z", "app", { op: "create" })],
    },
  ],
};

function demo(versions: NoteVersions = VERSIONS) {
  window.location.hash = `#/notes/${encodeURI(PROJECT_PATH)}`;
  const core = createDemoCore({ conflicts: false });
  core.data.versions[PROJECT_PATH] = versions;
  core.data.versionTexts = { "c-1": "# Website relaunch\n\nOne\nTwo\n", "c-2": "# Website relaunch\n\nOne\n2\n" };
  core.data.versionCompare = {
    "c-2": [
      { kind: "same", text: "# Website relaunch" },
      { kind: "removed", text: "2" },
      { kind: "added", text: "Launch the site" },
    ],
  };
  renderApp({ core });
  return core;
}

/** Opens the note's History from its "…" and gives back the panel. */
async function openHistory(): Promise<HTMLElement> {
  // The editor loads lazily, as print.test.tsx waits for it.
  await userEvent.click(await screen.findByRole("button", { name: en["print.noteMenu"] }, { timeout: 3000 }));
  await userEvent.click(await screen.findByRole("menuitem", { name: en["history.open"] }));
  const panel = await screen.findByRole("complementary", { name: /^History of/ });
  await within(panel).findByText(en["history.current"]);
  return panel;
}

/** Presses Restore, confirms it, and waits until the earlier version is restored. */
async function confirmRestore(core: ReturnType<typeof demo>, restore: HTMLElement): Promise<void> {
  await userEvent.click(restore);
  const confirm = await screen.findByRole("dialog", { name: /^Restore the version from/ });
  await userEvent.click(within(confirm).getByRole("button", { name: en["history.restoreConfirm"] }));
  await waitFor(() => {
    expect(core.restoredVersions).toEqual([`${PROJECT_PATH}@c-2`]);
  });
}

/** The panel's entries, newest first. */
const entriesOf = (panel: HTMLElement): HTMLElement[] => within(panel).getAllByRole("listitem").filter((li) => li.classList.contains("history__entry"));

/** Opens the app's earlier version from History and gives back its Restore, once the version has loaded. */
async function restoreButton(): Promise<HTMLElement> {
  const panel = await openHistory();
  const app = present(entriesOf(panel)[1]);
  await userEvent.click(within(app).getByRole("button", { name: /^View the version from/ }));
  const dialog = await screen.findByRole("dialog", { name: /^Version from/ });
  const restore = await within(dialog).findByRole("button", { name: en["history.restore"] });
  await waitFor(() => {
    expect(restore).toBeEnabled();
  });
  return restore;
}

afterEach(() => {
  window.localStorage.clear();
});

describe("R-3.6.112: a note's History panel", () => {
  it("opens from the note's \"…\", takes focus, lists each sitting as one entry that opens to its changes, and closes with Escape", async () => {
    demo();
    const panel = await openHistory();
    const heading = within(panel).getByRole("heading", { name: /^History of/ });
    expect(heading).toHaveFocus();
    // Newest first: Claude's edit, then the app's sitting, shown by its newest change.
    const entries = entriesOf(panel);
    expect(entries.map((e) => e.querySelector(".history__who")?.textContent)).toEqual([en["actor.agent"].replace("{name}", "claude"), en["actor.app"]]);
    const claude = present(entries[0]);
    const app = present(entries[1]);
    expect(within(claude).getByText(en["history.current"])).toBeInTheDocument();
    // The app's earlier save is behind a disclosure button, announced as collapsed.
    const toggle = within(app).getByRole("button", { name: "Show 1 earlier change" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(within(app).getAllByRole("button", { name: /^View the version from/ })).toHaveLength(1);
    await userEvent.click(toggle);
    expect(within(app).getByRole("button", { name: en["history.hideChanges"] })).toHaveAttribute("aria-expanded", "true");
    expect(within(app).getAllByRole("button", { name: /^View the version from/ })).toHaveLength(2);
    expect(within(app).getByText("Created projects/Website relaunch/index.md", { exact: false })).toBeInTheDocument();
    // Escape closes it and gives focus back to the "…" it was opened from.
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("complementary", { name: /^History of/ })).toBeNull();
    });
    expect(screen.getByRole("button", { name: en["print.noteMenu"] })).toHaveFocus();
    await settle();
  });

  it("shows a version read-only and compares it with the current text, each line said in words", async () => {
    demo();
    const panel = await openHistory();
    const app = present(entriesOf(panel)[1]);
    await userEvent.click(within(app).getByRole("button", { name: /^View the version from/ }));
    const dialog = await screen.findByRole("dialog", { name: /^Version from/ });
    // The version as the note reads (the core's parse), not the current text.
    expect(await within(dialog).findByText("2")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: en["history.thisVersion"] })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(within(dialog).getByRole("button", { name: en["history.compare"] }));
    expect(within(dialog).getByRole("button", { name: en["history.compare"] })).toHaveAttribute("aria-pressed", "true");
    expect(within(dialog).getByText(en["history.lineRemoved"].replace("{line}", "2"))).toHaveClass("visually-hidden");
    expect(within(dialog).getByText(en["history.lineAdded"].replace("{line}", "Launch the site"))).toBeInTheDocument();
    // Escape closes the version, not the panel.
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(screen.getByRole("complementary", { name: /^History of/ })).toBeInTheDocument();
    await settle();
  });

  it("asks before restoring, restores with the note's hash as read, and undoes the restore from the toast", async () => {
    const core = demo();
    const restore = await restoreButton();
    // Cancel: nothing restored, back at Restore.
    await userEvent.click(restore);
    const confirm = await screen.findByRole("dialog", { name: /^Restore the version from .*\?$/ });
    expect(within(confirm).getByText(en["history.restoreBody"])).toBeInTheDocument();
    await userEvent.click(within(confirm).getByRole("button", { name: en["capture.cancel"] }));
    await waitFor(() => {
      expect(screen.getAllByRole("dialog")).toHaveLength(1);
    });
    expect(restore).toHaveFocus();
    expect(core.restoredVersions).toEqual([]);
    // Confirmed: the version is restored as a change, against the note's hash as it is now (the
    // fake core refuses any other hash, as the core does).
    await confirmRestore(core, restore);
    expect(core.data.notes[PROJECT_PATH]?.text).toBe("# Website relaunch\n\nOne\n2\n");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // The toast says so and offers Undo, which undoes the restore's change.
    expect(await screen.findByText(/^Restored the version from/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-restore-c-2"]);
    });
    expect(await screen.findByText(en["changes.undone"])).toBeInTheDocument();
    await settle();
  });

  it("saves text typed in the editor before it restores, so the restore replaces what was on screen (E13)", async () => {
    // Regression: a restore read the note's saved hash and wrote over it, while the editor still
    // held typed text it would then merge back over the restored version.
    const core = demo();
    const restore = await restoreButton();
    const host = present(document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-editor"));
    const editor = present(EditorView.findFromDOM(host));
    act(() => {
      editor.dispatch({ changes: { from: editor.state.doc.length, insert: "\nTyped, not saved yet" } });
    });
    await confirmRestore(core, restore);
    // The typed text was saved first, as its own change, then the version replaced it.
    const saved = core.applied.flatMap((a) => a.ops).flatMap((op) => (op.kind === "write_note" ? [op.text] : []));
    expect(saved.some((text) => text.includes("Typed, not saved yet"))).toBe(true);
    expect(core.data.notes[PROJECT_PATH]?.text).toBe("# Website relaunch\n\nOne\n2\n");
    await settle();
  });

  it("says why a restore failed and restores nothing when the note changed meanwhile", async () => {
    const core = demo();
    const restore = await restoreButton();
    core.failNext("restoreVersion", new CoreError("conflict", "changed since"));
    await userEvent.click(restore);
    const confirm = await screen.findByRole("dialog", { name: /^Restore the version from/ });
    await userEvent.click(within(confirm).getByRole("button", { name: en["history.restoreConfirm"] }));
    expect(await screen.findByText(en["error.conflict"], { exact: false })).toBeInTheDocument();
    expect(core.restoredVersions).toEqual([]);
    // The version stays open to try again; the current version offers no Restore at all.
    expect(screen.getByRole("dialog", { name: /^Version from/ })).toBeInTheDocument();
    await settle();
  });

  it("marks a version history no longer has, says when there are none, and offers older versions", async () => {
    const versions: NoteVersions = {
      ...VERSIONS,
      more: true,
      groups: [{ actor: "app", start: "2026-11-01T10:00:00Z", end: "2026-11-01T10:00:00Z", versions: [version("c-9", "2026-11-01T10:00:00Z", "app", { available: false, merged: 4 })] }],
    };
    const core = demo(versions);
    const panel = await screen.findByRole("button", { name: en["print.noteMenu"] }, { timeout: 3000 }).then(async (more) => {
      await userEvent.click(more);
      await userEvent.click(await screen.findByRole("menuitem", { name: en["history.open"] }));
      return screen.findByRole("complementary", { name: /^History of/ });
    });
    expect(await within(panel).findByText(en["history.unavailable"])).toBeInTheDocument();
    expect(within(panel).getByText("4 changes that day, kept as one version")).toBeInTheDocument();
    expect(within(panel).queryByRole("button", { name: /^View the version from/ })).toBeNull();
    await userEvent.click(within(panel).getByRole("button", { name: en["history.showOlder"] }));
    await settle();
    // A note history has nothing of: said plainly, no error.
    core.data.versions = {};
    await userEvent.click(within(panel).getByRole("button", { name: en["history.showOlder"] }));
    expect(await within(panel).findByText(en["history.none"])).toBeInTheDocument();
    await settle();
  });
});

describe("R-3.6.112: a restore's and an undo's versions say what they did", () => {
  it("words a restore by the version's time and an undo as such", async () => {
    const versions: NoteVersions = {
      ...VERSIONS,
      groups: [
        {
          actor: "app",
          start: "2026-11-25T12:00:00Z",
          end: "2026-11-25T12:01:00Z",
          versions: [
            version("c-5", "2026-11-25T12:01:00Z", "app", { current: true, undoes: "c-4" }),
            version("c-4", "2026-11-25T12:00:00Z", "app", { restores: "c-1", restores_at: null }),
          ],
        },
      ],
    };
    demo(versions);
    const panel = await openHistory();
    expect(within(panel).getByText(en["history.undid"])).toBeInTheDocument();
    await userEvent.click(within(panel).getByRole("button", { name: "Show 1 earlier change" }));
    expect(within(panel).getByText(en["history.restoredEarlier"])).toBeInTheDocument();
    await settle();
  });
});

/** Settings shown over `core`: its "Version history" section and Personal's choice. */
async function retention(core: ReturnType<typeof createDemoCore>) {
  window.location.hash = "#/settings";
  renderApp({ core });
  const section = await screen.findByRole("region", { name: en["settings.history"] });
  return { section, personal: within(section).getByRole("combobox", { name: `Keep every change in ${VAULT.name} for` }) };
}

describe("R-3.6.113: Settings, version history per vault", () => {
  it("offers 30 days (the default) to a year per vault and writes the choice through the core", async () => {
    const core = createDemoCore({ conflicts: false });
    core.data.vaults = [...core.data.vaults, { id: "v-team" as VaultId, name: "Team", location: { kind: "folder", path: "/home/me/Team" }, week_start: "monday", statuses: [], history_days: 45 }];
    const { section, personal } = await retention(core);
    expect(within(personal).getAllByRole("option").map((o) => o.textContent)).toEqual(["30 days (default)", "60 days", "90 days", "180 days", "365 days"]);
    expect(personal).toHaveValue("30");
    // A value written by hand is shown as it is, among the others.
    const team = within(section).getByRole("combobox", { name: "Keep every change in Team for" });
    expect(team).toHaveValue("45");
    await userEvent.selectOptions(personal, "90");
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: VAULT.id, ops: [{ kind: "set_history_days", days: 90 }] });
    });
    expect(personal).toHaveValue("90");
    // Back to the default: the key is removed.
    await userEvent.selectOptions(personal, "30");
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: VAULT.id, ops: [{ kind: "set_history_days", days: null }] });
    });
    await settle();
  });

  it("keeps the shown value and says why when the core refuses", async () => {
    const core = createDemoCore({ conflicts: false });
    const { personal } = await retention(core);
    core.failNext("applyOps", new CoreError("io"));
    await userEvent.selectOptions(personal, "365");
    expect(await screen.findByText(en["error.io"], { exact: false })).toBeInTheDocument();
    expect(personal).toHaveValue("30");
    await settle();
  });
});

describe("R-3.6.116: Settings' Version history follows the vault's config", () => {
  it("shows a value changed elsewhere without a restart", async () => {
    const core = createDemoCore({ conflicts: false });
    const { personal } = await retention(core);
    expect(personal).toHaveValue("30");
    // Another device (or a hand edit) wrote `history_days = 90`; the vault reports a change.
    core.data.vaults = core.data.vaults.map((v) => (v.id === VAULT.id ? { ...v, history_days: 90 } : v));
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: [".allmend/config.toml" as NotePath] });
    });
    await waitFor(() => {
      expect(personal).toHaveValue("90");
    });
    await settle();
  });
});

describe("R-3.6.116: a choice just made shows until the vaults are read again", () => {
  it("shows the choice while the read runs, then follows what the read says", async () => {
    const core = createDemoCore({ conflicts: false });
    const { personal } = await retention(core);
    expect(personal).toHaveValue("30");
    // The reads of the vaults from now on wait until let go.
    const listVaults = core.listVaults.bind(core);
    const held: (() => void)[] = [];
    core.listVaults = () =>
      new Promise((resolve, reject) => {
        held.push(() => {
          listVaults().then(resolve, reject);
        });
      });
    await userEvent.selectOptions(personal, "90");
    await waitFor(() => {
      expect(core.applied.at(-1)).toEqual({ vault: VAULT.id, ops: [{ kind: "set_history_days", days: 90 }] });
    });
    await waitFor(() => {
      expect(held.length).toBeGreaterThan(0);
    });
    // No read has answered yet: the choice is what shows, not the value read before it.
    expect(personal).toHaveValue("90");
    // The read answers with what the vault holds by then (another device wrote 180 meanwhile).
    core.data.vaults = core.data.vaults.map((v) => (v.id === VAULT.id ? { ...v, history_days: 180 } : v));
    act(() => {
      for (const release of held.splice(0)) release();
    });
    await waitFor(() => {
      expect(personal).toHaveValue("180");
    });
    core.listVaults = listVaults;
    await settle();
  });
});

describe("R-3.6.112: older versions", () => {
  it("asks for the next page, shows the older versions and keeps the keyboard's place when the last page arrives", async () => {
    const at = (i: number) => new Date(Date.UTC(2026, 10, 25, 12) - i * 3_600_000).toISOString();
    // One more version than a page, each its own entry, newest first.
    const groups = Array.from({ length: VERSIONS_PAGE + 1 }, (_, i) => {
      const v = version(`c-${String(1000 - i)}`, at(i), i % 2 === 0 ? "app" : "agent:claude", { current: i === 0 });
      return { actor: v.actor, start: v.at, end: v.at, versions: [v] };
    });
    const core = demo({ ...VERSIONS, groups });
    const limits: (number | undefined)[] = [];
    const noteVersions = core.noteVersions.bind(core);
    core.noteVersions = (vault, path, limit) => {
      limits.push(limit);
      return noteVersions(vault, path, limit);
    };
    const panel = await openHistory();
    expect(within(panel).getAllByRole("button", { name: /^View the version from/ })).toHaveLength(VERSIONS_PAGE);
    expect(limits).toEqual([VERSIONS_PAGE]);
    await userEvent.click(within(panel).getByRole("button", { name: en["history.showOlder"] }));
    await waitFor(() => {
      expect(within(panel).getAllByRole("button", { name: /^View the version from/ })).toHaveLength(VERSIONS_PAGE + 1);
    });
    expect(limits.at(-1)).toBe(2 * VERSIONS_PAGE);
    // The button is gone with the last page; focus is on the first entry it brought.
    expect(within(panel).queryByRole("button", { name: en["history.showOlder"] })).toBeNull();
    const entries = within(panel).getAllByRole("listitem").filter((li) => li.classList.contains("history__entry"));
    expect(entries.at(-1)).toHaveFocus();
    await settle();
  });
});
