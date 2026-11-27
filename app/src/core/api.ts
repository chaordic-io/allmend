import type {
  AddedAttachment,
  ApplyResult,
  AttachmentInfo,
  Backlink,
  CapturePreview,
  CaptureRequest,
  CaptureResult,
  ChangeEntry,
  Conflict,
  CoreEvent,
  FolderEntry,
  HistoryFilter,
  LinkRef,
  LinkTarget,
  NoteDocument,
  NotePath,
  NoteSummary,
  Op,
  ProjectSummary,
  SearchHit,
  SearchKind,
  Span,
  StatusChoice,
  SyncStatus,
  TaskDetail,
  TaskQuery,
  TaskQueryResult,
  TaskRef,
  VaultId,
  VaultScope,
  VaultSummary,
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
  /** Mounts the vault in a folder (desktop, mobile), creating its `.vault/` if needed. */
  openVault(folder: string): Promise<VaultSummary>;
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
   * A task list. `status` is the list's status toggle (R-3.6.45): it replaces the query's own
   * status term; without it the query's own applies (the built-in lists: open).
   */
  queryTasks(scope: VaultScope, query: TaskQuery, status?: StatusChoice): Promise<TaskQueryResult>;
  getTask(task: TaskRef): Promise<TaskDetail>;
  listProjects(scope: VaultScope): Promise<readonly ProjectSummary[]>;
  listNotes(scope: VaultScope): Promise<readonly NoteSummary[]>;
  /** Saved views: notes under `views/` (02-queries.md). */
  listViews(scope: VaultScope): Promise<readonly NoteSummary[]>;
  /** Assignee handles in use, for the capture `@` picker. */
  listAssignees(scope: VaultScope): Promise<readonly string[]>;
  readNote(vault: VaultId, path: NotePath): Promise<NoteDocument>;
  /** Notes and tasks that link to a note. */
  backlinks(vault: VaultId, path: NotePath): Promise<readonly Backlink[]>;
  /** What a link written in the note `from` points at (R-3.2.22), or null when nothing matches. */
  resolveLink(vault: VaultId, from: NotePath, link: LinkRef): Promise<LinkTarget | null>;
  /** Titles, headings and tasks matching what's typed, for `[[` autocomplete. */
  search(scope: VaultScope, text: string, kinds: readonly SearchKind[]): Promise<readonly SearchHit[]>;

  /**
   * Copies a file into the vault's attachments folder (`attachments` in config.toml), under its
   * own name made portable, ` 2`, ` 3`… when taken; a byte-identical file there is reused. The
   * note is not edited: the caller inserts `link` through its own write. Over 32 MiB is refused
   * with `invalid` (field `bytes`).
   */
  addAttachment(vault: VaultId, note: NotePath, fileName: string, bytes: Uint8Array): Promise<AddedAttachment>;
  /** The bytes of a vault file that is not a note (not `.md`, not under `.vault/`). */
  readFile(vault: VaultId, path: NotePath): Promise<Uint8Array>;
  /** The vault's files that are not notes, with the notes linking to them; with `note`, only those it links to. */
  listAttachments(vault: VaultId, note?: NotePath): Promise<readonly AttachmentInfo[]>;

  /** Applies ops atomically per file, attributed to this app as the actor. */
  applyOps(vault: VaultId, ops: readonly Op[]): Promise<ApplyResult>;
  /** Reverts one change from history, while its file hasn't moved past it. */
  undo(vault: VaultId, change: string): Promise<ApplyResult>;

  /**
   * The notes tree (06 "Notes tree"): every folder holding a note at any depth, parents before
   * children, in path order. Without `root`, `.vault/`, the projects folder, `views/` and the
   * attachments folder are left out; with `root` (a project's folder), only that subtree.
   * Notes and folders are created, renamed, moved and deleted through `applyOps`.
   */
  listFolders(vault: VaultId, root?: NotePath): Promise<readonly FolderEntry[]>;

  /** Parses capture text as it is typed, without saving (SPEC 3.7), with the locale's grammar. */
  capturePreview(text: string, ignored: readonly Span[], locale: string, vault?: VaultId): Promise<CapturePreview>;
  capture(request: CaptureRequest): Promise<CaptureResult>;

  /** The Changes feed, newest first. */
  history(scope: VaultScope, filter: HistoryFilter): Promise<readonly ChangeEntry[]>;
  /** Marks review-mode changes as reviewed. */
  acknowledge(vault: VaultId, changes: readonly string[]): Promise<void>;
  /** Open conflict callouts. */
  listConflicts(scope: VaultScope): Promise<readonly Conflict[]>;
  syncStatus(): Promise<SyncStatus>;

  /** Changes pushed by the core: file edits (also by agents and other editors), sync status. */
  subscribe(listener: (event: CoreEvent) => void): Unsubscribe;
}
