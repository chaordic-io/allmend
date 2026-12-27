// SPDX-License-Identifier: AGPL-3.0-or-later
// An in-memory CoreApi for component tests and the screenshot demo only. It holds
// already-structured data (what the real core would return); it never parses markdown (E12).
// Production code never imports it (app/src/architecture.test.ts).
import type { CoreApi } from "../core/api";
import { CoreError, type CoreRefusal } from "../core/errors";
import { addFile, applyFolderOp, listFolders } from "./fakeFolders";
import { agentKey } from "../shell/agents/agents";
import type {
  CaptureProject,
  GitMerge,
  ResolveSyncConflict,
  SyncConflict,
  SyncNotice,
  AgentActivity,
  AgentChange,
  AgentReads,
  AgentSummary,
  ApplyResult,
  PeopleFile,
  Person,
  AssignChoice,
  Backlink,
  Bookmark,
  CaptureDefaults,
  CapturePreview,
  CaptureRequest,
  BulkUndo,
  ChangeEntry,
  DeletedNote,
  SkippedChange,
  UndoneChange,
  UndoSince,
  DiffLine,
  NoteVersions,
  Conflict,
  ContentHash,
  ContextOptions,
  ContextPack,
  CoreEvent,
  DateOrder,
  FolderEntry,
  Hold,
  Embed,
  LinkPreview,
  NoteEmbed,
  LinkState,
  LinkTarget,
  NewVault,
  RecentVault,
  NotePath,
  NoteSummary,
  Op,
  ParsedNote,
  ProjectSummary,
  RankedHit,
  RuleRepeat,
  SearchHit,
  SearchKind,
  SearchIndexStatus,
  SearchRequest,
  SearchResult,
  SortKey,
  Span,
  StatusChoice,
  SyncSummary,
  TaskDetail,
  TaskId,
  TaskQuery,
  TaskRef,
  TaskRow,
  ProcedureSummary,
  RunPreview,
  RunPreviewRequest,
  TemplateText,
  VaultId,
  VaultScope,
  VaultSummary,
  HealthPage,
  Stats,
  Subgraph,
} from "../core/types";
import { coreContextText, coreDateOrder, coreEditProcedure, coreEditTable, coreNewTable, coreParse, coreProcedureCheck } from "./coreParse";

/** What the fake needs of a pack item to name it. */
export interface ContextNamed {
  readonly kind: string;
  readonly path: string;
  readonly id: string | null;
  readonly heading: string | null;
  readonly line: number | null;
}

/**
 * The names `exclude` matches an item by, as vault-core's `ContextEntry::names` gives them
 * (R-3.10.34): a task (and a text bullet) only by its id, or `path:line` without one; anything
 * else by its path, and a section also as `path#heading`. The fake's stand-in for the core's rule.
 */
export function contextNames(item: ContextNamed): string[] {
  if (item.kind === "task" || item.kind === "text") return [item.id ?? `${item.path}:${String(item.line ?? 0)}`];
  return [item.path, ...(item.heading === null ? [] : [`${item.path}#${item.heading}`])];
}

/** `item` with the `name` the core's pack gives it: the most specific of its names. */
export function withName<T extends ContextNamed>(item: T): T & { readonly name: string } {
  return { ...item, name: contextNames(item).at(-1) ?? item.path };
}

export interface FakeNote {
  text: string;
  parsed: ParsedNote;
  hash: string;
}

export interface FakeData {
  vaults: VaultSummary[];
  /** Remembered folders that couldn't be reached at start (R-3.6.33). */
  unavailable: string[];
  /** The vaults closed on this device, newest first (R-3.6.149); closing a folder vault adds it. */
  recent: RecentVault[];
  /** Picked folders that are plain folders, which opening makes vaults (R-3.6.149); any other is a vault. */
  plainFolders: string[];
  /** Task lists by query: `inbox`, `today`, `upcoming`, `project:<key>`, or a query's text. */
  tasks: Record<string, TaskRow[]>;
  /** The `sort:` keys the core answers with, by the same keys as `tasks` (none: file order). */
  sorts: Record<string, SortKey[]>;
  /** The lists whose query names a status of its own (no toggle, R-3.6.45), by the same keys. */
  statusFixed: string[];
  /** The "Add task" defaults the core answers each list with, by the same keys (§Q8). */
  defaults: Record<string, CaptureDefaults>;
  /** Query texts that fail to parse, with the core's error. */
  badQueries: Record<string, { kind: string; start: number; end: number }>;
  /** Vaults whose query fails beside the others' tasks in an "All vaults" list (R-3.6.31), by query. */
  failedIn: Record<string, { vault: VaultId; error?: { kind: string; start: number; end: number } }[]>;
  details: Record<string, TaskDetail>;
  projects: ProjectSummary[];
  notes: Record<string, FakeNote>;
  noteList: NoteSummary[];
  views: NoteSummary[];
  assignees: string[];
  /** What `listAgents` answers (R-3.10.33), the core's cards given; `setAgent` changes them. */
  agents: AgentSummary[];
  /** What `agentActivity` answers (R-3.10.37), the core's counts given. */
  activity: AgentActivity[];
  /** What `agentReads` answers (R-3.10.36), the core's groups given, newest first. */
  reads: AgentReads[];
  /** The read log on this device (R-3.3.97): on, and how many reads it holds; `forgetReads` empties it. */
  readLog: { on: boolean; reads: number };
  backlinks: Record<string, Backlink[]>;
  /** What `graph` answers (R-3.10.47) per `vault|centre` (an overview: `vault|` and its folder, then `#tag` with a tag), the core's answer given; any other is empty, a centre that is no note not found. */
  graphs: Record<string, Subgraph>;
  /** What `noteHealth` answers per `vault|kind`, the core's first page given; any other is empty. */
  health: Record<string, HealthPage>;
  /** What `stats` answers per `vault|kind`, the core's answer given; any other kind is zeros. */
  stats: Record<string, Stats>;
  /** What `linkStates` answers per link target (R-3.10.38), the core's states given; any other target is missing. */
  linkStates: Record<string, LinkState>;
  /** What `linkPreview` answers per link target; any other is none. */
  linkPreviews: Record<string, LinkPreview>;
  /** What `embed` answers per link target (`Note` or `Note#Heading`, R-3.10.40), the core's answer given (`noteEmbed` below builds one); any other is missing. */
  embeds: Record<string, Embed>;
  /** Each vault's bookmarks (R-3.3.99), as `bookmarks` answers them; `bookmark`, `unbookmark` and `move_bookmark` change them. */
  bookmarks: Record<string, Bookmark[]>;
  /** What `templates` answers (R-3.10.39). */
  templates: NoteSummary[];
  /** What `procedures` answers (R-3.10.43), per vault by its `vault`. */
  procedures: ProcedureSummary[];
  /** What `templateText` answers per template path (R-3.10.39); any other is not found. */
  templateTexts: Record<string, TemplateText>;
  /** What `resolveLink` answers, by `<vault>|<from>|<target>`: the core's resolution, given. */
  links: Record<string, LinkTarget>;
  search: SearchHit[];
  /**
   * What ranked search answers (R-3.2.29), by the request's text: the core's hits, best first,
   * given. The fake then applies only the request's kind, status, scope and limit, as the core
   * filters them; it ranks nothing and parses no query.
   */
  ranked: Record<string, RankedHit[]>;
  /** What `searchStatus` answers per vault (R-3.2.48); a vault without one has an empty index and no PDFs. */
  searchStatus: Record<string, SearchIndexStatus>;
  /** The words a ranked search reports as searched, by the request's text (default: the text split at spaces). */
  rankedWords: Record<string, string[]>;
  history: ChangeEntry[];
  /** A note's versions as `noteVersions` answers them (R-3.10.41), by path: the core's grouping, given. */
  versions: Record<string, NoteVersions>;
  /** Each version's text by change id: what `readVersion` answers and `restoreVersion` writes. */
  versionTexts: Record<string, string>;
  /** What "Compare with current" lists per change id: the core's comparison, given. */
  versionCompare: Record<string, DiffLine[]>;
  /** What `deletedNotes` answers. */
  deleted: DeletedNote[];
  conflicts: Conflict[];
  /** What `syncConflicts` answers (R-3.6.142), the core's cards given; `resolveSyncConflict` writes the choice into `notes` and takes the card away. */
  syncConflicts: SyncConflict[];
  /** What `syncNotice` answers per vault (R-3.6.141); `dismissSyncNotice` removes it. */
  syncNotices: Record<string, SyncNotice>;
  /** What `gitMerge` answers per vault (R-3.6.143); a vault without one is in no git repository (`unavailable`). */
  gitMerges: Record<string, GitMerge>;
  sync: SyncSummary;
  /** Vault files that are not notes, by path: what `readFile` answers and `addAttachment` writes. */
  files: Record<string, Uint8Array>;
  /** Which notes link to each file, by its path (what the core's index would say). */
  linkedFrom: Record<string, NotePath[]>;
  /** The notes tree, as `listFolders` answers it; the notes, folder and project ops change it (./fakeFolders.ts). */
  folders: FolderEntry[];
  /** The folders `listFolders` leaves out without a root (views/, attachments). */
  hiddenFolders: string[];
  /**
   * The context packs `getTaskContext` answers (R-3.10.34), by task (`keyOf`), the core's pack given.
   * The fake applies only `exclude` (named found items left out) and `include`; it ranks
   * nothing. A task without one gets a pack with no items.
   */
  contexts: Record<string, ContextPack>;
  /** Each local vault's collaborators in `.allmend/members.json` (R-3.1.82), as `peopleFile` lists them; `addPerson`, `setPerson` and `removePerson` change them. */
  collaborators: { vault: VaultId; handle: string; name: string | null }[];
  /** The vaults on a sync server (R-3.1.82): their people are `members`, their collaborators leftovers. */
  synced: VaultId[];
  /** A synced vault's members from the device's cache, as `people` lists them (R-3.10.45). */
  members: Person[];
  /** When each synced vault's member cache was replaced, by vault. */
  membersAsOf: Record<string, string>;
  /** Why a vault's collaborators file can't be read, by vault (R-3.1.82). */
  membersDamaged: Record<string, string>;
}

export const VAULT: VaultSummary = {
  id: "v-personal" as VaultId,
  name: "Personal",
  location: { kind: "folder", path: "/home/me/Personal" }, week_start: "monday", statuses: ["In progress", "Blocked", "Waiting"], history_days: 30, templates: "templates",
};

/** A vault summary with VAULT's defaults: `id`, `name` and a folder `/home/me/<name>`, then `extra`; one place to add a VaultSummary field. */
export function vaultSummary(id: string, name: string, extra: Partial<VaultSummary> = {}): VaultSummary {
  return { ...VAULT, id: id as VaultId, name, location: { kind: "folder", path: `/home/me/${name}` }, ...extra };
}

let line = 0;

export function task(title: string, extra: Partial<TaskRow> = {}): TaskRow {
  line += 1;
  return {
    vault: VAULT.id,
    path: "Inbox.md" as NotePath,
    line,
    id: `t-${line.toString(36)}` as TaskId,
    status: "open",
    status_name: null,
    title,
    title_marks: [],
    tags: [],
    due: null,
    due_time: null,
    due_value: null,
    start: null,
    done: null,
    done_time: null,
    priority: null,
    assignees: [],
    project: null,
    note_title: "Inbox",
    heading_path: [],
    recurring: false,
    recurrence: null,
    cancelled: null,
    cancelled_time: null,
    group: null,
    parent: null,
    depth: 0,
    progress: null,
    blocked: false,
    blocked_by: [],
    hold: null,
    blocking: false,
    description: [],
    attachments: 0,
    ...extra,
  };
}

export const refOf = (row: TaskRow): TaskRef => ({ vault: row.vault, path: row.path, line: row.line, id: row.id });
export const keyOf = (ref: TaskRef): string => `${ref.path}:${String(ref.line)}`;

/** An agent's card as the core gives it (R-3.10.33): nothing on its list, never seen, unless `extra` says so. */
export function agentOf(name: string, extra: Partial<AgentSummary> = {}): AgentSummary {
  const lists = { working: [], stale: [], waiting: [], assigned: [], ...extra };
  return {
    vault: VAULT.id,
    name,
    label: null,
    color: "teal",
    color_set: false,
    claim: "assigned",
    configured: false,
    presence: null,
    last_change: null,
    ...lists,
    counts: extra.counts ?? { working: lists.working.length, stale: lists.stale.length, waiting: lists.waiting.length, assigned: lists.assigned.length },
  };
}

export function detailOf(row: TaskRow, extra: Partial<TaskDetail> = {}): TaskDetail {
  return { task: row, description: [], subtasks: [], backlinks: [], history: [], attachments: [], notes: [], reminders: [], blocks: [], outcome: null, comments: [], answers: [], run: null, options: [], ...extra };
}

export interface FakeCore extends CoreApi {
  readonly data: FakeData;
  readonly captured: CaptureRequest[];
  readonly applied: { vault: VaultId; ops: readonly Op[] }[];
  readonly undone: string[];
  /** The changes `restore` was asked for (R-3.10.32). */
  readonly restored: string[];
  /** The versions `restoreVersion` restored (R-3.10.41), as `<path>@<change>`. */
  readonly restoredVersions: string[];
  /** Every bulk undo asked for (R-3.10.42), dry runs too, in order. */
  readonly bulkUndos: { readonly request?: UndoSince; readonly changes?: readonly string[]; readonly dryRun: boolean }[];
  readonly acknowledged: string[];
  /** Every setAgent call, in order (R-3.3.88). */
  readonly agentChanges: { vault: VaultId; name: string; change: AgentChange }[];
  /** Every registerAgent call, in order (R-3.6.124). */
  readonly registered: { vault: VaultId; name: string; label: string | undefined }[];
  readonly previews: { text: string; ignored: readonly Span[]; locale: string; vault?: VaultId; dateOrder?: DateOrder | null }[];
  /** Every ranked search, in order (R-3.6.54, R-3.6.55). */
  readonly searched: { scope: VaultScope; request: SearchRequest }[];
  /** Every suggestion search, in order, with the note it was asked from (R-3.2.24). */
  readonly suggested: { scope: VaultScope; text: string; kinds: readonly SearchKind[]; from: NotePath | null }[];
  /** Every readPdfsAgain call, in order (R-3.2.48). */
  readonly pdfCalls: { vault: VaultId; again: true }[];
  /** Every queryTasks call's query and status choice, in order. */
  readonly queried: { query: TaskQuery; status: StatusChoice | undefined; assign?: AssignChoice | undefined }[];
  /** Unavailable folders a retry still can't reach (R-3.6.33). */
  readonly unreachable: Set<string>;
  /** Every openVault call's folder and what a vault it creates gets (R-3.1.65), in order. */
  readonly opened: { folder: string; created: NewVault | undefined }[];
  /** Every attachToTask call, in order (R-3.6.39). */
  readonly taskAttached: { task: TaskRef; fileName: string; size: number }[];
  /** Every addAttachment call, in order. */
  readonly attached: { vault: VaultId; note: NotePath; fileName: string; size: number }[];
  /** Every getTaskContext call, in order (R-3.10.34). */
  readonly contextAsked: { task: TaskRef; options: ContextOptions }[];
  /** Every addFile call, in order (R-3.10.26). */
  readonly added: { vault: VaultId; folder: string; fileName: string; size: number }[];
  /** Every resolveSyncConflict call, in order (R-3.6.142). */
  readonly syncResolved: { vault: VaultId; request: ResolveSyncConflict }[];
  /** The vaults excludeFromDropbox was asked for, in order (R-3.3.118). */
  readonly dropboxExcluded: VaultId[];
  /** Every previewRun call, in order (R-3.10.54). */
  readonly runPreviews: { vault: VaultId; request: RunPreviewRequest }[];
  /** What previewRun answers; the default is the procedure's title (and the first value) with no steps. */
  runPreview: (vault: VaultId, request: RunPreviewRequest) => RunPreview | Promise<RunPreview>;
  /** What capturePreview answers; the default has the text as title and no chips. */
  preview: (text: string, ignored: readonly Span[]) => CapturePreview;
  /** Every titleProject call, in order (R-3.7.15). */
  readonly titlesPreviewed: { task: TaskRef; title: string }[];
  /** What applyOps answers. */
  result: (ops: readonly Op[]) => ApplyResult;
  /** Makes the next call of a method reject with this error. */
  failNext(method: keyof CoreApi, error: CoreError): void;
  emit(event: CoreEvent): void;
  /** Replaces a note's text and parse, as an external editor would, and tells the UI. */
  editExternally(path: string, note: { text: string; parsed: ParsedNote }): void;
}

export type FakeInit = { readonly [K in keyof FakeData]?: FakeData[K] };

export const emptyPreview = (text: string, ignored: readonly Span[] = []): CapturePreview => ({
  title: text,
  due: null,
  start: null,
  remind: [],
  every: null,
  p: null,
  assign: [],
  target: null,
  chips: [],
  ignored,
});

/** The bookmark ops on the fake's list (R-3.3.99), as the core writes them: a note or file is added
 * once at the end, by its file name; a line is removed or moved when its link is still the op's; the lines are renumbered from 3
 * (below the note's `# Bookmarks` and a blank line). */
function bookmarkOp(data: FakeData, vault: VaultId, op: Extract<Op, { kind: "bookmark" | "unbookmark" | "move_bookmark" }>): void {
  const items = [...(data.bookmarks[vault] ?? [])];
  const at = (line: number) => items.findIndex((b) => b.line === line);
  if (op.kind === "bookmark") {
    const target = op.target;
    if (target.kind !== "note" && target.kind !== "file") throw new CoreError("invalid", "only notes, headings, views and files can be bookmarked", "target");
    const name = (target.path.split("/").at(-1) ?? "").replace(/\.md$/u, "");
    const heading = target.kind === "note" ? (target.heading ?? null) : null;
    if (items.some((b) => "path" in b.state && b.state.path === target.path && (b.link.heading ?? null) === heading)) return;
    const state: LinkState = target.kind === "note" ? { kind: "note", path: target.path, title: name, heading_found: heading === null ? null : true } : { kind: "file", path: target.path, file_kind: "other" };
    items.push({ line: 0, link: { kind: heading === null ? "note" : "heading", syntax: "wiki", target: name, heading }, text: null, state });
  } else {
    const from = at(op.line);
    if (from < 0) throw new CoreError("invalid", `line ${String(op.line)} is not a bookmark`);
    const found = items[from]?.link;
    if (found !== undefined && (found.kind !== op.link.kind || found.syntax !== op.link.syntax || found.target !== op.link.target || (found.heading ?? null) !== (op.link.heading ?? null))) {
      throw new CoreError("invalid", "the bookmark on that line has another link; read the bookmarks again", "link");
    }
    const [moved] = items.splice(from, 1);
    if (op.kind === "move_bookmark" && moved !== undefined) {
      const before = op.before === null ? items.length : items.findIndex((b) => b.line === op.before);
      items.splice(before < 0 ? items.length : before, 0, moved);
    }
  }
  data.bookmarks[vault] = items.map((b, i) => ({ ...b, line: i + 3 }));
}

/** Whether a `set_repeat` op's parts make a rule, as session `rule_text` checks them (R-3.10.21). */
function isRule(repeat: RuleRepeat): boolean {
  const days = (month: number) => new Date(Date.UTC(2024, month, 0)).getUTCDate();
  const months = (every: number) => Number.isInteger(every) && every >= 1 && every <= 9999;
  switch (repeat.kind) {
    case "day":
    case "weekday":
      return true;
    case "weekdays":
      return repeat.days.length > 0;
    case "interval":
      return Number.isInteger(repeat.n) && repeat.n >= 1;
    case "month_on":
      return months(repeat.every) && Number.isInteger(repeat.day) && repeat.day >= 1 && repeat.day <= 31;
    case "month_last":
    case "month_weekday":
      return months(repeat.every);
    case "year_on":
      return Number.isInteger(repeat.month) && repeat.month >= 1 && repeat.month <= 12 && Number.isInteger(repeat.day) && repeat.day >= 1 && repeat.day <= days(repeat.month);
  }
}

/** The core's limit for one added file (R-3.1.59): 32 MiB. */
const MAX_ATTACHMENT_BYTES = 32 * 1024 * 1024;

export const okResult = (extra: Partial<ApplyResult> = {}): ApplyResult => ({ files: [], change: "c-applied", next: null, created: null, merges: [], changes: [], ...extra });

/** A task with no id (Inbox.md, line 3), and `core` set so its next write gives it `t-9z9z` (`ensure_id`). */
export function idlessTask(core: FakeCore): TaskRef {
  const at: TaskRef = { vault: VAULT.id, path: "Inbox.md" as NotePath, line: 3, id: null };
  core.result = () => ({ ...okResult(), task: { ...at, id: "t-9z9z" as TaskId } });
  return at;
}

// Like vault-core's `Grammar::for_locale`: only these grammars exist, any other locale is refused.
const GRAMMARS = ["en-us", "en-gb"];
function refuseWithoutGrammar(locale: string): void {
  if (!GRAMMARS.includes(locale.toLowerCase().replace("_", "-"))) throw new CoreError("invalid");
}

/**
 * As the core answers a status choice (R-3.6.45), by tree (R-3.2.41), the top-level task's:
 * "open" the tasks that count as open (no done or cancelled task above them) and, under a parent
 * in the list, each task that counts as closed in the tree of an open top-level task (a ticked
 * subtask, and what it closes); "done" the rest, by completion, newest first, a due-grouped list
 * grouped by completion day; "all" every task; none, the list as given. Like the core's index,
 * it reads a task's ancestors from the rows given: a row's parent, and that parent's row when
 * given.
 */
function byStatus(rows: readonly TaskRow[], status: StatusChoice | undefined): TaskRow[] {
  if (status === undefined || status === "all") return [...rows];
  const key = (vault: string, path: string, line: number) => `${vault}:${path}:${String(line)}`;
  const byKey = new Map(rows.map((r) => [key(r.vault, r.path, r.line), r]));
  const parentRow = (r: TaskRow) => (r.parent === null ? undefined : byKey.get(key(r.vault, r.path, r.parent.line)));
  // Whether a done or cancelled task is above the row (R-3.2.41).
  const closedAbove = (r: TaskRow): boolean => {
    for (let at: TaskRow | undefined = r; at !== undefined && at.parent !== null; at = parentRow(at)) {
      if (at.parent.status !== "open") return true;
    }
    return false;
  };
  // Whether the row's top-level task is open; the topmost task the rows give stands in for it.
  const rootOpen = (r: TaskRow): boolean => {
    let at = r;
    while (at.parent !== null) {
      const up = parentRow(at);
      if (up === undefined) return at.parent.status === "open";
      at = up;
    }
    return at.status === "open";
  };
  const countsOpen = (r: TaskRow) => r.status === "open" && !closedAbove(r);
  const inOpenTree = (r: TaskRow) => !countsOpen(r) && r.parent !== null && rootOpen(r);
  if (status === "open") {
    const listed = new Set(rows.filter(countsOpen).map((r) => key(r.vault, r.path, r.line)));
    // Parents first: a parent's line comes before its subtasks' in its note.
    for (const r of rows.filter(inOpenTree).sort((a, b) => a.line - b.line)) {
      if (listed.has(key(r.vault, r.path, r.parent?.line ?? 0))) listed.add(key(r.vault, r.path, r.line));
    }
    return rows.filter((r) => listed.has(key(r.vault, r.path, r.line)));
  }
  const closed = (r: TaskRow) => r.done ?? r.cancelled ?? "";
  return rows
    .filter((r) => !countsOpen(r) && !inOpenTree(r))
    .sort((a, b) => (closed(a) < closed(b) ? 1 : closed(a) > closed(b) ? -1 : 0))
    .map((r) => (r.group === "due" ? { ...r, group: "done" as const } : r));
}

/** The core's `assign:` term (R-3.2.13, R-3.10.28): handles compare ignoring case; `me` is nobody without a handle. */
function byAssignee(rows: readonly TaskRow[], assign: AssignChoice | undefined): TaskRow[] {
  if (assign === undefined) return [...rows];
  if (assign === "none") return rows.filter((r) => r.assignees.length === 0);
  if (assign === "me") return [];
  const wanted = assign.handle.toLowerCase();
  return rows.filter((r) => r.assignees.some((a) => a.toLowerCase() === wanted));
}

function queryKey(query: TaskQuery): string {
  switch (query.kind) {
    case "builtin":
      return query.view;
    case "project":
      return `project:${query.key}`;
    case "query":
      return query.text;
  }
}

/**
 * A drawn note embed as the core gives it (R-3.10.40): `text` parsed by the real core
 * (./coreParse.ts), each of its links missing unless `extra` says otherwise.
 */
export function noteEmbed(path: string, title: string, text: string, extra: Partial<NoteEmbed> = {}): Embed {
  const parsed = coreParse(path, text);
  return {
    kind: "note",
    path: path as NotePath,
    title,
    heading: null,
    line: null,
    start_line: 3,
    text,
    truncated: false,
    parsed,
    link_states: parsed.links.map((): LinkState => ({ kind: "missing" })),
    embeds: [],
    ...extra,
  };
}

export function createFakeCore(initial: FakeInit = {}): FakeCore {
  const data: FakeData = {
    vaults: [],
    unavailable: [],
    recent: [],
    plainFolders: [],
    tasks: {},
    sorts: {},
    statusFixed: [],
    defaults: {},
    badQueries: {},
    failedIn: {},
    details: {},
    projects: [],
    notes: {},
    noteList: [],
    views: [],
    assignees: [],
    agents: [],
    collaborators: [],
    synced: [],
    members: [],
    membersAsOf: {},
    membersDamaged: {},
    activity: [],
    reads: [],
    readLog: { on: true, reads: 0 },
    backlinks: {},
    graphs: {},
    health: {},
    stats: {},
    links: {},
    linkStates: {},
    linkPreviews: {},
    embeds: {},
    bookmarks: {},
    templates: [],
    procedures: [],
    templateTexts: {},
    search: [],
    ranked: {},
    searchStatus: {},
    rankedWords: {},
    history: [],
    versions: {},
    versionTexts: {},
    versionCompare: {},
    deleted: [],
    conflicts: [],
    syncConflicts: [],
    syncNotices: {},
    gitMerges: {},
    sync: { state: "local" },
    files: {},
    linkedFrom: {},
    folders: [],
    // Project folders are listed like any folder (R-3.6.41, docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).
    hiddenFolders: ["views", "attachments"],
    contexts: {},
    ...structuredClone(initial),
  };
  const failures = new Map<keyof CoreApi, CoreError>();
  const listeners = new Set<(event: CoreEvent) => void>();
  let revision = 0;
  /** Each folder-op change's file and its hash after the change: undo checks it (R-3.3.11). */
  const afters = new Map<string, { readonly path: NotePath; readonly hash: string | null }>();

  /**
   * A bulk undo as the core does it (R-3.10.42), newest first: a change undone already is
   * `already_undone`, one whose entry is no longer `undoable` `moved_on`, the rest undone (as
   * `c-undo-<id>`, and in `undone` unless a dry run). A change of a bulk undo's own (`c-undo-…`)
   * puts its target back.
   */
  function bulkUndo(vault: VaultId, ids: readonly string[], dryRun: boolean, until: string): BulkUndo {
    const entries = ids
      .map((id) => data.history.find((e) => e.id === id) ?? { id, vault, actor: "app", at: until, op: "modify" as const, paths: [] as NotePath[], undoable: true, reviewed: true, overwrote: null, events: [] })
      .sort((a, b) => b.at.localeCompare(a.at));
    const undone: UndoneChange[] = [];
    const skipped: SkippedChange[] = [];
    for (const e of entries) {
      const path = e.paths[0] ?? ("" as NotePath);
      const base = { change: e.id, actor: e.actor, at: e.at, op: e.op, path };
      if (core.undone.includes(e.id)) skipped.push({ ...base, reason: "already_undone", message: null });
      else if (!e.undoable) skipped.push({ ...base, reason: "moved_on", message: null });
      else {
        undone.push({ ...base, from: e.paths[1] ?? null, undo: dryRun ? null : `c-undo-${e.id}`, merged: false });
        if (!dryRun) {
          if (e.id.startsWith("c-undo-")) {
            const target = e.id.slice("c-undo-".length);
            const i = core.undone.indexOf(target);
            if (i >= 0) core.undone.splice(i, 1);
          } else core.undone.push(e.id);
        }
      }
    }
    return { vault, dry_run: dryRun, until, undone, skipped };
  }

  /** The tasks `capture` added, as `<vault>|<keyOf>`: there for `attachToTask` though no list holds them. */
  const capturedTasks = new Set<string>();

  /**
   * Adds a file as the core's `add_attachment` does: a note's name or more than 32 MiB refused;
   * `attachments/<name>`, ` 2`, ` 3`… before the extension when taken by other bytes, the same
   * bytes reused.
   */
  function storeAttachment(fileName: string, bytes: Uint8Array): NotePath {
    if (fileName.toLowerCase().endsWith(".md")) throw new CoreError("invalid", "notes are added as notes", "file_name");
    if (bytes.length > MAX_ATTACHMENT_BYTES) throw new CoreError("invalid", "larger than 32 MiB", "bytes");
    const dot = fileName.lastIndexOf(".");
    const [stem, ext] = dot > 0 ? [fileName.slice(0, dot), fileName.slice(dot)] : [fileName, ""];
    const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);
    let path = `attachments/${fileName}`;
    for (let n = 2; ; n += 1) {
      const taken = data.files[path];
      if (taken === undefined || same(taken, bytes)) break;
      path = `attachments/${stem} ${String(n)}${ext}`;
    }
    data.files[path] = bytes.slice();
    return path as NotePath;
  }

  function answer<T>(method: keyof CoreApi, value: () => T): Promise<T> {
    const failure = failures.get(method);
    if (failure !== undefined) {
      failures.delete(method);
      return Promise.reject(failure);
    }
    try {
      return Promise.resolve(value());
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(String(error)));
    }
  }

  /** Opens `folder` as a vault, which is then no longer unavailable, nor recent (R-3.6.149: opening a vault, by any way, takes it off). */
  function mount(folder: string): VaultSummary {
    data.unavailable = data.unavailable.filter((f) => f !== folder);
    data.recent = data.recent.filter((r) => r.path !== folder);
    const vault: VaultSummary = vaultSummary(`v-${folder}`, folder.split("/").at(-1) ?? folder, { location: { kind: "folder", path: folder } });
    data.vaults.push(vault);
    return vault;
  }

  /** The task a ref names, as the lists and details hold it (the first found), or undefined. */
  function rowAt(vault: VaultId, ref: TaskRef): TaskRow | undefined {
    const same = (row: TaskRow) => row.vault === vault && keyOf(row) === keyOf(ref);
    return Object.values(data.tasks).flat().find(same) ?? [data.details[keyOf(ref)]?.task].find((row) => row !== undefined && same(row));
  }

  /** Changes a task wherever the lists and details hold it. */
  function updateRow(vault: VaultId, ref: TaskRef, change: Partial<TaskRow>): void {
    const update = (row: TaskRow) => (row.vault === vault && keyOf(row) === keyOf(ref) ? { ...row, ...change } : row);
    for (const key of Object.keys(data.tasks)) data.tasks[key] = (data.tasks[key] ?? []).map(update);
    const detail = data.details[keyOf(ref)];
    if (detail !== undefined) data.details[keyOf(ref)] = { ...detail, task: update(detail.task) };
  }

  /**
   * As session::write `apply_claim_op` for a person (R-3.10.30): "Take this" is refused with the
   * core's reason when someone holds the task, or it is closed, blocked or has another status
   * (unless `force`); it sets the claim status (the vault's first). "Release claim" clears it.
   */
  function claimOp(vault: VaultId, op: Extract<Op, { kind: "claim_task" | "release_claim" }>): void {
    const row = rowAt(vault, op.task);
    if (row === undefined) throw new CoreError("notFound");
    if (op.kind === "release_claim") {
      if (row.hold !== null) updateRow(vault, op.task, { hold: null, status_name: null });
      return;
    }
    const claimStatus = data.vaults.find((v) => v.id === vault)?.statuses[0] ?? VAULT.statuses[0] ?? null;
    const refuse = (reason: Extract<CoreRefusal, { kind: "claimRefused" }>["reason"]) => new CoreError("conflict", reason.reason, undefined, { kind: "claimRefused", reason });
    if (row.hold !== null) {
      if (row.hold.by.length === 0) return; // The person holds it already: nothing is written.
      throw refuse({ reason: "held", hold: row.hold });
    }
    if (op.force !== true) {
      if (row.status === "done" || row.status === "cancelled") throw refuse({ reason: row.status });
      if (row.blocked) throw refuse({ reason: "blocked" });
      if (row.status_name !== null && row.status_name !== claimStatus) throw refuse({ reason: "has_status", status: row.status_name });
    }
    const hold: Hold = { by: [], instance: null, since: new Date().toISOString(), stale: false };
    updateRow(vault, op.task, { status: "open", status_name: claimStatus, hold });
  }

  const core: FakeCore = {
    data,
    unreachable: new Set(),
    opened: [],
    captured: [],
    applied: [],
    undone: [],
    restored: [],
    restoredVersions: [],
    bulkUndos: [],
    acknowledged: [],
    agentChanges: [],
    registered: [],
    previews: [],
    queried: [],
    searched: [],
    suggested: [],
    pdfCalls: [],
    attached: [],
    taskAttached: [],
    added: [],
    contextAsked: [],
    syncResolved: [],
    dropboxExcluded: [],
    runPreviews: [],
    // As the core titles a run (R-3.1.78): the procedure's title, then the first value given.
    runPreview: (_vault, request) => {
      const title = data.procedures.find((p) => p.path === request.procedure)?.title ?? request.procedure;
      const first = Object.values(request.inputs).find((v) => v !== "");
      return { title: first === undefined ? title : `${title}: ${first}`, target: request.target ?? { kind: "inbox" }, steps: [], sections: [] };
    },
    preview: (text, ignored) => emptyPreview(text, ignored),
    titlesPreviewed: [],
    result: () => okResult(),
    failNext: (method, error) => failures.set(method, error),
    emit: (event) => {
      for (const listener of listeners) listener(event);
    },
    editExternally(path, note) {
      revision += 1;
      data.notes[path] = { ...note, hash: `h-ext-${String(revision)}` };
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: [path as NotePath] });
    },
    listVaults: () => answer("listVaults", () => data.vaults),
    openVault: (folder, created) =>
      answer("openVault", () => {
        core.opened.push({ folder, created });
        // As the shell does (R-3.6.33): a remembered unavailable folder opens as "Try again"
        // would, never while it can't be reached, and is then no longer unavailable.
        if (core.unreachable.has(folder) && data.unavailable.includes(folder)) {
          throw new CoreError("notFound", `${folder} can't be reached`);
        }
        return mount(folder);
      }),
    closeVault: (vault) =>
      answer("closeVault", () => {
        // As the shell does (R-3.6.149): a closed folder heads "Open recent".
        const closing = data.vaults.find((v) => v.id === vault);
        if (closing?.location.kind === "folder") {
          const path = closing.location.path;
          data.recent = [{ path, name: closing.name, closed: Date.now(), reachable: true }, ...data.recent.filter((r) => r.path !== path)].slice(0, 10);
        }
        data.vaults = data.vaults.filter((v) => v.id !== vault);
      }),
    folderKind: (folder) => answer("folderKind", () => (data.plainFolders.includes(folder) ? "new" : "vault")),
    listRecentVaults: () => answer("listRecentVaults", () => [...data.recent]),
    openRecentVault: (folder) =>
      answer("openRecentVault", () => {
        const recent = data.recent.find((r) => r.path === folder);
        if (recent === undefined) throw new CoreError("invalid", `${folder} is not a recent vault`);
        if (!recent.reachable) throw new CoreError("notFound", `${folder} can't be reached`);
        data.recent = data.recent.filter((r) => r.path !== folder);
        return mount(folder);
      }),
    clearRecentVaults: () =>
      answer("clearRecentVaults", () => {
        data.recent = [];
      }),
    listUnavailableVaults: () => answer("listUnavailableVaults", () => [...data.unavailable]),
    retryVault: (folder) =>
      answer("retryVault", () => {
        if (!data.unavailable.includes(folder)) throw new CoreError("invalid");
        if (core.unreachable.has(folder)) throw new CoreError("notFound", `${folder} can't be reached`);
        return mount(folder);
      }),
    forgetVault: (folder) =>
      answer("forgetVault", () => {
        if (!data.unavailable.includes(folder)) throw new CoreError("notFound");
        data.unavailable = data.unavailable.filter((f) => f !== folder);
      }),
    queryTasks: (scope, query, status, assign) =>
      answer("queryTasks", () => {
        core.queried.push({ query, status, ...(assign === undefined ? {} : { assign }) });
        const key = queryKey(query);
        const error = data.badQueries[key];
        // As the core answers a query that doesn't parse: no tasks, no status choice, no defaults.
        if (error !== undefined) return { ok: false, error, status_fixed: false, defaults: null };
        const fixed = data.statusFixed.includes(key);
        const all = byAssignee(fixed ? (data.tasks[key] ?? []) : byStatus(data.tasks[key] ?? [], status), assign);
        const inScope = scope.kind === "all" ? all : all.filter((t) => t.vault === scope.vault);
        // As the core: at most `limit` per vault, the first in order (R-3.6.69).
        const tasks = query.kind === "query" && query.limit !== undefined ? inScope.slice(0, query.limit) : inScope;
        const sort = data.sorts[key];
        const failed = data.failedIn[key];
        const defaults = data.defaults[key];
        return {
          ok: true,
          status_fixed: fixed,
          defaults: defaults ?? null,
          tasks,
          ...(sort === undefined ? {} : { sort }),
          ...(failed === undefined ? {} : { failed }),
        };
      }),
    getTask: (ref) =>
      answer("getTask", () => {
        const detail = data.details[keyOf(ref)];
        if (detail === undefined) throw new CoreError("notFound");
        return detail;
      }),
    getTaskContext: (ref, options) =>
      answer("getTaskContext", (): ContextPack => {
        core.contextAsked.push({ task: ref, options });
        const pack = data.contexts[keyOf(ref)];
        if (pack === undefined) {
          const row = rowAt(ref.vault, ref);
          if (row === undefined) throw new CoreError("notFound");
          return { task: { id: row.id, path: row.path, line: row.line, title: row.title }, items: [] };
        }
        // As the core: `exclude` leaves out found items only; `include` keeps the tiers named.
        const named = (item: ContextNamed) => contextNames(item).some((n) => options.exclude?.includes(n) === true);
        const items = pack.items.filter(
          (i) => (i.tier === "task" || options.include === undefined || options.include.includes(i.tier)) && (i.tier === "task" || i.tier === "attached" || !named(i)),
        );
        return { ...pack, items };
      }),
    // As the core: the scope's vaults' projects.
    listProjects: (scope) => answer("listProjects", () => data.projects.filter((p) => scope.kind === "all" || p.vault === scope.vault)),
    listNotes: (_scope, limit) => answer("listNotes", () => (limit === undefined ? data.noteList : data.noteList.slice(0, limit))),
    // As the core: the scope's vaults' views.
    listViews: (scope) => answer("listViews", () => data.views.filter((v) => scope.kind === "all" || v.vault === scope.vault)),
    listFolders: (vault, root) => answer("listFolders", () => listFolders(data, vault, root)),
    listAssignees: () => answer("listAssignees", () => data.assignees),
    listAgents: (scope) => answer("listAgents", () => data.agents.filter((a) => scope.kind === "all" || a.vault === scope.vault)),
    agentActivity: (scope) => answer("agentActivity", () => data.activity.filter((a) => scope.kind === "all" || a.vault === scope.vault)),
    // As the core filters (R-3.10.36): the scope's vaults, an agent in any letter case, and each
    // read since a time (a group left with none is dropped).
    agentReads: (scope, filter) =>
      answer("agentReads", () =>
        data.reads.flatMap((g) => {
          if (scope.kind !== "all" && g.vault !== scope.vault) return [];
          if (filter.actor !== undefined && g.actor.toLowerCase() !== filter.actor.toLowerCase()) return [];
          const since = filter.since;
          const reads = since === undefined ? g.reads : g.reads.filter((r) => Date.parse(r.time) >= Date.parse(since));
          return reads.length === 0 ? [] : [{ ...g, reads }];
        }),
      ),
    readsEnabled: () => answer("readsEnabled", () => data.readLog.on),
    setReadsEnabled: (_scope, on) =>
      answer("setReadsEnabled", () => {
        data.readLog = { ...data.readLog, on };
      }),
    forgetReads: () =>
      answer("forgetReads", () => {
        const forgotten = data.readLog.reads;
        data.readLog = { ...data.readLog, reads: 0 };
        return forgotten;
      }),
    people: (scope) => answer("people", () => fakePeople(data, scope)),
    peopleFile: (vault) =>
      answer("peopleFile", (): PeopleFile => {
        const damaged = data.membersDamaged[vault];
        const open = openCounts(data);
        return {
          vault,
          synced: data.synced.includes(vault),
          collaborators:
            damaged === undefined
              ? data.collaborators
                  .filter((c) => c.vault === vault)
                  .map((c) => ({ handle: c.handle, name: c.name, open_tasks: open.get(c.handle) ?? 0 }))
                  .sort((a, b) => (a.handle < b.handle ? -1 : 1))
              : [],
          damaged: damaged ?? null,
          skipped: [],
          members_as_of: data.membersAsOf[vault] ?? null,
        };
      }),
    // As the core's default handle (R-3.1.83) for the names tests use: lower case, accents
    // and other characters reduced, `-2` while taken.
    defaultPersonHandle: (vault, name) => answer("defaultPersonHandle", () => fakeHandle(data, vault, name)),
    addPerson: (vault, name, handle) =>
      answer("addPerson", () => {
        refuseMembers(data, vault);
        const written = handle ?? fakeHandle(data, vault, name);
        if (data.collaborators.some((c) => c.vault === vault && c.handle === written)) throw new CoreError("invalid", "taken", "handle");
        data.collaborators.push({ vault, handle: written, name });
        return written;
      }),
    setPerson: (vault, handle, name) =>
      answer("setPerson", () => {
        refuseMembers(data, vault);
        const found = data.collaborators.find((c) => c.vault === vault && c.handle === handle);
        if (found === undefined) throw new CoreError("notFound", handle, "handle");
        found.name = name;
      }),
    removePerson: (vault, handle) =>
      answer("removePerson", () => {
        const before = data.collaborators.length;
        data.collaborators = data.collaborators.filter((c) => c.vault !== vault || c.handle !== handle);
        if (data.collaborators.length === before) throw new CoreError("notFound", handle, "handle");
      }),
    setAsideMembersFile: (vault) =>
      answer("setAsideMembersFile", () => {
        if (data.membersDamaged[vault] === undefined) throw new CoreError("invalid");
        data.membersDamaged = Object.fromEntries(Object.entries(data.membersDamaged).filter(([v]) => v !== vault));
        return ".allmend/members.json.damaged-20261201T100000Z";
      }),
    registerAgent: (vault, name, label) =>
      answer("registerAgent", () => {
        core.registered.push({ vault, name, label });
        const known = data.agents.find((a) => a.vault === vault && a.name.toLowerCase() === name.toLowerCase());
        if (known?.configured === true) return false;
        data.agents = [...data.agents.filter((a) => a !== known), { ...(known ?? agentOf(name, { vault })), configured: true, label: label ?? known?.label ?? null }];
        return true;
      }),
    setAgent: (vault, name, change) =>
      answer("setAgent", () => {
        core.agentChanges.push({ vault, name, change });
        // As the core writes `config.toml` (R-3.3.88): `null` removes a key, a missing one leaves it.
        data.agents = data.agents.map((a) =>
          a.vault !== vault || a.name !== name
            ? a
            : {
                ...a,
                configured: true,
                ...(change.label === undefined ? {} : { label: change.label }),
                ...(change.color === undefined ? {} : change.color === null ? { color_set: false } : { color: change.color, color_set: true }),
                ...(change.claim === undefined ? {} : { claim: change.claim }),
              },
        );
      }),
    readNote: (vault, path) =>
      answer("readNote", () => {
        const note = data.notes[path];
        if (note !== undefined) return { vault, text: note.text, hash: note.hash as ContentHash, parsed: note.parsed };
        // A listed note the test gave no text: its title as its only line, as the real core reads every note it lists.
        const listed = data.noteList.find((n) => n.vault === vault && n.path === path);
        if (listed === undefined) throw new CoreError("notFound");
        const text = `# ${listed.title}\n`;
        return { vault, text, hash: `h-${path}` as ContentHash, parsed: coreParse(path, text) };
      }),
    // The real core's parse (./coreParse.ts): the fake makes up no parse of edited text.
    parseNote: (path, text) => answer("parseNote", () => coreParse(path, text)),
    // The real core's procedure check (./coreParse.ts): the fake reads no procedure itself.
    procedureCheck: (path, text) => answer("procedureCheck", () => coreProcedureCheck(path, text)),
    // The real core's "/" procedure items (./coreParse.ts): the fake writes no procedure syntax (R-3.10.53).
    editProcedure: (text, line, op) => answer("editProcedure", () => coreEditProcedure(text, line, op)),
    // The real core's table ops (./coreParse.ts): the fake writes no table syntax (R-3.1.69).
    editTable: (text, tableLine, op) => answer("editTable", () => coreEditTable(text, tableLine, op)),
    newTable: (columns, rows) => answer("newTable", () => coreNewTable(columns, rows)),
    backlinks: (_vault, path) => answer("backlinks", () => data.backlinks[path] ?? []),
    graph: (vault, request) =>
      answer("graph", () => {
        const tag = request.filter?.tag ?? null;
        const key = request.centre ? `${vault}|${request.centre}` : `${vault}|${request.filter?.folder ?? ""}${tag === null ? "" : `#${tag}`}`;
        const known = data.graphs[key];
        if (known !== undefined) return known;
        if (request.centre) throw new CoreError("notFound");
        return emptyGraph;
      }),
    noteHealth: (vault, request) => answer("noteHealth", () => data.health[`${vault}|${request.kind}`] ?? { kind: request.kind, items: [], next: null }),
    stats: (vault, request) => answer("stats", () => data.stats[`${vault}|${request.kind}`] ?? zeroStats(request.kind)),
    resolveLink: (vault, from, link) => answer("resolveLink", () => data.links[`${vault}|${from}|${link.target}`] ?? null),
    // As the core writes them (R-3.10.38): a note by its file name, text only when it differs.
    linkFor: (_vault, _from, to, text, inTableCell) =>
      answer("linkFor", () => {
        if (text !== null && /[[\]\n\r]/u.test(text)) throw new CoreError("invalid", "a link's text can't hold [, ] or a line break", "text");
        const shown = inTableCell ? null : text;
        if (to.kind === "web") return `[${shown ?? to.address}](${to.address})`;
        if (to.kind === "file") return shown === null ? `[[${to.path}]]` : `[[${to.path}|${shown}]]`;
        const inner = to.kind === "task" ? `@${to.id}` : `${(to.path.split("/").at(-1) ?? "").replace(/\.md$/u, "")}${to.heading === undefined || to.heading === null ? "" : `#${to.heading}`}`;
        return shown === null ? `[[${inner}]]` : `[[${inner}|${shown}]]`;
      }),
    linkStates: (_vault, _from, links) => answer("linkStates", () => links.map((l): LinkState => data.linkStates[l.target] ?? { kind: "missing" })),
    linkPreview: (_vault, _from, link) => answer("linkPreview", () => data.linkPreviews[link.target] ?? null),
    embed: (_vault, _from, link) =>
      answer("embed", (): Embed => data.embeds[link.heading === undefined || link.heading === null ? link.target : `${link.target}#${link.heading}`] ?? { kind: "missing" }),
    bookmarks: (vault) => answer("bookmarks", () => ({ vault, path: "Bookmarks.md" as NotePath, items: data.bookmarks[vault] ?? [] })),
    templates: (vault) => answer("templates", () => data.templates.filter((t) => t.vault === vault)),
    procedures: (vault) => answer("procedures", () => data.procedures.filter((p) => p.vault === vault)),
    // As the core's `offered_procedures` (§Q4 (a)): a project's own first, then the vault-wide ones.
    offeredProcedures: (vault, project) =>
      answer("offeredProcedures", () => {
        const mine = data.procedures.filter((p) => p.vault === vault);
        return [...(project === null ? [] : mine.filter((p) => p.project === project)), ...mine.filter((p) => p.project === null)];
      }),
    templateText: (_vault, template) =>
      answer("templateText", () => {
        const found = data.templateTexts[template];
        if (found === undefined) throw new CoreError("notFound", `no template ${template}`, "template");
        return found;
      }),
    // As the core names an added file (session `add_attachment`): `attachments/<name>`, ` 2`, ` 3`…
    // before the extension when taken, the same bytes reused. The fake takes names as given.
    addAttachment: (vault, note, fileName, bytes) =>
      answer("addAttachment", () => {
        core.attached.push({ vault, note, fileName, size: bytes.length });
        const path = storeAttachment(fileName, bytes);
        return { path, link: `![[${path}]]` };
      }),
    // As the core: a task that isn't there is `notFound` before anything is written; the file is
    // added as `addAttachment` adds it, its link (`[[<path>]]`, as the core writes one) in the
    // task's `Context:` list, so its detail lists it and its rows count it.
    attachToTask: (task, fileName, bytes) =>
      answer("attachToTask", () => {
        core.taskAttached.push({ task, fileName, size: bytes.length });
        const key = keyOf(task);
        const isIt = (r: TaskRow) => r.vault === task.vault && keyOf(refOf(r)) === key;
        const detail = data.details[key];
        if (detail === undefined && !capturedTasks.has(`${task.vault}|${key}`) && !Object.values(data.tasks).some((rows) => rows.some(isIt))) throw new CoreError("notFound", `no task at ${task.path}`);
        const path = storeAttachment(fileName, bytes);
        if (detail?.attachments.includes(path) !== true) {
          if (detail !== undefined) data.details[key] = { ...detail, attachments: [...detail.attachments, path], task: { ...detail.task, attachments: detail.task.attachments + 1 } };
          for (const [view, rows] of Object.entries(data.tasks)) data.tasks[view] = rows.map((r) => (isIt(r) ? { ...r, attachments: r.attachments + 1 } : r));
        }
        return { path, link: `[[${path}]]` };
      }),
    addFile: (vault, folder, fileName, bytes) =>
      answer("addFile", () => {
        core.added.push({ vault, folder, fileName, size: bytes.length });
        if (bytes.length > MAX_ATTACHMENT_BYTES) throw new CoreError("invalid", "larger than 32 MiB", "bytes");
        const path = addFile(data, vault, folder, fileName, bytes);
        return { path, link: `![[${path}]]` };
      }),
    readFile: (_vault, path) =>
      answer("readFile", () => {
        if (path.endsWith(".md")) throw new CoreError("invalid");
        const bytes = data.files[path];
        if (bytes === undefined) throw new CoreError("notFound");
        return bytes.slice();
      }),
    listAttachments: (_vault, note) =>
      answer("listAttachments", () =>
        Object.entries(data.files)
          .map(([path, bytes]) => ({ path: path as NotePath, size: bytes.length, linkedFrom: data.linkedFrom[path] ?? [] }))
          .filter((a) => note === undefined || a.linkedFrom.includes(note))
          .sort((a, b) => (a.path < b.path ? -1 : 1)),
      ),
    // As the core's file_info: the file's size and the notes linking to it, titled as listNotes
    // titles them (its file name for a note it doesn't list).
    fileInfo: (vault, path) =>
      answer("fileInfo", () => {
        const bytes = data.files[path];
        if (bytes === undefined || path.endsWith(".md")) throw new CoreError("notFound");
        const linkedFrom = [...(data.linkedFrom[path] ?? [])].sort().map((note) => ({
          vault,
          path: note,
          title: data.noteList.find((n) => n.path === note)?.title ?? note.replace(/^.*\//, ""),
        }));
        return { path, size: bytes.length, linkedFrom };
      }),
    // As the core searches (index/view.rs): every word of the query is a prefix of a word of the
    // hit's title or of its note's text, in the scope's vaults, in path order; `from` is not among
    // the notes, its headings and tasks are (R-3.2.24), and is refused outside one vault's scope. The core's title ranking is not copied:
    // the tests that need an order give the hits in it.
    suggest: (scope, text, kinds, from, limit) =>
      answer("suggest", () => {
        // As both cores: `from` names a note of the one vault in `scope`.
        if ((from ?? null) !== null && scope.kind !== "vault") throw new CoreError("invalid", "`from` names a note of one vault");
        core.suggested.push({ scope, text, kinds, from: from ?? null });
        const words = (s: string) => s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((w) => w !== "");
        const wanted = words(text);
        return data.search
          .filter((hit) => kinds.includes(hit.kind) && (scope.kind === "all" || hit.vault === scope.vault))
          .filter((hit) => !(hit.kind === "notes" && hit.path === from))
          .filter((hit) => {
            const have = [...words(hit.label), ...words(data.notes[hit.path]?.text ?? "")];
            return wanted.every((w) => have.some((h) => h.startsWith(w)));
          })
          .sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))
          .slice(0, limit);
      }),
    search: (scope, request) =>
      answer("search", (): SearchResult => {
        core.searched.push({ scope, request });
        const hits = (data.ranked[request.text] ?? [])
          .filter((hit) => scope.kind === "all" || hit.vault === scope.vault)
          .filter((hit) => {
            const kind = request.kind ?? "all";
            return kind === "all" || ({ notes: "note", tasks: "task", files: "file" } as const)[kind] === hit.kind;
          })
          .filter((hit) => {
            const status = request.status ?? "all";
            if (hit.task === null || status === "all") return true;
            return status === "open" ? hit.task.status === "open" : hit.task.status !== "open";
          });
        const words = data.rankedWords[request.text] ?? request.text.split(/\s+/).filter((w) => w !== "");
        return { hits: hits.slice(0, request.limit ?? 20), total: hits.length, words, filter: null };
      }),
    searchStatus: (scope) =>
      answer("searchStatus", () =>
        data.vaults
          .filter((v) => scope.kind === "all" || v.id === scope.vault)
          .map((v): SearchIndexStatus => data.searchStatus[v.id] ?? emptySearchStatus(v.id)),
      ),
    readPdfsAgain: (vault) =>
      answer("readPdfsAgain", () => {
        core.pdfCalls.push({ vault, again: true });
        return data.searchStatus[vault]?.pdfs.total ?? 0;
      }),
    applyOps: (vault, ops) =>
      answer("applyOps", () => {
        core.applied.push({ vault, ops });
        // Who held the task the last task op names, in the version the write replaces (R-3.10.30).
        // Only when someone did: the fake's other answers stay as they were.
        const lastTask = ops.findLast((op): op is Extract<Op, { task: TaskRef }> => "task" in op);
        const heldBefore = lastTask === undefined ? null : (rowAt(vault, lastTask.task)?.hold ?? null);
        for (const op of ops) {
          if (op.kind === "claim_task" || op.kind === "release_claim") claimOp(vault, op);
          // As the core refuses parts no rule has (R-3.10.21); the core writes the `@every` text.
          if (op.kind === "set_repeat" && op.repeat !== null && !isRule(op.repeat)) throw new CoreError("invalid", "not a repeat rule", "repeat");
          // As the core writes a project's `status:` (R-3.1.67): a folder that is no project is refused.
          if (op.kind === "set_project_status") {
            const at = data.projects.findIndex((p) => p.vault === vault && p.folder === op.folder);
            const found = data.projects[at];
            if (found === undefined) throw new CoreError("invalid", "not a project", "folder");
            data.projects[at] = { ...found, status: op.status, open_tasks: op.complete_open ? 0 : found.open_tasks };
          }
          if (op.kind === "bookmark" || op.kind === "unbookmark" || op.kind === "move_bookmark") bookmarkOp(data, vault, op);
          // As the core marks a note a procedure (R-3.10.43): `procedures` lists it from then on, by its file's name.
          if (op.kind === "mark_procedure" && !data.procedures.some((p) => p.vault === vault && p.path === op.note)) {
            data.procedures = [...data.procedures, { vault, path: op.note, title: op.note.replace(/^.*\//u, "").replace(/\.md$/u, ""), project: null, inputs: [] }];
          }
          if (op.kind === "unmark_procedure") data.procedures = data.procedures.filter((p) => !(p.vault === vault && p.path === op.note));
          // As the core writes `history_days` (R-3.3.100): the vault's summary reports it from then on.
          if (op.kind === "set_history_days") data.vaults = data.vaults.map((v) => (v.id === vault ? { ...v, history_days: op.days ?? 30 } : v));
          if (op.kind === "write_note") {
            const note = data.notes[op.path];
            revision += 1;
            // The fake can't parse: a written note keeps its old structure only if unchanged.
            if (note !== undefined) data.notes[op.path] = { text: op.text, parsed: op.text === note.text ? note.parsed : { ...note.parsed, headings: [], tasks: [], links: [], tags: [], query_blocks: [], stats_blocks: [], code_blocks: [], list_items: [] }, hash: `h-${String(revision)}` };
          }
          if (op.kind === "append_to_note") {
            // As ops::append_to_note with no heading: the text goes at the end, on lines of its own;
            // a missing note is created holding only the text, as the core does (R-3.1.57).
            const note = data.notes[op.path] ?? { text: "", parsed: { path: op.path, title: op.path.replace(/^.*\//, "").replace(/\.md$/, ""), frontmatter: null, headings: [], code_blocks: [], query_blocks: [], stats_blocks: [], list_items: [], tasks: [], links: [], tags: [] }, hash: "" };
            revision += 1;
            const sep = note.text === "" || note.text.endsWith("\n") ? "" : "\n";
            data.notes[op.path] = { ...note, text: `${note.text}${sep}${op.text}\n`, hash: `h-${String(revision)}` };
          }
        }
        // The notes, folder and project ops change the fake's tree, each with its own changes.
        const made = ops
          .map((op) => {
            const m = applyFolderOp(data, vault, op, () => `c-${String((revision += 1))}`);
            // As the core's `create_procedure` (R-3.1.90): the note it made is a procedure, titled as typed, asking for the example's input.
            if (op.kind === "create_procedure" && m !== null && m.created !== null) data.procedures = [...data.procedures, { vault, path: m.created, title: op.name, project: null, inputs: ["client"] }];
            return m;
          })
          .filter((m) => m !== null);
        const answered = core.result(ops);
        const result = answered.held_before === undefined && heldBefore !== null ? { ...answered, held_before: heldBefore } : answered;
        if (made.length === 0) return result;
        const files = made.flatMap((m) => m.files.map((path) => ({ path, hash: (data.notes[path]?.hash ?? null) as ContentHash | null })));
        const changes = made.flatMap((m) => m.changes);
        changes.forEach((id, i) => {
          const file = files[i];
          if (file !== undefined) afters.set(id, file);
        });
        return { ...result, files, created: made.at(-1)?.created ?? null, changes, change: changes.at(-1) ?? null };
      }),
    undo: (_vault, change) =>
      answer("undo", () => {
        // R-3.3.11: a change is undone only while its file is as the change left it.
        const after = afters.get(change);
        const now = after === undefined ? undefined : data.notes[after.path]?.hash;
        if (now !== undefined && after?.hash !== null && now !== after?.hash)
          throw new CoreError("conflict", "the file has changed in the same place since; undo it by hand");
        core.undone.push(change);
        return okResult({ change: null });
      }),
    restore: (_vault, change) =>
      answer("restore", () => {
        // R-3.10.32: the flag stays, marked restored.
        const entry = data.history.find((e) => e.id === change);
        if (entry === undefined || entry.overwrote === null) throw new CoreError("invalid", `the change \`${change}\` replaced no other author's recent text`);
        data.history = data.history.map((e) => (e.id === change && e.overwrote !== null ? { ...e, overwrote: { ...e.overwrote, restored: true } } : e));
        core.restored.push(change);
        return okResult({ change: `c-restore-${change}` });
      }),
    previewRun: (vault, request) =>
      answer("previewRun", () => {
        core.runPreviews.push({ vault, request });
        return core.runPreview(vault, request);
      }).then((preview) => preview),
    capturePreview: (text, ignored, locale, vault, dateOrder) =>
      answer("capturePreview", () => {
        core.previews.push({ text, ignored, locale, ...(vault === undefined ? {} : { vault }), ...(dateOrder === undefined ? {} : { dateOrder }) });
        refuseWithoutGrammar(locale);
        return core.preview(text, ignored);
      }),
    // As session `title_project` (R-3.7.15): the first `#Name` of the title that is not a tag the
    // task has already, found among the vault's projects by title or key, ignoring case.
    titleProject: (task, title) =>
      answer("titleProject", (): CaptureProject | null => {
        core.titlesPreviewed.push({ task, title });
        const row = rowAt(task.vault, task);
        const tags = [...(row?.tags ?? []), ...(row?.title_marks ?? []).flatMap((m) => (m.kind === "tag" ? [m.target] : []))];
        const name = [...title.matchAll(/#"([^"]+)"|#([\p{L}\p{N}_-]+)/gu)].map((m) => m[1] ?? m[2] ?? "").find((n) => !tags.some((t) => t.toLowerCase() === n.toLowerCase()));
        if (name === undefined) return null;
        const found = data.projects.find((p) => p.vault === task.vault && (p.title.toLowerCase() === name.toLowerCase() || p.key === name.toLowerCase()));
        return { name, key: found?.key ?? null, exists: found !== undefined, token: false };
      }),
    // The real core's grammar order (./coreParse.ts): the fake keeps no table of its own.
    captureDateOrder: (locale) =>
      answer("captureDateOrder", () => {
        refuseWithoutGrammar(locale);
        return coreDateOrder(locale);
      }),
    // The real core's verdict (./coreParse.ts): the fake parses no markdown (E12).
    contextText: (text) => answer("contextText", () => coreContextText(text)),
    capture: (request) =>
      answer("capture", () => {
        core.captured.push(request);
        refuseWithoutGrammar(request.locale);
        // A `#Name` the preview says is new becomes a project, as the core creates it (R-3.7.15).
        // Under a parent (R-3.6.158), `>Name` and `#Name` are text: nothing places it elsewhere.
        const under = request.parent !== undefined && request.parent !== null;
        const parsed = core.preview(request.text, request.ignored);
        const typed = under ? null : (parsed.project ?? null);
        const reply = request.unknown_project ?? null;
        // A typed `@project(key)` naming no project needs the answer, as the core refuses it.
        if (typed !== null && !typed.exists && typed.token === true && reply === null)
          throw new CoreError("invalid", `\`@project(${typed.name})\` names no project`, "unknown_project", { kind: "unknownProject", name: typed.name, token: true });
        // `drop`: no project, and the `#Name` not made (docs/proposals/open-vaults-and-unknown-projects.md).
        const project = typed !== null && !typed.exists && reply === "drop" ? null : typed;
        const name = request.project_name ?? project?.name ?? "";
        const created = project !== null && !project.exists ? (project.token === true ? project.name : name.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-")) : null;
        if (project !== null && created !== null) {
          // In the folder the save was asked for, the vault's root by default (R-3.7.15, R-3.6.43).
          const folder = request.project_folder === undefined || request.project_folder === "" ? name : `${request.project_folder}/${name}`;
          data.projects.push({ vault: request.vault, key: created, title: name, path: `${folder}/index.md` as NotePath, open_tasks: 1, status: "active", folder, index: `${folder}/index.md` as NotePath });
        }
        // Where it went, as the core decides it from what was saved: a `>` target, a `#` project, or a list's project.
        const placed = under || parsed.target !== null || project !== null || (request.defaults?.project ?? null) !== null;
        const path = under ? request.parent.path : ("Inbox.md" as NotePath);
        const task = { vault: request.vault, path, line: 1, id: "t-new" as TaskId };
        capturedTasks.add(`${task.vault}|${keyOf(task)}`);
        return { task, created_project: created, inbox: !placed, changes: ["c-captured"] };
      }),
    history: (_scope, filter) =>
      answer("history", () =>
        data.history
          .filter((entry) => {
            if (filter.path !== undefined && !entry.paths.includes(filter.path)) return false;
            if (filter.unreviewed === true && entry.reviewed) return false;
            // One agent in any letter case of its name, as vault-core folds it; anyone else exactly.
            if (filter.actor !== undefined && (filter.actor.startsWith("agent:") && entry.actor.startsWith("agent:") ? agentKey(entry.actor) !== agentKey(filter.actor) : entry.actor !== filter.actor)) return false;
            // As vault-core filters (session `history`, R-3.10.7): `app` and `cli` count as people,
            // `external` is other apps, `system` is in no filter.
            if (filter.actorKind === "agents") return entry.actor.startsWith("agent:");
            if (filter.actorKind === "people") return entry.actor.startsWith("user:") || entry.actor === "app" || entry.actor === "cli";
            if (filter.actorKind === "devices") return entry.actor.startsWith("device:");
            if (filter.actorKind === "apps") return entry.actor === "external";
            return true;
          })
          .slice(0, filter.limit),
      ),
    // As the core counts (session `unreviewed_count`): every unreviewed change of the scope's vaults.
    historyUnreviewedCount: (scope) => answer("historyUnreviewedCount", () => data.history.filter((entry) => !entry.reviewed && (scope.kind === "all" || entry.vault === scope.vault)).length),
    noteVersions: (_vault, path, limit) =>
      answer("noteVersions", () => {
        const found = data.versions[path];
        if (found === undefined) throw new CoreError("notFound", `history has no version of \`${path}\``);
        if (limit === undefined) return found;
        // As the core pages (R-3.10.41): the newest `limit` versions, `more` when older ones exist.
        let left = limit;
        const groups = found.groups
          .map((g) => {
            const versions = g.versions.slice(0, Math.max(left, 0));
            left -= versions.length;
            return { ...g, versions };
          })
          .filter((g) => g.versions.length > 0);
        const total = found.groups.reduce((n, g) => n + g.versions.length, 0);
        return { ...found, groups, more: found.more || total > limit };
      }),
    readVersion: (_vault, path, change) =>
      answer("readVersion", () => {
        const known = data.versions[path]?.groups.some((g) => g.versions.some((v) => v.change === change)) ?? false;
        if (!known) throw new CoreError("notFound", `\`${change}\` is no version of \`${path}\``);
        const text = data.versionTexts[change];
        if (text === undefined) throw new CoreError("unavailable", "history no longer has its text");
        // The real core's parse of the version's text (./coreParse.ts).
        return { change, path, text, hash: `h-${change}` as ContentHash, parsed: coreParse(path, text), compare: data.versionCompare[change] ?? [] };
      }),
    restoreVersion: (_vault, path, change, expected) =>
      answer("restoreVersion", () => {
        const text = data.versionTexts[change];
        if (text === undefined) throw new CoreError("unavailable", "history no longer has its text");
        const note = data.notes[path];
        // As the core: a note changed since it was read is refused, nothing written (R-3.10.41).
        if ((note?.hash ?? null) !== expected) throw new CoreError("conflict", `\`${path}\` changed since it was read`);
        revision += 1;
        const hash = `h-${String(revision)}`;
        if (note !== undefined) data.notes[path] = { ...note, text, hash };
        const id = `c-restore-${change}`;
        afters.set(id, { path, hash });
        core.restoredVersions.push(`${path}@${change}`);
        return okResult({ change: id, changes: [id], files: [{ path, hash: hash as ContentHash }], ...(note === undefined ? { created: path } : {}) });
      }),
    deletedNotes: (vault) => answer("deletedNotes", () => data.deleted.filter((d) => d.vault === vault)),
    undoSince: (vault, request, dryRun) =>
      answer("undoSince", () => {
        core.bulkUndos.push({ request, dryRun });
        const until = request.until ?? "2026-11-25T23:59:59Z";
        // As the core's filters (R-3.10.7): the actor (an agent in any letter case), else the kind.
        const folded = (a: string) => (a.startsWith("agent:") ? a.toLowerCase() : a);
        const kinds: Record<string, (a: string) => boolean> = {
          agents: (a) => a.startsWith("agent:"),
          people: (a) => a.startsWith("user:") || a === "app" || a === "cli",
          devices: (a) => a.startsWith("device:"),
          apps: (a) => a === "external",
        };
        const picked = data.history
          .filter((e) => e.vault === vault && e.at >= request.since && e.at <= until)
          .filter((e) => request.actor === undefined || folded(e.actor) === folded(request.actor))
          .filter((e) => request.actorKind === undefined || (kinds[request.actorKind]?.(e.actor) ?? false))
          .map((e) => e.id);
        return bulkUndo(vault, picked, dryRun, until);
      }),
    undoChanges: (vault, changes, dryRun) =>
      answer("undoChanges", () => {
        core.bulkUndos.push({ changes, dryRun });
        return bulkUndo(vault, changes, dryRun, "2026-11-25T23:59:59Z");
      }),
    acknowledge: (_vault, changes) =>
      answer("acknowledge", () => {
        core.acknowledged.push(...changes);
        data.history = data.history.map((e) => (changes.includes(e.id) ? { ...e, reviewed: true } : e));
      }),
    listConflicts: () => answer("listConflicts", () => data.conflicts),
    syncConflicts: (scope) => answer("syncConflicts", () => data.syncConflicts.filter((c) => scope.kind === "all" || c.vault === scope.vault)),
    resolveSyncConflict: (vault, request) =>
      answer("resolveSyncConflict", () => {
        const copyOf = (c: SyncConflict) => (c.source.kind === "copy" ? c.source.copy : null);
        const found = data.syncConflicts.find((c) => c.vault === vault && c.path === request.path && copyOf(c) === request.copy);
        if (found === undefined) throw new CoreError("notFound", `\`${request.path}\` has no such conflict`);
        // As the core: a version changed since it was shown is refused, nothing written (R-3.6.142).
        if (found.this_hash !== request.this_hash || found.other_hash !== request.other_hash) throw new CoreError("conflict", `\`${request.path}\` changed since the conflict was shown`);
        core.syncResolved.push({ vault, request });
        const text = { merge: found.merged, keep_this: found.this_text, keep_other: found.other_text }[request.choice];
        const note = data.notes[request.path];
        // Written as the core writes it: a new hash, the text parsed again.
        if (note !== undefined && text !== note.text) data.notes[request.path] = { text, parsed: coreParse(request.path, text), hash: `h-sync-${String(core.syncResolved.length)}` };
        data.syncConflicts = data.syncConflicts.filter((c) => c !== found);
        // The note's write (none for Keep this with a copy), then the copy's removal: undone newest first.
        const changes = [...(request.choice === "keep_this" && request.copy !== null ? [] : ["c-sync-note"]), ...(request.copy === null ? [] : ["c-sync-copy"])];
        return okResult({ change: changes.at(-1) ?? null, changes });
      }),
    syncNotice: (vault) => answer("syncNotice", () => data.syncNotices[vault] ?? null),
    dismissSyncNotice: (vault) =>
      answer("dismissSyncNotice", () => {
        data.syncNotices = Object.fromEntries(Object.entries(data.syncNotices).filter(([key]) => key !== vault));
      }),
    excludeFromDropbox: (vault) =>
      answer("excludeFromDropbox", () => {
        core.dropboxExcluded.push(vault);
        const notice = data.syncNotices[vault];
        if (notice !== undefined) data.syncNotices[vault] = { ...notice, dropbox_excluded: true };
      }),
    gitMerge: (vault, apply) =>
      answer("gitMerge", () => {
        const found = data.gitMerges[vault];
        if (found === undefined) throw new CoreError("unavailable", "the vault is in no git repository");
        if (found.kind === "no_cli") {
          if (apply) throw new CoreError("invalid", "no `allmend` to run as git's merge driver");
          return found;
        }
        if (!apply) return found;
        const written = found.attributes_needed || found.config_needed;
        data.gitMerges[vault] = { ...found, attributes_needed: false, config_needed: false, config_driver: null, written: false };
        return { ...found, written };
      }),
    syncStatus: () => answer("syncStatus", () => data.sync),
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  return core;
}

/** How many open tasks each handle is assigned to in the fake's lists (each row once). */
function openCounts(data: FakeData): Map<string, number> {
  const seen = new Set<string>();
  const counts = new Map<string, number>();
  for (const rows of Object.values(data.tasks)) {
    for (const row of rows) {
      const key = `${row.vault}:${row.path}:${String(row.line)}`;
      if (row.status !== "open" || seen.has(key)) continue;
      seen.add(key);
      for (const a of row.assignees) counts.set(a.toLowerCase(), (counts.get(a.toLowerCase()) ?? 0) + 1);
    }
  }
  return counts;
}

function refuseMembers(data: FakeData, vault: VaultId): void {
  if (data.synced.includes(vault)) throw new CoreError("invalid", "synced", undefined, { kind: "syncedVault" });
  if (data.membersDamaged[vault] !== undefined) throw new CoreError("invalid", "damaged", undefined, { kind: "damagedMembersFile" });
}

function fakeHandle(data: FakeData, vault: VaultId, name: string): string {
  const base =
    name
      .normalize("NFKD")
      .replace(/[^\x20-\x7e]/g, "")
      .toLowerCase()
      .replace(/[^a-z0-9_]+/g, "-")
      .replace(/^[-_]+|-+$/g, "")
      .slice(0, 28) || "person";
  const taken = (h: string) => data.collaborators.some((c) => c.vault === vault && c.handle === h);
  if (!taken(base)) return base;
  let n = 2;
  while (taken(`${base}-${String(n)}`)) n += 1;
  return `${base}-${String(n)}`;
}

/**
 * The people list as the core builds it (R-3.10.45), from the fake's data: each vault's
 * collaborators (or a synced vault's members), its agents, then the handles in use on no list
 * (`assignees`, counted as the first vault's), a synced vault's person handle on no list a former member
 * (only when that vault has a readable member list).
 */
export function fakePeople(data: FakeData, scope: VaultScope): Person[] {
  const vaults = data.vaults.length === 0 ? [VAULT.id] : data.vaults.map((v) => v.id);
  const inScope = scope.kind === "all" ? vaults : vaults.filter((v) => v === scope.vault);
  const open = openCounts(data);
  const out: Person[] = [];
  const base = (vault: VaultId, handle: string): Person => ({ vault, handle, name: null, kind: "person", sources: [], role: null, former: false, color: null, open_tasks: open.get(handle.toLowerCase()) ?? 0 });
  for (const vault of inScope) {
    const synced = data.synced.includes(vault);
    // As the core: former only against a member list this device has and can read (R-3.10.45).
    const knownMembers = synced && data.members.some((m) => m.vault === vault) && data.membersDamaged[vault] === undefined;
    const listed: Person[] = synced
      ? data.members.filter((m) => m.vault === vault)
      : data.membersDamaged[vault] === undefined
        ? data.collaborators.filter((c) => c.vault === vault).map((c) => ({ ...base(vault, c.handle), name: c.name, sources: ["collaborator"] }))
        : [];
    const agents: Person[] = data.agents
      .filter((a) => a.vault === vault)
      .map((a) => ({ ...base(vault, `agent:${a.name}`), name: a.label, kind: "agent", color: a.color, sources: a.configured ? ["agent_config"] : ["history"] }));
    const known = new Set([...listed, ...agents].map((p) => p.handle.toLowerCase()));
    const others: Person[] = (vault === inScope[0] ? data.assignees : [])
      .filter((h) => !known.has(h.toLowerCase()))
      .map((h) => ({ ...base(vault, h), kind: h.startsWith("agent:") ? "agent" : "person", sources: ["in_use"], former: knownMembers && !h.startsWith("agent:") }));
    out.push(...listed, ...agents, ...others);
  }
  return out;
}

/** The graph of nothing: an overview of a filter that matches no note. */
const emptyGraph: Subgraph = { nodes: [], edges: [], truncated: false, clustered: false, matched: 0 };

/** Stats with every count 0, over the default 28 days ending the fake's today (as the core answers an empty vault). */
function zeroStats(kind: Stats["kind"]): Stats {
  switch (kind) {
    case "notes":
      return { kind, notes: 0, links: 0, broken: 0, orphans: 0 };
    case "tasks":
      return { kind, from: "2026-10-29", to: "2026-11-25", project: null, totals: { open: 0, done: 0, cancelled: 0, overdue: 0 }, done_per_day: [] };
    case "actors":
      return { kind, from: "2026-10-29", to: "2026-11-25", actors: [] };
    case "agents":
      return { kind, from: "2026-10-29", to: "2026-11-25", project: null, tag: null, same_work: null, agents: [] };
  }
}

/** A vault's search index with nothing in it and no PDFs (R-3.3.76, R-3.2.48). */
export function emptySearchStatus(vault: VaultId): SearchIndexStatus {
  return {
    vault,
    storage: "disk",
    language: "english",
    notes: 0,
    tasks: 0,
    bytes: 0,
    updated: null,
    pdfs: { total: 0, done: 0, partial: 0, pending: 0, read: 0, skipped_pages: 0, pages: 0, not_read: [] },
    scanning: false,
  };
}
