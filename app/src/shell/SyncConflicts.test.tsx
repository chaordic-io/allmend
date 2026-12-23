// SPDX-License-Identifier: AGPL-3.0-or-later
// Bring your own sync in the app (docs/proposals/bring-your-own-sync.md step 5): the conflict card
// for a sync tool's copy or git's markers (R-3.6.142), the sync-tool notice (R-3.6.141) and
// Settings' "Use Allmend's merge with git" (R-3.6.143).
import { existsSync } from "node:fs";
import { join } from "node:path";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../core/errors";
import type { ContentHash, GitMerge } from "../core/types";
import fi from "../i18n/locales/fi.json";
import en from "../i18n/locales/en-US.json";
import { SYNC_HELP_URL } from "../product";
import { coreParse } from "../test/coreParse";
import { createDemoCore, demoSyncCopy, demoSyncMarkers, demoSyncNotice } from "../test/demoData";
import { VAULT } from "../test/fakeCore";
import { createFakePlatform, present, renderApp } from "../test/render";
import { intlFor } from "../test/intl";
import { settle } from "../test/settle";

afterEach(() => {
  window.location.hash = "";
});

function demo(hash: string) {
  window.location.hash = hash;
  return createDemoCore({ conflicts: false });
}

const fill = (message: string, values: Record<string, string | number>) => Object.entries(values).reduce((m, [k, v]) => m.replace(`{${k}}`, String(v)), message);
// The messages whose verb agrees with a count, formatted as the app formats them.
const english = intlFor("en-US", en);
const finnish = intlFor("fi", fi);

/** The conflicts page with the demo's Dropbox copy of "Meeting notes", and its card. */
async function copyCard() {
  const core = demo("#/conflicts");
  core.data.syncConflicts = [demoSyncCopy()];
  renderApp({ core });
  const card = await screen.findByRole("article", { name: fill(en["syncConflict.label"], { note: "Meeting notes" }) });
  return { core, card };
}

describe("R-3.6.142: the conflict card for a sync tool's copy or git's markers", () => {
  it("shows both versions and what differs on the conflicts page, and counts it in the sidebar", async () => {
    const { core, card } = await copyCard();
    expect(within(card).getByRole("link", { name: "Meeting notes" })).toBeInTheDocument();
    expect(within(card).getByText(fill(en["syncConflict.fromCopy"], { tool: "Dropbox" }))).toBeInTheDocument();
    expect(within(card).getByText(en["syncConflict.thisNote"], { selector: ".conflict__who" })).toBeInTheDocument();
    expect(within(card).getByText(fill(en["syncConflict.theCopy"], { tool: "Dropbox" }), { selector: ".conflict__who" })).toBeInTheDocument();
    expect(within(card).getByText(/Send the agenda/, { selector: "pre" })).toBeInTheDocument();
    expect(within(card).getByText(/Book the room/, { selector: "pre" })).toBeInTheDocument();
    // What differs, in words for screen readers. The label is quoted, as in the other locales
    // (review question app-ui-core#3, assumed 2026-12-03, not confirmed).
    expect(within(card).getByText("Only in “This note”: - [ ] Send the agenda")).toBeInTheDocument();
    expect(within(card).getByText("Only in “The copy from Dropbox”: - [ ] Book the room")).toBeInTheDocument();
    expect(within(card).getByText(/The 1 part where they differ is kept twice/)).toBeInTheDocument();
    for (const name of [en["syncConflict.merge"], en["syncConflict.keepThis"], en["syncConflict.keepCopy"]]) expect(within(card).getByRole("button", { name })).toBeInTheDocument();
    // Nothing is written until a choice.
    expect(core.syncResolved).toEqual([]);
    expect(await screen.findByRole("link", { name: "1 conflict" })).toBeInTheDocument();
    await settle();
  });

  it("counts a vault's conflict callouts and its sync tools' copies together in the sidebar (R-3.6.24)", async () => {
    // The e2e fixture vault's "Meeting notes" holds a callout; with two sync-tool copies the
    // sidebar says 3 conflicts, never only the copies (syncTools.e2e.ts).
    window.location.hash = "#/today";
    const core = createDemoCore();
    core.data.syncConflicts = [demoSyncCopy(), demoSyncMarkers()];
    renderApp({ core });
    expect(await screen.findByRole("link", { name: "3 conflicts" })).toBeInTheDocument();
    await settle();
  });

  it("Keep the copy writes the choice as shown, then offers Undo, which undoes newest first", async () => {
    const { core, card } = await copyCard();
    await userEvent.click(within(card).getByRole("button", { name: en["syncConflict.keepCopy"] }));
    await waitFor(() => {
      expect(core.syncResolved).toEqual([
        {
          vault: VAULT.id,
          request: { path: "Meeting notes.md", copy: "Meeting notes (Sam's conflicted copy 2026-12-03).md", choice: "keep_other", this_hash: "h-this", other_hash: "h-copy" },
        },
      ]);
    });
    expect(await screen.findByText(fill(en["syncConflict.keptOther"], { note: "Meeting notes" }))).toBeInTheDocument();
    // The card is gone once the core lists it no more.
    expect(await screen.findByText(en["conflict.noneTitle"])).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-sync-copy", "c-sync-note"]);
    });
    expect(await screen.findByText(en["changes.undone"])).toBeInTheDocument();
    await settle();
  });

  it("git's markers: this side and the other side with git's labels, Keep the other side, Merge", async () => {
    const core = demo("#/conflicts");
    core.data.syncConflicts = [demoSyncMarkers()];
    renderApp({ core });
    const card = await screen.findByRole("article", { name: fill(en["syncConflict.label"], { note: "Plan" }) });
    expect(within(card).getByText(en["syncConflict.fromMarkers"])).toBeInTheDocument();
    expect(within(card).getByText(fill(en["syncConflict.thisSideNamed"], { label: "HEAD" }), { selector: ".conflict__who" })).toBeInTheDocument();
    expect(within(card).getByText(fill(en["syncConflict.otherSideNamed"], { label: "laptop" }), { selector: ".conflict__who" })).toBeInTheDocument();
    expect(within(card).getByRole("button", { name: en["syncConflict.keepOther"] })).toBeInTheDocument();
    expect(within(card).queryByRole("button", { name: en["syncConflict.keepCopy"] })).toBeNull();
    expect(within(card).getByText(en["syncConflict.mergeHint"].replace(/^\{count, plural, =0 \{([^}]*)\}.*$/, "$1"))).toBeInTheDocument();
    await userEvent.click(within(card).getByRole("button", { name: en["syncConflict.merge"] }));
    await waitFor(() => {
      expect(core.syncResolved.map((r) => r.request)).toEqual([{ path: "Plan.md", copy: null, choice: "merge", this_hash: "h-plan", other_hash: "h-plan" }]);
    });
    expect(core.data.notes["Plan.md"]).toBeUndefined();
    expect(await screen.findByText(fill(en["syncConflict.merged"], { note: "Plan" }))).toBeInTheDocument();
    await settle();
  });

  it("a version that changed since is refused and said so; the card shows the versions as they are now", async () => {
    const { core, card } = await copyCard();
    // The copy changed after the card was shown.
    core.data.syncConflicts = [{ ...demoSyncCopy(), other_text: "# Meeting notes\n\n- [ ] Book the big room\n", other_hash: "h-copy2" as ContentHash }];
    await userEvent.click(within(card).getByRole("button", { name: en["syncConflict.keepThis"] }));
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
    expect(core.syncResolved).toEqual([]);
    expect(await screen.findByText(/Book the big room/, { selector: "pre" })).toBeInTheDocument();
    await settle();
  });

  it("shows on the note it is about", async () => {
    const core = demo("#/notes/Meeting%20notes.md");
    const text = "# Meeting notes\n\n- [ ] Send the agenda\n";
    core.data.notes["Meeting notes.md"] = { text, parsed: coreParse("Meeting notes.md", text), hash: "h-this" };
    core.data.syncConflicts = [demoSyncCopy(), demoSyncMarkers()];
    renderApp({ core });
    const card = await screen.findByRole("article", { name: fill(en["syncConflict.label"], { note: "Meeting notes" }) });
    // On its own note, the card doesn't link to it; another note's card isn't there.
    expect(within(card).queryByRole("link", { name: "Meeting notes" })).toBeNull();
    expect(screen.queryByRole("article", { name: fill(en["syncConflict.label"], { note: "Plan" }) })).toBeNull();
    await settle();
  });
});

describe("R-3.6.142: a choice made on the open note", () => {
  it("shows the chosen version in the editor at once (E13)", async () => {
    const core = demo("#/notes/Meeting%20notes.md");
    const text = "# Meeting notes\n\n- [ ] Send the agenda\n";
    core.data.notes["Meeting notes.md"] = { text, parsed: coreParse("Meeting notes.md", text), hash: "h-this" };
    core.data.syncConflicts = [demoSyncCopy()];
    renderApp({ core });
    const card = await screen.findByRole("article", { name: fill(en["syncConflict.label"], { note: "Meeting notes" }) });
    // The editor runs in a shadow root (R-3.6.27); its text is read from its state.
    const editor = await waitFor(
      () => {
        const dom = document.querySelector<HTMLElement>(".note__editor")?.shadowRoot?.querySelector<HTMLElement>(".cm-editor");
        const found = dom === null || dom === undefined ? null : EditorView.findFromDOM(dom);
        if (found === null) throw new Error("editor not ready");
        return found;
      },
      { timeout: 3000 },
    );
    expect(editor.state.doc.toString()).toBe(text);
    await userEvent.click(within(card).getByRole("button", { name: en["syncConflict.keepCopy"] }));
    await waitFor(() => {
      expect(editor.state.doc.toString()).toBe("# Meeting notes\n\n- [ ] Book the room\n");
    });
    await settle();
  });

  it("sends one choice: the buttons stay off until the card goes", async () => {
    const core = demo("#/conflicts");
    core.data.syncConflicts = [demoSyncCopy()];
    renderApp({ core });
    const card = await screen.findByRole("article", { name: fill(en["syncConflict.label"], { note: "Meeting notes" }) });
    const keep = within(card).getByRole("button", { name: en["syncConflict.keepThis"] });
    const merge = within(card).getByRole("button", { name: en["syncConflict.merge"] });
    // The list is read again only once the second click was made, so the card is still there.
    let release: () => void = () => undefined;
    const later = new Promise<void>((resolve) => {
      release = resolve;
    });
    const list = core.syncConflicts.bind(core);
    Object.assign(core, { syncConflicts: (scope: Parameters<typeof list>[0]) => later.then(() => list(scope)) });
    await userEvent.click(keep);
    await waitFor(() => {
      expect(core.syncResolved).toHaveLength(1);
    });
    await userEvent.click(merge);
    release();
    await waitFor(() => {
      expect(screen.queryByRole("article", { name: fill(en["syncConflict.label"], { note: "Meeting notes" }) })).toBeNull();
    });
    expect(core.syncResolved).toHaveLength(1);
    expect(screen.queryByText(en["error.notFound"])).toBeNull();
    await settle();
  });
  it("listed again with other versions after a choice (the copy rewritten since): the buttons are back", async () => {
    const core = demo("#/conflicts");
    core.data.syncConflicts = [demoSyncCopy()];
    renderApp({ core });
    const name = fill(en["syncConflict.label"], { note: "Meeting notes" });
    const card = await screen.findByRole("article", { name });
    // As the core when the tool rewrote the copy after the note was written: the choice is
    // written and the copy stays, listed against what the note now holds.
    const resolve = core.resolveSyncConflict.bind(core);
    Object.assign(core, {
      resolveSyncConflict: async (...args: Parameters<typeof resolve>) => {
        const result = await resolve(...args);
        core.data.syncConflicts = [{ ...demoSyncCopy(), this_hash: "h-note2" as ContentHash, other_hash: "h-copy3" as ContentHash }];
        return result;
      },
    });
    await userEvent.click(within(card).getByRole("button", { name: en["syncConflict.keepThis"] }));
    await waitFor(() => {
      expect(core.syncResolved).toHaveLength(1);
    });
    const again = await screen.findByRole("article", { name });
    await waitFor(() => {
      for (const label of [en["syncConflict.keepThis"], en["syncConflict.keepCopy"], en["syncConflict.merge"]]) expect(within(again).getByRole("button", { name: label })).toBeEnabled();
    });
    await settle();
  });
});

describe("R-3.6.141: the sync-tool notice", () => {
  const region = () => screen.findByRole("region", { name: fill(en["syncNotice.label"], { vault: VAULT.name }) });
  const dismiss = async (notice: HTMLElement) => {
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.dismiss"] }));
    await waitFor(() => {
      expect(screen.queryByRole("region", { name: fill(en["syncNotice.label"], { vault: VAULT.name }) })).toBeNull();
    });
  };

  it("says what Allmend did for Dropbox and how Syncthing skips the folder, with Copy and the help page", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["syncthing", "dropbox"], dropbox_excluded: true, dropbox_excluded_now: true, stignore_line: "/Notes/.allmend/local" }) };
    const platform = createFakePlatform();
    renderApp({ core, platform });
    const notice = await region();
    expect(within(notice).getByRole("heading", { name: english.t("syncNotice.title", { vault: VAULT.name, tools: "Syncthing and Dropbox", count: 2 }) })).toBeInTheDocument();
    expect(within(notice).getByText(en["syncNotice.dropboxDone"])).toBeInTheDocument();
    expect(within(notice).queryByRole("button", { name: en["syncNotice.dropboxButton"] })).toBeNull();
    expect(within(notice).getByText(en["syncNotice.syncthing"])).toBeInTheDocument();
    expect(within(notice).getByText("/Notes/.allmend/local")).toBeInTheDocument();
    expect(within(notice).getByRole("button", { name: en["connect.copy"] })).toBeInTheDocument();
    await userEvent.click(within(notice).getByRole("link", { name: en["syncNotice.help"] }));
    expect(platform.openedLinks).toEqual([SYNC_HELP_URL]);
    await settle();
  });

  it("the help page it links to is in the repository (R-3.6.144)", () => {
    const path = SYNC_HELP_URL.replace("https://github.com/chaordic-io/allmend/blob/main/", "");
    expect(existsSync(join(import.meta.dirname, "..", "..", "..", path))).toBe(true);
  });

  it("an existing folder: Dropbox is told to skip it only after the consequence is said and confirmed", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["dropbox"] }) };
    renderApp({ core });
    const notice = await region();
    expect(within(notice).getByText(en["syncNotice.dropboxAsk"])).toBeInTheDocument();
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.dropboxButton"] }));
    expect(within(notice).getByText(en["syncNotice.dropboxConfirm"])).toBeInTheDocument();
    // Cancel changes nothing.
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.cancel"] }));
    expect(core.dropboxExcluded).toEqual([]);
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.dropboxButton"] }));
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.dropboxConfirmButton"] }));
    expect(await within(notice).findByText(en["syncNotice.dropboxExcluded"])).toBeInTheDocument();
    expect(core.dropboxExcluded).toEqual([VAULT.id]);
    await settle();
  });

  it("a refused exclusion is said, and the button stays", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["dropbox"] }) };
    core.failNext("excludeFromDropbox", new CoreError("unavailable", "no attribute"));
    renderApp({ core });
    const notice = await region();
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.dropboxButton"] }));
    await userEvent.click(within(notice).getByRole("button", { name: en["syncNotice.dropboxConfirmButton"] }));
    expect(await screen.findByText(en["error.unavailable"])).toBeInTheDocument();
    expect(within(notice).getByRole("button", { name: en["syncNotice.dropboxButton"] })).toBeInTheDocument();
    await settle();
  });

  // Product owner 2026-12-11: the notice must not dissuade people from iCloud Drive and the like
  // (decision 2026-12-11-the-sync-notice-says-allmend-works-with-icloud-drive-onedriv).
  it("tools that can't skip a folder: Allmend works with them, notes and tasks unaffected; dismissed for this device", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["icloud_drive", "onedrive"], cannot_exclude: ["icloud_drive", "onedrive"] }) };
    renderApp({ core });
    const notice = await region();
    const text = english.t("syncNotice.cannotExclude", { tools: "iCloud Drive and OneDrive", count: 2 });
    expect(text).toMatch(/^Allmend works with iCloud Drive and OneDrive\. They also sync /);
    expect(text).toContain("your notes and tasks are never affected");
    expect(text).not.toMatch(/safer|copes|can’t/);
    expect(within(notice).getByText(text)).toBeInTheDocument();
    await dismiss(notice);
    expect(core.data.syncNotices).toEqual({});
    await settle();
  });

  it("another computer's state with no tool found: another app", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ foreign: { from_device: "fedcba98" } }) };
    renderApp({ core });
    const notice = await region();
    expect(within(notice).getByRole("heading", { name: fill(en["syncNotice.titleOther"], { vault: VAULT.name }) })).toBeInTheDocument();
    expect(within(notice).getByText(en["syncNotice.foreign"])).toBeInTheDocument();
    await settle();
  });

  it("R-3.6.153: git tracking .allmend/local: what is wrong, the one-time fix with Copy, the help page", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ git_untrack: "git rm -r --cached .allmend/local" }) };
    const platform = createFakePlatform();
    renderApp({ core, platform });
    const notice = await region();
    expect(within(notice).getByRole("heading", { name: english.t("syncNotice.title", { vault: VAULT.name, tools: "git", count: 1 }) })).toBeInTheDocument();
    expect(within(notice).getByText(en["syncNotice.gitTracked"])).toBeInTheDocument();
    expect(within(notice).getByText(en["syncNotice.gitCommandLabel"])).toBeInTheDocument();
    expect(within(notice).getByText("git rm -r --cached .allmend/local")).toBeInTheDocument();
    expect(within(notice).getByRole("button", { name: en["connect.copy"] })).toBeInTheDocument();
    await userEvent.click(within(notice).getByRole("link", { name: en["syncNotice.help"] }));
    expect(platform.openedLinks).toEqual([SYNC_HELP_URL]);
    // Dismissed for this device; nothing was run for the person.
    await dismiss(notice);
    expect(core.data.syncNotices).toEqual({});
    expect(core.dropboxExcluded).toEqual([]);
    await settle();
  });

  it("R-3.6.153: git is named with the other tools, and only when it tracks .allmend/local", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["dropbox"], dropbox_excluded: true, git_untrack: "git rm -r --cached .allmend/local" }) };
    renderApp({ core });
    const notice = await region();
    expect(within(notice).getByRole("heading", { name: english.t("syncNotice.title", { vault: VAULT.name, tools: "git and Dropbox", count: 2 }) })).toBeInTheDocument();
    expect(within(notice).getByText(en["syncNotice.gitTracked"])).toBeInTheDocument();
    await settle();
  });

  it("R-3.6.153: without git_untrack there is no git step", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["dropbox"], dropbox_excluded: true }) };
    renderApp({ core });
    const notice = await region();
    expect(within(notice).getByRole("heading", { name: english.t("syncNotice.title", { vault: VAULT.name, tools: "Dropbox", count: 1 }) })).toBeInTheDocument();
    expect(within(notice).queryByText(en["syncNotice.gitTracked"])).toBeNull();
    await settle();
  });

  // German used to be the case here; its new wording ("wird mit … synchronisiert") agrees with
  // nothing (decision 2026-12-11-the-sync-notice-says-allmend-works-with-icloud-drive-onedriv).
  it("the wording agrees with two tools where the language's does (fi)", async () => {
    const core = demo("#/inbox");
    core.data.syncNotices = { [VAULT.id]: demoSyncNotice({ tools: ["icloud_drive", "onedrive"], cannot_exclude: ["icloud_drive", "onedrive"] }) };
    renderApp({ core, languages: ["fi"] });
    const notice = await screen.findByRole("region", { name: finnish.t("syncNotice.label", { vault: VAULT.name }) });
    const tools = finnish.list(["iCloud Drive", "OneDrive"]);
    const title = finnish.t("syncNotice.title", { vault: VAULT.name, tools, count: 2 });
    expect(title).toContain("sovelluksilla");
    expect(within(notice).getByRole("heading", { name: title })).toBeInTheDocument();
    const cannot = finnish.t("syncNotice.cannotExclude", { tools, count: 2 });
    expect(cannot).toContain("sovellusten");
    expect(within(notice).getByText(cannot)).toBeInTheDocument();
    await settle();
  });

  it("no notice: nothing is shown", async () => {
    renderApp({ core: demo("#/inbox") });
    await screen.findByRole("heading", { level: 1 });
    expect(screen.queryByRole("region", { name: fill(en["syncNotice.label"], { vault: VAULT.name }) })).toBeNull();
    await settle();
  });
});

describe("R-3.6.143: Settings, Use Allmend's merge with git", () => {
  const ready = (extra: Partial<Extract<GitMerge, { kind: "ready" }>> = {}): GitMerge => ({
    kind: "ready",
    vault: VAULT.id,
    repository: "/home/me/Personal",
    attributes_needed: true,
    attributes_line: "*.md merge=allmend",
    config: "/home/me/Personal/.git/config",
    config_needed: true,
    config_driver: null,
    config_section: '[merge "allmend"]\n\tdriver = /home/me/.local/share/allmend/bin/allmend merge-driver %O %A %B %P',
    written: false,
    ...extra,
  });
  const title = fill(en["settings.gitMerge.title"], { vault: VAULT.name });

  /** Settings with the plan shown for a vault in a git repository: its row. */
  const showPlan = async (core: ReturnType<typeof demo>) => {
    core.data.gitMerges = { [VAULT.id]: ready() };
    renderApp({ core });
    const row = present((await screen.findByText(title)).closest("li"));
    await userEvent.click(within(row).getByRole("button", { name: en["settings.gitMerge.show"] }));
    return row;
  };

  it("not in a git repository: no row", async () => {
    renderApp({ core: demo("#/settings") });
    await screen.findByRole("heading", { name: en["settings.vaults"] });
    await settle();
    expect(screen.queryByText(title)).toBeNull();
  });

  it("shows what it writes, and writes it on the person's word", async () => {
    const core = demo("#/settings");
    const row = await showPlan(core);
    expect(within(row).getByText("*.md merge=allmend")).toBeInTheDocument();
    expect(within(row).getByText(fill(en["settings.gitMerge.config"], { path: "/home/me/Personal/.git/config" }))).toBeInTheDocument();
    expect(within(row).getByText(/merge-driver %O %A %B %P/)).toBeInTheDocument();
    await userEvent.click(within(row).getByRole("button", { name: en["settings.gitMerge.write"] }));
    expect(await within(row).findByText(en["settings.gitMerge.written"])).toBeInTheDocument();
    expect(core.data.gitMerges[VAULT.id]).toMatchObject({ attributes_needed: false, config_needed: false });
    await settle();
  });

  it("R-3.3.120: a driver that names another allmend is said, with its command, and rewritten on Write", async () => {
    const core = demo("#/settings");
    const old = "'/opt/old/allmend' merge-driver %O %A %B %P";
    core.data.gitMerges = { [VAULT.id]: ready({ attributes_needed: false, config_driver: old }) };
    renderApp({ core });
    const row = present((await screen.findByText(title)).closest("li"));
    // The old command sits inside the sentence, where the catalogue puts it, not after "this one".
    const code = within(row).getByText(old);
    expect(code.tagName).toBe("CODE");
    expect(code.parentElement).toHaveTextContent(fill(en["settings.gitMerge.staleDriver"], { driver: old }));
    expect(within(row).queryByText(en["settings.gitMerge.done"])).toBeNull();
    await userEvent.click(within(row).getByRole("button", { name: en["settings.gitMerge.show"] }));
    await userEvent.click(within(row).getByRole("button", { name: en["settings.gitMerge.write"] }));
    expect(await within(row).findByText(en["settings.gitMerge.written"])).toBeInTheDocument();
    expect(within(row).queryByText(old)).toBeNull();
    expect(core.data.gitMerges[VAULT.id]).toMatchObject({ config_needed: false, config_driver: null });
    await settle();
  });

  it("R-3.3.120: a section that names no driver is said as such, not as another copy of Allmend", async () => {
    const core = demo("#/settings");
    core.data.gitMerges = { [VAULT.id]: ready({ attributes_needed: false, config_driver: "" }) };
    renderApp({ core });
    const row = present((await screen.findByText(title)).closest("li"));
    expect(within(row).getByText(en["settings.gitMerge.noDriver"])).toBeInTheDocument();
    expect(within(row).queryByText(/another copy of Allmend/)).toBeNull();
    expect(row.querySelector("code")).toBeNull();
    await settle();
  });

  it("a failure other than no repository is shown in the row, not hidden (E9)", async () => {
    const core = demo("#/settings");
    core.data.gitMerges = { [VAULT.id]: ready() };
    core.failNext("gitMerge", new CoreError("io", "could not read .gitattributes"));
    renderApp({ core });
    const row = present((await screen.findByText(title)).closest("li"));
    expect(within(row).getByRole("alert")).toHaveTextContent(en["error.io"]);
    await settle();
  });

  it("a refused write is said, nothing is claimed written, and Write stays for a retry", async () => {
    const core = demo("#/settings");
    const row = await showPlan(core);
    core.failNext("gitMerge", new CoreError("conflict", "`.gitattributes` changed meanwhile"));
    await userEvent.click(within(row).getByRole("button", { name: en["settings.gitMerge.write"] }));
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
    expect(within(row).queryByText(en["settings.gitMerge.written"])).toBeNull();
    expect(within(row).getByRole("button", { name: en["settings.gitMerge.write"] })).toBeInTheDocument();
    expect(core.data.gitMerges[VAULT.id]).toMatchObject({ attributes_needed: true, config_needed: true });
    await settle();
  });

  it("Cancel closes the plan and writes nothing", async () => {
    const core = demo("#/settings");
    const row = await showPlan(core);
    await userEvent.click(within(row).getByRole("button", { name: en["settings.gitMerge.cancel"] }));
    expect(within(row).queryByText("*.md merge=allmend")).toBeNull();
    expect(within(row).getByRole("button", { name: en["settings.gitMerge.show"] })).toBeInTheDocument();
    expect(core.data.gitMerges[VAULT.id]).toMatchObject({ attributes_needed: true, config_needed: true });
    await settle();
  });

  it("already set up: says so; no CLI in this build: names the command", async () => {
    const core = demo("#/settings");
    core.data.gitMerges = { [VAULT.id]: ready({ attributes_needed: false, config_needed: false }) };
    const view = renderApp({ core });
    expect(await screen.findByText(en["settings.gitMerge.done"])).toBeInTheDocument();
    view.unmount();
    await settle();
    const other = demo("#/settings");
    other.data.gitMerges = { [VAULT.id]: { kind: "no_cli", repository: "/home/me/Personal" } };
    renderApp({ core: other });
    expect(await screen.findByText(fill(en["settings.gitMerge.noCli"], { command: "allmend init --git" }))).toBeInTheDocument();
    await settle();
  });
});
