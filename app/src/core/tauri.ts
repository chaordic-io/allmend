// SPDX-License-Identifier: AGPL-3.0-or-later
// The CoreApi over Tauri commands (desktop and mobile shells, app/src-tauri). Each method is one
// command; the shell's commands call vault-core and hold no format logic themselves. Arguments
// are snake_case like the core's JSON. The shell registers every name in CORE_COMMANDS
// (app/src-tauri/tests/core_bridge.rs reads this file and checks each one).
import { invoke, type InvokeArgs, type InvokeOptions } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CoreApi } from "./api";
import { toCoreError } from "./errors";
import type { CoreEvent } from "./types";

/** The name of every core command, in one place. */
export const CORE_COMMANDS = {
  listVaults: "core_list_vaults",
  openVault: "core_open_vault",
  closeVault: "core_close_vault",
  listUnavailableVaults: "core_unavailable_vaults",
  retryVault: "core_retry_vault",
  forgetVault: "core_forget_vault",
  folderKind: "core_folder_kind",
  listRecentVaults: "core_recent_vaults",
  openRecentVault: "core_open_recent_vault",
  clearRecentVaults: "core_clear_recent_vaults",
  queryTasks: "core_query_tasks",
  getTask: "core_get_task",
  getTaskContext: "core_get_task_context",
  listProjects: "core_list_projects",
  listNotes: "core_list_notes",
  listViews: "core_list_views",
  listAssignees: "core_list_assignees",
  listAgents: "core_list_agents",
  setAgent: "core_set_agent",
  people: "core_people",
  peopleFile: "core_people_file",
  defaultPersonHandle: "core_default_person_handle",
  addPerson: "core_add_person",
  setPerson: "core_set_person",
  removePerson: "core_remove_person",
  setAsideMembersFile: "core_set_aside_members_file",
  registerAgent: "core_register_agent",
  agentActivity: "core_agent_activity",
  agentReads: "core_agent_reads",
  readsEnabled: "core_reads_enabled",
  setReadsEnabled: "core_set_reads_enabled",
  forgetReads: "core_forget_reads",
  readNote: "core_read_note",
  parseNote: "core_parse_note",
  procedureCheck: "core_procedure_check",
  editProcedure: "core_edit_procedure",
  editTable: "core_edit_table",
  newTable: "core_new_table",
  backlinks: "core_backlinks",
  graph: "core_graph",
  noteHealth: "core_note_health",
  stats: "core_stats",
  resolveLink: "core_resolve_link",
  linkFor: "core_link_for",
  linkStates: "core_link_states",
  linkPreview: "core_link_preview",
  embed: "core_embed",
  bookmarks: "core_bookmarks",
  templates: "core_templates",
  procedures: "core_procedures",
  offeredProcedures: "core_offered_procedures",
  previewRun: "core_preview_run",
  templateText: "core_template_text",
  addAttachment: "core_add_attachment",
  attachToTask: "core_attach_to_task",
  addFile: "core_add_file",
  readFile: "core_read_file",
  listAttachments: "core_list_attachments",
  fileInfo: "core_file_info",
  suggest: "core_suggest",
  search: "core_search",
  searchStatus: "core_search_status",
  readPdfsAgain: "core_read_pdfs_again",
  applyOps: "core_apply_ops",
  undo: "core_undo",
  restore: "core_restore",
  capturePreview: "core_capture_preview",
  titleProject: "core_title_project",
  captureDateOrder: "core_capture_date_order",
  contextText: "core_context_text",
  capture: "core_capture",
  history: "core_history",
  historyUnreviewedCount: "core_history_unreviewed_count",
  noteVersions: "core_note_versions",
  readVersion: "core_read_version",
  restoreVersion: "core_restore_version",
  deletedNotes: "core_deleted_notes",
  undoSince: "core_undo_since",
  undoChanges: "core_undo_changes",
  acknowledge: "core_acknowledge",
  listConflicts: "core_list_conflicts",
  syncConflicts: "core_sync_conflicts",
  resolveSyncConflict: "core_resolve_sync_conflict",
  syncNotice: "core_sync_notice",
  dismissSyncNotice: "core_dismiss_sync_notice",
  excludeFromDropbox: "core_exclude_from_dropbox",
  gitMerge: "core_git_merge",
  syncStatus: "core_sync_status",
  listFolders: "core_list_folders",
} as const satisfies Record<Exclude<keyof CoreApi, "subscribe">, string>;

/** The event the shell emits for every CoreEvent. */
export const CORE_EVENT = "core://event";

async function call<T>(command: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  try {
    return await invoke<T>(command, args, options);
  } catch (raw: unknown) {
    throw toCoreError(raw);
  }
}

export function createTauriCore(): CoreApi {
  const c = CORE_COMMANDS;
  return {
    listVaults: () => call(c.listVaults),
    openVault: (folder, created) => call(c.openVault, { folder, ...(created === undefined ? {} : { statuses: created.statuses, locale: created.locale, starters: created.starters }) }),
    closeVault: (vault) => call(c.closeVault, { vault }),
    listUnavailableVaults: () => call(c.listUnavailableVaults),
    retryVault: (folder) => call(c.retryVault, { folder }),
    forgetVault: (folder) => call(c.forgetVault, { folder }),
    folderKind: (folder) => call(c.folderKind, { folder }),
    listRecentVaults: () => call(c.listRecentVaults),
    openRecentVault: (folder) => call(c.openRecentVault, { folder }),
    clearRecentVaults: () => call(c.clearRecentVaults),
    // The status toggle's choice only when the list has one (R-3.6.45): the command's `status` is optional.
    queryTasks: (scope, query, status, assign) => call(c.queryTasks, { scope, query, ...(status === undefined ? {} : { status }), ...(assign === undefined ? {} : { assign }) }),
    getTask: (task) => call(c.getTask, { task }),
    getTaskContext: (task, options) => call(c.getTaskContext, { task, options }),
    listProjects: (scope) => call(c.listProjects, { scope }),
    listNotes: (scope, limit) => call(c.listNotes, { scope, limit: limit ?? null }),
    listViews: (scope) => call(c.listViews, { scope }),
    listAssignees: (scope) => call(c.listAssignees, { scope }),
    listAgents: (scope) => call(c.listAgents, { scope }),
    setAgent: (vault, name, change) => call(c.setAgent, { vault, name, change }),
    people: (scope) => call(c.people, { scope }),
    peopleFile: (vault) => call(c.peopleFile, { vault }),
    defaultPersonHandle: (vault, name) => call(c.defaultPersonHandle, { vault, name }),
    addPerson: (vault, name, handle) => call(c.addPerson, { vault, name, handle: handle ?? null }),
    setPerson: (vault, handle, name) => call(c.setPerson, { vault, handle, name }),
    removePerson: (vault, handle) => call(c.removePerson, { vault, handle }),
    setAsideMembersFile: (vault) => call(c.setAsideMembersFile, { vault }),
    registerAgent: (vault, name, label) => call(c.registerAgent, { vault, name, label: label ?? null }),
    agentActivity: (scope) => call(c.agentActivity, { scope }),
    agentReads: (scope, filter) => call(c.agentReads, { scope, filter }),
    readsEnabled: (scope) => call(c.readsEnabled, { scope }),
    setReadsEnabled: (scope, on) => call(c.setReadsEnabled, { scope, on }),
    forgetReads: (scope) => call(c.forgetReads, { scope }),
    readNote: (vault, path) => call(c.readNote, { vault, path }),
    parseNote: (path, text) => call(c.parseNote, { path, text }),
    procedureCheck: (path, text) => call(c.procedureCheck, { path, text }),
    editProcedure: (text, line, op) => call(c.editProcedure, { text, line, op }),
    editTable: (text, tableLine, op) => call(c.editTable, { text, tableLine, op }),
    newTable: (columns, rows) => call(c.newTable, { columns, rows }),
    backlinks: (vault, path) => call(c.backlinks, { vault, path }),
    graph: (vault, request) => call(c.graph, { vault, request }),
    noteHealth: (vault, request) => call(c.noteHealth, { vault, request }),
    stats: (vault, request) => call(c.stats, { vault, request }),
    resolveLink: (vault, from, link) => call(c.resolveLink, { vault, from, link }),
    linkFor: (vault, from, to, text, inTableCell) => call(c.linkFor, { vault, from, to, text, inTableCell }),
    linkStates: (vault, from, links) => call(c.linkStates, { vault, from, links }),
    linkPreview: (vault, from, link) => call(c.linkPreview, { vault, from, link }),
    embed: (vault, from, link) => call(c.embed, { vault, from, link }),
    bookmarks: (vault) => call(c.bookmarks, { vault }),
    templates: (vault) => call(c.templates, { vault }),
    procedures: (vault) => call(c.procedures, { vault }),
    offeredProcedures: (vault, project) => call(c.offeredProcedures, { vault, project }),
    previewRun: (vault, request) => call(c.previewRun, { vault, request }),
    templateText: (vault, template, into) => call(c.templateText, { vault, template, into }),
    // The file crosses as the raw request body (tauri::ipc::Request), its other arguments as
    // headers, percent-encoded so any file name survives: no base64, no JSON array of numbers.
    addAttachment: (vault, note, fileName, bytes) =>
      call(c.addAttachment, bytes, {
        headers: { "x-vault": encodeURIComponent(vault), "x-note": encodeURIComponent(note), "x-file-name": encodeURIComponent(fileName) },
      }),
    attachToTask: (task, fileName, bytes) =>
      call(c.attachToTask, bytes, {
        headers: { "x-task": encodeURIComponent(JSON.stringify(task)), "x-file-name": encodeURIComponent(fileName) },
      }),
    addFile: (vault, folder, fileName, bytes) =>
      call(c.addFile, bytes, {
        headers: { "x-vault": encodeURIComponent(vault), "x-folder": encodeURIComponent(folder), "x-file-name": encodeURIComponent(fileName) },
      }),
    // The shell answers with raw bytes (tauri::ipc::Response), which arrive as an ArrayBuffer.
    readFile: async (vault, path) => new Uint8Array(await call<ArrayBuffer>(c.readFile, { vault, path })),
    listAttachments: (vault, note) => call(c.listAttachments, { vault, note: note ?? null }),
    fileInfo: (vault, path) => call(c.fileInfo, { vault, path }),
    suggest: (scope, text, kinds, from, limit) => call(c.suggest, { scope, text, kinds, from: from ?? null, limit: limit ?? null }),
    search: (scope, request) => call(c.search, { scope, request }),
    searchStatus: (scope, locale) => call(c.searchStatus, { scope, locale }),
    readPdfsAgain: (vault) => call(c.readPdfsAgain, { vault }),
    applyOps: (vault, ops) => call(c.applyOps, { vault, ops }),
    undo: (vault, change) => call(c.undo, { vault, change }),
    restore: (vault, change) => call(c.restore, { vault, change }),
    // `vault`: whose projects a `#Name` matches (R-3.7.15); null for the first open vault's.
    // `dateOrder`: the command's `date_order` (R-3.7.12).
    capturePreview: (text, ignored, locale, vault, dateOrder) => call(c.capturePreview, { text, ignored, locale, vault: vault ?? null, dateOrder: dateOrder ?? null }),
    titleProject: (task, title) => call(c.titleProject, { task, title }),
    captureDateOrder: (locale) => call(c.captureDateOrder, { locale }),
    contextText: (text) => call(c.contextText, { text }),
    capture: (request) => call(c.capture, { request }),
    history: (scope, filter) => call(c.history, { scope, filter }),
    historyUnreviewedCount: (scope) => call(c.historyUnreviewedCount, { scope }),
    noteVersions: (vault, path, limit) => call(c.noteVersions, { vault, path, limit: limit ?? null }),
    readVersion: (vault, path, change) => call(c.readVersion, { vault, path, change }),
    restoreVersion: (vault, path, change, expected) => call(c.restoreVersion, { vault, path, change, expected }),
    deletedNotes: (vault, since) => call(c.deletedNotes, { vault, since: since ?? null }),
    undoSince: (vault, request, dryRun) => call(c.undoSince, { vault, request, dryRun }),
    undoChanges: (vault, changes, dryRun) => call(c.undoChanges, { vault, changes, dryRun }),
    acknowledge: (vault, changes) => call(c.acknowledge, { vault, changes }),
    listConflicts: (scope) => call(c.listConflicts, { scope }),
    syncConflicts: (scope) => call(c.syncConflicts, { scope }),
    resolveSyncConflict: (vault, request) => call(c.resolveSyncConflict, { vault, request }),
    syncNotice: (vault) => call(c.syncNotice, { vault }),
    dismissSyncNotice: (vault) => call(c.dismissSyncNotice, { vault }),
    excludeFromDropbox: (vault) => call(c.excludeFromDropbox, { vault }),
    gitMerge: (vault, apply) => call(c.gitMerge, { vault, apply }),
    syncStatus: () => call(c.syncStatus),
    listFolders: (vault, root) => call(c.listFolders, { vault, root: root ?? null }),
    subscribe(listener) {
      let active = true;
      const unlisten = listen<CoreEvent>(CORE_EVENT, (event) => {
        if (active) listener(event.payload);
      });
      return () => {
        active = false;
        void unlisten.then((stop) => {
          stop();
        });
      };
    },
  };
}
