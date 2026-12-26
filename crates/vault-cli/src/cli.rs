// SPDX-License-Identifier: AGPL-3.0-or-later
//! The command line (R-3.3.53 to R-3.3.60).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Markdown-native tasks and notes, from the command line.
#[derive(Debug, Parser)]
#[command(name = "allmend", version, about, disable_help_subcommand = true)]
pub struct Args {
    /// The vault folder. Default: the nearest folder at or above the current one with a `.allmend/`.
    #[arg(long, global = true)]
    pub vault: Option<PathBuf>,
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    pub json: bool,
    // R-3.3.113.
    /// The model you are, as your provider writes it (`claude-opus-4-5`), recorded with the
    /// writes you make as `--as agent:<name>` (default: `ALLMEND_MODEL`); for `allmend mcp`,
    /// until the agent states its own with `set_model`.
    #[arg(long, global = true)]
    pub model: Option<String>,
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a vault: `.allmend/config.toml`, `AGENTS.md`, the inbox, default views and the
    /// starter templates (unless `--no-templates`).
    Init {
        /// The folder (default: the current one; created if missing).
        path: Option<PathBuf>,
        /// The vault's name (default: the folder's name).
        #[arg(long)]
        name: Option<String>,
        /// The IANA timezone for dates without one (default: UTC).
        #[arg(long, default_value = "UTC")]
        timezone: String,
        // R-3.3.120.
        /// Also have git merge the vault's notes with Allmend's merge, which never drops text:
        /// `*.md merge=allmend` in the vault's `.gitattributes` and the driver in the
        /// repository's `.git/config`. Run it on every clone. On a vault that exists, does only
        /// this.
        #[arg(long)]
        git: bool,
        /// With `--git`: show what it would write and write nothing (on a folder that is no
        /// vault yet, not the vault either).
        #[arg(long, requires = "git")]
        dry_run: bool,
        /// The language of the starter templates (`de-CH`, `fr`; default: the system's).
        #[arg(long)]
        locale: Option<String>,
        // R-3.3.56, R-3.6.149.
        /// Write no starter templates, and no templates folder (`allmend templates
        /// add-starter` adds them later).
        #[arg(long, conflicts_with = "locale")]
        no_templates: bool,
    },
    // R-3.3.119.
    /// git's merge driver for notes (`.gitattributes` `merge=allmend`): merges `<ours>` with
    /// `<theirs>` from `<base>` and writes the result into `<ours>`; clashes stay in the note
    /// as a conflict callout, so git never stops on a note. Set up by `allmend init --git`.
    #[command(name = "merge-driver")]
    MergeDriver {
        /// git's `%O`: the common version.
        base: PathBuf,
        /// git's `%A`: this side, where the merge is written.
        ours: PathBuf,
        /// git's `%B`: the other side.
        theirs: PathBuf,
        /// git's `%P`: the note's path in the repository.
        path: String,
    },
    /// Add a task from natural language: `allmend add "Call Bob tomorrow 3pm #work p1"`.
    Add {
        /// The task, in words; `>Name` sends it to a note or project, `#Name` files it in a
        /// project (made when there is none), and a typed `@project(key)` must name a project
        /// that exists.
        #[arg(required_unless_present = "gui", num_args = 1..)]
        text: Vec<String>,
        /// The language of the text (`en-US`, `en-GB`).
        #[arg(long, default_value = "en-US")]
        locale: String,
        // R-3.6.73.
        /// Open quick capture in the desktop app instead (starting it if it isn't running), for
        /// a desktop shortcut where the app's global hotkey can't work (Wayland).
        #[arg(long, conflicts_with_all = ["text", "locale", "as_", "instance"])]
        gui: bool,
        #[command(flatten)]
        who: AsArgs,
    },
    /// List tasks matching a query (default `is:open`).
    Ls {
        /// A query in the filter language, e.g. `due:<=today #work`.
        query: Vec<String>,
        /// Sort keys, e.g. `due,p`.
        #[arg(long)]
        sort: Option<String>,
        /// The most tasks to list.
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// Show one task.
    Show {
        /// The task id.
        id: String,
    },
    /// Complete a task (a recurring task gets its next instance). An agent (`--as
    /// agent:<name>`) completes only a task it has claimed, once it is ready (exit 7).
    Done {
        /// The task id.
        id: String,
        /// The completion date (default: today).
        #[arg(long)]
        date: Option<String>,
        // R-3.3.80.
        /// The Outcome, one line, written under the task as `Outcome: <text>`: the answer the
        /// tasks it blocks read in `show` and `get_task`.
        #[arg(long)]
        outcome: Option<String>,
        // R-3.3.102.
        /// The option decided: its number among the task's subtasks (from 1), or its label or
        /// title; ticked in the same change, the other subtasks cancelled. In a procedure's
        /// run, the chosen branch's steps are added after the task.
        #[arg(long)]
        option: Option<String>,
        // R-3.3.79 (assumed 2026-12-07, not confirmed: `force` on an agent's completion).
        /// Complete it although it is not ready yet or not claimed: an agent (`--as
        /// agent:<name>`) completes only a task it has claimed (`allmend claim`), and only from
        /// its start date, else its due date (exit 7 otherwise).
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.123.
    /// Comment on a task: what you did, found or decided, written under the task as a bullet
    /// of its `Comments:` list with the time and you as author. `--edit <n>` changes your own
    /// comment number n (as `show` numbers them, from 1), `--delete <n>` deletes it.
    Comment {
        /// The task id.
        id: String,
        /// The comment (several words are joined with spaces; a quoted text keeps its line
        /// breaks).
        #[arg(required_unless_present = "delete", num_args = 1..)]
        text: Vec<String>,
        /// Change your own comment number n instead (from 1, as `show` numbers them).
        #[arg(long, value_name = "N", conflicts_with = "delete")]
        edit: Option<usize>,
        /// Delete your own comment number n (from 1, as `show` numbers them).
        #[arg(long, value_name = "N", conflicts_with = "text")]
        delete: Option<usize>,
        /// With --edit or --delete: the comment's text as you read it; when the comment number
        /// n no longer has it (changed, or another comment moved into its place), nothing is
        /// written and the exit code is 4.
        #[arg(long, value_name = "TEXT")]
        expected: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Change a task's title or fields.
    Edit(Box<EditArgs>),
    // R-3.3.90.
    /// What an agent starts a task with: the task, what was attached to it (its `Context:`
    /// list: text as written, links as links), and links to what else may matter (its
    /// blockers, its links, its project, its neighbours, related notes, recent changes, your
    /// rules for agents), each with why. Open the links you need; it is a start, not a limit.
    Context(ContextArgs),
    // R-3.3.79.
    /// Claim a task: set it In progress (the vault's claim status) and assign it, only if
    /// nobody else holds it, and for an agent only once it is ready; refused (exit 7) with who
    /// holds it, or for an agent with when it is ready, otherwise. With a sync server,
    /// only once the server has committed it (offline: exit 6).
    Claim(ClaimArgs),
    // R-3.3.79.
    /// Release a claim: remove the claim status, and the assignee the claim added.
    Release(ClaimArgs),
    // R-3.3.79.
    /// The next task to do for an assignee: the first of its claimable open tasks in Today's
    /// order (priority, then due date); `--claim` claims it.
    Next {
        /// Whose next task: `agent:claude`, or a person's handle.
        #[arg(long = "for")]
        for_: String,
        /// Claim it as that assignee (the next one if someone takes it first).
        #[arg(long)]
        claim: bool,
        /// The agent's instance for the claim (default: one per run).
        #[arg(long)]
        instance: Option<String>,
    },
    /// Ranked full-text search over notes, tasks and the text of PDFs, best first: words,
    /// `"phrases"`, and query terms (`#tag`, `due:`, `is:`, `project:`) that filter. A PDF hit
    /// gives its page.
    Search {
        /// The words to look for.
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        /// `notes`, `tasks`, `files` (PDFs) or `all`.
        #[arg(long, default_value = "all")]
        kind: String,
        /// The most hits to print.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// The search index of this device (`.allmend/local/search/`).
    Index {
        /// What to do with the index.
        #[command(subcommand)]
        command: IndexCommand,
    },
    // R-3.2.48: the PDF helper the app, `allmend mcp` and `allmend index update` start. Hidden:
    // not in `--help`, not in the agent guide.
    /// Reads a PDF from standard input and writes its pages' text as JSON lines.
    #[command(name = "__extract-pdf", hide = true)]
    ExtractPdf {
        /// The first page to read, 1-based.
        #[arg(long, default_value_t = 1)]
        start: u32,
        /// The most memory the helper may use, in bytes; over it the helper ends.
        #[arg(long)]
        memory: Option<u64>,
    },
    // R-3.10.39.
    /// List the templates: the notes in the templates folder (`templates` in the config); `allmend
    /// templates add-starter` adds the starter templates the vault lacks.
    Templates {
        /// What to do; none lists them.
        #[command(subcommand)]
        command: Option<TemplatesCommand>,
    },
    // R-3.3.105.
    /// List whom tasks can be assigned to (the vault's people and agents), or change the local
    /// vault's collaborators: `allmend people add|rename|remove`.
    People {
        /// What to do; none lists them.
        #[command(subcommand)]
        command: Option<PeopleCommand>,
    },
    // R-3.3.108, R-3.3.110.
    /// Numbers from the vault's index and history: `notes`, `tasks` (over `--days`, optionally
    /// one `--project`), `actors` (per actor over `--days`), `agents` (each agent's track
    /// record over `--days`, optionally one `--actor`, `--project` and `--tag`), or a page of a
    /// note-health list: `orphans`, `broken`, `hubs`, `untouched`. Without a kind, the notes and
    /// tasks summaries.
    Stats {
        /// `notes`, `tasks`, `actors`, `agents`, `orphans`, `broken`, `hubs` or `untouched`.
        kind: Option<String>,
        /// The window in days ending today (default 28, 1 to 3,660).
        #[arg(long)]
        days: Option<u32>,
        /// `tasks`, `agents`: one project's, by key.
        #[arg(long)]
        project: Option<String>,
        /// `actors`: one actor (`agent:claude`, `user:sam`, `app`); `agents`: one agent.
        #[arg(long)]
        actor: Option<String>,
        /// `agents`: only tasks with this tag (nested tags included).
        #[arg(long)]
        tag: Option<String>,
        /// `agents`: compare on all work, not only projects and tags where each agent took 5
        /// or more tasks.
        #[arg(long)]
        all_work: bool,
        // R-3.3.114.
        /// `agents`: one row per `agent` (default), per agent and stated `model`, or per agent,
        /// model and `client` version.
        #[arg(long, value_parser = ["agent", "model", "client"])]
        by: Option<String>,
        /// A health list: entries per page (default 50, at most 500).
        #[arg(long)]
        limit: Option<usize>,
        /// A health list: the previous page's `next`.
        #[arg(long)]
        cursor: Option<String>,
        /// `untouched`: months of 30 days without a change (default 6).
        #[arg(long)]
        months: Option<u32>,
    },
    // R-3.3.108.
    /// The link graph, bounded: a note's neighbourhood with `--centre`, else an overview of the
    /// notes `--folder` and `--tag` cover, clustered by sub-folder above `--max-nodes`.
    Graph {
        /// The centre note: a path or a note id (`n-…`).
        #[arg(long)]
        centre: Option<String>,
        /// Links from the centre, 1 to 3 (default 1).
        #[arg(long)]
        depth: Option<u8>,
        /// The most nodes (default 2,000; an overview at most 10,000).
        #[arg(long)]
        max_nodes: Option<usize>,
        /// The centre's tasks as nodes too.
        #[arg(long)]
        tasks: bool,
        /// An overview's folder.
        #[arg(long)]
        folder: Option<String>,
        /// An overview's tag.
        #[arg(long)]
        tag: Option<String>,
    },
    // R-3.3.102.
    /// List the procedures: the notes marked `type: procedure`, with their project and inputs.
    Procedures {
        /// A project (key, title or folder name): its own procedures first, then the
        /// vault-wide ones.
        #[arg(long)]
        project: Option<String>,
    },
    // R-3.3.102.
    /// Start a procedure: one task for the run with the procedure's steps as subtasks, its
    /// `{{inputs}}` filled in (`--set client=Acme`) and relative dates (`@due(+2d)`) made
    /// dates. It goes into the procedure's project's note, else the inbox, unless `--note` or
    /// `--project` says otherwise. Decide a decision with `allmend done <id> --option <n>`.
    Run {
        #[command(flatten)]
        run: RunArgs,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Procedures.
    Procedure {
        /// What to do with a procedure.
        #[command(subcommand)]
        command: ProcedureCommand,
    },
    // R-3.3.98.
    /// Print the path of today's daily note (`daily_note` in the config), creating the note
    /// when it is missing; an existing note is left as it is.
    Daily {
        /// Another day's note, `YYYY-MM-DD` (default: today in the vault's time zone).
        #[arg(long)]
        date: Option<String>,
    },
    /// Check the vault; with `--fix`, write canonical forms.
    Lint {
        /// Repair duplicate ids, add missing recurrence instances, rewrite task lines canonically.
        #[arg(long)]
        fix: bool,
    },
    /// Copy a file into the vault's attachments folder and link it from a note, or attach it
    /// to a task.
    Attach {
        /// The file to copy in (at most 32 MiB).
        file: PathBuf,
        /// The note (created if missing) to append the link `![[<path>]]` to, with the path the
        /// file got in the vault's attachments folder.
        #[arg(long, required_unless_present = "task", conflicts_with = "task")]
        note: Option<String>,
        /// The task to attach it to, by id: its link goes into the task's `Context:` list, as
        /// the app's "Attach file" writes it (`allmend show` lists it).
        #[arg(long)]
        task: Option<String>,
        /// A heading in the note to put the link under (created if missing).
        #[arg(long, conflicts_with = "task")]
        heading: Option<String>,
    },
    /// List the vault's files that are not notes, with the notes linking to each.
    Attachments {
        /// Only the files this note links to.
        #[arg(long)]
        note: Option<String>,
    },
    /// Serve the vault to an agent over MCP on stdin and stdout.
    Mcp {
        /// Offer only the read tools.
        #[arg(long)]
        read_only: bool,
        /// This server's instance for claims (default: one per run).
        #[arg(long)]
        instance: Option<String>,
        // R-3.3.82.
        /// Who every write is attributed to, `agent:<name>` (default: the agent's own name for
        /// itself, its MCP `clientInfo.name`).
        #[arg(long = "as")]
        actor: Option<String>,
    },
    /// Projects.
    Project {
        /// What to do with projects.
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Notes.
    Note {
        /// What to do with notes.
        #[command(subcommand)]
        command: NoteCommand,
    },
    /// Files that are not notes.
    File {
        /// What to do with files.
        #[command(subcommand)]
        command: FileCommand,
    },
    /// Folders.
    Folder {
        /// What to do with folders.
        #[command(subcommand)]
        command: FolderCommand,
    },
    /// The change history, oldest first; `allmend history compact` applies the retention rules.
    #[command(alias = "changes", args_conflicts_with_subcommands = true)]
    History {
        /// `compact`: apply the retention rules now.
        #[command(subcommand)]
        command: Option<HistoryCommand>,
        /// Only changes by this actor (`cli`, `agent:claude`, `external`, …).
        #[arg(long)]
        actor: Option<String>,
        /// Only changes at or after this RFC 3339 time.
        #[arg(long)]
        since: Option<String>,
        /// Only changes to this note.
        #[arg(long)]
        path: Option<String>,
        /// The most changes to list (the newest).
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    // R-3.3.60, R-3.10.42.
    /// Undo one change from the history; or, with `--since`, an actor's changes since a time,
    /// newest first: what can be undone cleanly is, the rest is listed and left as it is
    /// (exit 4), never written with a conflict. `--dry-run` lists without writing.
    Undo {
        /// The change id (`c-…`).
        #[arg(required_unless_present = "since", conflicts_with_all = ["since", "actor", "until", "dry_run"])]
        change: Option<String>,
        /// Whose changes: an actor (`agent:claude`, `cli`, `user:ana`) or a kind (`people`,
        /// `agents`, `devices`, `apps`); default the `--as` agent, else required.
        #[arg(long)]
        actor: Option<String>,
        /// Undo the changes at or after this RFC 3339 time.
        #[arg(long)]
        since: Option<String>,
        /// Only changes at or before this RFC 3339 time (default: now).
        #[arg(long, requires = "since")]
        until: Option<String>,
        /// List what would be undone and what not; write nothing.
        #[arg(long, requires = "since")]
        dry_run: bool,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Log in to a sync server; the device token goes to the OS keychain.
    Login {
        /// The server, e.g. `https://sync.example.org`, or an email address or a domain whose
        /// `/.well-known/allmend` names it.
        server: String,
        /// The account's email (or `ALLMEND_EMAIL`; else the email address given). The password
        /// comes from `ALLMEND_PASSWORD` or stdin.
        #[arg(long)]
        email: Option<String>,
        /// This device's name (default: the host name).
        #[arg(long)]
        device_name: Option<String>,
    },
    /// Make a local folder that syncs with a vault on a server.
    Clone {
        /// `<server>/<vault-id>`.
        remote: String,
        /// The folder (default: the vault id; must be empty).
        path: Option<PathBuf>,
    },
    /// The vault's sync server.
    Remote {
        /// What to do with the remote.
        #[command(subcommand)]
        command: RemoteCommand,
    },
    /// Sync once: pull, then push.
    Sync,
    /// Watch the folder for outside edits and keep syncing, until Ctrl-C.
    Watch {
        /// Who outside edits are attributed to (default `external`), e.g. `agent:claude-laptop`.
        #[arg(long = "as")]
        actor: Option<String>,
    },
    /// Agent tokens on the vault's server.
    Token {
        /// What to do with tokens.
        #[command(subcommand)]
        command: TokenCommand,
    },
    // R-3.3.93.
    /// Check a sandbox's connection to the vault, with the code Allmend's Connect dialog shows:
    /// the same folder, the agent's writes reaching the app, the write lock shared, the files
    /// yours. Run it inside the sandbox while the app shows the code.
    Check {
        /// The code the app shows (six letters and digits).
        #[arg(long)]
        code: String,
    },
    // R-3.3.73.
    /// Print help: `allmend help agents` prints the full guide for agents,
    /// `allmend help <command>` a command's options.
    Help {
        /// `agents`, or a command (`project new`); none: the list of commands.
        topic: Vec<String>,
    },
}

/// History commands.
#[derive(Debug, Subcommand)]
pub enum HistoryCommand {
    /// Apply the retention rules now (they also run when a vault opens, at most once a day):
    /// changes older than 30 days are merged into one per file and day.
    Compact,
}

/// Templates commands (R-3.3.121).
#[derive(Debug, Subcommand)]
pub enum TemplatesCommand {
    /// Add the starter templates (Meeting notes, Daily note, …) the vault lacks; a note is never
    /// overwritten and one that exists under the same file name is kept.
    AddStarter {
        /// Their language (`de-CH`, `fr`; default: the system's).
        #[arg(long)]
        locale: Option<String>,
    },
}

/// People commands (R-3.3.105): the collaborators of a local-only vault, in
/// `.allmend/members.json`. A collaborator is a name to assign tasks to; it grants no access.
#[derive(Debug, Subcommand)]
pub enum PeopleCommand {
    /// Add a collaborator: `<name>`, with the handle `--handle` gives or one made from the name.
    Add {
        /// The display name, e.g. "Lee Chen".
        name: String,
        /// The handle tasks are assigned with (`@assign(<handle>)`): 1 to 32 of a-z, 0-9, - and
        /// _ (default: from the name, `lee-chen`).
        #[arg(long)]
        handle: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Change a collaborator's display name; the handle, and so every task, stays.
    Rename {
        /// The collaborator's handle.
        handle: String,
        /// The new display name.
        name: String,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Remove a collaborator; tasks assigned to them keep the assignment.
    Remove {
        /// The collaborator's handle.
        handle: String,
        #[command(flatten)]
        who: AsArgs,
    },
}

/// Remote commands.
#[derive(Debug, Subcommand)]
pub enum RemoteCommand {
    /// Attach this vault to a vault on a server: `<server>/<vault-id>`.
    Add {
        /// `<server>/<vault-id>`.
        remote: String,
    },
}

/// Token commands.
#[derive(Debug, Subcommand)]
pub enum TokenCommand {
    /// Create an agent token (shown once).
    Create {
        /// Its name, shown in history as `agent:<name>`.
        #[arg(long)]
        name: String,
        /// `viewer` (read tools only) or `editor`.
        #[arg(long, default_value = "editor")]
        role: String,
        /// The vault ids it may use (default: this vault's remote). Repeatable.
        #[arg(long = "vault-id")]
        vault_ids: Vec<String>,
    },
}

/// Note commands.
#[derive(Debug, Subcommand)]
pub enum NoteCommand {
    // R-3.3.69.
    /// Create a note titled `<title>`: `<folder>/<title>.md` holding `# <title>`, the file name
    /// made portable, numbered when taken; with `--template`, the template's text with its
    /// variables filled in (`allmend templates` lists them).
    New {
        /// The note's title.
        title: String,
        /// The folder (default: the vault's root).
        #[arg(long, default_value = "")]
        folder: String,
        // R-3.10.39.
        /// A template to make it from: its title, file name or path.
        #[arg(long)]
        template: Option<String>,
    },
    // R-3.3.84, R-3.3.101.
    /// Print a note's text as it is; `--json` gives its path, its rev (for `write --if-rev`)
    /// and its content. `--at <change>` prints that version instead (`allmend note history`).
    Show {
        /// The note: its path, file name or title, as a `[[link]]` names it; a deleted note's
        /// path with `--at`.
        note: String,
        /// A version: the change id `allmend note history` lists.
        #[arg(long)]
        at: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.101.
    /// A note's versions, newest first, as far as history keeps them (every change for
    /// `history_days`, then one per day), across its renames: who, when, what, the change id
    /// `note show --at` and `note restore --to` take, one entry per author's sitting.
    History {
        /// The note: its path, file name or title; a deleted note's path.
        note: String,
        /// The most versions to list (the newest).
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.101.
    /// Restore a version of a note as a new change (`allmend undo <change>` takes it back); a
    /// deleted note comes back, as `<name> (restored YYYY-MM-DD).md` when its path is taken.
    /// An agent restores only over its own changes.
    Restore {
        /// The note: its path, file name or title; a deleted note's path.
        note: String,
        /// The version: a change id from `allmend note history` (for a deleted note, from
        /// `allmend note deleted`).
        #[arg(long)]
        to: String,
        /// Only if the note still has this rev (default: the rev it has as the command reads it).
        #[arg(long = "if-rev")]
        if_rev: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.101.
    /// The notes deleted within the history retention (`history_days`), newest first, with
    /// the change `allmend note restore --to` takes to bring each back.
    Deleted {
        /// Only notes deleted at or after this RFC 3339 time.
        #[arg(long)]
        since: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.84.
    /// Replace a note's whole text with stdin (or `--file`). A note that exists needs
    /// `--if-rev` with the rev `show --json` gave, and the write is refused when the note has
    /// changed since; without it, only a new note is written.
    Write {
        /// The note: its path, file name or title; a new note: its path, ending in `.md`.
        note: String,
        /// Read the text from this file instead of stdin.
        #[arg(long)]
        file: Option<PathBuf>,
        /// The rev the text was made from (from `allmend note show <note> --json`).
        #[arg(long = "if-rev")]
        if_rev: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.84.
    /// Append text to a note, optionally under a heading; a missing note is created when
    /// `<note>` is a path ending in `.md`.
    Append {
        /// The note: its path, file name or title; a new note: its path, ending in `.md`.
        note: String,
        /// The text (default: stdin); it may start with `-`, as a list item does.
        #[arg(allow_hyphen_values = true)]
        text: Option<String>,
        /// A heading to append under (added at the end if missing).
        #[arg(long)]
        heading: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.84.
    /// Replace text in a note: each `--replace` must occur exactly once in it, as written,
    /// and is replaced by the `--with` after it. Repeatable; the edits may not overlap.
    Edit {
        /// The note: its path, file name or title.
        note: String,
        /// The text to replace, as it is in the note.
        #[arg(long, required = true, allow_hyphen_values = true)]
        replace: Vec<String>,
        /// What to put in its place.
        #[arg(long, required = true, allow_hyphen_values = true)]
        with: Vec<String>,
        /// Only if the note still has this rev (from `allmend note show <note> --json`).
        #[arg(long = "if-rev")]
        if_rev: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.85.
    /// Rename a note in its folder (the file name made portable); links to it are rewritten.
    /// Its heading stays as written.
    Rename {
        /// The note: its path, file name or title.
        note: String,
        /// The new name, without `.md`.
        name: String,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.85.
    /// Move a note into a folder, keeping its file name; links to it are rewritten.
    Move {
        /// The note: its path, file name or title.
        note: String,
        /// The folder (`""`: the vault's root).
        folder: String,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.85, R-3.3.126.
    /// Delete a note; `allmend undo <change>` brings it back. Links to it are left as written,
    /// or with `--redirect`, pointed at another note first (merging notes).
    Delete {
        /// The note: its path, file name or title.
        note: String,
        /// The note to point every link to this one at before it is deleted: its path, file
        /// name or title. Nothing changes if a link can't be pointed at it.
        #[arg(long)]
        redirect: Option<String>,
        #[command(flatten)]
        who: AsArgs,
    },
}

/// File commands, for files that are not notes (R-3.3.86).
#[derive(Debug, Subcommand)]
pub enum FileCommand {
    /// Copy a file (at most 32 MiB) into a folder of the vault under its own name; a name
    /// that is taken is refused, never overwritten.
    Add {
        /// The file to copy in.
        file: PathBuf,
        /// The folder (default: the vault's root).
        #[arg(long, default_value = "")]
        folder: String,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Rename a file in its folder (the name made portable); links to it are rewritten.
    Rename {
        /// The file's vault path.
        path: String,
        /// The new name, with its extension.
        name: String,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Move a file into a folder, keeping its name; links to it are rewritten.
    Move {
        /// The file's vault path.
        path: String,
        /// The folder (`""`: the vault's root).
        folder: String,
        #[command(flatten)]
        who: AsArgs,
    },
    /// Delete a file; `allmend undo <change>` brings it back. Links to it are left as written.
    Delete {
        /// The file's vault path.
        path: String,
        #[command(flatten)]
        who: AsArgs,
    },
}

/// Who a write command acts as: the note and file commands (R-3.3.84) and `add`, `done` and
/// `edit` (R-3.3.92).
#[derive(Debug, Default, clap::Args)]
pub struct AsArgs {
    /// The agent the write is recorded as, `agent:<name>` (default: the actor `cli`); its use
    /// is noted as the agent's presence on this device.
    #[arg(long = "as")]
    pub as_: Option<String>,
    /// The agent's copy, noted with its presence (needs `--as`).
    // A clap rule, so `--instance` without `--as` is exit 2 before any vault is opened, inside
    // a vault or not (R-3.3.84, R-3.3.92; review finding vault-cli#1).
    #[arg(long, requires = "as_")]
    pub instance: Option<String>,
}

/// Folder commands.
#[derive(Debug, Subcommand)]
pub enum FolderCommand {
    // R-3.3.70.
    /// Create an empty folder; no file is written.
    New {
        /// The folder, e.g. `Areas/Health`.
        path: String,
    },
    // R-3.3.126.
    /// Move or rename a folder with everything in it to a new path (missing folders are
    /// made); links to what it holds are rewritten.
    Move {
        /// The folder's vault path, e.g. `Areas/Health`.
        folder: String,
        /// Its new path, e.g. `Archive/Health`.
        path: String,
        #[command(flatten)]
        who: AsArgs,
    },
    // R-3.3.126.
    /// Delete a folder through history (`allmend undo` brings each file back); one that holds
    /// anything needs `--recursive`. Links to what it held are left as written.
    Delete {
        /// The folder's vault path.
        folder: String,
        /// Delete it with everything in it.
        #[arg(long)]
        recursive: bool,
        #[command(flatten)]
        who: AsArgs,
    },
}

/// `allmend index …`.
#[derive(Debug, Subcommand)]
pub enum IndexCommand {
    /// What the index holds: notes, tasks, PDFs read, size, language, last update.
    Status,
    /// Throw the index away and build it again from the notes and the PDF text already read.
    Rebuild {
        /// Also forget the PDF text read, so every PDF is read again.
        #[arg(long)]
        pdfs: bool,
    },
    // R-3.2.48.
    /// Read the vault's PDFs now, to the end, showing the progress.
    Update {
        /// Also try again the PDFs too large to open.
        #[arg(long)]
        retry: bool,
    },
}

/// Project commands.
#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    // R-3.3.58.
    /// Create a project: a folder `<folder>/<name>/` with an `index.md` marked `type: project`
    /// and titled with the name.
    New {
        /// The project's name.
        title: String,
        /// Its key (default: made from the folder's name), written into `index.md`.
        #[arg(long)]
        key: Option<String>,
        /// The folder to make it in (default: the vault's root).
        #[arg(long = "in", default_value = "")]
        folder: String,
    },
    // R-3.10.22.
    /// Make a folder a project: writes `type: project` into its `index.md`, creating the
    /// `index.md` when it is missing.
    Mark {
        /// The folder, e.g. `Areas/Health`.
        folder: String,
    },
    // R-3.1.67, R-3.3.58.
    /// Set a project's status: `active`, `paused`, `done` or `archived`. Done and archived
    /// projects' open tasks leave the task lists.
    Status {
        /// The project: its key, title or folder name, or its folder's path.
        project: String,
        /// `active`, `paused`, `done` or `archived`.
        status: String,
        /// Complete the project's open tasks first.
        #[arg(long)]
        complete_open: bool,
    },
    /// Make a project folder a plain folder again: removes `type: project` from its
    /// `index.md`; the note stays.
    Unmark {
        /// The folder, e.g. `Areas/Health`.
        folder: String,
    },
}

/// Procedure commands (R-3.3.102).
#[derive(Debug, Subcommand)]
pub enum ProcedureCommand {
    /// Make a note a procedure: writes `type: procedure` into its frontmatter.
    Mark {
        /// The note: its title, file name or path.
        note: String,
    },
    /// Make a procedure a plain note again: removes `type: procedure`; the note stays.
    Unmark {
        /// The note: its title, file name or path.
        note: String,
    },
}

/// What `allmend run` takes (R-3.3.102).
#[derive(Debug, clap::Args)]
pub struct RunArgs {
    /// The procedure: its title, file name or path.
    pub procedure: String,
    /// An input's value, `name=value`; repeatable.
    #[arg(long = "set", value_name = "NAME=VALUE")]
    pub set: Vec<String>,
    /// The note to add the run to (a vault path).
    #[arg(long)]
    pub note: Option<String>,
    /// A heading in the note to add it under (created if missing).
    #[arg(long)]
    pub heading: Option<String>,
    /// A project (key, title or folder name) to add it to.
    #[arg(long)]
    pub project: Option<String>,
    /// The run's title (default: the procedure's title and the first input).
    #[arg(long)]
    pub title: Option<String>,
}

/// `allmend claim` and `allmend release` (R-3.3.79).
#[derive(Debug, clap::Args)]
pub struct ClaimArgs {
    /// The task id.
    pub id: String,
    /// Who claims (or releases): `agent:<name>` for an agent, whose claim mode the vault's
    /// `[agents.<name>] claim` sets, or a person's handle. Default: a person with no handle
    /// (a claim assigns nobody; a release frees anyone's claim).
    #[arg(long = "as")]
    pub as_: Option<String>,
    /// The agent's instance (default: one per run): the same instance claiming again is a
    /// no-op, another one is refused.
    #[arg(long)]
    pub instance: Option<String>,
    /// Claim a done or cancelled task (it is reopened), a blocked one, one with another status,
    /// or (for an agent) one not ready yet: before its start date, else its due date.
    #[arg(long)]
    pub force: bool,
}

/// `allmend edit`'s arguments (R-3.3.57, R-3.3.78).
#[derive(Debug, clap::Args)]
pub struct EditArgs {
    /// The task id.
    pub id: String,
    /// A new title.
    #[arg(long)]
    pub title: Option<String>,
    /// The due date.
    #[arg(long)]
    pub due: Option<String>,
    /// The start date.
    #[arg(long)]
    pub start: Option<String>,
    /// The priority: `high`, `medium` or `low`.
    #[arg(long)]
    pub p: Option<String>,
    /// The status: one of the vault's statuses (`In progress`, `Blocked`, `Waiting` by
    /// default); it reopens a done task. `--unset status` removes the status.
    #[arg(long)]
    pub status: Option<String>,
    /// The project: its key, title or folder name. It must exist (make one with
    /// `allmend project new`); one that doesn't is refused.
    #[arg(long)]
    pub project: Option<String>,
    /// Any field: `key=value`, or `key` for a flag. Repeatable.
    #[arg(long = "set")]
    pub set: Vec<String>,
    /// Remove a field. Repeatable.
    #[arg(long = "unset")]
    pub unset: Vec<String>,
    /// A task this one waits on, by id (`@blocked-by`); the task counts as blocked while
    /// it is open. Repeatable.
    #[arg(long = "blocked-by")]
    pub blocked_by: Vec<String>,
    /// Remove a blocker, by id. Repeatable.
    #[arg(long = "unblock")]
    pub unblock: Vec<String>,
    /// Attach a note or task to the task's `Context:` list: a link (`[[Note]]`,
    /// `[[Note#Heading]]`), a task id or a note's name; one it has is kept once. Repeatable.
    #[arg(long = "context")]
    pub context: Vec<String>,
    /// Take a note or task off the task's `Context:` list, by link, id or name, or a text
    /// bullet by its exact text. Repeatable.
    #[arg(long = "uncontext")]
    pub uncontext: Vec<String>,
    /// Add a text to the task's `Context:` list for whoever works on it (a summary, a note),
    /// written word for word as a bullet without a link; one line, starting with words, not a
    /// link (attach a note with `--context`); one the list has is kept once. Repeatable.
    #[arg(long = "context-text", value_name = "TEXT", allow_hyphen_values = true)]
    pub context_text: Vec<String>,
    #[command(flatten)]
    pub who: AsArgs,
}

/// `allmend context`'s arguments (R-3.3.90).
#[derive(Debug, clap::Args)]
pub struct ContextArgs {
    /// The task id.
    pub id: String,
    /// A found item to leave out: a note's path, `path#heading`, a task id, or `path:line` for
    /// a task without an id (a path leaves out the note, not the tasks in it). Repeatable.
    #[arg(long)]
    pub exclude: Vec<String>,
    /// A tier to give (`attached`, `answers`, `linked`, `project`, `neighbours`, `related`,
    /// `recent`, `rules`); default all. Repeatable.
    #[arg(long)]
    pub include: Vec<String>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use std::collections::BTreeSet;

    use clap::CommandFactory;

    use super::*;

    /// Every command a user types, as `allmend <name> [<sub>]`: a command with required
    /// subcommands by each of them, any other by its name.
    fn command_paths() -> BTreeSet<String> {
        let args = Args::command();
        let mut out = BTreeSet::new();
        // A hidden command (the PDF helper, R-3.2.48) is in no guide.
        for c in args.get_subcommands().filter(|c| !c.is_hide_set()) {
            if c.is_subcommand_required_set() {
                for s in c.get_subcommands() {
                    out.insert(format!("{} {}", c.get_name(), s.get_name()));
                }
            } else {
                out.insert(c.get_name().to_owned());
            }
        }
        out
    }

    #[test]
    fn help_texts_never_show_a_spec_reference() {
        // Review vault-cli#1: spec references (`R-3.3.80`) are for the code's readers; no
        // command's `--help` shows one.
        fn check(cmd: &mut clap::Command, path: &str) {
            let help = cmd.render_long_help().to_string();
            assert!(
                !help
                    .match_indices("R-")
                    .any(|(i, _)| help[i + 2..].starts_with(|c: char| c.is_ascii_digit())),
                "`{path} --help` shows a spec reference:\n{help}"
            );
            for sub in cmd.get_subcommands_mut() {
                let path = format!("{path} {}", sub.get_name());
                check(sub, &path);
            }
        }
        let mut args = Args::command();
        args.build();
        check(&mut args, "allmend");
    }

    #[test]
    fn r_3_3_73_the_guide_lists_every_command_and_no_other() {
        // Claims match the code: the guide's command table is the CLI's commands.
        let args = Args::command();
        let mut listed = BTreeSet::new();
        for row in vault_mcp::GUIDE_CLI
            .lines()
            .filter_map(|l| l.strip_prefix("| `allmend "))
        {
            let mut cmd = &args;
            let mut path = Vec::new();
            for word in row.split([' ', '`']) {
                match cmd.find_subcommand(word) {
                    Some(sub) => {
                        path.push(word);
                        cmd = sub;
                    }
                    None => break,
                }
            }
            assert!(!path.is_empty(), "no such command: {row}");
            listed.insert(path.join(" "));
        }
        assert_eq!(listed, command_paths());
    }

    /// The guide's row for `allmend <name>`, and the long options that command takes.
    fn guide_row_and_options(name: &str) -> (&'static str, BTreeSet<String>) {
        let row = vault_mcp::GUIDE_CLI
            .lines()
            .find(|l| l.starts_with(&format!("| `allmend {name} ")))
            .unwrap();
        let args = Args::command();
        let command = args.find_subcommand(name).unwrap();
        let longs = command
            .get_arguments()
            .filter_map(|a| a.get_long().map(str::to_owned))
            .collect();
        (row, longs)
    }

    #[test]
    fn r_3_3_78_the_guide_s_edit_row_names_every_option() {
        // Claims match the code (review findings vault-mcp#3, vault-core-vault-history#1):
        // `allmend edit`'s row in the guide names each of its options, `--blocked-by` and
        // `--unblock` (R-3.3.78) among them, and each is one `edit` takes.
        let (row, longs) = guide_row_and_options("edit");
        for long in &longs {
            assert!(row.contains(&format!("`--{long}")), "--{long}: {row}");
        }
        for long in ["blocked-by", "unblock"] {
            assert!(longs.contains(long), "{long}");
        }
    }

    #[test]
    fn r_3_3_68_the_guide_s_attach_row_names_every_option() {
        // Claims match the code (review findings vault-mcp#1, vault-cli#1): `allmend attach`'s
        // row names each of its options, `--task` among them (R-3.3.68), so an agent on the
        // command line attaches to a task as MCP's `add_attachment` does.
        let (row, longs) = guide_row_and_options("attach");
        for long in &longs {
            assert!(row.contains(&format!("--{long} ")), "--{long}: {row}");
        }
        for long in ["note", "task", "heading"] {
            assert!(longs.contains(long), "{long}");
        }
        let (show, _) = guide_row_and_options("show");
        assert!(show.contains("`attached:`"), "{show}");
    }

    #[test]
    fn r_3_3_102_the_guide_s_run_row_names_every_option() {
        // Claims match the code (review finding vault-mcp#2): `allmend run`'s row in the guide
        // names each of its options, `--heading` and `--as` among them (R-3.3.102), and the
        // guide lists `run` among the commands that take `--as`.
        let (row, longs) = guide_row_and_options("run");
        for long in &longs {
            assert!(row.contains(&format!("[--{long}")), "--{long}: {row}");
        }
        for long in ["heading", "as", "instance"] {
            assert!(longs.contains(long), "{long}");
        }
        let intro: String = vault_mcp::GUIDE_CLI
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(intro.contains("`cli`; `run`, claims, `add`"), "{intro}");
    }

    #[test]
    fn r_3_3_84_every_note_and_file_command_but_new_takes_as_and_instance() {
        // R-3.3.84: a CLI-only agent's every note and file command is attributed to it, and
        // the guide says so.
        let args = Args::command();
        let mut seen = 0;
        for group in ["note", "file"] {
            for c in args.find_subcommand(group).unwrap().get_subcommands() {
                if c.get_name() == "new" {
                    continue;
                }
                let longs: BTreeSet<&str> =
                    c.get_arguments().filter_map(clap::Arg::get_long).collect();
                assert!(
                    longs.contains("as") && longs.contains("instance"),
                    "{group} {}",
                    c.get_name()
                );
                seen += 1;
            }
        }
        assert_eq!(seen, 14);
        // R-3.3.84: every note and file command but `note new` takes `--as` (review finding
        // vault-mcp#1: the guide said all of them did).
        let intro: String = vault_mcp::GUIDE_CLI
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            intro.contains(
                "every `note` and `file` command but `note new` take `--as agent:<name>`"
            )
        );
    }

    #[test]
    fn r_3_3_126_folder_move_and_delete_take_as_and_instance() {
        // R-3.3.126: a CLI-only agent's folder moves and deletes are attributed to it, and the
        // guide says so; `note delete` takes `--redirect`.
        let args = Args::command();
        let folder = args.find_subcommand("folder").unwrap();
        for name in ["move", "delete"] {
            let longs: BTreeSet<&str> = folder
                .find_subcommand(name)
                .unwrap()
                .get_arguments()
                .filter_map(clap::Arg::get_long)
                .collect();
            assert!(
                longs.contains("as") && longs.contains("instance"),
                "folder {name}"
            );
        }
        let intro: String = vault_mcp::GUIDE_CLI
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(intro.contains("and so do `folder move` and `folder delete`."));
        let delete = args
            .find_subcommand("note")
            .unwrap()
            .find_subcommand("delete")
            .unwrap();
        assert!(
            delete
                .get_arguments()
                .any(|a| a.get_long() == Some("redirect"))
        );
        assert!(
            vault_mcp::GUIDE_CLI.contains("| `allmend note delete <note> [--redirect <note>]` |")
        );
        assert!(
            vault_mcp::GUIDE_CLI.contains("| `allmend folder delete <folder> [--recursive]` |")
        );
    }

    #[test]
    fn r_3_3_92_every_task_writing_command_takes_as_and_instance() {
        // R-3.3.92: what an agent's work writes to a task can be recorded as the agent, and
        // the guide says which commands take `--as`.
        let args = Args::command();
        for name in ["add", "done", "edit", "claim", "release", "undo"] {
            let longs: BTreeSet<&str> = args
                .find_subcommand(name)
                .unwrap()
                .get_arguments()
                .filter_map(clap::Arg::get_long)
                .collect();
            assert!(longs.contains("as") && longs.contains("instance"), "{name}");
        }
        let intro: String = vault_mcp::GUIDE_CLI
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        // R-3.3.105: `people add`, `rename` and `remove` take `--as` too, so the intro names
        // them (review finding vault-mcp#1: it left them out).
        let people = args.find_subcommand("people").unwrap();
        for name in ["add", "rename", "remove"] {
            let longs: BTreeSet<&str> = people
                .find_subcommand(name)
                .unwrap()
                .get_arguments()
                .filter_map(clap::Arg::get_long)
                .collect();
            assert!(
                longs.contains("as") && longs.contains("instance"),
                "people {name}"
            );
        }
        assert!(intro.contains(
            "claims, `add`, `done`, `edit`, `undo`, `people add`/`rename`/`remove` and every `note` and `file` command"
        ));
    }

    #[test]
    fn r_3_3_92_the_managed_block_s_as_sentence_names_only_commands_that_take_it() {
        // Claims match the code (review finding vault-core-vault-history#1): the AGENTS.md
        // block's "Working safely" names the commands that take `--as`, and each one does; it
        // said "…, each with `--as`", which read as every command, `attach` and `undo` too.
        let args = Args::command();
        let body: String = vault_core::vault::GUIDE_BODY
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let (before, _) = body
            .split_once(" take `--as agent:<your name>` so your changes carry your name.")
            .unwrap();
        let sentence = before.rsplit_once(". ").unwrap().1;
        let named: Vec<&str> = sentence.split('`').skip(1).step_by(2).collect();
        assert_eq!(named, ["add", "done", "edit"], "{sentence}");
        for name in named {
            let takes = args
                .find_subcommand(name)
                .unwrap()
                .get_arguments()
                .any(|a| a.get_long() == Some("as"));
            assert!(takes, "`allmend {name}` has no --as");
        }
        assert!(!body.contains("…, each with `--as"));
    }

    #[test]
    fn r_3_3_91_every_command_the_managed_block_names_is_the_cli_s() {
        // Claims match the code (review finding vault-core-vault-history#1): every backticked
        // `allmend …` in the AGENTS.md block (`allmend context <id>`, `allmend edit <id>
        // --context "[[Note]]"`, …) is a command `allmend` has, its subcommands followed, with
        // options it takes.
        let args = Args::command();
        let body: String = vault_core::vault::GUIDE_BODY
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let global: BTreeSet<&str> = args
            .get_arguments()
            .filter_map(clap::Arg::get_long)
            .collect();
        let mut checked = BTreeSet::new();
        let mut note_spans = 0;
        for span in body
            .split('`')
            .skip(1)
            .step_by(2)
            .filter_map(|s| s.strip_prefix("allmend "))
        {
            let mut words = span.split(' ').peekable();
            let first = words.next().unwrap();
            let mut cmd = args
                .find_subcommand(first)
                .unwrap_or_else(|| panic!("no `allmend {first}`: {span}"));
            while let Some(sub) = words.peek().and_then(|w| cmd.find_subcommand(w)) {
                cmd = sub;
                words.next();
            }
            // A word after a command with subcommands names one (`allmend note show`).
            if let Some(w) = words.peek().filter(|w| !w.starts_with(['-', '<'])) {
                assert!(
                    !cmd.has_subcommands(),
                    "no `{} {w}`: {span}",
                    cmd.get_name()
                );
            }
            let longs: BTreeSet<&str> = cmd
                .get_arguments()
                .filter_map(clap::Arg::get_long)
                .collect();
            for flag in words.filter_map(|w| w.strip_prefix("--")) {
                assert!(
                    longs.contains(flag) || global.contains(flag),
                    "`allmend {first}` has no --{flag}: {span}"
                );
            }
            checked.insert(first);
            note_spans += usize::from(first == "note");
        }
        for name in ["context", "edit", "show", "done", "note"] {
            assert!(checked.contains(name), "{name} not named: {checked:?}");
        }
        assert!(note_spans >= 3, "{note_spans}");
        assert!(body.contains("`allmend edit <id> --context \"[[Note]]\"`"));
    }

    #[test]
    fn r_3_3_84_the_managed_block_s_note_commands_are_the_cli_s() {
        // Claims match the code (review finding vault-core-vault-history#1): every command the
        // AGENTS.md block's list names is one `note` has. Each `allmend note …` span, with its
        // options, is checked with every other `allmend …` span (r_3_3_91, vault-cli#6).
        let args = Args::command();
        let note = args.find_subcommand("note").unwrap();
        let body: String = vault_core::vault::GUIDE_BODY
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        // The list after `allmend note show`: `write`, `append`, … up to the sentence's end.
        let list = body
            .split_once("`allmend note show`, ")
            .unwrap()
            .1
            .split_once(" each with")
            .unwrap()
            .0;
        let named: Vec<&str> = list.split('`').skip(1).step_by(2).collect();
        assert!(named.len() >= 6, "{named:?}");
        for name in named {
            assert!(note.find_subcommand(name).is_some(), "no `note {name}`");
        }
    }

    #[test]
    fn r_3_3_82_the_guide_s_mcp_row_names_every_option() {
        // Claims match the code: an agent setting up its own server learns `--as agent:<name>`
        // (R-3.3.82) from the guide.
        let (row, longs) = guide_row_and_options("mcp");
        for long in &longs {
            assert!(row.contains(&format!("[--{long}")), "--{long}: {row}");
        }
        assert!(row.contains("[--as agent:<name>]"), "{row}");
    }
}
