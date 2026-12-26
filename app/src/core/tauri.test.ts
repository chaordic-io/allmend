// SPDX-License-Identifier: AGPL-3.0-or-later
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CoreError } from "./errors";
import { CORE_COMMANDS, CORE_EVENT, createTauriCore } from "./tauri";
import type { ContentHash, CoreEvent, NotePath, TaskId, VaultId } from "./types";

afterEach(() => {
  clearMocks();
});

const vault = "v-1" as VaultId;
const all = { kind: "all" } as const;

/** Records what `command` is invoked with, headers included: mockIPC hands its handler no
 * options, so the headers are seen where invoke passes them on. */
function recordHeaders(command: string, seen: { payload: unknown; headers: unknown }[]): void {
  const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown, options?: { headers?: unknown }) => Promise<unknown> } }).__TAURI_INTERNALS__;
  const mocked = internals.invoke;
  internals.invoke = (cmd, args, options) => {
    if (cmd === command) seen.push({ payload: args, headers: options?.headers });
    return mocked(cmd, args, options);
  };
}

describe("the Tauri core adapter", () => {
  it("sends each CoreApi call to its command with named arguments", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, payload) => {
      calls.push([cmd, payload]);
      return [];
    });
    const core = createTauriCore();
    const ref = { vault, path: "Inbox.md" as NotePath, line: 3, id: "t-1" as TaskId };
    const ops = [{ kind: "complete", task: ref }] as const;
    await core.listVaults();
    await core.openVault("/home/me/Vault");
    await core.closeVault(vault);
    await core.listUnavailableVaults();
    await core.retryVault("/media/usb/Notes");
    await core.forgetVault("/media/usb/Notes");
    await core.folderKind("/home/me/Plain");
    await core.listRecentVaults();
    await core.openRecentVault("/home/me/Old");
    await core.clearRecentVaults();
    await core.queryTasks(all, { kind: "builtin", view: "today" });
    await core.getTask(ref);
    await core.getTaskContext(ref, { exclude: ["Venue.md"], include: ["attached"] });
    await core.listProjects(all);
    await core.listNotes(all);
    await core.listViews(all);
    await core.listAssignees(all);
    await core.listAgents(all);
    await core.setAgent(vault, "claude", { label: "Claude", color: null });
    await core.people(all);
    await core.peopleFile(vault);
    await core.defaultPersonHandle(vault, "Lee Chen");
    await core.addPerson(vault, "Lee Chen");
    await core.setPerson(vault, "lee-chen", "Lee C.");
    await core.removePerson(vault, "lee-chen");
    await core.setAsideMembersFile(vault);
    await core.registerAgent(vault, "claude", "Claude Code");
    await core.agentActivity(all);
    await core.agentReads(all, { actor: "agent:claude" });
    await core.readsEnabled(all);
    await core.setReadsEnabled(all, false);
    await core.forgetReads(all);
    await core.readNote(vault, "Inbox.md" as NotePath);
    await core.parseNote("Inbox.md" as NotePath, "# Inbox\n");
    await core.procedureCheck("P.md" as NotePath, "---\ntype: procedure\n---\n# P\n");
    await core.editProcedure("---\ntype: procedure\n---\n# P\n", 5, { kind: "section" });
    await core.editTable("| a |\n|---|\n", 1, { kind: "insert_row", at: 1 });
    await core.newTable(3, 2);
    await core.backlinks(vault, "Inbox.md" as NotePath);
    await core.graph(vault, { centre: "Inbox.md" as NotePath, depth: 2, tasks: true });
    await core.noteHealth(vault, { kind: "orphans", limit: 10, cursor: "a.md" });
    await core.stats(vault, { kind: "tasks", days: 7, project: "web" });
    await core.resolveLink(vault, "Inbox.md" as NotePath, { kind: "note", syntax: "wiki", target: "Plan" });
    await core.linkFor(vault, "Inbox.md" as NotePath, { kind: "note", path: "Plan.md" as NotePath, heading: null }, "the plan", false);
    await core.linkStates(vault, "Inbox.md" as NotePath, [{ kind: "note", syntax: "wiki", target: "Plan" }]);
    await core.linkPreview(vault, "Inbox.md" as NotePath, { kind: "task", syntax: "wiki", target: "t-1a2b" });
    await core.embed(vault, "Inbox.md" as NotePath, { kind: "embed", syntax: "wiki", target: "Plan", heading: "Goals" });
    await core.bookmarks(vault);
    await core.templates(vault);
    await core.procedures(vault);
    await core.offeredProcedures(vault, "web");
    await core.previewRun(vault, { procedure: "procedures/Onboarding.md" as NotePath, inputs: { client: "Acme" }, target: null });
    await core.templateText(vault, "templates/Meeting.md" as NotePath, "Plan.md" as NotePath);
    await core.addAttachment(vault, "Inbox.md" as NotePath, "a.png", new Uint8Array([1]));
    await core.attachToTask({ vault, path: "Inbox.md" as NotePath, line: 1, id: null }, "a.pdf", new Uint8Array([1]));
    await core.addFile(vault, "Work", "a.pdf", new Uint8Array([1]));
    await core.readFile(vault, "attachments/a.png" as NotePath);
    await core.listAttachments(vault);
    await core.fileInfo(vault, "Work/a.pdf" as NotePath);
    await core.suggest(all, "Land", ["notes"]);
    await core.search(all, { text: "land", limit: 5, locale: "de-CH" });
    await core.searchStatus(all, "de-CH");
    await core.readPdfsAgain(vault);
    await core.applyOps(vault, ops);
    await core.undo(vault, "c-1");
    await core.restore(vault, "c-1");
    await core.capturePreview("Call Bob", [{ start: 0, end: 4 }], "en-US");
    await core.titleProject({ vault, path: "Inbox.md" as NotePath, line: 2, id: null }, "Call #Bob");
    await core.captureDateOrder("en-GB");
    await core.contextText("- Ask Sam");
    await core.capture({ vault, text: "Call Bob", ignored: [], locale: "en-US" });
    await core.history(all, { limit: 5 });
    await core.historyUnreviewedCount(all);
    await core.noteVersions(vault, "Plan.md" as NotePath, 50);
    await core.readVersion(vault, "Plan.md" as NotePath, "c-1");
    await core.restoreVersion(vault, "Plan.md" as NotePath, "c-1", "h-1" as ContentHash);
    await core.deletedNotes(vault);
    await core.undoSince(vault, { since: "2026-11-25T10:00:00Z", actor: "agent:claude" }, true);
    await core.undoChanges(vault, ["c-2"], false);
    await core.acknowledge(vault, ["c-1"]);
    await core.listConflicts(all);
    await core.syncConflicts(all);
    await core.resolveSyncConflict(vault, { path: "Plan.md" as NotePath, copy: null, choice: "merge", this_hash: "h-1" as ContentHash, other_hash: "h-1" as ContentHash });
    await core.syncNotice(vault);
    await core.dismissSyncNotice(vault);
    await core.excludeFromDropbox(vault);
    await core.gitMerge(vault, true);
    await core.syncStatus();
    await core.listFolders(vault, "projects/Website" as NotePath);
    expect(calls.map(([cmd]) => cmd)).toEqual(Object.values(CORE_COMMANDS));
    const args = Object.fromEntries(calls);
    expect(args["core_open_vault"]).toEqual({ folder: "/home/me/Vault" });
    // R-3.10.47: the insights requests go as the core's request shapes.
    expect(args["core_graph"]).toEqual({ vault, request: { centre: "Inbox.md", depth: 2, tasks: true } });
    expect(args["core_note_health"]).toEqual({ vault, request: { kind: "orphans", limit: 10, cursor: "a.md" } });
    expect(args["core_stats"]).toEqual({ vault, request: { kind: "tasks", days: 7, project: "web" } });
    // R-3.10.45, R-3.10.46: the people list and its writes; an absent handle or label goes as null.
    expect(args["core_add_person"]).toEqual({ vault, name: "Lee Chen", handle: null });
    expect(args["core_set_person"]).toEqual({ vault, handle: "lee-chen", name: "Lee C." });
    expect(args["core_register_agent"]).toEqual({ vault, name: "claude", label: "Claude Code" });
    expect(args["core_retry_vault"]).toEqual({ folder: "/media/usb/Notes" });
    // R-3.6.149: the vault menu's commands, by the names the shell takes.
    expect(args["core_folder_kind"]).toEqual({ folder: "/home/me/Plain" });
    expect(args["core_open_recent_vault"]).toEqual({ folder: "/home/me/Old" });
    // R-3.6.141 to R-3.6.143: the sync tools' conflicts, the notice and git's merge, by name as the shell's commands take them.
    expect(args["core_sync_conflicts"]).toEqual({ scope: all });
    expect(args["core_resolve_sync_conflict"]).toEqual({ vault, request: { path: "Plan.md", copy: null, choice: "merge", this_hash: "h-1", other_hash: "h-1" } });
    expect(args["core_sync_notice"]).toEqual({ vault });
    expect(args["core_dismiss_sync_notice"]).toEqual({ vault });
    expect(args["core_exclude_from_dropbox"]).toEqual({ vault });
    expect(args["core_git_merge"]).toEqual({ vault, apply: true });
    // Tauri maps arguments by name to `core_restore(vault, change)` (R-3.10.32).
    expect(args["core_restore"]).toEqual({ vault, change: "c-1" });
    // R-3.10.41: a note's versions, one version, a restore with the hash as read, the deleted notes.
    expect(args["core_note_versions"]).toEqual({ vault, path: "Plan.md", limit: 50 });
    expect(args["core_read_version"]).toEqual({ vault, path: "Plan.md", change: "c-1" });
    expect(args["core_restore_version"]).toEqual({ vault, path: "Plan.md", change: "c-1", expected: "h-1" });
    expect(args["core_deleted_notes"]).toEqual({ vault, since: null });
    // R-3.10.42: a bulk undo, as a dry run, and the undo of its own changes.
    expect(args["core_undo_since"]).toEqual({ vault, request: { since: "2026-11-25T10:00:00Z", actor: "agent:claude" }, dryRun: true });
    expect(args["core_undo_changes"]).toEqual({ vault, changes: ["c-2"], dryRun: false });
    // R-3.1.65, R-3.3.3: what a vault the open creates gets goes along as `statuses` and `locale`.
    calls.length = 0;
    // R-3.6.149: whether it gets the starter templates, as the dialog's checkbox answered.
    await core.openVault("/home/me/Neu", { statuses: ["In Arbeit", "Blockiert", "Wartet"], locale: "de-DE", starters: false });
    expect(calls).toEqual([["core_open_vault", { folder: "/home/me/Neu", statuses: ["In Arbeit", "Blockiert", "Wartet"], locale: "de-DE", starters: false }]]);
    expect(args["core_file_info"]).toEqual({ vault, path: "Work/a.pdf" });
    expect(args["core_forget_vault"]).toEqual({ folder: "/media/usb/Notes" });
    expect(args["core_query_tasks"]).toEqual({ scope: all, query: { kind: "builtin", view: "today" } });
    expect(args["core_apply_ops"]).toEqual({ vault, ops });
    expect(args["core_parse_note"]).toEqual({ path: "Inbox.md", text: "# Inbox\n" });
    // R-3.10.52: the procedure check, as `core_procedure_check(path, text)`.
    expect(args["core_procedure_check"]).toEqual({ path: "P.md", text: "---\ntype: procedure\n---\n# P\n" });
    // R-3.10.53: a "/" procedure item, as `core_edit_procedure(text, line, op)`.
    expect(args["core_edit_procedure"]).toEqual({ text: "---\ntype: procedure\n---\n# P\n", line: 5, op: { kind: "section" } });
    // R-3.1.69: a table op and a new table, as `core_edit_table(text, table_line, op)` and `core_new_table(columns, rows)`.
    expect(args["core_edit_table"]).toEqual({ text: "| a |\n|---|\n", tableLine: 1, op: { kind: "insert_row", at: 1 } });
    expect(args["core_new_table"]).toEqual({ columns: 3, rows: 2 });
    expect(args["core_resolve_link"]).toEqual({ vault, from: "Inbox.md", link: { kind: "note", syntax: "wiki", target: "Plan" } });
    // The date format's order joins the preview (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    expect(args["core_capture_preview"]).toEqual({ text: "Call Bob", ignored: [{ start: 0, end: 4 }], locale: "en-US", vault: null, dateOrder: null });
    // R-3.7.15: a title edit's project, previewed by the task and the title typed.
    expect(args["core_title_project"]).toEqual({ task: { vault, path: "Inbox.md", line: 2, id: null }, title: "Call #Bob" });
    expect(args["core_capture_date_order"]).toEqual({ locale: "en-GB" });
    // R-3.6.85: "Add a note for the agent" asks the core about the text as typed.
    expect(args["core_context_text"]).toEqual({ text: "- Ask Sam" });
    expect(args["core_capture"]).toEqual({ request: { vault, text: "Call Bob", ignored: [], locale: "en-US" } });
    expect(args["core_suggest"]).toEqual({ scope: all, text: "Land", kinds: ["notes"], from: null, limit: null });
    expect(args["core_search"]).toEqual({ scope: all, request: { text: "land", limit: 5, locale: "de-CH" } });
    expect(args["core_search_status"]).toEqual({ scope: all, locale: "de-CH" });
    expect(args["core_read_pdfs_again"]).toEqual({ vault });
    // R-3.6.54: quick open asks for its first rows only.
    expect(args["core_list_notes"]).toEqual({ scope: all, limit: null });
    await core.listNotes(all, 20);
    expect(calls.at(-1)).toEqual(["core_list_notes", { scope: all, limit: 20 }]);
    expect(args["core_list_folders"]).toEqual({ vault, root: "projects/Website" });
    // R-3.10.33: an agent's change goes as given; `null` removes a key, a missing one leaves it.
    expect(args["core_list_agents"]).toEqual({ scope: all });
    expect(args["core_set_agent"]).toEqual({ vault, name: "claude", change: { label: "Claude", color: null } });
    // R-3.10.38: links are written and read in one note of one vault.
    expect(args["core_link_for"]).toEqual({ vault, from: "Inbox.md", to: { kind: "note", path: "Plan.md", heading: null }, text: "the plan", inTableCell: false });
    expect(args["core_link_states"]).toEqual({ vault, from: "Inbox.md", links: [{ kind: "note", syntax: "wiki", target: "Plan" }] });
    expect(args["core_link_preview"]).toEqual({ vault, from: "Inbox.md", link: { kind: "task", syntax: "wiki", target: "t-1a2b" } });
    // R-3.10.40: an embed is drawn from the note it is written in.
    expect(args["core_embed"]).toEqual({ vault, from: "Inbox.md", link: { kind: "embed", syntax: "wiki", target: "Plan", heading: "Goals" } });
    // R-3.3.99, R-3.10.39: bookmarks and templates are one vault's.
    expect(args["core_bookmarks"]).toEqual({ vault });
    expect(args["core_templates"]).toEqual({ vault });
    // R-3.10.43: the procedures are one vault's.
    expect(args["core_procedures"]).toEqual({ vault });
    // R-3.10.44: the offered ones, for a project by its key.
    expect(args["core_offered_procedures"]).toEqual({ vault, project: "web" });
    // R-3.10.54: the run preview takes its request whole.
    expect(args["core_preview_run"]).toEqual({ vault, request: { procedure: "procedures/Onboarding.md", inputs: { client: "Acme" }, target: null } });
    expect(args["core_template_text"]).toEqual({ vault, template: "templates/Meeting.md", into: "Plan.md" });
    // R-3.10.37, R-3.10.36: the Agents page's activity and reads, by scope.
    expect(args["core_agent_activity"]).toEqual({ scope: all });
    expect(args["core_agent_reads"]).toEqual({ scope: all, filter: { actor: "agent:claude" } });
    // R-3.10.36: the read log's switch and Forget go to every vault in scope.
    expect(args["core_reads_enabled"]).toEqual({ scope: all });
    expect(args["core_set_reads_enabled"]).toEqual({ scope: all, on: false });
    expect(args["core_forget_reads"]).toEqual({ scope: all });
    // R-3.10.34: the pack's options go as the dialog sends them (snake_case, as the core reads them).
    expect(args["core_get_task_context"]).toEqual({ task: ref, options: { exclude: ["Venue.md"], include: ["attached"] } });
  });

  it("R-3.2.24: sends the note a link is written in with the suggestion search", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, payload) => {
      calls.push([cmd, payload]);
      return [];
    });
    const scope = { kind: "vault", vault } as const;
    await createTauriCore().suggest(scope, "Launch p", ["notes", "headings"], "Launch announcement.md" as NotePath);
    expect(calls).toEqual([["core_suggest", { scope, text: "Launch p", kinds: ["notes", "headings"], from: "Launch announcement.md", limit: null }]]);
  });

  it("sends the suggestions' limit, and asks the core to count the unreviewed changes (R-3.6.23)", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, payload) => {
      calls.push([cmd, payload]);
      return cmd === "core_history_unreviewed_count" ? 3 : [];
    });
    const scope = { kind: "vault", vault } as const;
    await createTauriCore().suggest(scope, "Web", ["notes"], null, 50);
    expect(await createTauriCore().historyUnreviewedCount(all)).toBe(3);
    expect(calls).toEqual([
      ["core_suggest", { scope, text: "Web", kinds: ["notes"], from: null, limit: 50 }],
      ["core_history_unreviewed_count", { scope: all }],
    ]);
  });

  it("sends an attachment's bytes as the raw body, its other arguments as encoded headers", async () => {
    const seen: { payload: unknown; headers: unknown }[] = [];
    mockIPC((cmd) => {
      if (cmd === CORE_COMMANDS.readFile) return new Uint8Array([7, 8]).buffer;
      if (cmd === CORE_COMMANDS.addAttachment) return { path: "attachments/ä b.png", link: "![[attachments/ä b.png]]" };
      return [];
    });
    recordHeaders(CORE_COMMANDS.addAttachment, seen);
    const core = createTauriCore();
    const bytes = new Uint8Array([0, 255, 10]);
    expect(await core.addAttachment(vault, "Notes/ä.md" as NotePath, "ä b.png", bytes)).toEqual({ path: "attachments/ä b.png", link: "![[attachments/ä b.png]]" });
    expect(seen).toEqual([{ payload: bytes, headers: { "x-vault": "v-1", "x-note": "Notes%2F%C3%A4.md", "x-file-name": "%C3%A4%20b.png" } }]);
    expect(await core.readFile(vault, "attachments/a.png" as NotePath)).toEqual(new Uint8Array([7, 8]));
  });

  it("sends a file attached to a task as the raw body, the task's address and the name as encoded headers (R-3.6.39)", async () => {
    const seen: { payload: unknown; headers: unknown }[] = [];
    mockIPC((cmd) => (cmd === CORE_COMMANDS.attachToTask ? { path: "attachments/ä.pdf", link: "[[attachments/ä.pdf]]" } : []));
    recordHeaders(CORE_COMMANDS.attachToTask, seen);
    const task = { vault, path: "Notes/ä.md" as NotePath, line: 3, id: null };
    const bytes = new Uint8Array([1, 2]);
    expect(await createTauriCore().attachToTask(task, "ä.pdf", bytes)).toEqual({ path: "attachments/ä.pdf", link: "[[attachments/ä.pdf]]" });
    expect(seen).toEqual([{ payload: bytes, headers: { "x-task": encodeURIComponent(JSON.stringify(task)), "x-file-name": "%C3%A4.pdf" } }]);
  });

  it("sends a file added to a folder as the raw body, its folder and name as encoded headers (R-3.10.27)", async () => {
    const seen: { payload: unknown; headers: unknown }[] = [];
    mockIPC((cmd) => (cmd === CORE_COMMANDS.addFile ? { path: "Work/ä b.pdf", link: "![[Work/ä b.pdf]]" } : []));
    recordHeaders(CORE_COMMANDS.addFile, seen);
    const bytes = new Uint8Array([1, 0, 254]);
    expect(await createTauriCore().addFile(vault, "Work/Clients", "ä b.pdf", bytes)).toEqual({ path: "Work/ä b.pdf", link: "![[Work/ä b.pdf]]" });
    expect(seen).toEqual([{ payload: bytes, headers: { "x-vault": "v-1", "x-folder": "Work%2FClients", "x-file-name": "%C3%A4%20b.pdf" } }]);
  });

  it("sends a list's status choice and the capture preview's vault only as given (R-3.6.45, R-3.7.15)", async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, payload) => {
      calls.push([cmd, payload]);
      return [];
    });
    const core = createTauriCore();
    await core.queryTasks(all, { kind: "builtin", view: "today" }, "done");
    // R-3.6.68: the "Assigned to" choice goes along as `assign`.
    await core.queryTasks(all, { kind: "builtin", view: "inbox" }, "open", { handle: "agent:claude" });
    await core.capturePreview("Buy #Website", [], "en-US", vault);
    expect(calls).toEqual([
      [CORE_COMMANDS.queryTasks, { scope: all, query: { kind: "builtin", view: "today" }, status: "done" }],
      [CORE_COMMANDS.queryTasks, { scope: all, query: { kind: "builtin", view: "inbox" }, status: "open", assign: { handle: "agent:claude" } }],
      // The date format's order joins the preview (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
      [CORE_COMMANDS.capturePreview, { text: "Buy #Website", ignored: [], locale: "en-US", vault, dateOrder: null }],
    ]);
  });

  it("asks for one note's attachments, or the vault's (null)", async () => {
    const calls: unknown[] = [];
    mockIPC((cmd, payload) => {
      if (cmd === CORE_COMMANDS.listAttachments) calls.push(payload);
      return [];
    });
    const core = createTauriCore();
    await core.listAttachments(vault);
    await core.listAttachments(vault, "Inbox.md" as NotePath);
    expect(calls).toEqual([
      { vault, note: null },
      { vault, note: "Inbox.md" },
    ]);
  });

  it("keeps the field an invalid error names (an attachment over the limit)", async () => {
    mockIPC(() => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      throw { code: "invalid", message: "larger than 32 MiB", field: "bytes" };
    });
    await expect(createTauriCore().addAttachment(vault, "Inbox.md" as NotePath, "a.bin", new Uint8Array())).rejects.toMatchObject({ code: "invalid", field: "bytes" });
  });

  it("rejects with the shell's error code", async () => {
    mockIPC(() => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects invoke with the command's serialized error value, not an Error
      throw { code: "conflict", message: "Inbox.md changed" };
    });
    const error: unknown = await createTauriCore().openVault("/x").catch((e: unknown) => e);
    expect(error).toBeInstanceOf(CoreError);
    expect((error as CoreError).code).toBe("conflict");
  });

  it("maps a command the shell doesn't have yet to an internal error", async () => {
    mockIPC(() => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects an unknown command with a plain string
      throw "command core_list_vaults not found";
    });
    await expect(createTauriCore().listVaults()).rejects.toMatchObject({ code: "internal" });
  });

  it("delivers core events until unsubscribed", async () => {
    mockIPC(() => undefined, { shouldMockEvents: true });
    const core = createTauriCore();
    const seen = vi.fn<(event: CoreEvent) => void>();
    const stop = core.subscribe(seen);
    await vi.waitFor(async () => {
      await emit(CORE_EVENT, { kind: "syncStatus", status: { state: "synced" } });
      expect(seen).toHaveBeenCalledWith({ kind: "syncStatus", status: { state: "synced" } });
    });
    stop();
    seen.mockClear();
    await emit(CORE_EVENT, { kind: "syncStatus", status: { state: "error" } });
    expect(seen).not.toHaveBeenCalled();
  });

  it("R-3.4.35: delivers a vault's sync state with the vault and its details", async () => {
    mockIPC(() => undefined, { shouldMockEvents: true });
    const core = createTauriCore();
    const seen = vi.fn<(event: CoreEvent) => void>();
    const stop = core.subscribe(seen);
    const event: CoreEvent = {
      kind: "syncStatus",
      vault,
      status: { state: "offline", pending: 2, reason: "signedOut", server: "https://sync.example.org" },
    };
    await vi.waitFor(async () => {
      await emit(CORE_EVENT, event);
      expect(seen).toHaveBeenCalledWith(event);
    });
    // The details as the shell's SyncView sends them (sync/status.rs): the files' paths, and the last
    // round's end in milliseconds since the epoch.
    const details: CoreEvent = {
      kind: "syncStatus",
      vault,
      status: { state: "synced", server: "https://sync.example.org", skipped: ["Big.pdf"], tooLarge: ["Big.pdf"], lastSync: 7 },
    };
    await emit(CORE_EVENT, details);
    expect(seen).toHaveBeenLastCalledWith(details);
    stop();
  });
});
