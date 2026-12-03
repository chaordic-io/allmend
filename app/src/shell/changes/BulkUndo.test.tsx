// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.114: "Undo all from <actor> since <time>" in the Changes feed (docs/proposals/version-history.md
// step 4, §Q-a 4 (a)): the dry run shown first, Confirm, the report with links, the whole undo
// undone, cancelling writes nothing, and the dialog's keyboard and screen-reader behaviour.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { CoreError } from "../../core/errors";
import type {
  BulkUndo,
  ChangeEntry,
  NotePath,
  UndoSince,
  VaultId,
} from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { agentOf, VAULT } from "../../test/fakeCore";
import { renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { registerEditor } from "../editor/openEditor";
import { localMinute } from "./BulkUndoDialog";

const entry = (
  id: string,
  at: string,
  actor: string,
  path: string,
  undoable = true,
): ChangeEntry => ({
  id,
  vault: VAULT.id,
  actor: actor,
  at,
  op: "modify",
  paths: [path as NotePath],
  undoable,
  reviewed: true,
  overwrote: null,
  events: [],
});

/** Claude's sitting (three edits in two notes, one of which moved on since) after the user's edit. */
function demo(hash = "#/changes") {
  window.location.hash = hash;
  const core = createDemoCore({ conflicts: false });
  core.data.history = [
    entry("c-4", "2026-11-25T10:50:00Z", "agent:claude", "Plan.md"),
    entry("c-3", "2026-11-25T10:45:00Z", "agent:claude", "Notes.md", false),
    entry("c-2", "2026-11-25T10:42:30Z", "agent:claude", "Ideas.md"),
    entry("c-1", "2026-11-25T09:00:00Z", "user:ana", "Plan.md"),
  ];
  return core;
}

/** The demo with a second vault, Team, where Claude also edited Plan.md in the sitting. */
function withTeam() {
  const core = demo();
  const team = "v-team" as VaultId;
  core.data.vaults = [
    ...core.data.vaults,
    {
      id: team,
      name: "Team",
      location: { kind: "folder", path: "/home/me/Team" },
      week_start: "monday",
      statuses: [],
      history_days: 30,
    },
  ];
  core.data.history = [
    ...core.data.history.slice(0, 1),
    {
      ...entry("c-t", "2026-11-25T10:48:00Z", "agent:claude", "Plan.md"),
      vault: team,
    },
    ...core.data.history.slice(1),
  ];
  return { core, team };
}

const since = new Date(localMinute("2026-11-25T10:42:30Z")).toISOString();

async function openGroupDialog() {
  const button = await screen.findByRole("button", {
    name: /^Undo all changes by claude \(agent\) since /,
  });
  await userEvent.click(button);
  return {
    button,
    dialog: await screen.findByRole("dialog", {
      name: "Undo changes by claude (agent)",
    }),
  };
}

/** Opens the group's dialog, confirms its dry run of two changes, and gives back the dialog with the result shown. */
async function undoTwo() {
  const { dialog } = await openGroupDialog();
  await within(dialog).findByText(/will be undone/);
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Undo 2 changes" }),
  );
  return {
    dialog,
    result: await within(dialog).findByText("Undid 2 changes."),
  };
}

afterEach(() => {
  window.location.hash = "";
});

describe("R-3.6.114: undo all from an actor since a time", () => {
  it("shows the dry run, undoes what is clean on Confirm, reports the rest and undoes the whole", async () => {
    const { core } = renderApp({ core: demo() });
    const { button, dialog } = await openGroupDialog();
    // The time starts at the group's oldest change, to the minute, and the dry run ran with it.
    expect(within(dialog).getByLabelText(en["changes.bulk.since"])).toHaveValue(
      localMinute("2026-11-25T10:42:30Z"),
    );
    await within(dialog).findByText(
      /^2 changes in 2 files since .* will be undone\.$/,
    );
    expect(core.bulkUndos).toEqual([
      { request: { since, actor: "agent:claude" }, dryRun: true },
    ]);
    expect(
      within(dialog).getByText("1 change can’t be undone and stays as it is:"),
    ).toBeInTheDocument();
    const skipped = within(dialog).getByRole("list", {
      name: "1 change can’t be undone and stays as it is:",
    });
    expect(
      within(skipped).getByRole("link", { name: /Notes\.md/ }),
    ).toHaveAttribute("href", "#/notes/Notes.md");
    expect(
      within(skipped).getByText(en["changes.bulk.reason.movedOn"]),
    ).toBeInTheDocument();
    expect(core.undone).toEqual([]);

    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 2 changes" }),
    );
    // The run covers only what the dry run showed: its `until` goes back.
    const result = await within(dialog).findByText("Undid 2 changes.");
    expect(core.bulkUndos.at(-1)).toEqual({
      request: { since, until: "2026-11-25T23:59:59Z", actor: "agent:claude" },
      dryRun: false,
    });
    expect(core.undone).toEqual(["c-4", "c-2"]);
    // Said to screen readers, and focused.
    expect(result.closest("[role=status]")).not.toBeNull();
    expect(result).toHaveFocus();
    expect(
      within(dialog).getByText("1 change wasn’t undone:"),
    ).toBeInTheDocument();

    // "Undo": the bulk undo's own changes, undone as a whole.
    await userEvent.click(
      within(dialog).getByRole("button", { name: en["changes.bulk.revert"] }),
    );
    expect(
      await within(dialog).findByText("Put back 2 changes."),
    ).toHaveFocus();
    expect(core.bulkUndos.at(-1)).toEqual({
      changes: ["c-undo-c-4", "c-undo-c-2"],
      dryRun: false,
    });
    expect(core.undone).toEqual([]);
    expect(
      within(dialog).queryByRole("button", { name: en["changes.bulk.revert"] }),
    ).toBeNull();

    await userEvent.click(
      within(dialog).getByRole("button", { name: en["history.closeVersion"] }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(button).toHaveFocus();
    await settle();
  });

  it("writes nothing when cancelled, or closed with Escape", async () => {
    const { core } = renderApp({ core: demo() });
    let { dialog } = await openGroupDialog();
    await within(dialog).findByText(/will be undone/);
    await userEvent.click(
      within(dialog).getByRole("button", { name: en["capture.cancel"] }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    ({ dialog } = await openGroupDialog());
    await within(dialog).findByText(/will be undone/);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(core.bulkUndos.every((b) => b.dryRun)).toBe(true);
    expect(core.undone).toEqual([]);
    await settle();
  });

  it("runs the dry run again for another time, and offers nothing to confirm when nothing is left", async () => {
    const { core } = renderApp({ core: demo() });
    const { dialog } = await openGroupDialog();
    await within(dialog).findByText(/will be undone/);
    const field = within(dialog).getByLabelText(en["changes.bulk.since"]);
    // The keyboard reaches the time first: it has focus when the dialog opens.
    expect(field).toHaveFocus();
    await userEvent.clear(field);
    await userEvent.type(field, localMinute("2026-11-25T11:30:00Z"));
    await within(dialog).findByText(/^There’s nothing to undo since /);
    expect(core.bulkUndos.at(-1)?.request?.since).toBe(
      new Date(localMinute("2026-11-25T11:30:00Z")).toISOString(),
    );
    expect(within(dialog).getByRole("button", { name: "Undo" })).toBeDisabled();
    await settle();
  });

  it("saves an open editor's typed text before it undoes that note (E13)", async () => {
    const { core } = renderApp({ core: demo() });
    const order: string[] = [];
    const unregister = registerEditor(VAULT.id, "Plan.md", () => {
      order.push(
        `save, then ${String(core.bulkUndos.filter((b) => !b.dryRun).length)} runs`,
      );
      return Promise.resolve(null);
    });
    const { dialog } = await openGroupDialog();
    await within(dialog).findByText(/will be undone/);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 2 changes" }),
    );
    await within(dialog).findByText("Undid 2 changes.");
    expect(order).toEqual(["save, then 0 runs"]);
    unregister();
    await settle();
  });

  it("opens a skipped note from the report and closes the dialog", async () => {
    renderApp({ core: demo() });
    const { dialog } = await openGroupDialog();
    await userEvent.click(
      await within(dialog).findByRole("link", { name: /Notes\.md/ }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Notes.md");
    });
    await settle();
  });

  it("offers Undo all since… for the one agent the feed is filtered to, from its oldest change listed", async () => {
    const { core } = renderApp({
      core: demo("#/changes?actor=agent%3Aclaude"),
    });
    await userEvent.click(
      await screen.findByRole("button", { name: en["changes.bulk.undoSince"] }),
    );
    const dialog = await screen.findByRole("dialog", {
      name: "Undo changes by claude (agent)",
    });
    await within(dialog).findByText(/will be undone/);
    expect(core.bulkUndos[0]).toEqual({
      request: { since, actor: "agent:claude" },
      dryRun: true,
    });
    await settle();
  });

  it("offers no Undo all since… without one actor chosen", async () => {
    renderApp({ core: demo() });
    await screen.findByRole("button", { name: /^Undo all changes by claude/ });
    expect(
      screen.queryByRole("button", { name: en["changes.bulk.undoSince"] }),
    ).toBeNull();
    await settle();
  });

  it("says it is checking while another time's dry run runs, and never confirms the old one", async () => {
    const { core } = renderApp({ core: demo() });
    const { dialog } = await openGroupDialog();
    await within(dialog).findByText(
      /^2 changes in 2 files since .* will be undone\.$/,
    );
    // Dry runs from now on wait until let go.
    const undoSince = core.undoSince.bind(core);
    const held: (() => void)[] = [];
    core.undoSince = (vault, request, dryRun) =>
      dryRun
        ? new Promise<BulkUndo>((resolve, reject) => {
            held.push(() => {
              undoSince(vault, request, dryRun).then(resolve, reject);
            });
          })
        : undoSince(vault, request, dryRun);
    const field = within(dialog).getByLabelText(en["changes.bulk.since"]);
    await userEvent.clear(field);
    await userEvent.type(field, localMinute("2026-11-25T09:00:00Z"));
    // The old counts are not shown under the new time, and Confirm waits for the new dry run.
    expect(
      within(dialog).getByText(en["changes.bulk.checking"]),
    ).toBeInTheDocument();
    expect(within(dialog).queryByText(/will be undone/)).toBeNull();
    expect(
      within(dialog).getByRole("button", { name: /^Undo/ }),
    ).toBeDisabled();
    act(() => {
      for (const release of held) release();
    });
    await within(dialog).findByText(
      /^2 changes in 2 files since .* will be undone\.$/,
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 2 changes" }),
    );
    await within(dialog).findByText("Undid 2 changes.");
    // The run is for the time its dry run was for.
    expect(core.bulkUndos.at(-1)?.request?.since).toBe(
      new Date(localMinute("2026-11-25T09:00:00Z")).toISOString(),
    );
    await settle();
  });

  it("reports a dry run that fails and offers nothing to confirm", async () => {
    const core = demo();
    core.failNext(
      "undoSince",
      new CoreError("io", "the history can't be read"),
    );
    renderApp({ core });
    const { dialog } = await openGroupDialog();
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      en["error.io"],
    );
    expect(
      within(dialog).getByRole("button", { name: /^Undo/ }),
    ).toBeDisabled();
    expect(core.undone).toEqual([]);
    await settle();
  });

  it("reports a Confirm that fails and stays on the dry run, writing nothing", async () => {
    const { core } = renderApp({ core: demo() });
    const { dialog } = await openGroupDialog();
    await within(dialog).findByText(/will be undone/);
    core.failNext("undoSince", new CoreError("conflict", "changed meanwhile"));
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 2 changes" }),
    );
    expect(await screen.findByText(en["error.conflict"])).toBeInTheDocument();
    expect(core.undone).toEqual([]);
    expect(
      within(dialog).getByRole("button", { name: "Undo 2 changes" }),
    ).toBeEnabled();
    expect(within(dialog).queryByText(/^Undid/)).toBeNull();
    await settle();
  });

  it("writes nothing when an open editor's text can't be saved first, and says why (E13)", async () => {
    const { core } = renderApp({ core: demo() });
    const unregister = registerEditor(VAULT.id, "Plan.md", () =>
      Promise.resolve(new CoreError("io", "disk full")),
    );
    const { dialog } = await openGroupDialog();
    await within(dialog).findByText(/will be undone/);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 2 changes" }),
    );
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(core.bulkUndos.filter((b) => !b.dryRun)).toEqual([]);
    expect(core.undone).toEqual([]);
    unregister();
    await settle();
  });

  it("across two vaults counts each vault's files, keeps what one vault undid when the other fails, and reloads the feed", async () => {
    const { core, team } = withTeam();
    const runs: { vault: VaultId; request: UndoSince; dryRun: boolean }[] = [];
    const undoSince = core.undoSince.bind(core);
    core.undoSince = (vault, request, dryRun) => {
      runs.push({ vault, request, dryRun });
      return !dryRun && vault === team
        ? Promise.reject(
            new CoreError("io", "the Team folder can't be written"),
          )
        : undoSince(vault, request, dryRun);
    };
    let feedReads = 0;
    const history = core.history.bind(core);
    core.history = (...args) => {
      feedReads += 1;
      return history(...args);
    };
    renderApp({ core });
    const { dialog } = await openGroupDialog();
    // Plan.md in each vault is two files.
    await within(dialog).findByText(
      /^3 changes in 3 files since .* will be undone\.$/,
    );
    expect(runs.map((r) => [r.vault, r.dryRun])).toEqual([
      [VAULT.id, true],
      [team, true],
    ]);
    const reads = feedReads;
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 3 changes" }),
    );
    // The vault that succeeded is reported, with its Undo; the other's failure is said.
    await within(dialog).findByText("Undid 2 changes.");
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: en["changes.bulk.revert"] }),
    ).toBeEnabled();
    expect(core.undone).toEqual(["c-4", "c-2"]);
    // Each vault's run goes with its own dry run's until.
    expect(
      runs.filter((r) => !r.dryRun).map((r) => [r.vault, r.request.until]),
    ).toEqual([
      [VAULT.id, "2026-11-25T23:59:59Z"],
      [team, "2026-11-25T23:59:59Z"],
    ]);
    await waitFor(() => {
      expect(feedReads).toBeGreaterThan(reads);
    });
    await settle();
  });

  it("keeps Undo offered for a vault whose Undo failed, and puts back only that vault when pressed again", async () => {
    const { core, team } = withTeam();
    const undoChanges = core.undoChanges.bind(core);
    let teamFailures = 1;
    core.undoChanges = (vault, changes, dryRun) => {
      if (vault === team && teamFailures > 0) {
        teamFailures -= 1;
        return Promise.reject(
          new CoreError("io", "the Team folder can't be written"),
        );
      }
      return undoChanges(vault, changes, dryRun);
    };
    renderApp({ core });
    const { dialog } = await openGroupDialog();
    await within(dialog).findByText(
      /^3 changes in 3 files since .* will be undone\.$/,
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Undo 3 changes" }),
    );
    await within(dialog).findByText("Undid 3 changes.");
    await userEvent.click(
      within(dialog).getByRole("button", { name: en["changes.bulk.revert"] }),
    );
    // Personal's two are put back; Team's one is still undone, its failure said, and Undo offered again.
    expect(
      await within(dialog).findByText("Put back 2 changes."),
    ).toBeInTheDocument();
    expect(within(dialog).getByText("Undid 1 change.")).toBeInTheDocument();
    expect(await screen.findByText(en["error.io"])).toBeInTheDocument();
    expect(core.bulkUndos.at(-1)).toEqual({
      changes: ["c-undo-c-4", "c-undo-c-2"],
      dryRun: false,
    });
    await userEvent.click(
      within(dialog).getByRole("button", { name: en["changes.bulk.revert"] }),
    );
    expect(
      await within(dialog).findByText("Put back 1 change."),
    ).toBeInTheDocument();
    expect(core.bulkUndos.at(-1)).toEqual({
      changes: ["c-undo-c-t"],
      dryRun: false,
    });
    expect(
      within(dialog).queryByRole("button", { name: en["changes.bulk.revert"] }),
    ).toBeNull();
    await settle();
  });

  it("lists what couldn't be put back after Undo", async () => {
    const { core } = renderApp({ core: demo() });
    const { dialog } = await undoTwo();
    // One undo moved on since: it can't be taken back.
    core.data.history = [
      {
        ...entry("c-undo-c-4", "2026-11-25T11:00:00Z", "app", "Plan.md", false),
      },
      ...core.data.history,
    ];
    await userEvent.click(
      within(dialog).getByRole("button", { name: en["changes.bulk.revert"] }),
    );
    await within(dialog).findByText("Put back 1 change.");
    expect(
      within(dialog).getByText(/^1 change couldn’t be put back/),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText(en["changes.bulk.reason.movedOn"]),
    ).toBeInTheDocument();
    await settle();
  });

  it("leaves focus where it is when the vault changes after the result appeared", async () => {
    const { core } = renderApp({ core: demo() });
    const { dialog, result } = await undoTwo();
    expect(result).toHaveFocus();
    const focused = within(dialog).getByRole("button", {
      name: en["history.closeVersion"],
    });
    act(() => {
      focused.focus();
    });
    act(() => {
      core.emit({
        kind: "vaultChanged",
        vault: VAULT.id,
        paths: ["Plan.md" as NotePath],
      });
    });
    await settle();
    expect(focused).toHaveFocus();
  });

  it("names an agent by its display name in the button and the dialog (R-3.6.83)", async () => {
    const core = demo();
    core.data.agents = [agentOf("claude", { label: "Claude Code" })];
    renderApp({ core });
    await userEvent.click(
      await screen.findByRole("button", {
        name: /^Undo all changes by Claude Code \(agent\) since /,
      }),
    );
    expect(
      await screen.findByRole("dialog", {
        name: "Undo changes by Claude Code (agent)",
      }),
    ).toBeInTheDocument();
    await settle();
  });
});
