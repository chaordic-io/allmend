// SPDX-License-Identifier: AGPL-3.0-or-later
import type {
  CaptureProject,
  FolderKind,
  RecentVault,
  AddedAttachment,
  TableEdit,
  TableOp,
  GraphRequest,
  HealthPage,
  HealthRequest,
  Stats,
  StatsRequest,
  Subgraph,
  AgentActivity,
  AgentChange,
  AgentReads,
  AgentSummary,
  PeopleFile,
  Person,
  ApplyResult,
  AssignChoice,
  AttachmentInfo,
  Backlink,
  Bookmarks,
  CapturePreview,
  CaptureRequest,
  CaptureResult,
  ChangeEntry,
  Conflict,
  GitMerge,
  ResolveSyncConflict,
  SyncConflict,
  SyncNotice,
  BulkUndo,
  ContextOptions,
  ContextPack,
  ContextTextCheck,
  ContentHash,
  CoreEvent,
  DateOrder,
  DeletedNote,
  Embed,
  FileInfo,
  FolderEntry,
  HistoryFilter,
  LinkPreview,
  LinkQuery,
  LinkRef,
  LinkState,
  LinkTarget,
  LinkTo,
  NewVault,
  NoteDocument,
  NotePath,
  NoteSummary,
  NoteVersions,
  Op,
  ParsedNote,
  ProcedureCheck,
  ProcedureEdit,
  ProcedureOp,
  ProjectSummary,
  ReadsFilter,
  SearchHit,
  SearchKind,
  SearchIndexStatus,
  SearchRequest,
  SearchResult,
  Span,
  StatusChoice,
  SyncSummary,
  TaskDetail,
  TaskQuery,
  TaskQueryResult,
  TaskRef,
  ProcedureSummary,
  RunPreview,
  RunPreviewRequest,
  TemplateText,
  VaultId,
  VaultScope,
  UndoSince,
  VaultSummary,
  VersionText,
} from "./types";

export type Unsubscribe = () => void;

/**
 * Everything the UI asks about vault content goes through this interface, implemented by the
 * core: natively through Tauri commands (desktop, mobile) or as WASM (web). The UI never reads or
 * writes vault markdown itself (E12). Every method rejects with a CoreError.
 *
 * The method set is TODO(core-api): the Rust index, ops, history and merge modules are being
 * built. The shapes it carries are marked CONFIRMED or TODO in ./types.ts.
 */
export interface CoreApi {
  /** The vaults this client has mounted. */
  listVaults(): Promise<readonly VaultSummary[]>;
  /**
   * Mounts the vault in a folder (desktop, mobile), creating its `.allmend/` if needed; a
   * vault created so gets `created` (R-3.1.65), without it the English default statuses.
   */
  openVault(folder: string, created?: NewVault): Promise<VaultSummary>;
  /** Unmounts a vault; its files stay where they are. */
  closeVault(vault: VaultId): Promise<void>;
  /**
   * The remembered folders (desktop) that couldn't be reached or opened at start: still
   * remembered, not open (R-3.6.33). Empty where nothing is remembered by folder (the web).
   */
  listUnavailableVaults(): Promise<readonly string[]>;
  /** Opens a remembered unavailable folder again; `notFound` while it still can't be reached. */
  retryVault(folder: string): Promise<VaultSummary>;
  /** Forgets a remembered unavailable folder (the user closed it). */
  forgetVault(folder: string): Promise<void>;
  /**
   * What opening a picked folder would do (R-3.6.149): `vault` when it is in one, `new` when the
   * plain folder would become one, which the UI asks about first. Nothing is written. Refuses
   * with `invalid` (desktop) for a folder the shell didn't get from the user (R-3.6.34) or one
   * opening would refuse; the web build answers `notFound` for a folder its picker didn't give.
   */
  folderKind(folder: string): Promise<FolderKind>;
  /** The vaults closed on this device, newest first (R-3.6.149); none on the web. */
  listRecentVaults(): Promise<readonly RecentVault[]>;
  /**
   * Opens a recent vault; `notFound` while it can't be reached (it is never made a vault).
   * `invalid` (desktop) for a folder the recent list doesn't hold; the web build, which keeps no
   * recent list, answers `notFound` for every folder.
   */
  openRecentVault(folder: string): Promise<VaultSummary>;
  /** Empties "Open recent". */
  clearRecentVaults(): Promise<void>;

  /**
   * A task list. `status` is the list's status toggle (R-3.6.45): it replaces the query's own
   * status term; without it the query's own applies (the built-in lists: open). `assign` is its
   * "Assigned to" choice (R-3.6.68): an `assign:` term ANDed with the query; without it, everyone.
   */
  queryTasks(scope: VaultScope, query: TaskQuery, status?: StatusChoice, assign?: AssignChoice): Promise<TaskQueryResult>;
  getTask(task: TaskRef): Promise<TaskDetail>;
  /**
   * The task's context pack (R-3.10.34): what an agent is handed with it, put together by fixed
   * rules over the vault: the task and the person's text as text, the rest as links with reasons.
   */
  getTaskContext(task: TaskRef, options: ContextOptions): Promise<ContextPack>;
  listProjects(scope: VaultScope): Promise<readonly ProjectSummary[]>;
  /** Each vault's notes in path order, vault after vault; with `limit`, the first that many (quick open, R-3.6.54). */
  listNotes(scope: VaultScope, limit?: number): Promise<readonly NoteSummary[]>;
  /** Saved views: notes under `views/` (02-queries.md). */
  listViews(scope: VaultScope): Promise<readonly NoteSummary[]>;
  /** Assignee handles in use, for the capture `@` picker and the lists' "Assigned to" choice (R-3.6.68). */
  listAssignees(scope: VaultScope): Promise<readonly string[]>;
  /** Every agent known in the scope's vaults with its card (R-3.10.33): one entry per vault it is known in. */
  listAgents(scope: VaultScope): Promise<readonly AgentSummary[]>;
  /** An agent's `label`, `color` or `claim` in the vault's `config.toml`, written as the app (R-3.3.88). */
  setAgent(vault: VaultId, name: string, change: AgentChange): Promise<void>;
  /** Whom a task can be assigned to in the scope's vaults (R-3.10.45): people, then agents, then handles in use only, vault after vault. */
  people(scope: VaultScope): Promise<readonly Person[]>;
  /** A vault's collaborators file for Settings → People (R-3.10.45). */
  peopleFile(vault: VaultId): Promise<PeopleFile>;
  /** The handle a collaborator named `name` would get now (R-3.10.45), shown before saving. */
  defaultPersonHandle(vault: VaultId, name: string): Promise<string>;
  /** Adds a collaborator to a local vault's `.allmend/members.json` (R-3.10.46); the handle written (from the name when none is given). */
  addPerson(vault: VaultId, name: string, handle?: string): Promise<string>;
  /** Changes a collaborator's display name (R-3.10.46); the handle stays. */
  setPerson(vault: VaultId, handle: string, name: string): Promise<void>;
  /** Removes a collaborator (R-3.10.46); their tasks keep the assignment. */
  removePerson(vault: VaultId, handle: string): Promise<void>;
  /** "Start a new list": moves a collaborators file that can't be read aside (R-3.10.46); where it went. */
  setAsideMembersFile(vault: VaultId): Promise<string>;
  /** Records a connected agent as `[agents.<name>]` in `config.toml` (R-3.10.46, R-3.6.124); whether anything was written. */
  registerAgent(vault: VaultId, name: string, label?: string): Promise<boolean>;
  /** Each agent's activity by local day in the scope's vaults (R-3.10.37): one entry per vault an agent changed. */
  agentActivity(scope: VaultScope): Promise<readonly AgentActivity[]>;
  /** What agents read through Allmend, grouped for the timeline (R-3.10.36), newest first; the web keeps none. */
  agentReads(scope: VaultScope, filter: ReadsFilter): Promise<readonly AgentReads[]>;
  /** Whether the read log is on for every vault in scope on this device (R-3.3.97, R-3.6.90); the web keeps none. */
  readsEnabled(scope: VaultScope): Promise<boolean>;
  /** Turns the read log on or off in every vault in scope on this device (R-3.6.90). */
  setReadsEnabled(scope: VaultScope, on: boolean): Promise<void>;
  /** "Forget what agents read" in every vault in scope (R-3.6.90): how many reads were forgotten. */
  forgetReads(scope: VaultScope): Promise<number>;
  readNote(vault: VaultId, path: NotePath): Promise<NoteDocument>;
  /**
   * The core's parse of text the editor holds, not yet saved (R-3.6.49): what `readNote` gives
   * for the same text. Pure: needs no open vault, reads and writes nothing.
   */
  parseNote(path: NotePath, text: string): Promise<ParsedNote>;
  /**
   * The check of a procedure being written (R-3.10.52, R-3.6.165): null for text that is no
   * procedure (no `type: procedure`), else its inputs, steps, sections, decisions and the per-note
   * problems lint reports for the same text (R-3.1.80). Pure: needs no open vault, reads and
   * writes nothing. `invalid` when `path` is not a vault path.
   */
  procedureCheck(path: NotePath, text: string): Promise<ProcedureCheck | null>;
  /**
   * One of the "/" menu's procedure items (Decision, Section, Input; R-3.10.53, R-3.6.99) on a
   * procedure the editor holds, the cursor on `line` (1-based): the replacements it makes (byte
   * spans into `text`) and the selection afterwards (byte offsets into the edited text). Pure:
   * needs no open vault. `invalid` for text that is no procedure; a line it lacks or one in its
   * frontmatter; a column outside the line; an edit that would not read back as intended (for an
   * Input, with the refusal `inputName`, reason `unwritable`; for a Decision or a Section, no
   * refusal); and a name that can be no input, with the refusal `inputName`.
   */
  editProcedure(text: string, line: number, op: ProcedureOp): Promise<ProcedureEdit>;
  /**
   * One table op on the table whose first line is `tableLine` (1-based, the parse's `Block.line`)
   * in text the editor holds (R-3.1.69, R-3.6.65): one replacement over the table's lines that
   * change, and the cell to focus. The app applies it as an editor change, saved as typing is; it
   * writes no pipes or padding itself. Pure: needs no open vault. `invalid` for no table on that
   * line, a row or column the table can't take (the header row for a row op on body rows, the
   * last column), an op that would grow the table past 1000 columns (the core's MAX_TABLE_SIZE),
   * or an edit that would not read back.
   */
  editTable(text: string, tableLine: number, op: TableOp): Promise<TableEdit>;
  /**
   * A new pipe table of `columns` × `rows`, the header row counted, every cell empty and padded,
   * with no line break after its last row (R-3.1.69, R-3.6.65): the app places it on its own
   * lines. Pure: needs no open vault. `invalid` for no columns or rows, or more than 1000 of either
   * (the core's MAX_TABLE_SIZE).
   */
  newTable(columns: number, rows: number): Promise<string>;
  /** Notes and tasks that link to a note. */
  backlinks(vault: VaultId, path: NotePath): Promise<readonly Backlink[]>;
  /** The link graph (R-3.10.47, R-3.2.37): a note's neighbourhood, or an overview clustered by folder above its bound. */
  graph(vault: VaultId, request: GraphRequest): Promise<Subgraph>;
  /** A page of a note-health list (R-3.10.47, R-3.2.36): orphans, broken links, hubs or untouched notes. */
  noteHealth(vault: VaultId, request: HealthRequest): Promise<HealthPage>;
  /** Stats from the index's counters and history's daily buckets (R-3.10.47, R-3.2.36 to R-3.2.39). */
  stats(vault: VaultId, request: StatsRequest): Promise<Stats>;
  /** What a link written in the note `from` points at (R-3.2.22), or null when nothing matches. */
  resolveLink(vault: VaultId, from: NotePath, link: LinkRef): Promise<LinkTarget | null>;
  /** The text of a link from `from` to `to`, with `text` when it adds something (none in a table cell), checked to resolve back (R-3.10.38). */
  linkFor(vault: VaultId, from: NotePath, to: LinkTo, text: string | null, inTableCell: boolean): Promise<string>;
  /** What each link written in `from` points at now, for chips (R-3.10.38): one call per parse. */
  linkStates(vault: VaultId, from: NotePath, links: readonly LinkQuery[]): Promise<readonly LinkState[]>;
  /** What a link's preview card shows (R-3.10.38), or null for a link that points nowhere. */
  linkPreview(vault: VaultId, from: NotePath, link: LinkQuery): Promise<LinkPreview | null>;
  /** What a note embed written in `from` draws (R-3.10.40): the note or its section, nested embeds resolved. */
  embed(vault: VaultId, from: NotePath, link: LinkQuery): Promise<Embed>;
  /** The vault's bookmarks, each with its line and state (R-3.3.99). */
  bookmarks(vault: VaultId): Promise<Bookmarks>;
  /** The template notes, by title (R-3.10.39). */
  templates(vault: VaultId): Promise<readonly NoteSummary[]>;
  /** The vault's procedures by title, each with its project and inputs (R-3.10.43); start one with the `start_procedure` op. */
  procedures(vault: VaultId): Promise<readonly ProcedureSummary[]>;
  /**
   * The procedures offered where a run is started (R-3.10.44, §Q4 (a)): in the project `project`
   * (its key), its own first, then the vault-wide ones; with null, only the vault-wide ones.
   */
  offeredProcedures(vault: VaultId, project: string | null): Promise<readonly ProcedureSummary[]>;
  /**
   * What starting a procedure would write (R-3.10.54, R-3.6.118): the run's title and target,
   * its steps and the procedure's sections, read without writing; refused as `start_procedure` is.
   */
  previewRun(vault: VaultId, request: RunPreviewRequest): Promise<RunPreview>;
  /** What "Insert template" puts at the cursor of the note `into` (R-3.10.39). */
  templateText(vault: VaultId, template: NotePath, into: NotePath | null): Promise<TemplateText>;
  /**
   * Titles, headings and tasks matching what's typed, for `[[` autocomplete and the capture pickers
   * (R-3.2.24): notes whose title matches first. `from`, the note a link is being written in (a
   * note of the one vault in `scope`), is left out of the notes; its headings and tasks are not.
   * `limit` keeps the first so many hits (over several vaults, of their lists one after another);
   * none, every hit.
   */
  suggest(scope: VaultScope, text: string, kinds: readonly SearchKind[], from?: NotePath | null, limit?: number): Promise<readonly SearchHit[]>;
  /**
   * Ranked full-text search (R-3.2.29): quick open (R-3.6.54) and the search page (R-3.6.55). Over
   * several vaults the hits are merged by score and cut to the limit.
   */
  search(scope: VaultScope, request: SearchRequest): Promise<SearchResult>;
  /** The search index of each vault in the scope (R-3.3.76): notes, tasks and how far its PDFs were read (R-3.2.48). */
  searchStatus(scope: VaultScope, locale: string | null): Promise<readonly SearchIndexStatus[]>;
  /** "Read PDFs again" (R-3.2.48): forgets the text read of the vault's PDFs; answers how many there are. */
  readPdfsAgain(vault: VaultId): Promise<number>;

  /**
   * Copies a file into the vault's attachments folder (`attachments` in config.toml), under its
   * own name made portable, ` 2`, ` 3`… when taken; a byte-identical file there is reused. The
   * note is not edited: the caller inserts `link` through its own write. Over 32 MiB is refused
   * with `invalid` (field `bytes`).
   */
  addAttachment(vault: VaultId, note: NotePath, fileName: string, bytes: Uint8Array): Promise<AddedAttachment>;
  /**
   * Copies a file into the attachments folder and attaches it to the task, its link in the
   * task's `Context:` list (R-3.6.39): `link` is the link written. `notFound` when no task is at
   * the address (checked before the file is copied); otherwise refused as `addAttachment` refuses
   * (over 32 MiB `invalid`, field `bytes`; a note's name, `.md`, `invalid`, field `file_name`).
   */
  attachToTask(task: TaskRef, fileName: string, bytes: Uint8Array): Promise<AddedAttachment>;
  /**
   * Writes a file into `folder` ("" the root; made when missing) under its own name made portable
   * (R-3.10.26); a name a file or note in the folder has is refused (`conflict`), never overwritten
   * or numbered. A name ending in `.md` is `invalid` (field `file_name`), and so is a name starting
   * with `.` (also field `file_name`: tell the two apart by the name, a `.md` one being a note's);
   * a hidden folder is `invalid`; over 32 MiB is `invalid` (field `bytes`).
   */
  addFile(vault: VaultId, folder: string, fileName: string, bytes: Uint8Array): Promise<AddedAttachment>;
  /** The bytes of a vault file that is not a note (not `.md`, not under `.allmend/`). */
  readFile(vault: VaultId, path: NotePath): Promise<Uint8Array>;
  /** The vault's files that are not notes, with the notes linking to them; with `note`, only those it links to. */
  listAttachments(vault: VaultId, note?: NotePath): Promise<readonly AttachmentInfo[]>;
  /** One file that is not a note, for its page (R-3.6.63): its size and the notes linking to it, by
   * title, without listing every file; `notFound` when the vault has no such file. */
  fileInfo(vault: VaultId, path: NotePath): Promise<FileInfo>;

  /** Applies ops atomically per file, attributed to this app as the actor. */
  applyOps(vault: VaultId, ops: readonly Op[]): Promise<ApplyResult>;
  /** Reverts one change from history, while its file hasn't moved past it. */
  undo(vault: VaultId, change: string): Promise<ApplyResult>;
  /**
   * Restores what an outside write overwrote (R-3.10.32): the overwritten text merged back onto
   * the note with the 3-way merge, keeping both; `merges` names any conflict callout it wrote.
   */
  restore(vault: VaultId, change: string): Promise<ApplyResult>;

  /**
   * The notes tree (06 "Notes tree", R-3.10.14): every folder holding a note or another file at any depth and
   * every empty folder (one holding no file at any depth, R-3.10.15), parents before children, in
   * path order, the root (`""`) first. Hidden folders (`.allmend/`, any name starting with `.`)
   * are never listed; without `root`, `views/` and the attachments folder are left out too, and project
   * folders are listed like any other (R-3.6.41); with `root` (a project's folder), only
   * that subtree. Each folder lists its notes and its other files (`files`, R-3.1.68). Notes,
   * folders and files are created, renamed, moved and deleted through `applyOps`; files are
   * added with `addFile`.
   */
  listFolders(vault: VaultId, root?: NotePath): Promise<readonly FolderEntry[]>;

  /**
   * Parses capture text as it is typed, without saving (SPEC 3.7), with the locale's grammar.
   * `dateOrder`: the order numeric dates are typed in, null for the locale's, as
   * `CaptureRequest.date_order` (R-3.7.12).
   */
  capturePreview(text: string, ignored: readonly Span[], locale: string, vault?: VaultId, dateOrder?: DateOrder | null): Promise<CapturePreview>;
  capture(request: CaptureRequest): Promise<CaptureResult>;
  /**
   * The project a title typed for `task` names (R-3.7.15): its first `#Name` that is not a tag
   * the task has, read as capture reads it, with whether it exists; null without one. The edit
   * asks "Create project “Name”?" for one that does not exist and saves with `edit_title`.
   */
  titleProject(task: TaskRef, title: string): Promise<CaptureProject | null>;
  /**
   * The order the capture grammar for `locale` reads numeric dates in when no `dateOrder` is sent
   * (R-3.7.12), which the date field reads typed dates in with "Follow language" (R-3.6.7). Pure:
   * needs no open vault. `invalid` for a locale with no grammar.
   */
  captureDateOrder(locale: string): Promise<DateOrder>;
  /**
   * What a text for whoever works on a task would be written as in its `Context:` list
   * (R-3.1.72): "Add a note for the agent" asks before listing it (R-3.6.85), so the UI parses no
   * markdown. Pure: needs no open vault, reads and writes nothing.
   */
  contextText(text: string): Promise<ContextTextCheck>;

  /** The Changes feed, newest first. */
  history(scope: VaultScope, filter: HistoryFilter): Promise<readonly ChangeEntry[]>;
  /** How many changes in `scope` are unreviewed (R-3.6.23), every one counted: the sidebar's Changes count. */
  historyUnreviewedCount(scope: VaultScope): Promise<number>;
  /**
   * A note's versions, newest first, as far as history keeps them (R-3.10.41): one author's
   * changes with no gap over 15 minutes are one entry. At most `limit` versions; `more` says
   * whether there are older ones. `notFound` when history has none.
   */
  noteVersions(vault: VaultId, path: NotePath, limit?: number): Promise<NoteVersions>;
  /** One version's text and parse; `notFound` for a change that is no version of this note, `unavailable` when history no longer has its text. */
  readVersion(vault: VaultId, path: NotePath, change: string): Promise<VersionText>;
  /**
   * Restores a version as a new change by this app (R-3.10.41), which undo takes back; it asks
   * nothing itself. `expected` is the note's hash as read (null: the note is deleted); a note
   * changed since is `conflict`. A deleted note whose path is taken comes back as
   * `<name> (restored YYYY-MM-DD).md` (`created`).
   */
  restoreVersion(vault: VaultId, path: NotePath, change: string, expected: ContentHash | null): Promise<ApplyResult>;
  /**
   * Undoes an actor's (or a kind's) changes since a time, newest first (R-3.10.42): what is
   * clean is undone, the rest reported in `skipped` and left as it is. `dryRun` writes nothing
   * and says what a run now would do; pass its `until` back to cover only what it showed.
   */
  undoSince(vault: VaultId, request: UndoSince, dryRun: boolean): Promise<BulkUndo>;
  /** Undoes these changes newest first, as `undoSince` does them (R-3.10.42): "Undo" after a bulk undo, with its `undo` ids. */
  undoChanges(vault: VaultId, changes: readonly string[], dryRun: boolean): Promise<BulkUndo>;
  /** The notes deleted within the retention period (or since `since`), newest first (R-3.10.41). */
  deletedNotes(vault: VaultId, since?: string): Promise<readonly DeletedNote[]>;
  /** Marks review-mode changes as reviewed. */
  acknowledge(vault: VaultId, changes: readonly string[]): Promise<void>;
  /** The open conflicts (`Session::conflicts`, R-3.6.24): conflict callouts in the notes and conflict copies of other files, by path and line; resolved with the `resolve_conflict` op. */
  listConflicts(scope: VaultScope): Promise<readonly Conflict[]>;
  /** The conflicts sync tools and git left (R-3.1.86, R-3.1.87, R-3.6.142): each tool's conflict copy of a note, each note with git's markers. None where the vault is no folder on this computer (the web). */
  syncConflicts(scope: VaultScope): Promise<readonly SyncConflict[]>;
  /** Merge, Keep this or Keep the copy (the other side), as this app (R-3.6.142); a version changed since it was shown is `conflict`. The changes are undone newest first. */
  resolveSyncConflict(vault: VaultId, request: ResolveSyncConflict): Promise<ApplyResult>;
  /** The notice about the sync tools the vault's folder is in, when this device has something new to be told (R-3.6.141); null otherwise. */
  syncNotice(vault: VaultId): Promise<SyncNotice | null>;
  /** Hides the sync notice on this device (R-3.6.141). */
  dismissSyncNotice(vault: VaultId): Promise<void>;
  /** Tells Dropbox to skip the vault's `.allmend/local` (R-3.3.118), at the person's word; `unavailable` where it can't. */
  excludeFromDropbox(vault: VaultId): Promise<void>;
  /** Shows (`apply` false) or writes what setting up Allmend's merge with git writes (R-3.6.143); `unavailable` when the vault is in no git repository; `invalid` to write it (`apply` true) when this build has no CLI to run (the `no_cli` answer). */
  gitMerge(vault: VaultId, apply: boolean): Promise<GitMerge>;
  /** The sidebar's one sync state and, in the desktop shell, every open vault's (R-3.4.35). */
  syncStatus(): Promise<SyncSummary>;

  /** Changes pushed by the core: file edits (also by agents and other editors), sync status. */
  subscribe(listener: (event: CoreEvent) => void): Unsubscribe;
}
