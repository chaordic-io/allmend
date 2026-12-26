// SPDX-License-Identifier: AGPL-3.0-or-later
// The data the UI receives from the core (crates/vault-core), as JSON.
//
// Every shape mirrors a Rust type that exists and serialises this way (the module is named in the
// comment; most are `vault_core::session::api`, SPEC 3.10), except those marked TODO(core-api),
// which the core doesn't offer yet. The core's JSON conventions (crates/vault-core/src/model/mod.rs):
// snake_case fields, lowercase enum strings, `null` for absent optionals, `[]` for empty lists,
// 1-based lines, and spans as UTF-8 byte offsets into the note's text (./spans.ts for UTF-16).
// Generating these from Rust is the follow-up (E2).
//
// The UI never parses or writes vault markdown (E12): every structure below comes from the core.

import type { Mount } from "../platform/agents";

/** A value tagged with a phantom brand, so ids of different kinds can't be mixed up. */
type Brand<T, B extends string> = T & { readonly __brand: B };

/** CONFIRMED (ids): a task's `@id`, e.g. `t-8f2k`. */
export type TaskId = Brand<string, "TaskId">;
/** CONFIRMED (ids): a note's `id`, e.g. `n-3k9x`. */
export type NoteId = Brand<string, "NoteId">;
/** CONFIRMED (paths `VaultPath`): a portable, `/`-separated path inside a vault. */
export type NotePath = Brand<string, "NotePath">;
/** CONFIRMED (index/record.rs `ContentHash`): a file's content hash, used for compare-and-swap. */
export type ContentHash = Brand<string, "ContentHash">;
/** session::api: how a client names an open vault (the desktop shell: its folder). */
export type VaultId = Brand<string, "VaultId">;
/** CONFIRMED (date `Date` via date_serde): a floating calendar date, `YYYY-MM-DD`. */
export type PlainDate = Brand<string, "PlainDate">;
/** CONFIRMED (model `DateValue`): `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM` or with an offset. */
export type DateValueText = Brand<string, "DateValueText">;

/** CONFIRMED (model `Span`): UTF-8 byte offsets into the note's text, end exclusive. */
export interface Span {
  readonly start: number;
  readonly end: number;
}

/** CONFIRMED (model `TaskStatus`). */
export type TaskStatus = "open" | "done" | "cancelled";

/** CONFIRMED (model `LinkKind`, `LinkSyntax`, `Link`). */
export type LinkKind = "note" | "heading" | "task" | "embed" | "external";
export type LinkSyntax = "wiki" | "markdown";
export interface Link {
  readonly kind: LinkKind;
  readonly syntax: LinkSyntax;
  readonly target: string;
  readonly heading: string | null;
  /** The link text: a markdown link's, or what follows `|` in a wiki link (an embed's alt text), R-3.1.23. */
  readonly text: string | null;
  readonly span: Span;
  /** Where a wiki link's text after `|` is (trimmed); left out for other links (R-3.1.23). */
  readonly text_span?: Span;
  /** An external link written as an image (`![alt](https://…)`); left out when false (R-3.1.24). */
  readonly image?: boolean;
}

/** CONFIRMED (model `Token`): `@key(value)`, or `@key` with value null. */
export interface Token {
  readonly key: string;
  readonly value: string | null;
  readonly span: Span;
}

/** CONFIRMED (model `TagOccurrence`): the tag without `#`. */
export interface TagOccurrence {
  readonly tag: string;
  readonly span: Span;
}

/** CONFIRMED (model `Location`). */
export interface Location {
  readonly path: NotePath;
  readonly line: number;
  readonly last_line: number;
  readonly line_span: Span;
  readonly span: Span;
  readonly heading_path: readonly string[];
}

/** CONFIRMED (model `DescriptionLine`). */
export interface DescriptionLine {
  readonly line: number;
  readonly span: Span;
  readonly text: string;
}

/** CONFIRMED (model `Task`). */
export interface Task {
  readonly status: TaskStatus;
  readonly title: string;
  readonly tags: readonly string[];
  readonly links: readonly Link[];
  readonly tokens: readonly Token[];
  readonly parent: number | null;
  readonly subtasks: readonly number[];
  readonly description: readonly DescriptionLine[];
  readonly location: Location;
}

/** A formula (format `MathSpan`, R-3.1.73): `$…$` inline or `$$…$$` display math. */
export interface MathSpan {
  readonly display: boolean;
  /** The whole formula, its dollars included. */
  readonly span: Span;
  /** The source between the dollars; in a quote or list its lines keep their `> ` markers and indentation. */
  readonly content_span: Span;
  /** The TeX, as the core reads it: without the container markers of its lines. */
  readonly tex: string;
}

/** CONFIRMED (format `Heading`, `CodeBlock`, `QueryBlock`, `ListItem`). */
export interface Heading {
  readonly level: number;
  readonly text: string;
  readonly line: number;
  readonly span: Span;
  /** The `#` run, or a setext underline (R-3.1.58). */
  readonly marker_span: Span;
}
export interface CodeBlock {
  readonly fenced: boolean;
  readonly info: string | null;
  readonly line: number;
  readonly last_line: number;
  readonly span: Span;
  readonly content_span: Span;
  /** The code itself, without its lines' indentation or `>` markers, line breaks as `\n` (R-3.6.53). */
  readonly code: string;
  /** The opening and (when closed) closing fence runs; left out when empty (R-3.1.58). */
  readonly fence_spans?: readonly Span[];
}
export interface QueryBlock {
  readonly query: string;
  readonly line: number;
  readonly span: Span;
  readonly content_span: Span;
}
/** format `StatsBlockError` (R-3.1.85): the first line of a `stats` block that couldn't be read. */
export interface StatsBlockError {
  /** 1-based, in the note. */
  readonly line: number;
  readonly code: "unknown_key" | "bad_value" | "repeated" | "not_for_kind";
  readonly key: string;
}
/** format `StatsBlock` (R-3.1.85): a ```` ```stats ```` block, its request or why it has none. */
export interface StatsBlock {
  readonly line: number;
  readonly span: Span;
  readonly content_span: Span;
  readonly request: StatsRequest | null;
  readonly error: StatsBlockError | null;
}
export interface ListItem {
  readonly line: number;
  readonly last_line: number;
  readonly line_span: Span;
  readonly span: Span;
  readonly parent: number | null;
  readonly task: number | null;
  /** `-`, `*`, `+`, or `1.` (R-3.1.58). */
  readonly marker_span: Span;
  /** A task's `[ ]` with its brackets; left out for a plain item. */
  readonly checkbox_span?: Span;
}

/** CONFIRMED (format `InlineKind`, R-3.1.63). */
export type InlineKind = "strong" | "emphasis" | "strikethrough" | "code";
/** CONFIRMED (format `InlineStyle`, R-3.1.63): a style with its delimiter runs. */
export interface InlineStyle {
  readonly kind: InlineKind;
  readonly span: Span;
  readonly open_span: Span;
  readonly close_span: Span;
}

/** CONFIRMED (model `Frontmatter`, `FrontmatterKey`). */
export interface Frontmatter {
  readonly span: Span;
  readonly yaml_span: Span;
  readonly fields: Readonly<Record<string, unknown>>;
  readonly keys: readonly { readonly key: string; readonly span: Span }[];
  readonly error: string | null;
}

/** CONFIRMED (format `ParsedNote`): every element with its span in the note's text. */
export interface ParsedNote {
  readonly path: NotePath;
  readonly title: string;
  readonly frontmatter: Frontmatter | null;
  readonly headings: readonly Heading[];
  readonly code_blocks: readonly CodeBlock[];
  readonly query_blocks: readonly QueryBlock[];
  /** `stats` blocks in order (R-3.1.85). */
  readonly stats_blocks: readonly StatsBlock[];
  readonly list_items: readonly ListItem[];
  readonly tasks: readonly Task[];
  readonly links: readonly Link[];
  readonly tags: readonly TagOccurrence[];
  /** Every blockquote `>` marker; left out when empty (R-3.1.58). */
  readonly quote_markers?: readonly Span[];
  /** Every block quote, thematic break and table, in order of their start; left out when empty (R-3.1.64). */
  readonly blocks?: readonly Block[];
  /** Every inline style, in order of their start; left out when empty (R-3.1.63). */
  readonly inline_styles?: readonly InlineStyle[];
  /** Every formula in the body, in order (format `MathSpan`, R-3.1.73); absent when there are none. */
  readonly math?: readonly MathSpan[];
}

/** format `BlockKind` (R-3.1.64, R-3.1.69). CONFIRMED */
export type BlockKind = "quote" | "rule" | "table";

/** format `Block`: a block quote (lazy lines included; a nested one is its own), a thematic break or a pipe table, line-aligned. CONFIRMED */
export interface Block {
  readonly kind: BlockKind;
  readonly line: number;
  readonly last_line: number;
  readonly span: Span;
  /** A table's columns and rows; left out for other blocks (R-3.1.69). */
  readonly table?: Table;
}

/** format `Alignment`: a table column's, from its delimiter row (R-3.1.69). CONFIRMED */
export type Alignment = "none" | "left" | "center" | "right";

/** format `Table`: a GitHub Flavored Markdown pipe table (R-3.1.69). CONFIRMED */
export interface Table {
  readonly alignments: readonly Alignment[];
  /** The header row first, then the body rows (the delimiter row is none). */
  readonly rows: readonly TableRow[];
  /** The backslashes a cell's `\|` drops; left out when empty. */
  readonly escapes?: readonly Span[];
}

/** format `TableRow`: its line and one cell per column, each cell's text trimmed (R-3.1.69). CONFIRMED */
export interface TableRow {
  readonly line: number;
  readonly span: Span;
  readonly cells: readonly Span[];
}

/**
 * format `TableOp`: one change to a pipe table (R-3.1.69). Rows count the header row as 0 and the
 * body rows from 1 (the delimiter row is none); columns count from 0. Cell text is as the user
 * means it: the core escapes `|` and writes line breaks as spaces.
 */
export type TableOp =
  | { readonly kind: "set_cell"; readonly row: number; readonly col: number; readonly text: string }
  /** A new empty body row at `at` (1 to the row count; the row count appends). */
  | { readonly kind: "insert_row"; readonly at: number }
  /** A body row; the header row can't be deleted. */
  | { readonly kind: "delete_row"; readonly row: number }
  /** Body rows only; `to` is the row's index afterwards. */
  | { readonly kind: "move_row"; readonly from: number; readonly to: number }
  /** A new empty column at `at` (0 to the column count). */
  | { readonly kind: "insert_column"; readonly at: number }
  /** Refused for a table's last column. */
  | { readonly kind: "delete_column"; readonly col: number }
  | { readonly kind: "move_column"; readonly from: number; readonly to: number }
  | { readonly kind: "align"; readonly col: number; readonly alignment: Alignment }
  /** Pads every column to its widest cell. */
  | { readonly kind: "tidy" }
  /** A paste: overwrites from (`row`, `col`) rightward and downward, adding rows and columns as needed. */
  | { readonly kind: "fill"; readonly row: number; readonly col: number; readonly cells: readonly (readonly string[])[] };

/** format `TableCell`: a cell of a table, row 0 the header row (R-3.1.69). */
export interface TableCell {
  readonly row: number;
  readonly col: number;
}

/**
 * format `TableEdit`: what a table op writes (R-3.1.69): one replacement of `span` (offsets into
 * the text it was given, whole lines of the table) by `insert`, and the cell to focus afterwards.
 */
export interface TableEdit {
  readonly span: Span;
  readonly insert: string;
  readonly caret: TableCell;
}

/**
 * session::api `ProcedureOp` (R-3.10.53): one of the "/" menu's procedure items. The labels come
 * from the app's catalogue; `column` is the cursor's place in its line in UTF-8 bytes.
 */
export type ProcedureOp =
  | { readonly kind: "decision"; readonly question: string; readonly yes: string; readonly no: string; readonly section: string }
  | { readonly kind: "section" }
  | { readonly kind: "input"; readonly name: string; readonly column: number };

/** session::api `TextChange`: `span` (byte offsets into the text the edit was asked of) replaced by `insert`. */
export interface TextChange {
  readonly span: Span;
  readonly insert: string;
}

/**
 * session::api `ProcedureEdit` (R-3.10.53): a "/" procedure item's replacements, in order and
 * apart, applied as one editor change, and the selection afterwards (byte offsets into the edited
 * text, `start` the anchor, `end` the head).
 */
export interface ProcedureEdit {
  readonly changes: readonly TextChange[];
  readonly selection: Span;
}

/** session::api `NoteDocument`: what `readNote` returns: the text, its hash and the core's parse of it. */
export interface NoteDocument {
  readonly vault: VaultId;
  readonly text: string;
  readonly hash: ContentHash;
  readonly parsed: ParsedNote;
}

/** Which vaults a read covers: one, or all mounted vaults (the default for task views, 06-ux). */
export type VaultScope = { readonly kind: "all" } | { readonly kind: "vault"; readonly vault: VaultId };

/** session::api `VaultSummary` (the desktop shell reports a folder). */
/** vault/config.rs `Weekday` as config.toml writes it (`week_start`, R-3.3.4). */
export type WeekdayName = "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday";

/** What opening a picked folder would do (R-3.6.149): open a vault, or make the plain folder one. */
export type FolderKind = "vault" | "new";

/** A vault closed on this device, for "Open recent" (R-3.6.149; the shell's `RecentVaultView`). */
export interface RecentVault {
  /** Its folder. */
  readonly path: string;
  /** Its name when it was closed. */
  readonly name: string;
  /** When it was closed, in milliseconds since the Unix epoch. */
  readonly closed: number;
  /** Whether its `.allmend/` can be seen now; one that can't is shown dimmed and never opened. */
  readonly reachable: boolean;
}

export interface VaultSummary {
  readonly id: VaultId;
  readonly name: string;
  readonly location: { readonly kind: "folder"; readonly path: string } | { readonly kind: "browser" };
  /** The vault's `week_start` (R-3.3.4), which the date picker's grid starts its weeks on. */
  readonly week_start: WeekdayName;
  /**
   * The vault's in-between task statuses in its config's order (R-3.1.65, R-3.10.24), as the
   * config spells them; `["In progress", "Blocked", "Waiting"]` when the config has no `statuses`.
   */
  readonly statuses: readonly string[];
  /** How many days the vault's history keeps every change (`history_days`, R-3.3.100): 30 to 3650, 30 by default. */
  readonly history_days: number;
  /** The vault's templates folder (`templates`, R-3.1.75) as its config names it: its row in the notes tree offers "Add starter templates" (R-3.6.146). */
  readonly templates: string;
}

/**
 * What a vault that an open creates gets (R-3.1.65; docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md):
 * its in-between statuses, the catalogue's default names in the user's language, written into
 * its config, and the starter templates in the app's language (R-3.3.3). An existing vault is
 * opened as it is.
 */
export interface NewVault {
  readonly statuses: readonly string[];
  /** The app's locale (`de-CH`): the starter templates are written in it (R-3.3.3, R-3.1.88). */
  readonly locale: string;
  /**
   * Whether it gets the starter templates: the answer to "Add starter templates" (R-3.6.149);
   * false writes none and no templates folder.
   */
  readonly starters: boolean;
}

/** Where a task is, for ops that address it before it has an `@id`. */
export interface TaskRef {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly line: number;
  readonly id: TaskId | null;
}

/** session::api `TitleMark`: a link or tag in a task's title, bytes into the title. */
export interface TitleMark {
  readonly kind: "link" | "tag";
  readonly span: Span;
  /** The link's target note (`kind: "link"`) or the tag without `#`. */
  readonly target: string;
  /** A link as `resolveLink` takes it, so a click can open it (R-3.6.13); absent on a tag. */
  readonly link?: LinkRef;
  /** A link's heading part, for its chip's `Title › Heading` (R-3.6.96); absent when none. */
  readonly heading?: string | null;
  /** A link's own text (`[[Note|text]]`, `[text](…)`), which its chip shows (R-3.6.96); absent when none. */
  readonly text?: string | null;
}

/** session::api `TaskRow`. */
export interface TaskRow {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly line: number;
  readonly id: TaskId | null;
  /** The checkbox: to do, done or cancelled (R-3.1.65). */
  readonly status: TaskStatus;
  /**
   * An open task's in-between status (`@status`, R-3.1.65): as the vault's config spells it, or as
   * written when the config doesn't define it; null without one and on done or cancelled tasks.
   */
  readonly status_name: string | null;
  readonly title: string;
  readonly title_marks: readonly TitleMark[];
  readonly tags: readonly string[];
  /** The day it is due on the device's clock: a `Z` or offset time on its local day, a date or floating time as written (R-3.1.62). */
  readonly due: PlainDate | null;
  /** `HH:MM` when the due token has a time: on the device's clock, or as written when floating. */
  readonly due_time: string | null;
  /** `@due` as written in the note (`2026-11-28T12:00Z`), or null. */
  readonly due_value: DateValueText | null;
  readonly start: PlainDate | null;
  /** The day it was completed on the device's clock: a stamped instant on its local day, a date as written (R-3.1.46, R-3.1.62). */
  readonly done: PlainDate | null;
  /** `HH:MM` when `@done` has a time: on the device's clock, or as written when floating. */
  readonly done_time: string | null;
  readonly priority: Priority | null;
  readonly assignees: readonly string[];
  readonly project: { readonly key: string; readonly title: string } | null;
  /** The note the task is written in (its location), for "from Daily 25 Nov". */
  readonly note_title: string;
  readonly heading_path: readonly string[];
  /** Has an `@every` rule. */
  readonly recurring: boolean;
  /** The `@every` rule as data the UI words per locale (R-3.6.13), or null. */
  readonly recurrence: Recurrence | null;
  /** The `@cancelled` date, for a cancelled task, on the device's clock as `done`. */
  readonly cancelled: PlainDate | null;
  /** `HH:MM` when `@cancelled` has a time, as `done_time`. */
  readonly cancelled_time: string | null;
  /**
   * How the list is grouped (its query's `group:` line), or null when it is not (R-3.6.30);
   * `done` is a due-grouped list shown with the "Done" toggle: grouped by completion day (R-3.6.45).
   */
  readonly group: TaskGroup | null;
  /** The task it is a subtask of, in the same note (R-3.2.32): a list nests it under that row, or names it ("in: …") when the parent is not in the list (R-3.6.67). */
  readonly parent: RelatedTask | null;
  /** How many tasks it is nested under in its note: 0 for a top-level task. */
  readonly depth: number;
  /** How many direct subtasks are done or cancelled, of how many; null without subtasks (R-3.2.32). */
  readonly progress: Progress | null;
  /** Whether an open blocker blocks it (R-3.2.34, R-3.10.29): worked out by the core, never written, never a status. */
  readonly blocked: boolean;
  /** Its `@blocked-by` values, each once in written order, with the task each resolves to (`task: null`: a missing blocker, R-3.1.70). */
  readonly blocked_by: readonly Blocker[];
  /** Who holds it, when it is claimed (R-3.3.79, R-3.10.30), `stale` once it has been unchanged for the vault's `claim_stale_minutes` (2 hours by default); worked out by the core, never written. */
  readonly hold: Hold | null;
  /** Whether an open task waits on it (R-3.2.34): completing it asks for an Outcome (R-3.6.71, R-3.10.31); worked out, never written. */
  readonly blocking: boolean;
  /** The first line of its prose (R-3.1.61) as a preview card shows a line, for the row's description line (R-3.6.167): links as their text, markers dropped, at most 120 characters (a cut line ends in "…"); empty without prose. */
  readonly description: readonly PreviewPart[];
  /** How many files and notes are attached to it, as its detail lists them (`attachments` and `notes`), for the row's paperclip (R-3.6.39). */
  readonly attachments: number;
}

/** ops::Hold: who holds a claimed task (R-3.3.79, R-3.10.30). */
export interface Hold {
  /** The holders: whom the standing claim was for, else the task's assignees (`agent:claude` for an agent); empty when nobody is named. */
  readonly by: readonly string[];
  /** The agent instance holding it, when history names one. */
  readonly instance: string | null;
  /** When it was claimed (RFC 3339, UTC), when history says. */
  readonly since: string | null;
  /** Unchanged for the vault's `claim_stale_minutes`: shown as stale, so a person can release or reassign it. */
  readonly stale: boolean;
}

/** vault::AgentColor: an agent's colour, one of twelve named tokens drawn from the app's palette (R-3.3.88, R-3.6.82). */
export const AGENT_COLORS = ["red", "orange", "amber", "lime", "green", "teal", "cyan", "blue", "indigo", "violet", "purple", "pink"] as const;
export type AgentColor = (typeof AGENT_COLORS)[number];

/** vault::ClaimMode: which tasks an agent may claim (R-3.3.79). */
export type ClaimMode = "assigned" | "unassigned";

/** session::api::AgentSummary: one agent known in a vault, for the Agents page (R-3.3.88, R-3.10.33). */
export interface AgentSummary {
  readonly vault: VaultId;
  /** As in `agent:<name>`. */
  readonly name: string;
  /** `[agents.<name>] label`, when set. */
  readonly label: string | null;
  /** The colour set in `config.toml`, else the one the core generates from the name. */
  readonly color: AgentColor;
  readonly color_set: boolean;
  readonly claim: ClaimMode;
  /** Whether `config.toml` has an `[agents.<name>]` table for it. */
  readonly configured: boolean;
  /** When it last used the vault on this device (R-3.3.83). */
  readonly presence: AgentPresence | null;
  /** Its newest change in history, RFC 3339. */
  readonly last_change: string | null;
  /** Open tasks it holds (not stale). */
  readonly working: readonly TaskRow[];
  /** Open tasks it holds whose hold is stale. */
  readonly stale: readonly TaskRow[];
  /** The decisions its open tasks wait on (R-3.6.71), each with those tasks. */
  readonly waiting: readonly WaitingDecision[];
  /** Open tasks given to it, not held, waiting on no decision. */
  readonly assigned: readonly TaskRow[];
  /** How many there are of each; the lists hold at most 50. */
  readonly counts: AgentCounts;
}

/** session::api::PersonKind (R-3.10.45). */
export type PersonKind = "person" | "agent";

/** session::api::PersonSource: where an entry of the people list comes from (R-3.10.45). */
export type PersonSource = "member" | "collaborator" | "agent_config" | "in_use" | "history" | "presence";

/** session::api::Person: whom a task can be assigned to (R-3.10.45). */
export interface Person {
  readonly vault: VaultId;
  /** As written in `@assign(…)`: `sam`, `agent:claude`. */
  readonly handle: string;
  /** A collaborator's or member's display name, an agent's label. */
  readonly name: string | null;
  readonly kind: PersonKind;
  readonly sources: readonly PersonSource[];
  /** A member's role, from the device's member cache. */
  readonly role: string | null;
  /** A person handle in use in a synced vault that no member has (only against a member cache this device has and can read, R-3.10.45). */
  readonly former: boolean;
  /** An agent's colour (R-3.3.88). */
  readonly color: AgentColor | null;
  readonly open_tasks: number;
}

/** session::api::Collaborator: one entry of `.allmend/members.json` (R-3.1.82). */
export interface Collaborator {
  readonly handle: string;
  readonly name: string | null;
  readonly open_tasks: number;
}

/** session::api::PeopleFile: a vault's collaborators file for Settings → People (R-3.10.45). */
export interface PeopleFile {
  readonly vault: VaultId;
  /** On a sync server: its people are its members, the collaborators are leftovers. */
  readonly synced: boolean;
  readonly collaborators: readonly Collaborator[];
  /** Why the file can't be read; it is never saved over until "Start a new list". */
  readonly damaged: string | null;
  readonly skipped: readonly string[];
  /** When the member cache was last replaced, RFC 3339. */
  readonly members_as_of: string | null;
}

/** How an agent reached the vault's folder (R-3.3.83): a FUSE or 9P mount is a sandbox's or a VM's. One list, platform/agents.ts's MOUNTS, pinned to vault_core's Mount. */
export type AgentMount = Mount;

/** session::api::AgentPresence (R-3.3.83). */
export interface AgentPresence {
  readonly last_seen: string;
  readonly client: string | null;
  readonly read_only: boolean;
  /** Null when its presence doesn't say (written before R-3.3.83 had it). */
  readonly mount: AgentMount | null;
}

/** session::api::WaitingDecision: a decision a person is to answer and the agent's tasks waiting on it. */
export interface WaitingDecision {
  readonly decision: TaskRow;
  readonly waiting: readonly TaskRow[];
}

/** session::api::AgentCounts. */
export interface AgentCounts {
  readonly working: number;
  readonly stale: number;
  readonly waiting: number;
  readonly assigned: number;
}

/** vault::AgentChange: each key absent leaves it, `null` removes it (R-3.3.88). */
export interface AgentChange {
  readonly label?: string | null;
  readonly color?: AgentColor | null;
  readonly claim?: ClaimMode;
}

/** index::LinkedTask: a task another one waits on, or that waits on it (R-3.2.34). */
export interface LinkedTask {
  readonly id: TaskId | null;
  readonly path: NotePath;
  readonly line: number;
  readonly title: string;
  /** Its own checkbox (R-3.2.41): a task closed with its tree stays open here. */
  readonly status: TaskStatus;
  /** Whether it counts as open (R-3.2.41): false for a task closed with a task above it, never an open blocker. */
  readonly open: boolean;
}

/** index::Blocker: one `@blocked-by` of a task, its id as written and the task it names (`null`: missing, R-3.1.70). */
export interface Blocker {
  readonly id: string;
  readonly task: LinkedTask | null;
}

/** index::RelatedTask: a task's parent or one of its subtasks, in the same note (R-3.2.32). */
export interface RelatedTask {
  readonly line: number;
  readonly id: TaskId | null;
  readonly title: string;
  readonly status: TaskStatus;
}

/** index::Progress: closed (done or cancelled) direct subtasks, of how many (R-3.2.32). */
export interface Progress {
  readonly done: number;
  readonly total: number;
}

/** A weekday in a recurrence rule. */
export type RuleWeekday = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";

/** How a task list is grouped (R-3.6.30, R-3.6.45); `status` by `TaskRow.status_name` and the checkbox (R-3.2.25). */
export type TaskGroup = "due" | "project" | "done" | "status";

/** A task's priority (`@p`, R-3.1.18): three named levels; no token is none. */
export type Priority = "high" | "medium" | "low";

/** session::api (recurrence `Repeat`): what a rule repeats on. */
export type RuleRepeat =
  | { readonly kind: "day" }
  | { readonly kind: "weekday" }
  | { readonly kind: "weekdays"; readonly days: readonly RuleWeekday[] }
  | { readonly kind: "interval"; readonly n: number; readonly unit: "day" | "week" | "month" | "year" }
  | { readonly kind: "month_on"; readonly every: number; readonly day: number }
  | { readonly kind: "month_last"; readonly every: number }
  | { readonly kind: "month_weekday"; readonly every: number; readonly nth: RuleNth; readonly day: RuleWeekday }
  | { readonly kind: "year_on"; readonly month: number; readonly day: number };

/** session::api (recurrence `Nth`): which of a month's weekdays a rule falls on. */
export type RuleNth = "first" | "second" | "third" | "fourth" | "last";

/** session::api (recurrence `Rule`): a task's `@every` rule, with the next instance's date. */
export interface Recurrence {
  /** The canonical rule as written in `@every(…)`, e.g. `monday,friday` or `2w!`. */
  readonly rule: string;
  readonly repeat: RuleRepeat;
  /** `!`: counted from the completion date. */
  readonly from_completion: boolean;
  /** The date the next instance would be due if the task were completed today, or null. */
  readonly next: PlainDate | null;
}

/** session::api: the status toggle's choice on a task list (06 "Status toggle", R-3.6.45). */
export type StatusChoice = "open" | "done" | "all";

/**
 * query::Assignee: a list's "Assigned to" choice (R-3.6.68, R-3.10.28), the `assign:` term the
 * core ANDs with the list's query: `"me"` (`assign:me`), `"none"` (`assign:none`) or a handle
 * (`assign:<handle>`, a person as `sam`, an agent as `agent:claude`, R-3.2.33).
 */
export type AssignChoice = "me" | "none" | { readonly handle: string };

/** What to list. Built-in views are named, so their definitions stay in the core (02). */
export type TaskQuery =
  | { readonly kind: "builtin"; readonly view: "inbox" | "today" | "upcoming" }
  | { readonly kind: "project"; readonly key: string }
  /** A query in the 02-queries.md language (a view note or a `query` block). */
  /**
   * `limit`: at most this many rows the query matches itself, the first in its order, per vault
   * (the blocker search, R-3.6.69). In To do, the ticked subtasks under the kept rows come on top
   * of the limit (R-3.2.41).
   */
  | { readonly kind: "query"; readonly text: string; readonly limit?: number };

/** CONFIRMED (query/error.rs `ParseError`): a query that doesn't parse; key `query.<kind>`. */
export interface QueryParseError {
  readonly kind: string;
  readonly start: number;
  readonly end: number;
}

/** query::ast `SortKey`: a `sort:` key. */
export type SortKey = "due" | "start" | "done" | "completed" | "priority" | "title" | "path" | "project";

/** session::api `VaultQueryError`: a vault whose query didn't parse, in an "All vaults" list. */
export interface VaultQueryError {
  readonly vault: VaultId;
  readonly error?: QueryParseError;
}

/** session::api `TaskQueryResult`: a task list, or why the query doesn't parse. */
export interface TaskQueryResult {
  readonly ok: boolean;
  readonly tasks?: readonly TaskRow[];
  readonly error?: QueryParseError;
  /** The query's `sort:` keys, which the core's merge of several vaults' lists orders by. */
  readonly sort?: readonly SortKey[];
  /** The list's `group:` (R-3.6.30); absent when it isn't grouped. */
  readonly group?: TaskGroup;
  /** With `group: status`, the vault's statuses in config order, which the core's merge orders the groups by (R-3.2.25). */
  readonly statuses?: readonly string[];
  /** In a list of several vaults, each vault whose query didn't parse; `tasks` are the others' (R-3.6.31). */
  readonly failed?: readonly VaultQueryError[];
  /** The query names a status other than open (`is:done`…): `status` was ignored, and the list shows no toggle. */
  readonly status_fixed: boolean;
  /** The fields the list gives a new task from its "Add task" row (Today: due today; a project: its key; §Q8). */
  readonly defaults: CaptureDefaults | null;
}

/** session::context `ContextOptions` (R-3.10.34, R-3.3.89): every field may be left out. */
export interface ContextOptions {
  /** The tiers to give by name; absent gives every one (the detail panel reads only `attached`). */
  readonly include?: readonly ContextTier[];
  /** Found items to leave out: notes by path (`Venue.md`), sections as `path#heading`, tasks by id, a task without an id as `path:line`; a path names the note, not the tasks in it. The task and its `Context:` list are never left out. */
  readonly exclude?: readonly string[];
}

/** session::context `ContextTier`: where an item comes from, in rank order. */
export type ContextTier = "task" | "attached" | "answers" | "linked" | "project" | "neighbours" | "related" | "recent" | "rules";

/** session::context `ContextKind`: `text` is a bullet of the `Context:` list the person wrote for the agent. */
export type ContextKind = "text" | "note" | "task" | "file" | "change";

/** session::context `ContextReason`: why an item is in the pack; the app words it from its catalogue. */
export type ContextReason =
  | { readonly kind: "task" }
  /** `by`: the actor that wrote the list's bullet (`app`, `agent:claude`, `user:sam`), null when history doesn't say. */
  | { readonly kind: "attached"; readonly by: string | null }
  | { readonly kind: "blocker" }
  | { readonly kind: "blockerNote" }
  | { readonly kind: "linked" }
  | { readonly kind: "linksHere" }
  | { readonly kind: "projectOverview"; readonly project: string }
  | { readonly kind: "projectDecision"; readonly project: string }
  | { readonly kind: "projectOutcome"; readonly project: string }
  | { readonly kind: "parent" }
  | { readonly kind: "sibling" }
  | { readonly kind: "waiting" }
  /** `tasks`: how many similar tasks, since completed, agents read it while working on (R-3.10.34). */
  | { readonly kind: "readBySimilar"; readonly tasks: number }
  | { readonly kind: "matches"; readonly words: readonly string[] }
  | { readonly kind: "changed" }
  | { readonly kind: "rules" };

/**
 * session::context `ContextEntry`: one item of a pack: the task or a text bullet as text, else a
 * link (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links).
 */
export interface ContextEntry {
  readonly kind: ContextKind;
  readonly path: NotePath;
  readonly line: number | null;
  readonly id: string | null;
  readonly heading: string | null;
  readonly title: string;
  readonly reason: ContextReason;
  readonly tier: ContextTier;
  /** The task as written; a text bullet word for word; the words after a link bullet's link; a task's Outcome; a change's line. Never another note's content. */
  readonly text: string;
  /** What `exclude` takes to name exactly this item (R-3.10.34), as the core gives it. */
  readonly name: string;
}

/** session::context `ContextPack` (R-3.10.34). */
export interface ContextPack {
  readonly task: { readonly id: TaskId | null; readonly path: NotePath; readonly line: number; readonly title: string };
  readonly items: readonly ContextEntry[];
}

/** session::api `AttachedNote`: a note attached to a task (R-3.6.39). */
export interface AttachedNote {
  readonly path: NotePath;
  readonly title: string;
}

/** session::api `TaskDetail` (06 "Task detail panel"). */
export interface TaskDetail {
  readonly task: TaskRow;
  /** The prose (CONFIRMED `DescriptionLine.text`): the description lines outside the `Comments:`,
   * `Log:` and `Context:` lists, the Outcome and a run's `Inputs:` (SPEC R-3.1.61), shown as text. */
  readonly description: readonly string[];
  readonly subtasks: readonly TaskRow[];
  readonly backlinks: readonly Backlink[];
  readonly history: readonly ChangeEntry[];
  /** The non-note files linked from the task's line and its subtree, in order, each once. */
  readonly attachments: readonly NotePath[];
  /** The notes attached to it: those its `Context:` list links to, resolved, in order, each once (R-3.6.39). */
  readonly notes: readonly AttachedNote[];
  /** The task's `@remind` values, in order. */
  readonly reminders: readonly DateValueText[];
  /** The tasks whose `@blocked-by` resolves to this one, in path and line order (R-3.2.34). */
  readonly blocks: readonly LinkedTask[];
  /** Its own Outcome (R-3.1.71), the text after `Outcome:`; null without one. */
  readonly outcome: string | null;
  /**
   * Its comments (R-3.1.89): those of its `Log:` and `Comments:` lists, in line order (oldest
   * first). The index in this list is what `edit_comment` and `delete_comment` take.
   */
  readonly comments: readonly TaskComment[];
  /** What each of its blockers that resolves answered, in `blocked_by` order (R-3.10.31). */
  readonly answers: readonly Answer[];
  /** The run it is in, the run's own task included (R-3.10.44); null outside a run. */
  readonly run: RunState | null;
  /** Its options when it is a decision (a direct subtask points at a section, R-3.1.77), in order; empty otherwise (R-3.10.44). */
  readonly options: readonly DecisionOption[];
}

/** format `Comment`: one comment of a task (R-3.1.89). */
export interface TaskComment {
  /** When it was written, as written: `YYYY-MM-DD HH:MM`, local in the vault's zone; null for a work log entry without a time. */
  readonly at: string | null;
  /** Who wrote it, the actor as written (`app`, `cli`, `agent:claude`, `user:…`); null for a work log entry without one. The app may edit and delete only those whose author is `app`. */
  readonly author: string | null;
  /** The text, its lines joined with `\n` (a blank line between paragraphs kept). */
  readonly text: string;
  /** The bullet's line in the note, 1-based. */
  readonly line: number;
  /** The comment's last line, 1-based. */
  readonly last_line: number;
}

/** session::api `RunState`: a run as a task's panel shows it (R-3.10.44). */
export interface RunState {
  /** The run's task (the one with `@procedure`), in the same note. */
  readonly task: RelatedTask;
  /** The `@procedure` value, as written. */
  readonly named: string;
  /** The procedure it names; null when that is no procedure of the vault. */
  readonly procedure: NoteSummary | null;
  /** How far along: the run's steps (its direct subtasks) closed, of how many. */
  readonly progress: Progress;
  /** The first open decision of the run: what it waits on. */
  readonly waiting: RelatedTask | null;
  /** Decisions decided whose branch is not in the run yet (decided in a plain editor): "Continue the run" adds them (R-3.1.79). */
  readonly pending: readonly RelatedTask[];
  /** Whether the procedure's steps changed since the run started (R-3.1.81): branches come from it as it is now. */
  readonly changed: boolean;
}

/** session::api `DecisionOption`: one option of a decision (R-3.10.44), what the decision dialog offers. */
export interface DecisionOption {
  /** Its number among the decision's direct subtasks, from 1: what `complete`'s `option` takes. */
  readonly number: number;
  readonly line: number;
  /** Its title without the arrow and the section link. */
  readonly label: string;
  /** The section it continues with; null for an option that only records the choice. */
  readonly section: string | null;
  readonly ticked: boolean;
}

/** session::api `Answer`: a blocker's Outcome, ticked options and linked notes (R-3.10.31). */
export interface Answer {
  /** The `@blocked-by` value: the blocker's `@id`. */
  readonly id: string;
  readonly outcome: string | null;
  /** Its done direct subtasks, in note order. */
  readonly ticked: readonly RelatedTask[];
  /** The notes the Outcome and the ticked options link to, each once. */
  readonly notes: readonly AnswerNote[];
}

/** session::api `AnswerNote`: a note an answer links to, with its text when at most 4 KiB. */
export interface AnswerNote {
  readonly path: NotePath;
  readonly title: string;
  readonly text: string | null;
}

/** session::api `Backlink`. */
export interface Backlink {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly title: string;
  readonly line: number;
  /** The linking line as plain text, for context. */
  readonly excerpt: string;
  /** Set when the link is in a task. */
  readonly task: { readonly title: string; readonly status: TaskStatus } | null;
}

/** index `LinkRef`: a link from the core's parse, as `resolveLink` takes it. */
export type LinkRef = Pick<Link, "kind" | "syntax" | "target">;

/**
 * index `LinkTarget`: what a link resolves to: a note, a task (its note and its index there), or a
 * vault file that is not a note (an attachment). A note wins over a file for one target.
 */
export type LinkTarget = { readonly note: NotePath } | { readonly task: readonly [NotePath, number] } | { readonly file: NotePath };

/** session `AddedAttachment`: where the core wrote an added file, and the link to insert for it. */
export interface AddedAttachment {
  readonly path: NotePath;
  /** `![[<full vault path>]]`, inserted at the cursor by the caller (R-3.1.59). */
  readonly link: string;
}

/** session `AttachmentInfo`: a vault file that is not a note, with the notes that link to it. */
export interface AttachmentInfo {
  readonly path: NotePath;
  /** Bytes. */
  readonly size: number;
  readonly linkedFrom: readonly NotePath[];
}

/** session `FileInfo`: one vault file that is not a note, for its page (R-3.6.63): its size and
 * the notes linking to it, with their titles. */
export interface FileInfo {
  readonly path: NotePath;
  /** Bytes. */
  readonly size: number;
  readonly linkedFrom: readonly NoteSummary[];
}

/** A project's status (`status:` in its `index.md`, R-3.1.67); `paused` counts as active. */
export type ProjectStatus = "active" | "paused" | "done" | "archived";

/** session::api `ProjectSummary`. */
export interface ProjectSummary {
  readonly vault: VaultId;
  readonly key: string;
  readonly title: string;
  readonly path: NotePath;
  /**
   * The open tasks the project's own list holds, sub-projects included (R-3.2.31): a subtask is
   * part of its parent's work and is not counted where its parent task is in the project too,
   * while one filed into another project by its own `@project` counts there (product owner
   * 2026-12-04, R-3.6.60).
   */
  readonly open_tasks: number;
  /** Its own status (R-3.1.67); `listProjects` lists every project whatever its status (R-3.10.24). */
  readonly status: ProjectStatus;
  /** The project's folder (R-3.1.36), e.g. `projects/Website`; `path` is always `<folder>/index.md`. */
  readonly folder: string;
  /** The folder's `index.md` when it exists. */
  readonly index: NotePath | null;
}

export interface NoteSummary {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly title: string;
}

/** session::api `ProcedureSummary`: a note marked `type: procedure` (R-3.1.77, R-3.10.43). */
export interface ProcedureSummary {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly title: string;
  /** The key of the project whose folder holds it; null for a vault-wide procedure. */
  readonly project: string | null;
  /** Its inputs, in the order "Start procedure" asks for them. */
  readonly inputs: readonly string[];
}

/** The per-note procedure problems lint reports (R-3.1.80), each named by its stable code. */
export type ProcedureProblemCode = "procedure-missing-section" | "procedure-unknown-input" | "procedure-invalid-inputs";

/** session::api `ProcedureProblem` (R-3.10.52): one per-note problem of a procedure being written. */
export interface ProcedureProblem {
  readonly code: ProcedureProblemCode;
  readonly severity: "error" | "warning";
  /** The 1-based line it is on. */
  readonly line: number;
  /** The section an option names, or the input a `{{…}}` names; null for `inputs:`. */
  readonly name: string | null;
}

/** session::api `ProcedureCheck` (R-3.10.52): a procedure being written, as the core reads its text. */
export interface ProcedureCheck {
  /** The inputs `inputs:` lists, in order. */
  readonly inputs: readonly string[];
  /** How many steps: the top-level tasks of the main path and of every section. */
  readonly steps: number;
  /** Its `##` sections' names, in order. */
  readonly sections: readonly string[];
  /** How many decision points it has (R-3.1.77). */
  readonly decisions: number;
  /** Its per-note problems, in the order of their lines. */
  readonly problems: readonly ProcedureProblem[];
}

/** session::api `RunPreviewRequest` (R-3.10.54): the fields `start_procedure` takes. */
export interface RunPreviewRequest {
  readonly procedure: NotePath;
  /** The values by input; an empty one is not sent, so the run keeps its `{{name}}` (R-3.1.78). */
  readonly inputs: Readonly<Record<string, string>>;
  /** Where the run would go; null for the default. */
  readonly target: TaskTarget | null;
  /** The run's title; absent or null: the procedure's title, then `: ` and the first input given. */
  readonly title?: string | null;
}

/** ops `PreviewOption`: one option of a previewed decision. */
export interface PreviewOption {
  readonly label: string;
  /** The section it leads to, as the procedure's heading spells it; null for one that only records the choice. */
  readonly section: string | null;
}

/** ops `PreviewStep` (R-3.10.54): one step as its task would be written. */
export interface PreviewStep {
  /** 0 right under the run's task (or at a section's top level). */
  readonly depth: number;
  /** The line without its tokens, the inputs filled in. */
  readonly title: string;
  readonly due: DateValueText | null;
  readonly start: DateValueText | null;
  /** The first `@remind`. */
  readonly remind: DateValueText | null;
  /** Whether it is a decision point (R-3.1.77). */
  readonly decision: boolean;
  /** A decision's options, in order; empty otherwise. */
  readonly options: readonly PreviewOption[];
}

/** ops `PreviewSection`: a section as deciding an option for it would add it today (R-3.1.79). */
export interface PreviewSection {
  readonly name: string;
  readonly steps: readonly PreviewStep[];
}

/** ops `RunPreview` (R-3.10.54): what starting a procedure would write, nothing written. */
export interface RunPreview {
  /** The run's title, without the link to the procedure. */
  readonly title: string;
  /** Where it goes: the target given, else the default. */
  readonly target: TaskTarget;
  readonly steps: readonly PreviewStep[];
  /** Every `##` section of the procedure, in order. */
  readonly sections: readonly PreviewSection[];
}

/** session::api `Bookmark`: one bookmark, a list item of the bookmarks note and its first link (R-3.3.99). */
export interface Bookmark {
  /** Its line in the bookmarks note, 1-based: what `unbookmark` and `move_bookmark` take. */
  readonly line: number;
  readonly link: LinkQuery;
  /** The link's own text (`[[Plan|text]]`), if any. */
  readonly text: string | null;
  /** What it points at now; `missing` when nothing (shown as missing, never dropped). */
  readonly state: LinkState;
}

/** session::api `Bookmarks`: the vault's bookmarks in the note's order (R-3.3.99). */
export interface Bookmarks {
  readonly vault: VaultId;
  /** The bookmarks note, whether it exists or not. */
  readonly path: NotePath;
  readonly items: readonly Bookmark[];
}

/** format::template `Expanded`: a template's text with its variables filled in, and where `{{cursor}}` was (R-3.10.39). */
export interface TemplateText {
  readonly text: string;
  /** A UTF-8 byte offset into `text`, or null without a `{{cursor}}`. */
  readonly cursor: number | null;
}

/**
 * session::api `FolderEntry`: one folder of the notes tree (06 "Notes tree"), from `listFolders`:
 * every folder holding a note or another file at any depth, and every empty folder, parents
 * before children, in path order (R-3.10.14).
 */
export interface FolderEntry {
  readonly vault: VaultId;
  /** `""` is the vault's root. */
  readonly path: string;
  /** The folder's own name; the vault's name for the root (R-3.10.14). */
  readonly name: string;
  /** Its direct child folders' paths, alphabetical. */
  readonly folders: readonly string[];
  /** The notes directly in it, by file name (R-3.6.41). */
  readonly notes: readonly NoteSummary[];
  /** The files directly in it that are not notes, by file name (R-3.10.14, R-3.1.68). */
  readonly files: readonly FileSummary[];
}

/** session::api `FileKind`: what a file that is not a note is, by its extension (R-3.10.14). */
export type FileKind = "pdf" | "image" | "other";

/** session::api `FileSummary`: a file that is not a note, as the notes tree lists it (R-3.10.14). */
export interface FileSummary {
  readonly path: NotePath;
  /** The file name, with its extension. */
  readonly name: string;
  readonly kind: FileKind;
  /** Its size in bytes. */
  readonly size: number;
}

/** session::api `SearchKind`, `SearchHit`: `[[` autocomplete and the capture pickers (R-3.2.24). */
export type SearchKind = "notes" | "headings" | "tasks";
export interface SearchHit {
  readonly kind: SearchKind;
  readonly vault: VaultId;
  readonly path: NotePath;
  /** The note title, heading text or task title. */
  readonly label: string;
  /** What to write inside `[[…]]`: `Note`, `Note#Heading`, or a task's `@id` link; empty for a task without an id, given one when chosen (R-3.6.21). */
  readonly insert: string;
  /** For a task: where it is, so one without an id can be given one (`ensure_id`); absent or null for notes and headings. */
  readonly task?: TaskRef | null;
}

/** session::api `LinkTo`: what a link is to point at (R-3.10.38). */
export type LinkTo =
  | { readonly kind: "note"; readonly path: NotePath; readonly heading?: string | null }
  | { readonly kind: "task"; readonly id: TaskId }
  | { readonly kind: "web"; readonly address: string }
  /** A file that is not a note, by its path (R-3.3.99). */
  | { readonly kind: "file"; readonly path: NotePath };

/** session::api `LinkQuery`: a link as the parse gives it, to get its state (R-3.10.38). */
export interface LinkQuery {
  readonly kind: LinkRef["kind"];
  readonly syntax: LinkRef["syntax"];
  readonly target: string;
  readonly heading?: string | null;
  /** The note it is written in, when not the call's `from`: a task list asks for all its titles' links at once (R-3.6.96). */
  readonly from?: NotePath | null;
}

/** session::api `LinkState`: what a link points at now, for its chip (R-3.10.38). */
export type LinkState =
  | { readonly kind: "note"; readonly path: NotePath; readonly title: string; readonly heading_found: boolean | null }
  | {
      readonly kind: "task";
      readonly path: NotePath;
      readonly line: number;
      readonly title: string;
      readonly status: TaskStatus;
      readonly status_name: string | null;
      readonly blocked: boolean;
      readonly held_by: readonly string[];
    }
  | { readonly kind: "file"; readonly path: NotePath; readonly file_kind: FileKind }
  | { readonly kind: "web"; readonly address: string }
  | { readonly kind: "missing" };

/** session::api `PreviewPart`: a piece of a preview card's line, as the core parsed the note (R-3.10.38): plain text, a link as its chip names it, an embed by its file's name. */
export type PreviewPart =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "link"; readonly text: string }
  | { readonly kind: "embed"; readonly name: string };

/** session::api `LinkPreview`: what a link's preview card shows (R-3.10.38). */
export type LinkPreview =
  | {
      readonly kind: "note";
      readonly path: NotePath;
      readonly title: string;
      readonly folder: string | null;
      /** Its first lines after the title (at most 5 lines, 300 characters), each as parts. */
      readonly lines: readonly (readonly PreviewPart[])[];
    }
  | { readonly kind: "task"; readonly task: TaskDetail }
  | { readonly kind: "file"; readonly path: NotePath; readonly file_kind: FileKind }
  | { readonly kind: "web"; readonly address: string };

/** session::api `NoteEmbed`: an embedded note's text, cut and parsed (R-3.10.40). */
export interface NoteEmbed {
  readonly path: NotePath;
  readonly title: string;
  /** The heading whose section this is, as the note writes it; null for the whole note. */
  readonly heading: string | null;
  /** The heading's line (1-based), where "Open" puts the cursor; null for the whole note. */
  readonly line: number | null;
  /** The note's line (1-based) that `text` starts at. */
  readonly start_line: number;
  /** The lines drawn (at most 300), as written. */
  readonly text: string;
  /** Lines were cut off at the end. */
  readonly truncated: boolean;
  /** The core's parse of `text`. */
  readonly parsed: ParsedNote;
  /** What each of `parsed.links` points at now, in order. */
  readonly link_states: readonly LinkState[];
  /** The embeds alone on their lines in `text` that are not files, by line (1-based, in `text`). */
  readonly embeds: readonly { readonly line: number; readonly embed: Embed }[];
}

/** session::api `Embed`: what a note embed draws (R-3.10.40), or why it draws as a link. */
export type Embed =
  | ({ readonly kind: "note" } & NoteEmbed)
  | { readonly kind: "missing" }
  | { readonly kind: "missing_heading"; readonly path: NotePath; readonly title: string; readonly heading: string }
  /** A note already drawn above it. */
  | { readonly kind: "cycle"; readonly path: NotePath; readonly title: string }
  /** Deeper than three embeds. */
  | { readonly kind: "too_deep"; readonly path: NotePath; readonly title: string }
  /** Past the notes one embed draws. */
  | { readonly kind: "limit"; readonly path: NotePath; readonly title: string }
  /** A file that is not a note. */
  | { readonly kind: "file"; readonly path: NotePath };

/** session::api `SearchScope`: what a ranked search returns (R-3.2.29, R-3.2.48: `files` is PDF pages). */
export type SearchScope = "all" | "notes" | "tasks" | "files";

/** session::api `SearchRequest`: a ranked search (R-3.2.29; R-3.6.54 quick open, R-3.6.55 search). */
export interface SearchRequest {
  /** Words and `"phrases"` for the full text; query-language terms (`#tag`, `due:`, `is:`, 02) filter. */
  readonly text: string;
  readonly kind?: SearchScope;
  /** Quick open: notes by title and path only. */
  readonly titles?: boolean;
  /** Tasks' To do · Done · All; null or absent is all. A status term in `text` wins. */
  readonly status?: StatusChoice | null;
  /** A vault path prefix (as `in:`). */
  readonly folder?: string | null;
  /** A project key; its sub-projects included (as `project:`). */
  readonly project?: string | null;
  /** The most hits; null or absent is 20. */
  readonly limit?: number | null;
  /** The UI language (a catalogue locale), whose stemmer the device's index uses. */
  readonly locale?: string | null;
}

/** session::api `HitKind`: `file` is a PDF's page (R-3.2.48). */
export type HitKind = "note" | "task" | "file";

/** session::api `RankedHit`: one hit, best first. */
export interface RankedHit {
  readonly kind: HitKind;
  readonly vault: VaultId;
  readonly path: NotePath;
  /** 1-based: the task's line, or the note's first line with a matched word (1 for a title or path match). */
  readonly line: number;
  readonly title: string;
  /** The text around the matched words, whitespace collapsed. */
  readonly snippet: string;
  /** The matched words in `snippet`, UTF-8 byte spans in order (./spans.ts for UTF-16). */
  readonly highlights: readonly Span[];
  readonly score: number;
  /** A task hit's row; null for a note. */
  readonly task: TaskRow | null;
  /** A PDF hit's best page, 1-based (R-3.2.48); null for a note or task. */
  readonly page: number | null;
  /** A PDF hit's other matching pages, best first; [] otherwise. */
  readonly more_pages: readonly number[];
}

/** pdf `PdfState`: where a PDF's reading stands (R-3.2.48). */
export type PdfState = "partial" | "done" | "encrypted" | "unreadable" | "too-large";

/** pdf `SkipReason`: why a PDF's page was skipped. */
export type PdfSkipReason = "time" | "memory" | "crash" | "too-much-text";

/** pdf::cache `SkippedPage`. */
export interface SkippedPage {
  readonly page: number;
  readonly reason: PdfSkipReason;
}

/** session::api `PdfNotRead`: a PDF not fully read (R-3.2.48). */
export interface PdfNotRead {
  readonly path: NotePath;
  readonly state: PdfState;
  /** Its pages; 0 until it was opened. */
  readonly pages: number;
  /** Pages 1 to this one were read or skipped; 0 for none. */
  readonly read_to: number;
  readonly skipped: readonly SkippedPage[];
}

/** session::api `PdfStatus`: how far a vault's PDFs were read on this device (R-3.2.48). */
export interface PdfStatus {
  readonly total: number;
  readonly done: number;
  readonly partial: number;
  readonly pending: number;
  /** Read to the end or found not readable: what "N of M read" counts (R-3.3.76). */
  readonly read: number;
  readonly skipped_pages: number;
  /** Pages of PDFs in the index. */
  readonly pages: number;
  /** The PDFs not fully read, in path order. */
  readonly not_read: readonly PdfNotRead[];
}

/** session::api `SearchIndexStatus`: a vault's search index on this device (R-3.3.76, R-3.2.48). */
export interface SearchIndexStatus {
  readonly vault: VaultId;
  /** `disk` or `memory`. */
  readonly storage: string;
  readonly language: string;
  readonly notes: number;
  readonly tasks: number;
  readonly bytes: number;
  readonly updated: string | null;
  readonly pdfs: PdfStatus;
  /** Whether PDFs are being read now. */
  readonly scanning: boolean;
}

/** session::api `SearchResult`. */
export interface SearchResult {
  /** Best first, at most the request's limit (merged across vaults by score). */
  readonly hits: readonly RankedHit[];
  /** How many hits there were before the limit. */
  readonly total: number;
  /** The words and phrases searched as full text, as typed ("No hits for …"). */
  readonly words: readonly string[];
  /** The canonical text of the query-language filter applied, or null. */
  readonly filter: string | null;
}

/**
 * session::api `Op` (the subset the UI uses): the core turns each into minimal line edits
 * (CLAUDE.md "Minimal writes"), adding an `@id` when it touches a task. `move` places the task
 * before `before` (which must be in `note`, R-3.6.16), or at the end of `note` when it is null.
 */
export type Op =
  /**
   * With `outcome`, the Outcome the person wrote is written under the task in the same change (R-3.1.71); null or blank writes none.
   * With `option` (its number among the direct subtasks from 1, or its label or title), that option is ticked in the same change,
   * the other direct subtasks not cancelled already are cancelled, and a run's decision continues with the chosen branch (R-3.1.79, R-3.10.43).
   */
  | { readonly kind: "complete"; readonly task: TaskRef; readonly outcome?: string | null; readonly option?: string }
  /** Completes every open subtask, at any depth, in one change; the task itself stays as it is (R-3.10.28). */
  | { readonly kind: "complete_subtasks"; readonly task: TaskRef }
  | { readonly kind: "reopen"; readonly task: TaskRef }
  | { readonly kind: "cancel"; readonly task: TaskRef }
  /** R-3.1.66: a status the vault defines, or null (no status); either reopens a closed task first. */
  | { readonly kind: "set_status"; readonly task: TaskRef; readonly status: string | null }
  /** R-3.10.38, R-3.6.21: gives the task an `@id` when it has none (one line-local write, in history); the result's `task` carries the id. */
  | { readonly kind: "ensure_id"; readonly task: TaskRef }
  /** R-3.10.29: `@blocked-by(<the blocker's id>)` on the task's line; the blocker gets an `@id` when it has none. */
  | { readonly kind: "add_blocker"; readonly task: TaskRef; readonly blocker: TaskRef }
  /** R-3.10.29: removes every `@blocked-by(<id>)` from the task's line. */
  | { readonly kind: "remove_blocker"; readonly task: TaskRef; readonly id: string }
  /** R-3.10.30 "Take this": the conditional claim, refused (`conflict`, refusal `claimRefused`) when someone else holds the task, or it is closed, blocked or has another status unless `force`. */
  | { readonly kind: "claim_task"; readonly task: TaskRef; readonly force?: boolean }
  /** R-3.10.30 "Release claim": the claim status removed, the assignee the claim added taken off. */
  | { readonly kind: "release_claim"; readonly task: TaskRef }
  | { readonly kind: "set_title"; readonly task: TaskRef; readonly title: string }
  /**
   * The in-place title edit (R-3.7.15): its first new `#Name` is read as capture reads it (preview it
   * with `titleProject`); one that does not exist needs `unknown_project` (`invalid` without it).
   */
  | {
      readonly kind: "edit_title";
      readonly task: TaskRef;
      readonly title: string;
      readonly unknown_project?: UnknownProject | null;
      readonly project_name?: string | null;
      readonly project_folder?: string;
    }
  | { readonly kind: "set_due"; readonly task: TaskRef; readonly due: PlainDate | null }
  /** The time of the task's `@due` (`HH:MM` on the device's clock, stored in UTC; or null for the date alone); the date stays (R-3.1.62). */
  | { readonly kind: "set_due_time"; readonly task: TaskRef; readonly time: string | null }
  | { readonly kind: "set_priority"; readonly task: TaskRef; readonly priority: Priority | null }
  | { readonly kind: "set_project"; readonly task: TaskRef; readonly project: string }
  /**
   * "No project" (the project picker): the task's `@project` token goes, and a top-level task whose
   * project is its folder's moves to the Inbox. A subtask with its parent's project is `invalid`.
   */
  | { readonly kind: "clear_project"; readonly task: TaskRef }
  /** Sets (or, with `repeat` null, removes) the task's `@every` rule from its parts; the core writes the canonical text (R-3.10.21). */
  | { readonly kind: "set_repeat"; readonly task: TaskRef; readonly repeat: RuleRepeat | null; readonly from_completion: boolean }
  /** Changes tokens in place (`@start`, `@remind`, `@assign`, a due with a time); others stay. */
  | { readonly kind: "update_task"; readonly task: TaskRef; readonly changes: readonly FieldChange[] }
  /** Replaces the task's prose (none removes it), keeping its lists, Outcome and inputs (SPEC R-3.1.61). */
  | { readonly kind: "set_description"; readonly task: TaskRef; readonly lines: readonly string[] }
  /**
   * R-3.10.34, R-3.1.72: edits the task's `Context:` list: every bullet stays as written but those
   * a link of `remove` names; each of `add` (a link, a task id or a note name) that names none of
   * them is appended, then each of `add_text` (a note for the agent) as a bullet without a link;
   * with `assign` (`agent:<name>`, "Give this to an agent", R-3.6.85) adds that assignee and an
   * `@id` in the same change.
   */
  | { readonly kind: "set_context"; readonly task: TaskRef; readonly add: readonly string[]; readonly add_text?: readonly string[]; readonly remove: readonly string[]; readonly assign?: string | null }
  /**
   * R-3.1.89, R-3.10.51: adds a comment to the task, a bullet of its `Comments:` list (made when
   * missing) with the time now in the vault's zone and the app (`app`) as its author; several
   * lines and paragraphs are kept. A blank text, or one that would read back as other markdown
   * (a task, heading, table, quote, rule or code block), is `invalid`.
   */
  | { readonly kind: "add_comment"; readonly task: TaskRef; readonly text: string }
  /**
   * R-3.1.89, R-3.10.51: changes the text of comment `index` (its place in `TaskDetail.comments`).
   * Only the app's own (`author` `app`): another's is `invalid` with the refusal `notOwnComment`;
   * with `expected` (its text as read), a comment that says something else now is `conflict`;
   * no comment at `index` is `notFound`. Its time and author stay as written.
   */
  | { readonly kind: "edit_comment"; readonly task: TaskRef; readonly index: number; readonly text: string; readonly expected?: string | null }
  /** R-3.1.89, R-3.10.51: deletes comment `index`, checked as `edit_comment` checks it; the `Comments:` line goes with the last comment. */
  | { readonly kind: "delete_comment"; readonly task: TaskRef; readonly index: number; readonly expected?: string | null }
  /** A new task with its tokens (`[key, value]`, null for a flag) at `target` (R-3.1.43). */
  | { readonly kind: "create_task"; readonly task: NewTask; readonly target: TaskTarget }
  /** Deletes the task line with its subtree, through history (undoable). */
  | { readonly kind: "delete_task"; readonly task: TaskRef }
  /** Moves the task line (and its subtree) before another task, in the same or another note. */
  | { readonly kind: "move"; readonly task: TaskRef; readonly before: TaskRef | null; readonly note: NotePath }
  | { readonly kind: "promote_to_note"; readonly task: TaskRef }
  /** "New note for this task" (R-3.6.160): a note titled after the task in its project's folder, else its note's, linked into its `Context:` list in one change; `created` is the note. */
  | { readonly kind: "new_note_for_task"; readonly task: TaskRef }
  /** Appends text to the end of the note (or under `heading`), each line a line of its own (R-3.1.57). */
  | { readonly kind: "append_to_note"; readonly path: NotePath; readonly text: string; readonly heading: string | null }
  | { readonly kind: "write_note"; readonly vault: VaultId; readonly path: NotePath; readonly expected: ContentHash; readonly text: string }
  /** `write_note` of a live session's text (R-3.6.177): its change also names the session and everyone else who typed in it (`user:<id>`). */
  | { readonly kind: "write_live_note"; readonly vault: VaultId; readonly path: NotePath; readonly expected: ContentHash; readonly text: string; readonly session: string; readonly coauthors: readonly Actor[] }
  /**
   * Resolves an open conflict (R-3.6.24) by its `Conflict.id`, as one undoable write of only its lines: `mine` removes the
   * callout, `both` turns the quote into plain text below, `theirs` replaces the local text with the quote (`conflict`
   * when `keep_theirs` is false: "Edit the note to choose"). A conflict copy: `mine` deletes the copy, `theirs` puts the
   * copy's content in place and deletes the copy, `both` is `invalid`.
   */
  | { readonly kind: "resolve_conflict"; readonly vault: VaultId; readonly path: NotePath; readonly conflict: string; readonly keep: ConflictKeep }
  // Notes, folders and projects (06 "Notes tree", R-3.1.36): `created` names what a create op
  // made; a name is made portable by the core, ` 2`, ` 3`… when a note's is taken. Each goes
  // through history (`changes`, undone newest first).
  /** `<folder>/<name>/index.md` marked `type: project`, with `# <name>` (`folder` "" is the root,
   * R-3.6.43); `invalid` when a project or folder has that name. */
  /** `key`: the key written into its `index.md`, for a project made from a `@project(key)` token (absent: the folder name's). */
  | { readonly kind: "create_project"; readonly name: string; readonly folder: string; readonly key?: string }
  /** Makes a folder a project: `type: project` in its `index.md`, created when missing (`created`; R-3.10.22). */
  | { readonly kind: "mark_project"; readonly folder: string }
  /** Makes a project folder a plain folder again; its `index.md` stays (R-3.10.22). */
  | { readonly kind: "unmark_project"; readonly folder: string }
  /** R-3.1.67: writes the project's `status:`; with `complete_open` completes its open tasks first, each its own change. */
  | { readonly kind: "set_project_status"; readonly folder: string; readonly status: ProjectStatus; readonly complete_open: boolean }
  /** `<folder>/<name>.md` with `# <name>` (`folder` "" is the root); with `template`, that template's expansion titled `name` (R-3.10.39). */
  | { readonly kind: "create_note"; readonly folder: string; readonly name: string; readonly template?: NotePath }
  /** A template's tasks with their subtasks, ids dropped and variables filled in, where `create_task` would put a task (R-3.10.39). */
  | { readonly kind: "add_tasks_from_template"; readonly template: NotePath; readonly target: TaskTarget }
  /**
   * Starts a procedure (R-3.1.78, R-3.10.43): one task for the run with the main path's steps as subtasks, filled in from `inputs`
   * (by name); `target` null: the procedure's project's note, else the Inbox; `title` null: the procedure's title and the first input.
   * The result's `task` is the run's task.
   */
  | {
      readonly kind: "start_procedure";
      readonly procedure: NotePath;
      readonly inputs: Readonly<Record<string, string>>;
      readonly target?: TaskTarget | null;
      readonly title?: string | null;
    }
  /** "Continue the run" (R-3.10.44): every pending branch of the run `task` is in (decided in a plain editor) added, as `lint --fix` does; nothing pending writes nothing. */
  | { readonly kind: "continue_run"; readonly task: TaskRef }
  /** "Mark as procedure": `type: procedure` in the note's frontmatter (R-3.10.43); another `type:` is refused. */
  | { readonly kind: "mark_procedure"; readonly note: NotePath }
  /** "New procedure" (R-3.1.90, R-3.10.43): `<folder>/<name>.md` holding the example procedure in the language `locale` picks, marked, in one change; named as `create_note` names a note. `created` is its path. */
  | { readonly kind: "create_procedure"; readonly folder: string; readonly name: string; readonly locale: string }
  /** "Unmark as procedure": the `type: procedure` line goes; the note stays (R-3.10.43). */
  | { readonly kind: "unmark_procedure"; readonly note: NotePath }
  /** `daily_template` in config.toml (R-3.3.98); null removes it. */
  | { readonly kind: "set_daily_template"; readonly template: NotePath | null }
  /** `history_days` in config.toml (R-3.3.100): 30 to 3650 days; null removes it (the default, 30). */
  | { readonly kind: "set_history_days"; readonly days: number | null }
  /** The starter templates the vault lacks, in `locale` (R-3.10.50), into the templates folder as an existing folder spells it; no note is overwritten. `files` in the result lists those written, empty when none was missing (all are there already). `invalid` where a case-folding storage spells a parent folder otherwise (R-3.10.16) or a starter name can't be written in the templates folder. */
  | { readonly kind: "add_starter_templates"; readonly locale: string }
  /** Bookmarks a note, a heading, a view or a file (R-3.3.99): one line appended to the bookmarks note, made when missing; nothing when bookmarked already. */
  | { readonly kind: "bookmark"; readonly target: LinkTo }
  /** Removes the bookmark on that line of the bookmarks note (R-3.3.99), when its link is still `link` (the item's `link` from `bookmarks`); another link on that line (the note changed since it was read) is `invalid` with field `link`. */
  | { readonly kind: "unbookmark"; readonly line: number; readonly link: LinkQuery }
  /** Moves the bookmark on `line` before the one on `before`, or to the end (null) (R-3.3.99), when its link is still `link`, as `unbookmark`. */
  | { readonly kind: "move_bookmark"; readonly line: number; readonly link: LinkQuery; readonly before: number | null }
  /** The day's note (session `OpenDailyNote`, R-3.3.98): made only when missing; its path is `created`. */
  | { readonly kind: "open_daily_note"; readonly date: PlainDate | null }
  /** A saved view (R-3.10.23, "Save as view" R-3.6.55): `<views folder>/<name>.md` with `# <name>`
   * and a `query` block holding `query`; `created` is its path. `invalid` for a query that doesn't
   * parse (field `query`) or an empty name (field `name`); `conflict` when that view exists. */
  | { readonly kind: "create_view"; readonly name: string; readonly query: string }
  /** Makes a real, empty folder (no file, no history change); `created` is its path (R-3.10.15). */
  | { readonly kind: "create_folder"; readonly path: string }
  /** Renames a note; links to it are rewritten (R-3.1.49). */
  | { readonly kind: "rename_note"; readonly path: NotePath; readonly to: NotePath }
  /** Moves a note into a folder ("" the root), keeping its file name; links are rewritten. */
  | { readonly kind: "move_note"; readonly path: NotePath; readonly folder: string }
  /** Renames or moves a folder with every file under it; links are rewritten. */
  | { readonly kind: "rename_folder"; readonly from: string; readonly to: string }
  /** Renames a note in its folder to a name as typed, made portable by the core; `created` is its new path (R-3.6.42). */
  | { readonly kind: "rename_note_as"; readonly path: NotePath; readonly name: string }
  /** Renames a folder in its parent to a name as typed, made portable by the core; `created` is its new path (R-3.6.42). */
  | { readonly kind: "rename_folder_as"; readonly from: string; readonly name: string }
  | { readonly kind: "delete_note"; readonly path: NotePath }
  | { readonly kind: "delete_folder"; readonly path: string }
  /** Renames a file that is not a note in its folder to a name as typed (made portable by the core), links rewritten; `created` is its new path (R-3.10.25). */
  | { readonly kind: "rename_file"; readonly path: NotePath; readonly name: string }
  /** Moves a file that is not a note into a folder ("" the root), keeping its name, links rewritten; `created` is its new path (R-3.10.25). */
  | { readonly kind: "move_file"; readonly path: NotePath; readonly folder: string }
  /** Deletes a file that is not a note through history; links to it stay as written (R-3.10.25). */
  | { readonly kind: "delete_file"; readonly path: NotePath };

/** ops::NewTask: a title and tokens, as `[key, value]` (null for a flag). */
export interface NewTask {
  readonly title: string;
  readonly tokens: readonly (readonly [string, string | null])[];
}

/** ops::Target: where a new task goes (R-3.1.43); the kinds the app writes (the core's `under` and `before` take its own task address). */
export type TaskTarget =
  | { readonly kind: "inbox" }
  | { readonly kind: "note"; readonly path: NotePath; readonly heading: string | null }
  | { readonly kind: "project"; readonly key: string; readonly section: string | null };

/** ops::FieldChange. */
export type FieldChange =
  | { readonly kind: "title"; readonly title: string }
  | { readonly kind: "set"; readonly key: string; readonly value: string | null }
  | { readonly kind: "add"; readonly key: string; readonly value: string | null }
  | { readonly kind: "remove"; readonly key: string }
  /** Removes every token with this key whose value, trimmed, is `value` (R-3.1.70, R-3.3.78). */
  | { readonly kind: "remove_value"; readonly key: string; readonly value: string };

/** session::api `ApplyResult`. */
/** merge/mod.rs `ConflictInfo`: a conflict callout a merge wrote (R-3.4.13). */
export interface ConflictInfo {
  readonly kind: "text" | "title" | "frontmatter";
  /** 1-based line of the callout's `> [!conflict]` line. */
  readonly line: number;
  readonly local: string;
  readonly remote: string;
  /** Whether the merge put a blank line after the callout to end its quote (R-3.6.24). */
  readonly separated: boolean;
}

/** session::api `NoteMerge`: a write merged onto a newer version of its note (R-3.10.6). */
export interface NoteMerge {
  readonly path: NotePath;
  /** The conflict callouts the merge wrote; empty when it merged cleanly. */
  readonly conflicts: readonly ConflictInfo[];
}

export interface ApplyResult {
  readonly files: readonly { readonly path: NotePath; readonly hash: ContentHash | null }[];
  /** The history entry, for undo. */
  readonly change: string | null;
  /** Completing a recurring task: its next instance (06 "Next: Mon 1 Dec" toast). */
  readonly next: TaskRow | null;
  /** promote_to_note and the create ops: the new note (create_project: its index.md). */
  readonly created: NotePath | null;
  /** Every history change the call made, in order; a multi-file op (delete_folder, rename_folder) makes several, undone newest first. */
  readonly changes: readonly string[];
  /** The task the last op acted on, where it is now. */
  readonly task?: TaskRef | null;
  /** Writes merged onto a newer version of their note, with the callouts each merge wrote. */
  readonly merges: readonly NoteMerge[];
  /** Who held the task the last op changed in the version the write replaced (R-3.10.30), for the "moved underneath" notice; null when nobody did. */
  readonly held_before?: Hold | null;
}

/** capture/mod.rs `Capture`, `Chip`, `Field` (session::api `CapturePreview`). */
export type CaptureField = "due" | "start" | "remind" | "every" | "priority" | "assign" | "target" | "project";
export interface CaptureChip {
  readonly span: Span;
  readonly field: CaptureField;
}
export interface CapturePreview {
  readonly title: string;
  readonly due: string | null;
  readonly start: string | null;
  readonly remind: readonly string[];
  readonly every: string | null;
  readonly p: string | null;
  readonly assign: readonly string[];
  readonly target: string | null;
  /** The `#Name` project typed (R-3.7.15): an existing one (with its key) or a new one. */
  readonly project?: CaptureProject | null;
  readonly chips: readonly CaptureChip[];
  readonly ignored: readonly Span[];
}

/**
 * capture `CaptureProject`: a `#Name` (or a typed `@project(key)`, `token`) in capture or a title
 * edit: the project it names, and whether it exists yet. One that doesn't is asked about ("Create
 * project “Name”?", docs/proposals/open-vaults-and-unknown-projects.md) and saved with the answer.
 */
export interface CaptureProject {
  /** The name as typed; for a token, its value (the key a project made from it keeps). */
  readonly name: string;
  readonly key: string | null;
  readonly exists: boolean;
  /** Whether a typed `@project(key)` token names it rather than a `#Name`. */
  readonly token?: boolean;
}

/**
 * session::api `UnknownProject`: the answer to "Create project “Name”?" (R-3.7.15): `create` makes it
 * (top level unless a folder is given) and files the task there; `drop` saves without it.
 */
export type UnknownProject = "create" | "drop";

/**
 * session::api `CaptureDefaults`: what a list's "Add task" row gives a new task (06 "Add task"): a due date, a
 * project (by key), a tag, a priority, a status. A `#Name` typed in the text wins over `project`,
 * a typed `@status(…)` over `status` (R-3.6.57).
 */
export interface CaptureDefaults {
  readonly due?: PlainDate;
  readonly project?: string;
  readonly tag?: string;
  readonly priority?: Priority;
  /** A status the vault defines (R-3.10.24), as its config spells it. */
  readonly status?: string;
}

export interface CaptureRequest {
  readonly vault: VaultId;
  /** What the user typed; the core parses it again with `ignored` and writes the line. */
  readonly text: string;
  /** Byte spans of chips the user turned back into text. */
  readonly ignored: readonly Span[];
  /** Picks the capture grammar (R-3.7.12). */
  readonly locale: string;
  /** The list's defaults, when added from an "Add task" row. */
  readonly defaults?: CaptureDefaults | null;
  /**
   * The order numeric dates are typed in (Settings → Date format, R-3.6.25): `dmy`, `mdy` or
   * `ymd`, read instead of the locale's order; absent or null: the locale's (R-3.7.12).
   */
  readonly date_order?: DateOrder | null;
  /** The folder a new `#Name` project is made in (R-3.7.15, R-3.6.43); absent or "": the vault's root. */
  readonly project_folder?: string;
  /**
   * "Add subtask" (R-3.6.158): the task the new one goes under, as its last subtask; `>Name` and
   * `#Name` are then title text and the defaults' project is not used. Absent or null: where the
   * text and the defaults say.
   */
  readonly parent?: TaskRef | null;
  /** The new task's description, a line each, written as written under it in the same save (R-3.10.8, R-3.6.167): no token read from it, blank lines dropped. */
  readonly description?: readonly string[];
  /**
   * The answer for a project the text names that does not exist (the preview's `project` with
   * `exists: false`). Absent or null: a new `#Name` is created, a typed `@project(key)` is refused
   * (`invalid`, field `unknown_project`, refusal `unknownProject`). `drop` in a list with a project
   * keeps the task in that list's project.
   */
  readonly unknown_project?: UnknownProject | null;
  /** The name `create` gives the project; absent or null: the `#Name` as typed, or the token's value. */
  readonly project_name?: string | null;
}

/** The order of day, month and year in a numeric date (`27.11.2026` is `dmy`). */
export type DateOrder = "dmy" | "mdy" | "ymd";

/**
 * CONFIRMED (session::api `ContextTextCheck`): what a text for whoever works on a task would be
 * written as in its `Context:` list (R-3.1.72, R-3.6.85): `text` the bullet's text (trimmed, a
 * leading list marker taken off); `empty` writes nothing; `link` starts with a link (attach it
 * as one); `markdown` would read back as a task, a quote or other markdown; `line_break` has one.
 */
export type ContextTextCheck =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "empty" }
  | { readonly kind: "link" }
  | { readonly kind: "markdown" }
  | { readonly kind: "line_break" };

export interface CaptureResult {
  readonly task: TaskRef;
  /** The new project's key, when a `#Name` made one. */
  readonly created_project: string | null;
  /** Whether the task went to the vault's Inbox. */
  readonly inbox: boolean;
  /** Every history change the save made, in order (undo them newest first). */
  readonly changes: readonly string[];
}

/**
 * history `Actor` as the core writes it: `app`, `cli`, `system`, `external`, `user:<id>`,
 * `device:<id>` or `agent:<name>` (docs/SPEC.md R-3.4.27).
 */
export type Actor = string;

/** history `ChangeOp`: what a change did to its file. */
export type ChangeOp = "create" | "modify" | "delete" | "rename";

/**
 * session::api `ChangeEntry`. TODO(core-api): a task-aware description (06 "a diff that
 * understands tasks") and the text diff.
 */
export interface ChangeEntry {
  readonly id: string;
  readonly vault: VaultId;
  readonly actor: Actor;
  /** RFC 3339 in UTC; formatted with Intl. */
  readonly at: string;
  readonly op: ChangeOp;
  /** The files it touched (a rename lists the old path too). */
  readonly paths: readonly NotePath[];
  /** False once the file has moved past this change. */
  readonly undoable: boolean;
  /** Review mode isn't in the core yet: always true. */
  readonly reviewed: boolean;
  /** When this outside write removed text another author's change of the last few minutes added (R-3.3.81, R-3.10.32): the feed flags it with Restore. */
  readonly overwrote: Overwrite | null;
  /** What it did to the note's tasks, in order (R-3.3.95, R-3.10.35). */
  readonly events: readonly ActivityEvent[];
  /** A live session's write: everyone else whose typing went into it (`user:<id>`, R-3.6.177); the core always says, empty when none. */
  readonly coauthors?: readonly Actor[];
  /** A live session's write: the session's id, the same in all its writes (R-3.6.177); null otherwise. */
  readonly session?: string | null;
}

/** session::api `ActivityCounts`: what an agent did in a span of time (R-3.10.37). */
export interface ActivityCounts {
  readonly completed: number;
  readonly created: number;
  /** Notes it changed, each once per day. */
  readonly edited: number;
  /** Blockers it added that ask a person now. */
  readonly asked: number;
}

/** session::api `AgentActivity`: one agent's activity in one vault by local day (R-3.10.37). */
export interface AgentActivity {
  readonly vault: VaultId;
  readonly name: string;
  /** The 7 local days ending today, oldest first; `day` is `YYYY-MM-DD`. */
  readonly days: readonly (ActivityCounts & { readonly day: string })[];
  /** Since the start of this week (the vault's week start). */
  readonly week: ActivityCounts;
}

/** session::api `ReadsFilter` (R-3.10.36). */
export interface ReadsFilter {
  /** RFC 3339; only reads at or after it. */
  readonly since?: string;
  /** Only this actor's reads (`agent:claude`). */
  readonly actor?: string;
}

/** vault::reads `ReadKind`. */
export type ReadKind = "task" | "context" | "note" | "backlinks";

/** session::api `AgentReads`: one agent's reads for one task on one UTC day (R-3.10.36). */
export interface AgentReads {
  /** The vault the reads were in, so groups from several vaults stay apart. */
  readonly vault: VaultId;
  readonly actor: Actor;
  readonly task: string | null;
  readonly task_title: string | null;
  readonly day: string;
  /** Oldest first. */
  readonly reads: readonly { readonly time: string; readonly kind: ReadKind; readonly path: string | null; readonly id: string | null }[];
}

/** history::EventKind: what a change did to one task (R-3.3.95). */
export type EventKind =
  | "created"
  | "removed"
  | "completed"
  | "reopened"
  | "cancelled"
  | "status"
  | "assigned"
  | "unassigned"
  | "blocker_added"
  | "blocker_removed"
  | "due"
  | "outcome"
  | "context"
  | "edited"
  | "claimed"
  | "released";

/** session::api `ActivityEvent` (R-3.10.35). */
export interface ActivityEvent {
  readonly kind: EventKind;
  /** The task's `@id`, if it has one. */
  readonly task: string | null;
  /** The task's title as of the change. */
  readonly title: string;
  /** The new status or due date (as written), or the assignee added (`assigned`) or taken off (`unassigned`); null when cleared or for other kinds. */
  readonly value: string | null;
  /** For a blocker event, the `@blocked-by` value. */
  readonly blocker: string | null;
  /** The blocker's title in the vault now, if a task has that id. */
  readonly blocker_title: string | null;
  /** For `blocker_added`: the blocker is a decision a person is to answer now (R-3.6.71). */
  readonly asks: boolean;
  /** For `context`: the bullets added to the task's `Context:` list, in written order. */
  readonly context: readonly string[];
}

/** session::api `Overwrite`: what an outside write replaced (R-3.10.32). */
export interface Overwrite {
  /** The changes whose added text it removed, oldest first. */
  readonly changes: readonly OverwrittenChange[];
  /** Their text is in the note again: no Restore. */
  readonly restored: boolean;
}

/** session::api `OverwrittenChange`. */
export interface OverwrittenChange {
  readonly id: string;
  readonly actor: Actor;
  /** RFC 3339 in UTC. */
  readonly at: string;
}

/** session::api `NoteVersion`: one version of a note, one change history keeps of it (R-3.10.41). */
export interface NoteVersion {
  /** The change that made it: what `readVersion` and `restoreVersion` take. */
  readonly change: string;
  readonly actor: Actor;
  /** RFC 3339 in UTC. */
  readonly at: string;
  readonly op: ChangeOp;
  /** Where the note was then (a rename: its new path). */
  readonly path: NotePath;
  /** For a rename or move, the path before. */
  readonly from: NotePath | null;
  /** The text after the change; for a delete, the text it removed. */
  readonly hash: ContentHash | null;
  /** How many changes compaction merged into it (0: one change; R-3.3.12). */
  readonly merged: number;
  /** The change it undid, if it was an undo. */
  readonly undoes: string | null;
  /** The version it brought back, if it was a restore. */
  readonly restores: string | null;
  /** That version's time, when history still has it. */
  readonly restores_at: string | null;
  /** Whether history still has its text. */
  readonly available: boolean;
  /** Whether it is the note's text now. */
  readonly current: boolean;
  /** What it did to the note's tasks (R-3.3.95). */
  readonly events: readonly ActivityEvent[];
}

/** session::api `VersionGroup`: one author's run of changes with no gap over 15 minutes (version-history §Q-a 2 (a)). */
export interface VersionGroup {
  readonly actor: Actor;
  /** The oldest change's time. */
  readonly start: string;
  /** The newest change's time. */
  readonly end: string;
  /** Newest first; the first is the entry's version. */
  readonly versions: readonly NoteVersion[];
}

/** session::api `NoteVersions`: a note's versions, newest first (R-3.10.41). */
export interface NoteVersions {
  readonly vault: VaultId;
  /** The note's path as the vault spells it. */
  readonly path: NotePath;
  readonly groups: readonly VersionGroup[];
  /** Whether history has older versions than the limit gave. */
  readonly more: boolean;
}

/** session::api `VersionText`: one version's text and the core's parse of it (R-3.10.41). */
export interface VersionText {
  readonly change: string;
  readonly path: NotePath;
  readonly text: string;
  readonly hash: ContentHash;
  readonly parsed: ParsedNote;
  /** "Compare with current": the lines from this version to the note's text now, in order (R-3.10.41). */
  readonly compare: readonly DiffLine[];
}

/** session::api `DiffLine`: one compared line, in both, only in the version (`removed`) or only in the text now (`added`). */
export interface DiffLine {
  readonly kind: "same" | "removed" | "added";
  readonly text: string;
}

/** session::api `DeletedNote`: a note deleted within the retention period (R-3.10.41). */
export interface DeletedNote {
  readonly vault: VaultId;
  readonly path: NotePath;
  /** Its title when deleted, when history still has its text. */
  readonly title: string | null;
  readonly deleted_at: string;
  readonly actor: Actor;
  /** The delete: `restoreVersion` with it brings the note back. */
  readonly change: string;
}

/** session::api `UndoSince`: which changes a bulk undo covers (R-3.10.42): one actor's or one kind's, at or after `since`, at or before `until` (default: now). */
export interface UndoSince {
  readonly since: string;
  /** Pass a dry run's `until` back, so the undo covers what it showed and nothing newer. */
  readonly until?: string;
  readonly actor?: Actor;
  readonly actorKind?: "people" | "agents" | "devices" | "apps";
}

/** session::api `UndoneChange`: a change a bulk undo took back (R-3.10.42). */
export interface UndoneChange {
  readonly change: string;
  readonly actor: Actor;
  readonly at: string;
  readonly op: ChangeOp;
  /** The file (a rename: its new path). */
  readonly path: NotePath;
  readonly from: NotePath | null;
  /** The undo's own change; null in a dry run. */
  readonly undo: string | null;
  /** Taken back on top of newer text with the clean 3-way merge. */
  readonly merged: boolean;
}

/** session::api `SkipReason`: why a bulk undo left a change (R-3.10.42). */
export type SkipReason = "moved_on" | "already_undone" | "unavailable" | "failed";

/** session::api `SkippedChange`: a change a bulk undo left as it is (R-3.10.42). */
export interface SkippedChange {
  readonly change: string;
  readonly actor: Actor;
  readonly at: string;
  readonly op: ChangeOp;
  readonly path: NotePath;
  readonly reason: SkipReason;
  /** For `failed`, what went wrong, in English, for logs. */
  readonly message: string | null;
}

/** session::api `BulkUndo`: what a bulk undo did or, as a dry run, would do (R-3.10.42); both lists newest first. */
export interface BulkUndo {
  readonly vault: VaultId;
  readonly dry_run: boolean;
  /** The newest time it covered: pass it back as `until` to undo what a dry run showed. */
  readonly until: string;
  readonly undone: readonly UndoneChange[];
  readonly skipped: readonly SkippedChange[];
}

export interface HistoryFilter {
  readonly since?: string;
  /** `people` counts `app` and `cli` (a person drove them); `apps` is other apps (`external`) (R-3.10.7). */
  readonly actorKind?: "people" | "agents" | "devices" | "apps";
  /** Only this actor's changes (`agent:claude`, R-3.10.7, R-3.10.33): an agent in any letter case of its name, anyone else exactly. */
  readonly actor?: Actor;
  readonly path?: NotePath;
  /** Only changes in review mode not yet marked as reviewed, filtered by the core before `limit`. */
  readonly unreviewed?: boolean;
  readonly limit?: number;
}

/** session::api `ConflictKind`: a callout about text, a task's title or a frontmatter entry (R-3.4.13), or a conflict copy of a file that is not a note (R-3.4.15). */
export type ConflictKind = "text" | "title" | "frontmatter" | "copy";

/** session::api `ConflictKeep`: what `resolve_conflict` keeps. */
export type ConflictKeep = "mine" | "theirs" | "both";

/**
 * session::api `Conflict`: an open conflict as `Session::conflicts` lists it (R-3.6.24, 06 "Conflicts"): a
 * `> [!conflict]` callout in a note, or a conflict copy of a file that is not a note.
 */
export interface Conflict {
  /** What `resolve_conflict` names it by; the same while the callout's lines are. */
  readonly id: string;
  readonly vault: VaultId;
  /** The note; for a copy, the file it is a copy of. */
  readonly path: NotePath;
  readonly note_title: string;
  readonly kind: ConflictKind;
  /** The callout's bytes in the note (a copy: empty). */
  readonly span: Span;
  /** The callout's 1-based `[!conflict]` line (a copy: 0). */
  readonly line: number;
  /** The version in place (the local side). */
  readonly mine: ConflictSide;
  /** The quoted version (a copy: the copy's). */
  readonly theirs: ConflictSide;
  /** Whether Keep theirs can be done; false: "Edit the note to choose" (app-sync §Q10). */
  readonly keep_theirs: boolean;
  /** For a copy: the copy; null otherwise. */
  readonly copy: NotePath | null;
}

/** session::api `ConflictSide`: one side's text (empty for a copy), who and when. */
export interface ConflictSide {
  readonly text: string;
  /** An actor (`device:…`, `app`) or the name a callout's header gives (`conflict copy (Dropbox)`). */
  readonly actor: Actor;
  readonly at: string;
}

// Bring your own sync (docs/proposals/bring-your-own-sync.md): what file sync tools and git leave.

/** sync_tools `SyncTool`: a file sync tool, by its stable name (never translated). */
export type SyncTool = "dropbox" | "syncthing" | "icloud_drive" | "onedrive" | "google_drive" | "git";

/** session::api `SyncConflictSource`: a tool's conflict copy (R-3.1.86) or git's markers in the note (R-3.1.87). */
export type SyncConflictSource =
  | { readonly kind: "copy"; readonly copy: NotePath; readonly tool: SyncTool }
  | { readonly kind: "markers"; readonly ours: string; readonly theirs: string };

/**
 * session::api `SyncConflict` as the conflict card shows it (R-3.6.142), with `differences`, the
 * line comparison the shell adds (`SyncConflictCard`, app/src-tauri/src/core.rs): `removed` only
 * in this note, `added` only in the other version.
 */
export interface SyncConflict {
  readonly vault: VaultId;
  readonly path: NotePath;
  readonly note_title: string;
  readonly source: SyncConflictSource;
  readonly this_text: string;
  readonly this_hash: ContentHash;
  readonly other_text: string;
  /** With markers: the note's hash again. */
  readonly other_hash: ContentHash;
  /** What Merge writes (R-3.4.31). */
  readonly merged: string;
  /** How many conflict callouts Merge writes. */
  readonly merge_conflicts: number;
  readonly differences: readonly DiffLine[];
}

/** session::api `SyncConflictChoice`. */
export type SyncConflictChoice = "merge" | "keep_this" | "keep_other";

/** session::api `ResolveSyncConflict`: the hashes as shown, so a version changed since is refused (`conflict`). */
export interface ResolveSyncConflict {
  readonly path: NotePath;
  /** The copy; null for git's markers. */
  readonly copy: NotePath | null;
  readonly choice: SyncConflictChoice;
  readonly this_hash: ContentHash;
  readonly other_hash: ContentHash;
}

/** session::api `SyncNotice` (R-3.6.141). */
export interface SyncNotice {
  readonly vault: VaultId;
  /** The tools found, git left out. */
  readonly tools: readonly SyncTool[];
  /** The tools that can't be told to skip `.allmend/local`. */
  readonly cannot_exclude: readonly SyncTool[];
  /** Whether Dropbox's ignore attribute is set on `.allmend/local`. */
  readonly dropbox_excluded: boolean;
  /** Whether this open made `.allmend/local` and set the attribute itself (R-3.3.118): the notice says so. */
  readonly dropbox_excluded_now: boolean;
  /** The line for the Syncthing folder's `.stignore`, when it is not there yet. */
  readonly stignore_line: string | null;
  /** Another computer's state this open found (R-3.3.116). */
  readonly foreign: { readonly from_device: string } | null;
  /** The one-time fix, to run in the vault's folder, when git already tracks `.allmend/local` (R-3.3.122, R-3.6.153); never run by the app. */
  readonly git_untrack: string | null;
}

/** session::api `GitSetup` (R-3.3.120). */
export interface GitSetup {
  readonly vault: VaultId;
  readonly repository: string;
  readonly attributes_needed: boolean;
  readonly attributes_line: string;
  /** The repository's config file. */
  readonly config: string;
  readonly config_needed: boolean;
  /**
   * The driver the config's `[merge "allmend"]` names now when it is not this program's (an allmend that moved): its
   * `driver` line is rewritten. Empty when the section names no driver; `null` when there is no such section or it
   * names this program.
   */
  readonly config_driver: string | null;
  readonly config_section: string;
  /** Whether this call wrote it. */
  readonly written: boolean;
}

/** The shell's `GitMerge` (R-3.6.143): what setting up git's merge writes, or no CLI in this build to run it. */
export type GitMerge = ({ readonly kind: "ready" } & GitSetup) | { readonly kind: "no_cli"; readonly repository: string };

/** Why a vault with a server is not syncing though the server may be up (R-3.4.35). */
export type SyncPause = "signedOut" | "accessLost";

/**
 * What the desktop shell tells of a vault's sync besides its state (R-3.4.35); absent where it does not apply
 * (the web client, a vault with no server).
 */
export interface SyncDetails {
  /** The server the vault syncs with. */
  readonly server?: string;
  /** The vault paths of the files the last round left out (§3.10, R-3.4.22), the too-large ones among them. */
  readonly skipped?: readonly string[];
  /** The vault paths of the files the server refused as over its size limit; each is also in `skipped`. */
  readonly tooLarge?: readonly string[];
  /** When the last round that reached the server ended well, in milliseconds since the Unix epoch. */
  readonly lastSync?: number;
  /** While Upload's first round pushes the vault: the files on the server so far of those to push (R-3.4.34). */
  readonly progress?: SyncProgress;
}

/** How far an Upload's push has got: `done` of `total` files (R-3.4.34, R-3.6.170). */
export interface SyncProgress {
  readonly done: number;
  readonly total: number;
}

/** 06-ux "Sync status". `local` is a vault with no server (phase 1). */
export type SyncStatus = SyncDetails &
  (
    | { readonly state: "local" }
    | { readonly state: "synced" }
    | { readonly state: "syncing" }
    /** Not reaching the server; `reason` when signed out or no longer let in, with the edits waiting. */
    | { readonly state: "offline"; readonly pending: number; readonly reason?: SyncPause }
    /**
     * `message` says what went wrong; `code` is the shell's error code (`certificate`, `remote`, `agentSignIn`,
     * `quota` for an upload past the vault owner's storage quota, R-3.8.21, R-3.6.169, ...).
     */
    | { readonly state: "error"; readonly message?: string; readonly code?: string }
  );

/** A vault's own sync state, in `core_sync_status`'s `vaults` (R-3.4.35). */
export type VaultSyncStatus = SyncStatus & { readonly vault: VaultId };

/**
 * `core_sync_status`: the state that needs the user most over every open vault (the sidebar's one indicator),
 * `vault` naming the vault it is, and each vault's own (the desktop shell, R-3.4.35).
 */
export type SyncSummary = SyncStatus & {
  readonly vault?: VaultId;
  readonly vaults?: readonly VaultSyncStatus[];
};

/** What the core pushes to the UI (the desktop shell's `core://event`; the web client refreshes). */
export type CoreEvent =
  | { readonly kind: "vaultChanged"; readonly vault: VaultId; readonly paths: readonly NotePath[] }
  /** The device's time zone changed: today, overdue and every time shown follow it (R-3.6.32). */
  | { readonly kind: "timeZoneChanged" }
  /** A vault's sync state changed (the desktop shell names the vault, R-3.4.35). */
  | { readonly kind: "syncStatus"; readonly vault?: VaultId; readonly status: SyncStatus };

// Insights (R-3.10.47; docs/proposals/insights.md): the link graph, note health and stats.

/** index `GraphNodeKind`. */
export type GraphNodeKind = "note" | "task" | "cluster";

/** index `GraphNode`: one node of a graph answer (R-3.2.37). */
export interface GraphNode {
  readonly kind: GraphNodeKind;
  /** The note; for a task, its note; for a cluster, its folder. */
  readonly path: NotePath;
  /** A task's position in its note's tasks. */
  readonly task: number | null;
  readonly title: string;
  readonly status: TaskStatus | null;
  /** Hops from the centre (0 for the centre and its tasks, and in an overview). */
  readonly depth: number;
  /** Links from other notes into the note (a cluster: into its notes from outside it). */
  readonly backlinks: number;
  /** How many notes a cluster stands for; 1 for a note, 0 for a task. */
  readonly notes: number;
}

/** index `GraphEdgeKind`. */
export type GraphEdgeKind = "link" | "task" | "blocked_by";

/** index `GraphEdge`: between two nodes of the same answer, by position. */
export interface GraphEdge {
  readonly from: number;
  readonly to: number;
  readonly kind: GraphEdgeKind;
  /** How many links it stands for. */
  readonly count: number;
}

/** index `Subgraph`: a bounded part of the graph (R-3.2.37). */
export interface Subgraph {
  readonly nodes: readonly GraphNode[];
  readonly edges: readonly GraphEdge[];
  /** Nodes were left out to stay within the bound. */
  readonly truncated: boolean;
  /** An overview folded its notes into folder clusters. */
  readonly clustered: boolean;
  /** The notes the request matched before any bound. */
  readonly matched: number;
}

/** index `GraphFilter`: which notes an overview covers. */
export interface GraphFilter {
  /** Only notes under this folder, letter case ignored. */
  readonly folder?: string | null;
  /** Only notes carrying this tag or one nested under it. */
  readonly tag?: string | null;
}

/** session::api::GraphRequest: a neighbourhood (with `centre`) or an overview of `filter`. */
export interface GraphRequest {
  readonly centre?: NotePath | null;
  /** 1 to 3; default 1. */
  readonly depth?: number | null;
  /** Default 2,000; at most 2,000 for a neighbourhood, 10,000 for an overview. */
  readonly max_nodes?: number | null;
  /** The centre's tasks as nodes too. */
  readonly tasks?: boolean;
  readonly filter?: GraphFilter;
}

/** session::api::HealthKind (R-3.2.36). */
export type HealthKind = "orphans" | "broken" | "hubs" | "untouched";

/** session::api::HealthRequest: a page of a note-health list. */
export interface HealthRequest {
  readonly kind: HealthKind;
  /** Default 50, at most 500. */
  readonly limit?: number | null;
  /** The previous page's `next`. */
  readonly cursor?: string | null;
  /** For `untouched`: months without a change (default 6). */
  readonly months?: number | null;
}

/** index `BrokenLink`: a link naming no note, task or file (R-3.2.36). */
export interface BrokenLink {
  readonly source: NotePath;
  readonly link: number;
  readonly kind: LinkKind;
  readonly markdown: boolean;
  readonly target: string;
  readonly line: number;
}

/** session::api::HealthItem. */
export interface HealthItem {
  readonly path: NotePath;
  readonly title: string;
  /** A hub's links in. */
  readonly backlinks: number | null;
  /** A broken link. */
  readonly link: BrokenLink | null;
  /** An untouched note's last change in history (RFC 3339), or null when history has none. */
  readonly last_change: string | null;
}

/** session::api::HealthPage. */
export interface HealthPage {
  readonly kind: HealthKind;
  readonly items: readonly HealthItem[];
  /** The next page's cursor; null on the last. */
  readonly next: string | null;
}

/** session::api::StatsKind. */
export type StatsKind = "notes" | "tasks" | "actors" | "agents";

/** session::api::StatsRequest. */
export interface StatsRequest {
  readonly kind: StatsKind;
  /** The window in days ending today: default 28, 1 to 3,660. */
  readonly days?: number | null;
  /** For `tasks`: one project's, by key. */
  readonly project?: string | null;
  /** For `actors`: one actor (`agent:claude`); for `agents`, one agent. */
  readonly actor?: string | null;
  /** For `agents`: only tasks with this tag (nested tags too). */
  readonly tag?: string | null;
  /** For `agents`: compare on the same work (default true, R-3.2.45). */
  readonly same_work?: boolean | null;
  /** For `agents`: a row per agent (default), per agent and model, or per agent, model and client version (R-3.2.47). */
  readonly by?: ScoreBy | null;
  /** For `agents`: only the work stated with this model, exactly as stated (R-3.2.47). */
  readonly model?: string | null;
}

/** session::api::ScoreBy (R-3.2.47): what one row of the agents' stats is. */
export type ScoreBy = "agent" | "model" | "client";

/** history::scorecard::Rate (R-3.2.44): a proportion with its count and 95% Wilson interval. */
export interface Rate {
  readonly hits: number;
  readonly n: number;
  /** hits ÷ n; null without cases. */
  readonly rate: number | null;
  readonly low: number | null;
  readonly high: number | null;
  /** `few`: counts only ("too few to say"); `range`: with the interval; `rate`: the rate alone. */
  readonly show: "few" | "range" | "rate";
}

/** history::scorecard::Spread: durations' count, median and 80th percentile, in minutes. */
export interface Spread {
  readonly n: number;
  readonly median_minutes: number;
  readonly p80_minutes: number;
}

/** session::api::WorkCounts (R-3.2.42): what an agent took and how each taking ended. */
export interface WorkCounts {
  readonly taken: number;
  readonly unclaimed: number;
  readonly finished: number;
  readonly handed_back: number;
  readonly released_by_others: number;
  readonly closed_by_others: number;
  readonly closed_with_parent: number;
  readonly still_open: number;
  readonly went_stale: number;
  readonly external: number;
}

/** session::api::AgentScorecard (R-3.10.48). */
export interface AgentScorecard {
  /** As its newest change spells it: `agent:claude`. */
  readonly agent: string;
  /** By model or client: the row's model as the agent stated it (null: not stated); by agent null (R-3.2.47). */
  readonly model: string | null;
  /** By client: the row's MCP client and its version; else null. */
  readonly client: string | null;
  readonly client_version: string | null;
  /** The models stated in the row's work, in order. */
  readonly models: readonly string[];
  /** Whether some of the row's work stated no model. */
  readonly model_unstated: boolean;
  readonly claim: ClaimMode;
  readonly work: WorkCounts;
  readonly finish_rate: Rate;
  readonly claim_to_done: Spread | null;
  readonly working_time: Spread | null;
  readonly waiting_minutes: number;
  readonly questions: number;
  readonly answered: number;
  readonly answer_time: Spread | null;
  readonly outcomes: Rate;
  readonly reopened: Rate;
  readonly reopened_pending: number;
  /** Reopened by someone else so far within 14 days, settled or not: a count that only grows. */
  readonly reopened_count: number;
  readonly changes: number;
  readonly undone: Rate;
  readonly undone_pending: number;
  readonly undone_count: number;
  readonly reworked: Rate;
  readonly reworked_pending: number;
  readonly reworked_count: number;
  readonly lint: Rate;
  readonly lint_codes: Readonly<Record<string, number>>;
  /** Each week's first day (UTC) and the tasks finished in it, oldest first. */
  readonly finished_per_week: readonly { readonly day: string; readonly count: number }[];
  /** `project:<key>` or `#tag`, with the counts of its tasks. */
  readonly groups: readonly { readonly group: string; readonly counts: WorkCounts }[];
  /** With the same-work comparison: its compared tasks of all it took. */
  readonly coverage: Rate | null;
}

/** index `TaskTotals` (R-3.2.38). */
export interface TaskTotals {
  readonly open: number;
  readonly done: number;
  readonly cancelled: number;
  /** Open tasks due before today in the viewer's zone. */
  readonly overdue: number;
}

/** history `DayCounts`: what one actor did on one UTC day (R-3.2.39). */
export interface DayCounts {
  readonly changes: number;
  readonly created: number;
  readonly completed: number;
  readonly reopened: number;
  readonly cancelled: number;
  readonly removed: number;
  readonly claimed: number;
  readonly released: number;
  readonly outcomes: number;
  /** The actor's changes another actor undid that day. */
  readonly undone_by_others: number;
}

/** session::api::ActorStats. */
export interface ActorStats {
  /** As history writes it: `agent:claude`, `user:sam`, `app`. */
  readonly actor: string;
  readonly totals: DayCounts;
  /** Days with a change, in order. */
  readonly days: readonly { readonly day: string; readonly counts: DayCounts }[];
}

/** session::api::Stats, by kind. */
export type Stats =
  | { readonly kind: "notes"; readonly notes: number; readonly links: number; readonly broken: number; readonly orphans: number }
  | {
      readonly kind: "tasks";
      readonly from: string;
      readonly to: string;
      readonly project: string | null;
      readonly totals: TaskTotals;
      readonly done_per_day: readonly { readonly day: string; readonly count: number }[];
    }
  | { readonly kind: "actors"; readonly from: string; readonly to: string; readonly actors: readonly ActorStats[] }
  | {
      readonly kind: "agents";
      readonly from: string;
      readonly to: string;
      readonly project: string | null;
      readonly tag: string | null;
      /** The projects and tags compared on; null without the comparison (R-3.2.45). */
      readonly same_work: readonly string[] | null;
      readonly agents: readonly AgentScorecard[];
    };
