//! The command line (R-3.3.53 to R-3.3.60).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Markdown-native tasks and notes, from the command line.
#[derive(Debug, Parser)]
#[command(name = "mimirbase", version, about)]
pub struct Args {
    /// The vault folder. Default: the nearest folder at or above the current one with a `.mimirbase/`.
    #[arg(long, global = true)]
    pub vault: Option<PathBuf>,
    /// Print JSON instead of text.
    #[arg(long, global = true)]
    pub json: bool,
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a vault: `.mimirbase/config.toml`, `AGENTS.md`, the inbox and default views.
    Init {
        /// The folder (default: the current one; created if missing).
        path: Option<PathBuf>,
        /// The vault's name (default: the folder's name).
        #[arg(long)]
        name: Option<String>,
        /// The IANA timezone for dates without one (default: UTC).
        #[arg(long, default_value = "UTC")]
        timezone: String,
    },
    /// Add a task from natural language: `mimirbase add "Call Bob tomorrow 3pm #work p1"`.
    Add {
        /// The task, in words; `>Name` sends it to a note or project.
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        /// The language of the text (`en-US`, `en-GB`).
        #[arg(long, default_value = "en-US")]
        locale: String,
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
    /// Complete a task (a recurring task gets its next instance).
    Done {
        /// The task id.
        id: String,
        /// The completion date (default: today).
        #[arg(long)]
        date: Option<String>,
    },
    /// Change a task's title or fields.
    Edit {
        /// The task id.
        id: String,
        /// A new title.
        #[arg(long)]
        title: Option<String>,
        /// The due date.
        #[arg(long)]
        due: Option<String>,
        /// The start date.
        #[arg(long)]
        start: Option<String>,
        /// The priority, 1 to 4.
        #[arg(long)]
        p: Option<String>,
        /// The project key.
        #[arg(long)]
        project: Option<String>,
        /// Any field: `key=value`, or `key` for a flag. Repeatable.
        #[arg(long = "set")]
        set: Vec<String>,
        /// Remove a field. Repeatable.
        #[arg(long = "unset")]
        unset: Vec<String>,
    },
    /// Full-text search over notes and tasks.
    Search {
        /// The words to look for.
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
        /// `notes`, `tasks` or `all`.
        #[arg(long, default_value = "all")]
        kind: String,
    },
    /// Check the vault; with `--fix`, write canonical forms.
    Lint {
        /// Repair duplicate ids, add missing recurrence instances, rewrite task lines canonically.
        #[arg(long)]
        fix: bool,
    },
    /// Copy a file into the vault's attachments folder and link it from a note.
    Attach {
        /// The file to copy in (at most 32 MiB).
        file: PathBuf,
        /// The note (created if missing) to append the link `![[<path>]]` to, with the path the
        /// file got in the vault's attachments folder.
        #[arg(long)]
        note: String,
        /// A heading in the note to put the link under (created if missing).
        #[arg(long)]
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
    /// Folders.
    Folder {
        /// What to do with folders.
        #[command(subcommand)]
        command: FolderCommand,
    },
    /// The change history, oldest first; `mimirbase history compact` applies the retention rules.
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
    /// Undo one change from the history.
    Undo {
        /// The change id (`c-…`).
        change: String,
    },
    /// Log in to a sync server; the device token goes to the OS keychain.
    Login {
        /// The server, e.g. `https://sync.example.org`.
        server: String,
        /// The account's email (or `MIMIRBASE_EMAIL`). The password comes from `MIMIRBASE_PASSWORD` or
        /// stdin.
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
}

/// History commands.
#[derive(Debug, Subcommand)]
pub enum HistoryCommand {
    /// Apply the retention rules now (they also run when a vault opens, at most once a day):
    /// changes older than 30 days are merged into one per file and day.
    Compact,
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
    /// Create a note titled `<title>`: `<folder>/<title>.md` holding `# <title>`, the file name
    /// made portable, numbered when taken (R-3.3.69).
    New {
        /// The note's title.
        title: String,
        /// The folder (default: the vault's root).
        #[arg(long, default_value = "")]
        folder: String,
    },
}

/// Folder commands.
#[derive(Debug, Subcommand)]
pub enum FolderCommand {
    /// Create an empty folder; no file is written (R-3.3.70).
    New {
        /// The folder, e.g. `Areas/Health`.
        path: String,
    },
}

/// Project commands.
#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    /// Create a project: a folder `<projects folder>/<name>/` with an `index.md` titled with
    /// the name.
    New {
        /// The project's name.
        title: String,
        /// Its key (default: made from the folder's name), written into `index.md`.
        #[arg(long)]
        key: Option<String>,
    },
}
