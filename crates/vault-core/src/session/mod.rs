// SPDX-License-Identifier: AGPL-3.0-or-later
//! One open vault as every client uses it (R-3.10.1 to R-3.10.8): the vault on any storage
//! ([`Fs`]), its parsed notes and index kept up to date file by file, and the requests clients
//! make: lists and queries, notes, search and backlinks, operations written through
//! compare-and-swap as a given actor, capture, history and undo. The desktop and mobile shells,
//! the web client (`vault-wasm`), the CLI and MCP all use it, with the shapes in [`api`] (E2).
//!
//! Pure apart from the storage: the clock, randomness and the viewer's local time come in.

mod access;
mod agent_activity;
mod agents;
mod answers;
pub mod api;
mod attach;
mod bulk_undo;
mod capture_save;
mod claims;
mod conflicts;
mod context;
mod embeds;
mod error;
mod file_ops;
mod files;
mod insights;
mod links;
mod lists;
pub mod merge;
mod overwrites;
mod pdfs;
mod people;
mod preview;
mod procedure_edit;
mod procedures;
mod projects;
mod reads;
mod reorganise;
mod reread;
mod scorecards;
mod search;
mod sync_conflicts;
mod templates;
mod versions;
mod views;
mod write;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use crate::format::ParsedNote;
use crate::history::overwrite::OverwriteScan;
use crate::history::{Actor, ActorKind, ChangeFilter, ChangeRecord, EventKind, TaskEvent};
use crate::ids::TaskId;
use crate::index::{BacklinkTarget, Index, IndexConfig, LinkRef, LinkTarget, TaskRef as IndexTask};
use crate::model::{DateValue, Span};
use crate::ops::TaskRef;
use crate::paths::VaultPath;
use crate::query::{Expr, Group, ProjectSpec, Query, ResolvedQuery, TaskView, Term};
use crate::vault::{ContentHash, Fs, Stamp, Vault, VaultConfig, VaultEnv, VaultError};

pub use access::{Applied, NoteWrite, OpFn, RETRIES, SessionError, WriteMode};
pub use agents::AGENT_SECTION_LIMIT;
use api::{
    ActivityEvent, Backlink, BacklinkTask, ChangeEntry, HistoryFilter, NoteDocument, NoteSummary,
    ProjectBrief, ProjectSummary, SearchHit, SearchKind, TaskAddress, TaskDetail, TaskQuery,
    TaskQueryResult, TaskRow, TitleMark, TitleMarkKind, VaultLocation, VaultSummary,
};
pub use attach::{MAX_ATTACHMENT_BYTES, attachment_folder, attachment_name, embed_link};
pub use capture_save::PreparedCapture;
pub use claims::{ClaimResult, ReleaseResult};
pub use context::{
    CONTEXT_RECENT_DAYS, CONTEXT_TIER_CAP, ContextEntry, ContextKind, ContextOptions, ContextPack,
    ContextReason, ContextTask, ContextTier,
};
pub use embeds::{EMBED_DEPTH, EMBED_LINES, EMBED_NOTES};
pub use error::{ApiError, InputNameProblem, Locked, Refusal};
pub use insights::{
    HEALTH_DEFAULT_LIMIT, HEALTH_MAX_LIMIT, OVERVIEW_MAX_NODES, STATS_DEFAULT_DAYS, STATS_MAX_DAYS,
    UNTOUCHED_DEFAULT_MONTHS,
};
pub use pdfs::{
    Hashed, Kept, PdfJob, PdfPlan, PlanItem, Reported, WithSession, WithSessionRef, with_session,
};
#[cfg(not(target_arch = "wasm32"))]
pub use pdfs::{PassEnd, PdfScanner, run_pdf_pass};
pub use procedure_edit::edit_procedure;
pub use reorganise::{DeleteItem, ItemKind, item_path};
pub use search::{DEFAULT_LIMIT as SEARCH_DEFAULT_LIMIT, DEFAULT_LOCALE as SEARCH_DEFAULT_LOCALE};

/// Whether an actor is of a kind the feed filters by.
pub(crate) type ActorKindFilter = fn(&Actor) -> bool;

/// The feed's actor filters (R-3.10.7): `app` and `cli` count as people, since a person drove
/// them; `system` matches no filter. `None` for no kind.
pub(crate) fn actor_kind_filter(kind: Option<&str>) -> Result<Option<ActorKindFilter>, ApiError> {
    Ok(match kind {
        None => None,
        Some("people") => Some(|a| matches!(a, Actor::User(_) | Actor::App | Actor::Cli)),
        Some("agents") => Some(|a| a.kind() == ActorKind::Agent),
        Some("devices") => Some(|a| a.kind() == ActorKind::Device),
        Some("apps") => Some(|a| a.kind() == ActorKind::External),
        Some(other) => return Err(ApiError::invalid(format!("unknown actor kind `{other}`"))),
    })
}

/// The core's parse of text the editor holds, not yet saved (R-3.6.49): what `read_note` gives
/// for the same text, so the editor styles each edit as soon as it is typed. Pure: no vault is
/// read and nothing is written.
///
/// # Errors
/// `invalid` when `path` is not a vault path.
pub fn parse_note(path: &str, text: String) -> Result<ParsedNote, ApiError> {
    let path = VaultPath::new(path).map_err(|e| ApiError::invalid(e.to_string()))?;
    Ok(ParsedNote::parse(path, text))
}

/// The check of a procedure being written (R-3.10.52, R-3.6.165): null when the text is no
/// procedure (no `type: procedure` in its frontmatter, R-3.1.77), told from the frontmatter
/// alone so a plain note costs no second parse; else the procedure as `Procedure::read` reads it
/// and the per-note problems lint reports for the same text (R-3.1.80), each with its line and
/// the section or input it names. Pure: no vault is read and nothing is written.
///
/// # Errors
/// `invalid` when `path` is not a vault path.
pub fn procedure_check(path: &str, text: String) -> Result<Option<api::ProcedureCheck>, ApiError> {
    let path = VaultPath::new(path).map_err(|e| ApiError::invalid(e.to_string()))?;
    if !crate::format::procedure::is_procedure_source(&text) {
        return Ok(None);
    }
    let note = ParsedNote::parse(path, text);
    let Some(p) = crate::format::procedure::Procedure::read(&note) else {
        return Ok(None);
    };
    let mut problems: Vec<api::ProcedureProblem> = crate::lint::procedure_problems(&note, &p)
        .into_iter()
        .map(|(d, name)| api::ProcedureProblem {
            code: d.code,
            severity: d.severity,
            line: d.line.unwrap_or(1),
            name,
        })
        .collect();
    problems.sort_by_key(|q| q.line);
    Ok(Some(api::ProcedureCheck {
        steps: p.main.len() + p.sections.iter().map(|s| s.steps.len()).sum::<usize>(),
        sections: p.sections.iter().map(|s| s.name.clone()).collect(),
        decisions: p.decisions.len(),
        inputs: p.inputs,
        problems,
    }))
}

/// One table op on text the editor holds (R-3.1.69, R-3.6.65): the replacement it makes over
/// the table's lines (`format::edit_table`). The app applies it as an editor change, saved as
/// typing is. Pure: no vault is read and nothing is written.
///
/// # Errors
/// `invalid` when no table starts on `table_line`, the op names a row or column the table cannot
/// take, or the edited table would not read back as intended.
pub fn edit_table(
    text: &str,
    table_line: u32,
    op: &crate::format::TableOp,
) -> Result<crate::format::TableEdit, ApiError> {
    crate::format::edit_table(text, table_line, op).map_err(|e| ApiError::invalid(e.to_string()))
}

/// A new pipe table of `columns` × `rows` (the header row counted; R-3.1.69, R-3.6.66), every
/// cell empty, with no line break after its last row (`format::new_table`). Pure: needs no
/// vault.
///
/// # Errors
/// `invalid` for no columns or rows, or more than `format::MAX_TABLE_SIZE`.
pub fn new_table(columns: usize, rows: usize) -> Result<String, ApiError> {
    crate::format::new_table(columns, rows).map_err(|e| ApiError::invalid(e.to_string()))
}

/// The order a locale's capture grammar reads numeric dates in (R-3.7.12): what quick capture
/// reads `3/4` as when no `date_order` is sent. The app's date field reads typed dates in the
/// same order while the date format follows the language (R-3.6.7), so the order has one source.
/// Pure: needs no vault.
///
/// # Errors
/// `invalid` for a locale with no grammar.
pub fn capture_date_order(locale: &str) -> Result<crate::capture::DateOrder, ApiError> {
    crate::capture::Grammar::for_locale(locale)
        .map(|g| g.date_order())
        .ok_or_else(|| ApiError::invalid(format!("no capture grammar for `{locale}` yet")))
}

/// What a text for whoever works on a task would be written as in its `Context:` list
/// (R-3.1.72), as `format::context_text` writes it: what "Add a note for the agent" checks a
/// text with before listing it (R-3.6.85), so a text Give would be refused for is never listed.
/// Pure: needs no vault.
#[must_use]
pub fn context_text_check(text: &str) -> api::ContextTextCheck {
    use crate::format::ContextError;
    match crate::format::context_text(text) {
        Ok(Some(text)) => api::ContextTextCheck::Text { text },
        Ok(None) => api::ContextTextCheck::Empty,
        Err(ContextError::LineBreak(_)) => api::ContextTextCheck::LineBreak,
        Err(ContextError::NotText(t)) if crate::format::entry_link(&t).is_some() => {
            api::ContextTextCheck::Link
        }
        Err(_) => api::ContextTextCheck::Markdown,
    }
}

/// The tasks history's claim notes name, read up to its record `last` (`seen` records).
#[derive(Debug, Default)]
struct Claimed {
    seen: usize,
    last: Option<crate::history::ChangeId>,
    tasks: std::collections::HashSet<TaskId>,
}

/// The current moment in the viewer's time zone (R-3.2.5, R-3.6.32); the platform supplies it,
/// read afresh on every call so a change of the device's zone is followed.
pub type Now = Box<dyn Fn() -> ZonedDateTime + Send + Sync>;

/// Whether a re-read may skip a file by its stamp ([`crate::vault::Stamp`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stamps {
    /// Skip a file whose settled stamp is unchanged since it was read.
    Trust,
    /// Read every file.
    Ignore,
}

/// One open vault.
pub struct Session {
    id: String,
    vault: Vault,
    notes: BTreeMap<VaultPath, ParsedNote>,
    /// The stamp each note had when it was last read, so a re-read skips unchanged files.
    stamps: BTreeMap<VaultPath, Stamp>,
    index: Index,
    /// The files that are not notes (attachments, R-3.1.59), for links to resolve to.
    files: crate::ops::FileTable,
    now: Option<Now>,
    /// The zone the vault clock is read in when no [`Now`] is given: the vault's `timezone`
    /// when `None` (server-side work), the system's for the CLI.
    zone: Option<TimeZone>,
    /// The ranked search index (R-3.2.29), opened on the first search and then kept up to
    /// date with every note the session re-reads.
    search: std::sync::Mutex<search::SearchState>,
    /// The tasks history has a claim note of, as of how many records it had (R-3.3.79): a
    /// list's rows look a task's claim up only when it has one.
    claimed: std::sync::Mutex<Claimed>,
    /// Per note and task, how far history's records were read for its standing claim
    /// (R-3.3.79): a later look reads only the records added since.
    claim_scans: std::sync::Mutex<claims::ClaimScans>,
    /// The vault's PDFs: their hashes, what the cache holds of each (R-3.2.48).
    pdf: std::sync::Mutex<pdfs::PdfIndex>,
    /// The conflict copies and git's markers among the files read (R-3.1.86, R-3.1.87).
    left: reread::SyncLeft,
    /// Whether the sync notice was dismissed since this open (R-3.6.141): what this open
    /// itself did (told Dropbox to skip `.allmend/local`) is then said.
    notice_dismissed: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Opens the vault in `fs` and indexes every note. `id` is how clients name the vault.
    ///
    /// # Errors
    /// `notFound` when the storage holds no vault; storage errors.
    pub fn open(id: &str, fs: Arc<dyn Fs>, env: VaultEnv) -> Result<Self, ApiError> {
        Ok(Self::from_vault(id, Vault::open(fs, env)?))
    }

    /// Creates a vault in `fs` (R-3.3.3) as `actor` and opens it.
    ///
    /// # Errors
    /// `invalid` when the storage already holds a vault; storage errors.
    pub fn init(
        id: &str,
        fs: Arc<dyn Fs>,
        config: VaultConfig,
        actor: &Actor,
        env: VaultEnv,
    ) -> Result<Self, ApiError> {
        Ok(Self::from_vault(id, Vault::init(fs, config, actor, env)?))
    }

    /// Creates a vault in `fs` with the starter templates of the set `locale` picks (R-3.3.3,
    /// R-3.1.88) as `actor`, and opens it: what the apps create.
    ///
    /// # Errors
    /// As [`Session::init`].
    pub fn init_with_starters(
        id: &str,
        fs: Arc<dyn Fs>,
        config: VaultConfig,
        locale: &str,
        actor: &Actor,
        env: VaultEnv,
    ) -> Result<Self, ApiError> {
        Self::init_choosing_starters(id, fs, config, Some(locale), actor, env)
    }

    /// Creates a vault as the apps do once the user has answered whether it gets the starter
    /// templates (R-3.6.149): with `starters`, the set that locale picks
    /// ([`Session::init_with_starters`]); with `None`, none and no templates folder at all
    /// ([`Session::init`]).
    ///
    /// # Errors
    /// As [`Session::init`].
    pub fn init_choosing_starters(
        id: &str,
        fs: Arc<dyn Fs>,
        config: VaultConfig,
        starters: Option<&str>,
        actor: &Actor,
        env: VaultEnv,
    ) -> Result<Self, ApiError> {
        let set = starters.map(crate::vault::starter::starter_set);
        Ok(Self::from_vault(
            id,
            Vault::init_choosing_starters(fs, config, set, actor, env)?,
        ))
    }

    /// A session over a vault that is already open.
    #[must_use]
    pub fn from_vault(id: &str, vault: Vault) -> Self {
        let config = index_config(&vault.config());
        let pdf = pdfs::PdfIndex::new(vault.fs());
        let mut session = Self {
            id: id.to_owned(),
            vault,
            notes: BTreeMap::new(),
            stamps: BTreeMap::new(),
            index: Index::new(config),
            files: crate::ops::FileTable::default(),
            now: None,
            zone: None,
            search: std::sync::Mutex::default(),
            claimed: std::sync::Mutex::default(),
            claim_scans: std::sync::Mutex::default(),
            pdf: std::sync::Mutex::new(pdf),
            left: reread::SyncLeft::default(),
            notice_dismissed: std::sync::atomic::AtomicBool::new(false),
        };
        // A note that cannot be read now is read on the next `file_changed` or `reload`, which
        // report the error; opening a vault does not fail on one unreadable note.
        let _ = session.reload();
        session
    }

    /// The open vault.
    #[must_use]
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// The index.
    #[must_use]
    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Takes the viewer's current moment and zone from `now` instead of the vault's clock and
    /// timezone (the app on a device, R-3.2.5, R-3.6.32).
    #[must_use]
    pub fn with_now(mut self, now: Now) -> Self {
        self.now = Some(now);
        self
    }

    /// Reads the vault's clock in `zone` instead of the vault's `timezone` (the CLI, which
    /// works in the system's zone, R-3.1.62).
    #[must_use]
    pub fn with_zone(mut self, zone: TimeZone) -> Self {
        self.zone = Some(zone);
        self
    }

    /// The current moment in the viewer's zone: the one [`Session::with_now`] gave, else the
    /// vault clock's in the zone [`Session::with_zone`] gave, else in the vault's timezone (UTC
    /// if the zone is unknown).
    #[must_use]
    pub fn now_zoned(&self) -> ZonedDateTime {
        if let Some(now) = &self.now {
            return now();
        }
        let tz = self.zone.clone().unwrap_or_else(|| {
            TimeZone::get(&self.vault.config().timezone).unwrap_or(TimeZone::UTC)
        });
        self.vault.clock().now().to_zoned_datetime(tz)
    }

    /// The viewer's zone, in which times are shown, days counted and local times given to the
    /// session stored in UTC (R-3.1.62).
    #[must_use]
    pub fn zone(&self) -> TimeZone {
        self.now_zoned().time_zone().clone()
    }

    /// What a completion made now is stamped with: its instant in UTC, to the minute (R-3.1.46,
    /// R-3.1.62); the local date when the instant is outside the four-digit years. The app, the
    /// CLI and MCP all stamp through this, so they write the same `@done`.
    #[must_use]
    pub fn completion_stamp(&self) -> DateValue {
        let now = self.now_zoned();
        DateValue::from_instant(now.timestamp()).unwrap_or(DateValue::Date(now.date()))
    }

    /// The time a comment made now is written with (R-3.1.89): the local date and time to the
    /// minute in the vault's zone (`timezone` in `config.toml`; the session's zone when the
    /// vault's is unknown), `2026-12-06 14:02`, so every writer stamps comments alike.
    #[must_use]
    pub fn comment_time(&self) -> String {
        let now = self.now_zoned();
        let zone = TimeZone::get(&self.vault.config().timezone).unwrap_or_else(|_| self.zone());
        crate::format::comment_stamp(&now.timestamp().to_zoned_datetime(zone).datetime())
    }

    /// The vault's zone (`timezone` in `config.toml`; the session's zone when the vault's is
    /// unknown) and its name (its IANA name). A session zone without an IANA name (a fixed
    /// offset, a POSIX `TZ` string) gives UTC, so the name always fits the zone (as R-3.3.45's
    /// `local` and `timezone`).
    #[must_use]
    pub fn vault_zone(&self) -> (TimeZone, String) {
        let config = self.vault.config();
        if let Ok(zone) = TimeZone::get(&config.timezone) {
            let name = zone.iana_name().unwrap_or(&config.timezone).to_owned();
            return (zone, name);
        }
        let zone = self.zone();
        match zone.iana_name().map(str::to_owned) {
            Some(name) => (zone, name),
            None => (TimeZone::UTC, "UTC".to_owned()),
        }
    }

    /// The vault's zone and the moment now, for judging whether a task is ready for an agent
    /// (R-3.3.79): from its start, else its due, in the vault's timezone, so every device
    /// judges alike.
    #[must_use]
    pub fn ready_clock(&self) -> crate::ops::ReadyClock {
        let (zone, zone_name) = self.vault_zone();
        crate::ops::ReadyClock {
            zone,
            zone_name,
            now: self.now_zoned().timestamp(),
        }
    }

    /// The current local date and time, as [`Session::now_zoned`] sees it.
    #[must_use]
    pub fn now(&self) -> DateTime {
        self.now_zoned().datetime()
    }

    /// Today, as [`Session::now_zoned`] sees it.
    #[must_use]
    pub fn today(&self) -> Date {
        self.now_zoned().date()
    }

    /// The vault's settings.
    #[must_use]
    pub fn config(&self) -> Arc<VaultConfig> {
        self.vault.config()
    }

    /// Every file of the vault, and the names the listing skipped (lint).
    ///
    /// # Errors
    /// Storage errors.
    pub fn listing(&self) -> Result<crate::vault::Listing, ApiError> {
        Ok(self.vault.fs().list()?)
    }

    /// Every note as last read, in path order.
    pub fn notes(&self) -> impl Iterator<Item = &ParsedNote> {
        self.notes.values()
    }

    /// One note as last read.
    #[must_use]
    pub fn note(&self, path: &VaultPath) -> Option<&ParsedNote> {
        self.notes.get(path)
    }

    /// A note's rev (the SHA-256 of its text) as last read.
    #[must_use]
    pub fn rev(&self, path: &VaultPath) -> Option<ContentHash> {
        self.index.hash(path).copied()
    }

    /// Re-reads every note from the storage (R-3.10.1): after a watcher overflow, or when the
    /// storage may have changed in ways nobody reported. Every file is read, whatever its stamp.
    ///
    /// # Errors
    /// `io` when the storage could not be listed, a note could not be read, or the version held
    /// of a replaced note could not be kept in history (R-3.6.20); every note that could be read
    /// is still re-read, and a note that could not be keeps its last version.
    pub fn reload(&mut self) -> Result<(), ApiError> {
        self.refresh_config();
        Ok(self.reload_all(Stamps::Ignore)?)
    }

    /// Re-reads the notes that may have changed (R-3.10.1, R-3.3.44): what a long-running
    /// server does before each request. A file whose stamp (size, modification and
    /// status-change time, identity; [`crate::vault::Stamp`]) is settled and unchanged since it
    /// was read is not read again; every other file is.
    ///
    /// # Errors
    /// As [`Session::reload`].
    pub fn refresh(&mut self) -> Result<(), ApiError> {
        self.refresh_config();
        Ok(self.reload_all(Stamps::Trust)?)
    }

    /// [`Session::reload`] or [`Session::refresh`] with the vault's error.
    pub(crate) fn reload_all(&mut self, stamps: Stamps) -> Result<(), VaultError> {
        let listed = self.vault.fs().list();
        let mut paths: Vec<VaultPath> = listed
            .as_ref()
            .map_or_else(|_| Vec::new(), |l| l.files.clone());
        if let Ok(l) = &listed {
            self.set_files(&l.files);
        }
        paths.extend(self.notes.keys().cloned());
        paths.extend(self.left.copies.keys().cloned());
        paths.sort();
        paths.dedup();
        let read = self.reread(&paths, stamps);
        listed?;
        read
    }

    /// Re-reads `paths` from the storage into the parsed notes and the index (R-3.10.1): the
    /// shells call it for their watcher's events, after the watcher has recorded them in
    /// history. Paths that are not markdown are ignored; missing files (and files that are not
    /// UTF-8 text) are dropped.
    ///
    /// # Errors
    /// `io` when a note could not be read: that note keeps its last parsed version (a storage
    /// hiccup is not a deletion, R-3.10.1), every other path is still re-read, and the first
    /// error is returned for the caller to report. A failed store of the version held of a
    /// replaced note (R-3.6.20) is reported the same way.
    pub fn file_changed(&mut self, paths: &[VaultPath]) -> Result<(), ApiError> {
        self.changed_files(paths).1
    }

    /// [`Session::file_changed`], and which of `paths` this session now holds differently: a
    /// note whose content differs from the parsed one (or that is gone, or new), a file not a
    /// note that appeared or went (R-3.10.1). The desktop shell tells the UI about these only,
    /// so a watcher event for the session's own write causes no reload. Every path is still
    /// re-read when one fails; the error is the second value.
    pub fn changed_files(&mut self, paths: &[VaultPath]) -> (Vec<VaultPath>, Result<(), ApiError>) {
        // A reported change is always read: a sync tool can deliver new content under the old
        // stamp; the hash still spares the parse when nothing changed.
        let mut changed = self.reread_files(paths);
        let read = self.reread_changed(paths, Stamps::Ignore, &mut changed);
        changed.sort();
        changed.dedup();
        (changed, read.map_err(ApiError::from))
    }

    /// [`Session::file_changed`] with the vault's error; with [`Stamps::Trust`], a file whose
    /// settled stamp is unchanged is skipped unread.
    pub(crate) fn reread(&mut self, paths: &[VaultPath], stamps: Stamps) -> Result<(), VaultError> {
        self.reread_changed(paths, stamps, &mut Vec::new())
    }

    /// [`Session::reread`], adding the notes whose parsed version changed to `changed`.
    fn reread_changed(
        &mut self,
        paths: &[VaultPath],
        stamps: Stamps,
        changed: &mut Vec<VaultPath>,
    ) -> Result<(), VaultError> {
        // The projects are recomputed once, after every file is read (R-3.2.28).
        let index = &mut self.index;
        let mut reread = reread::Reread {
            vault: &self.vault,
            notes: &mut self.notes,
            stamps: &mut self.stamps,
            left: &mut self.left,
            trust: stamps,
            changed,
            first_error: None,
        };
        let again = index.bulk(|ix| reread.all(ix, paths));
        let read = reread.first_error.map_or(Ok(()), Err);
        // The web build has no index to keep up to date (R-3.2.29).
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.search_changed(paths);
            self.search_changed(&again);
        }
        #[cfg(target_arch = "wasm32")]
        drop(again);
        read
    }

    /// Keeps the version of a note this session held, now replaced or gone, in history, so an
    /// edit made from it still merges (R-3.6.20, the product owner 2026-11-30: another editor
    /// "should not break anything"). A note some Allmend process recorded is there already. A
    /// failed store is the first error unless one came before: without the blob, a save from
    /// that version is refused as a conflict ([`SessionError::Conflict`]), so the failure must
    /// reach the caller, which logs it (E9).
    fn keep_held(vault: &Vault, held: &ParsedNote, first_error: &mut Option<VaultError>) {
        if let Err(e) = vault.history().store_blob(held.source().as_bytes()) {
            first_error.get_or_insert(VaultError::Fs(e));
        }
    }

    /// Re-reads `path` after this session wrote it. The write itself succeeded, so a failed
    /// re-read is not the write's error: the note keeps its last parsed version until the next
    /// [`Session::file_changed`] or [`Session::reload`], which report the failure.
    pub(crate) fn reread_written(&mut self, paths: &[VaultPath]) {
        // Not an error of the write; see the doc comment.
        let _ = self.reread(paths, Stamps::Ignore);
    }

    /// Takes in files changed outside the vault's write path that nobody has recorded yet (the
    /// web client's refresh, a flush conflict): records each in history as `actor` (normally
    /// [`Actor::External`]) and re-indexes it (R-3.10.1).
    ///
    /// # Errors
    /// Storage errors.
    pub fn external_changes(&mut self, paths: &[VaultPath], actor: &Actor) -> Result<(), ApiError> {
        for path in paths {
            if !crate::vault::is_watch_ignored(path.as_str()) {
                self.vault.record_external(path, actor)?;
            }
        }
        self.vault.history().refresh()?;
        self.file_changed(paths)
    }

    /// The address of the task with this `@id`, if any.
    #[must_use]
    pub fn task_by_id(&self, id: &TaskId) -> Option<TaskAddress> {
        self.index.task_by_id(id).map(|t| self.address(&t))
    }

    fn address(&self, t: &IndexTask<'_>) -> TaskAddress {
        TaskAddress {
            vault: self.id.clone(),
            path: t.note_path().clone(),
            line: t.line(),
            id: t.id().cloned(),
        }
    }

    /// The vault's summary, in the browser (the desktop shell names its folder instead).
    #[must_use]
    pub fn summary(&self) -> VaultSummary {
        VaultSummary {
            id: self.id.clone(),
            name: self.vault.config().name.clone(),
            location: VaultLocation::Browser,
            week_start: crate::vault::weekday_name(self.vault.config().week_start).to_owned(),
            statuses: self.vault.config().statuses(),
            history_days: self.vault.config().history_days(),
            templates: self.vault.config().templates().to_string(),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Reads

    /// A task as a row, its dates and times on the viewer's days and clock (R-3.1.62).
    pub(crate) fn row(&self, t: &IndexTask<'_>) -> TaskRow {
        self.row_at(t, &self.now_zoned())
    }

    /// [`Session::row`] at `now`, the viewer's moment and zone, read once for a whole list.
    pub(crate) fn row_at(&self, t: &IndexTask<'_>, now: &ZonedDateTime) -> TaskRow {
        let zone = now.time_zone();
        let t = &t.clone().in_zone(zone);
        let hm = |local: Option<(Date, Option<jiff::civil::Time>)>| {
            local
                .and_then(|(_, time)| time)
                .map(|time| format!("{:02}:{:02}", time.hour(), time.minute()))
        };
        let due_time = hm(t.due_local());
        TaskRow {
            vault: self.id.clone(),
            path: t.note_path().clone(),
            line: t.line(),
            id: t.id().cloned(),
            // The line's own checkbox; its completion below is the one it counts with, a closed
            // task's above it when that closes it (R-3.2.41), so lists group it with its tree.
            status: t.checkbox(),
            title: TaskView::title(t).to_owned(),
            title_marks: self
                .notes
                .get(t.note_path())
                .map_or_else(Vec::new, |n| title_marks(n, t.position())),
            tags: t.tags().map(str::to_owned).collect(),
            due: t.due(),
            due_time,
            due_value: t.due_value(),
            start: t.start(),
            done: t.done(),
            done_time: hm(t.done_local()),
            priority: t.priority(),
            status_name: t.shown_status().map(str::to_owned),
            assignees: t.assignees().map(str::to_owned).collect(),
            project: t.project_brief().map(|(key, title)| ProjectBrief {
                key: key.to_owned(),
                title: title.to_owned(),
            }),
            note_title: t.note_title().to_owned(),
            heading_path: t.heading_path().to_vec(),
            cancelled: t.cancelled(),
            cancelled_time: hm(t.cancelled_local()),
            recurring: t.field_values("every").next().is_some(),
            recurrence: lists::recurrence(
                t.field_values("every").next(),
                t.field_values("due").next(),
                now.date(),
                zone,
            ),
            group: None,
            parent: t.parent_task(),
            depth: t.depth(),
            progress: t.progress(),
            blocked: t.is_blocked(),
            blocked_by: t.blockers(),
            hold: self.hold(t.note_path(), t.position()),
            blocking: t.is_blocking(),
            description: self
                .notes
                .get(t.note_path())
                .map_or_else(Vec::new, |n| self.description_line(n, t.position())),
            attachments: self
                .notes
                .get(t.note_path())
                .map_or(0, |n| self.attachment_count(n, t.position())),
        }
    }

    /// The query's tasks as rows, at most `limit` of them (the first in its order). In To do the
    /// limit counts the rows the query itself matches; a task To do adds under its parent comes
    /// with that parent, never in its place (R-3.2.41).
    fn rows(
        &self,
        query: &ResolvedQuery,
        rule: crate::index::TreeRule<'_>,
        limit: Option<usize>,
    ) -> Vec<TaskRow> {
        let group = query.group.filter(|g| *g != Group::None);
        let now = self.now_zoned();
        let mut tasks: Vec<_> = self
            .index
            .query_list(query, rule, "", now.time_zone())
            .iter()
            .filter_map(|h| self.index.task(&h.path, h.task))
            .collect();
        if let Some(limit) = limit {
            if matches!(rule, crate::index::TreeRule::ToDo { .. }) {
                let added = |t: &crate::index::TaskRef<'_>| {
                    t.closed_in_open_tree()
                        && !query.matches(&t.clone().in_zone(now.time_zone()), "")
                };
                let added: Vec<bool> = tasks.iter().map(added).collect();
                let key = |t: &crate::index::TaskRef<'_>| (t.note_path().clone(), t.line());
                // The first `limit` rows the query matches itself, then each added task whose
                // parent is kept, parents first (a parent comes before its subtasks in its note).
                let mut kept: std::collections::HashSet<(VaultPath, u32)> = tasks
                    .iter()
                    .zip(&added)
                    .filter(|(_, a)| !**a)
                    .take(limit)
                    .map(|(t, _)| key(t))
                    .collect();
                let mut order: Vec<usize> = (0..tasks.len()).filter(|&i| added[i]).collect();
                order.sort_unstable_by_key(|&i| key(&tasks[i]));
                for i in order {
                    let t = &tasks[i];
                    if t.parent_task()
                        .is_some_and(|p| kept.contains(&(t.note_path().clone(), p.line)))
                    {
                        kept.insert(key(t));
                    }
                }
                tasks.retain(|t| kept.contains(&key(t)));
            } else {
                tasks.truncate(limit);
            }
        }
        tasks
            .into_iter()
            .map(|t| TaskRow {
                group,
                ..self.row_at(&t, &now)
            })
            .collect()
    }

    fn resolve(&self, query: &Query) -> ResolvedQuery {
        query.resolve_dates(self.today(), self.vault.config().week_start)
    }

    /// The query of a built-in view: the first `query` block of the vault's `views/<Name>.md`,
    /// or the default one when the note is missing or has none (02, R-3.10.5).
    fn builtin_text(&self, name: &str, default_note: &str) -> String {
        let from = |parsed: &ParsedNote| parsed.query_blocks.first().map(|q| q.query.clone());
        VaultPath::new(&format!("views/{name}.md"))
            .ok()
            .and_then(|p| self.notes.get(&p))
            .and_then(from)
            .or_else(|| {
                let path = VaultPath::new("views/default.md").ok()?;
                from(&ParsedNote::parse(path, default_note))
            })
            .unwrap_or_default()
    }

    /// The tasks of a list (R-3.10.5).
    ///
    /// # Errors
    /// Never for now; the result carries a query's parse error.
    pub fn query_tasks(&self, query: &TaskQuery) -> Result<TaskQueryResult, ApiError> {
        self.query_tasks_with(query, None)
    }

    /// Open tasks due from `from` to `to`, both included, by due date then priority (R-3.2.26).
    #[must_use]
    pub fn agenda(&self, from: Date, to: Date) -> Vec<TaskRow> {
        let now = self.now_zoned();
        self.index
            .agenda(from, to, "", now.time_zone())
            .iter()
            .filter_map(|h| self.index.task(&h.path, h.task))
            .map(|t| self.row_at(&t, &now))
            .collect()
    }

    /// The task a request names: by `@id` when it has one, else by note and line. An address
    /// for another vault is `notFound`, as for every request that names a vault. An address
    /// with an `@id` the vault no longer has is `notFound` too: the task is gone, and the line
    /// it was on may now hold another task, which must not be changed in its place.
    pub(crate) fn locate(&self, address: &TaskAddress) -> Result<TaskRef, ApiError> {
        self.check_vault(&address.vault)?;
        if let Some(id) = &address.id
            && let Some(t) = self.index.task_by_id(id)
        {
            return Ok(TaskRef {
                path: t.note_path().clone(),
                index: t.position(),
            });
        }
        let note = self
            .notes
            .get(&address.path)
            .ok_or_else(|| ApiError::not_found(format!("no note `{}`", address.path)))?;
        let index = note
            .tasks
            .iter()
            .position(|t| t.location.line == address.line)
            .ok_or_else(|| {
                ApiError::not_found(format!(
                    "no task on line {} of `{}`",
                    address.line, address.path
                ))
            })?;
        if let Some(id) = &address.id
            && note.tasks[index].id().as_ref() != Some(id)
        {
            return Err(ApiError::not_found(format!("the task `{id}` is gone")));
        }
        Ok(TaskRef {
            path: address.path.clone(),
            index,
        })
    }

    /// The task detail panel.
    ///
    /// # Errors
    /// `notFound`; storage errors.
    pub fn get_task(&self, address: &TaskAddress) -> Result<TaskDetail, ApiError> {
        let at = self.locate(address)?;
        let t = self
            .index
            .task(&at.path, at.index)
            .ok_or_else(|| ApiError::not_found("the task is gone"))?;
        let note = self
            .notes
            .get(&at.path)
            .ok_or_else(|| ApiError::not_found("the note is gone"))?;
        let task = note
            .tasks
            .get(at.index)
            .ok_or_else(|| ApiError::not_found("the task is gone"))?;
        let subtasks = task
            .subtasks
            .iter()
            .filter_map(|i| self.index.task(&at.path, *i))
            .map(|s| self.row(&s))
            .collect();
        let backlinks = match t.id() {
            Some(id) => self.backlinks_to(&BacklinkTarget::Task(id.clone())),
            None => Vec::new(),
        };
        let history = self.history(&HistoryFilter {
            path: Some(at.path.clone()),
            limit: Some(20),
            ..HistoryFilter::default()
        })?;
        Ok(TaskDetail {
            task: self.row(&t),
            // The prose alone: the lists, the Outcome and a run's inputs have their own sections
            // (R-3.1.61, R-3.6.17).
            description: note
                .description_prose(at.index)
                .iter()
                .map(|d| d.text.clone())
                .collect(),
            subtasks,
            backlinks,
            history,
            attachments: self.files_linked_in(note, task.location.span),
            notes: self.notes_attached(note, at.index),
            reminders: t.field_values("remind").map(str::to_owned).collect(),
            blocks: t.blocks(),
            outcome: note.outcome(at.index).map(|o| o.text),
            comments: note.comments(at.index),
            answers: self.answers(&t),
            run: self.run_state(note, at.index),
            options: Self::decision_options(note, at.index),
        })
    }

    /// Every project with its count of open tasks.
    #[must_use]
    pub fn list_projects(&self) -> Vec<ProjectSummary> {
        let projects = self.index.projects();
        let keys: Vec<&str> = projects.iter().map(|p| p.key.as_str()).collect();
        let counts = self.index.open_task_counts(&keys);
        projects
            .into_iter()
            .zip(counts)
            .map(|(p, open_tasks)| ProjectSummary {
                vault: self.id.clone(),
                open_tasks,
                key: p.key,
                title: p.title,
                folder: p.folder.as_str().to_owned(),
                index: p.has_index.then(|| p.path.clone()),
                path: p.path,
                // Its own `status:` (R-3.1.67, R-3.10.24); the app works out the status it shows
                // inside a closed project itself (R-3.6.60).
                status: p.status,
            })
            .collect()
    }

    /// Every note, in path order; with `limit`, only the first that many (quick open's list with
    /// its field empty, R-3.6.54, so a large vault is not handed over whole for a few rows).
    #[must_use]
    pub fn list_notes(&self, limit: Option<usize>) -> Vec<NoteSummary> {
        self.index
            .notes()
            .into_iter()
            .take(limit.unwrap_or(usize::MAX))
            .map(|n| NoteSummary {
                vault: self.id.clone(),
                path: n.path,
                title: n.title,
            })
            .collect()
    }

    /// The saved views: notes under `views/`.
    #[must_use]
    pub fn list_views(&self) -> Vec<NoteSummary> {
        self.index
            .views()
            .into_iter()
            .map(|v| NoteSummary {
                vault: self.id.clone(),
                path: v.path,
                title: v.title,
            })
            .collect()
    }

    /// Every assignee handle in use, sorted, each once.
    #[must_use]
    pub fn list_assignees(&self) -> Vec<String> {
        let mut all = BTreeSet::new();
        for t in self.index.tasks() {
            all.extend(t.assignees().map(str::to_owned));
        }
        all.into_iter().collect()
    }

    /// A note's text, hash and parse.
    ///
    /// # Errors
    /// `notFound`.
    pub fn read_note(&self, path: &VaultPath) -> Result<NoteDocument, ApiError> {
        let parsed = self
            .notes
            .get(path)
            .ok_or_else(|| ApiError::not_found(format!("no note `{path}`")))?;
        Ok(NoteDocument {
            vault: self.id.clone(),
            text: parsed.source().to_owned(),
            hash: ContentHash::of(parsed.source().as_bytes()),
            parsed: parsed.clone(),
        })
    }

    /// Notes and tasks linking to a note, for its "Linked from" (R-3.6.166), one entry per line:
    /// the note's own links to itself and its headings are no backlinks, as in the graph's counts
    /// (02 "The graph"). The index's [`Index::backlinks`] (MCP, R-3.2.23) keeps every link.
    #[must_use]
    pub fn backlinks(&self, path: &VaultPath) -> Vec<Backlink> {
        let own = path.case_key();
        let mut found = self.backlinks_to(&BacklinkTarget::Note(path.clone()));
        found.retain(|b| b.path.case_key() != own);
        found
    }

    /// What a link written in the note `from` points at (R-3.2.22), for the editor's
    /// Ctrl/Cmd-click (R-3.6.19) and its embeds: the index's own resolution, so the UI never
    /// re-implements it; a link naming no note names a file that is not a note, if one matches
    /// (R-3.1.59).
    #[must_use]
    pub fn resolve_link(&self, from: &VaultPath, link: &LinkRef) -> Option<LinkTarget> {
        self.index
            .resolve_link(from, link)
            .or_else(|| self.resolve_file_link(from, link))
    }

    fn backlinks_to(&self, target: &BacklinkTarget) -> Vec<Backlink> {
        // The bookmarks note links to what is bookmarked, not about it: it is no backlink of
        // each bookmark (R-3.3.99; assumed 2026-11-30, not confirmed). Its links still follow
        // a rename like any other.
        let bookmarks = self.config().bookmarks().case_key();
        let mut seen = std::collections::HashSet::new();
        self.index
            .backlinks(target)
            .into_iter()
            .filter(|b| b.source.case_key() != bookmarks)
            .filter_map(|b| {
                let source = self.notes.get(&b.source)?;
                let text = source.source();
                let line_start = text[..b.span.start].rfind('\n').map_or(0, |i| i + 1);
                let line_end = text[b.span.start..]
                    .find('\n')
                    .map_or(text.len(), |i| b.span.start + i);
                let line = text[..b.span.start].matches('\n').count() + 1;
                let task = b
                    .task
                    .and_then(|i| source.tasks.get(i))
                    .map(|t| BacklinkTask {
                        title: t.title.clone(),
                        status: t.status,
                    });
                Some(Backlink {
                    vault: self.id.clone(),
                    path: b.source.clone(),
                    title: source.title.clone(),
                    line: u32::try_from(line).unwrap_or(u32::MAX),
                    excerpt: self.line_text(
                        source,
                        crate::model::Span::new(line_start, line_end),
                        u32::try_from(line).unwrap_or(u32::MAX),
                    ),
                    task,
                })
            })
            // One entry per line (R-3.6.166): two links on one line show the same line twice.
            .filter(|b| seen.insert((b.path.clone(), b.line)))
            .collect()
    }

    /// The suggestion search (R-3.2.24, R-3.10.5): `[[` autocomplete and the capture pickers,
    /// notes by title and text, headings, and tasks with or without an `@id` (R-3.6.21). A
    /// hit's `insert` always resolves back to what it names (R-3.10.38): a note or heading no
    /// `[[…]]` can name is left out; a task without an `@id` has an empty `insert` and its
    /// address in `task`, to give it one with `Op::EnsureId` when it is chosen. Notes are
    /// ranked by title, and `from`, the note a link is being written in, is not among them;
    /// its headings and tasks are (R-3.2.24). Ranked search is [`Session::search`] (R-3.2.29).
    #[must_use]
    pub fn suggest(
        &self,
        text: &str,
        kinds: &[SearchKind],
        from: Option<&VaultPath>,
    ) -> Vec<SearchHit> {
        self.suggest_at_most(text, kinds, from, None)
    }

    /// [`Session::suggest`], only its first `limit` hits (all with `None`): the ones a list of
    /// suggestions shows, without working out what to insert for the thousands a word's first
    /// letter matches in a large vault (R-3.2.24, R-3.6.154).
    #[must_use]
    pub fn suggest_at_most(
        &self,
        text: &str,
        kinds: &[SearchKind],
        from: Option<&VaultPath>,
        limit: Option<usize>,
    ) -> Vec<SearchHit> {
        use crate::index::SearchKind as Ix;
        let limit = limit.unwrap_or(usize::MAX);
        let mut out = Vec::new();
        if limit == 0 {
            return out;
        }
        if kinds.contains(&SearchKind::Notes) {
            for h in self.index.suggest_notes(text, from) {
                // What resolves back to this note, not to another of the same title (R-3.6.21).
                let Some(insert) = self.link_target(&h.path) else {
                    continue;
                };
                out.push(SearchHit {
                    kind: SearchKind::Notes,
                    vault: self.id.clone(),
                    insert,
                    label: h.title,
                    path: h.path,
                    task: None,
                });
                if out.len() >= limit {
                    return out;
                }
            }
        }
        if kinds.contains(&SearchKind::Headings) {
            for h in self.index.search_headings(text) {
                // A heading with `#`, `|` or a bracket would make a link that points elsewhere.
                if !links::wiki_safe(&h.text) {
                    continue;
                }
                let Some(target) = self.link_target(&h.path) else {
                    continue;
                };
                out.push(SearchHit {
                    kind: SearchKind::Headings,
                    vault: self.id.clone(),
                    insert: format!("{target}#{}", h.text),
                    label: h.text,
                    path: h.path,
                    task: None,
                });
                if out.len() >= limit {
                    return out;
                }
            }
        }
        if kinds.contains(&SearchKind::Tasks) {
            for h in self.index.search(text, Ix::Tasks) {
                let Some(t) = h.task.and_then(|i| self.index.task(&h.path, i)) else {
                    continue;
                };
                // A task without an id is offered too: it is given one when chosen (R-3.6.21).
                out.push(SearchHit {
                    kind: SearchKind::Tasks,
                    vault: self.id.clone(),
                    insert: t.id().map_or_else(String::new, |id| format!("@{id}")),
                    label: h.title,
                    path: h.path,
                    task: Some(self.address(&t)),
                });
                if out.len() >= limit {
                    return out;
                }
            }
        }
        out
    }

    /// The Changes feed, newest first (R-3.10.7).
    ///
    /// # Errors
    /// `invalid` for a bad `since`; storage errors.
    pub fn history(&self, filter: &HistoryFilter) -> Result<Vec<ChangeEntry>, ApiError> {
        let since = filter
            .since
            .as_deref()
            .map(|s| {
                s.parse::<Timestamp>()
                    .map_err(|e| ApiError::invalid(e.to_string()))
            })
            .transpose()?;
        let kind = actor_kind_filter(filter.actor_kind.as_deref())?;
        let history = self.vault.history();
        history.refresh()?;
        let records = history.list(&ChangeFilter {
            since,
            // An agent is every spelling of its name ([`ChangeFilter::matches`]).
            actor: filter.actor.clone(),
            path: filter.path.clone(),
        })?;
        // One scan for the whole page: the log indexed once, each version read once.
        let mut scan = history.overwrite_scan(self.vault.config().overwrite_window());
        let (records, mut entries): (Vec<ChangeRecord>, Vec<ChangeEntry>) = records
            .into_iter()
            .rev()
            .filter(|r| kind.is_none_or(|k| k(&r.actor)))
            .map(|r| {
                let e = self.entry(&r, &mut scan);
                (r, e)
            })
            .filter(|(_, e)| !filter.unreviewed || !e.reviewed)
            .take(filter.limit.unwrap_or(usize::MAX))
            .unzip();
        // The page's activity in one call (R-3.3.95, R-3.3.96), the blockers looked up now.
        let activity = history.activity_reading(&records, &mut |hash| scan.text(*hash));
        for (entry, events) in entries.iter_mut().zip(activity) {
            entry.events = events.into_iter().map(|e| self.activity_event(e)).collect();
        }
        Ok(entries)
    }

    /// How many of the vault's changes are unreviewed (R-3.6.23): the Changes item's count in
    /// the sidebar, asked after every change, so without building the feed's entries (no
    /// record copied, no version read; R-3.6.154). The feed's `unreviewed` filter keeps the
    /// same changes ([`Session::reviewed`]).
    ///
    /// # Errors
    /// Storage errors.
    pub fn unreviewed_count(&self) -> Result<usize, ApiError> {
        Ok(self.vault.history().count(|r| !Self::reviewed(r))?)
    }

    /// Whether a change counts as reviewed (R-3.6.23). Review mode does not exist yet: every
    /// change is ([`ChangeEntry::reviewed`]).
    fn reviewed(_change: &ChangeRecord) -> bool {
        true
    }

    /// An event of a change's activity in the session's shape (R-3.10.35): a blocker's title
    /// and whether it asks a person, as the vault is now.
    pub(super) fn activity_event(&self, e: TaskEvent) -> ActivityEvent {
        let blocker = e
            .blocker
            .as_deref()
            .and_then(|b| self.index.resolve_blocker(b));
        ActivityEvent {
            asks: e.kind == EventKind::BlockerAdded
                && blocker.as_ref().is_some_and(agents::asks_a_person),
            blocker_title: blocker.map(|b| b.title().to_owned()),
            kind: e.kind,
            task: e.task,
            title: e.title,
            value: e.value,
            blocker: e.blocker,
            context: e.context,
        }
    }

    fn entry(&self, r: &ChangeRecord, scan: &mut OverwriteScan<'_>) -> ChangeEntry {
        let latest = self.vault.history().latest(&r.path);
        ChangeEntry {
            id: r.id.clone(),
            vault: self.id.clone(),
            actor: r.actor.clone(),
            at: r.time.to_string(),
            op: r.op,
            paths: r
                .from
                .iter()
                .cloned()
                .chain(std::iter::once(r.path.clone()))
                .collect(),
            undoable: latest == Some(r.after),
            reviewed: Self::reviewed(r),
            overwrote: self.overwrite_of(r, scan),
            events: Vec::new(),
            coauthors: r.coauthors.clone(),
            session: r.session.clone(),
        }
    }
}

/// What the index needs from the vault's settings: its name, its statuses, its templates
/// folder and its bookmarks note.
fn index_config(config: &VaultConfig) -> IndexConfig {
    IndexConfig {
        vault: config.name.clone(),
        statuses: config.statuses(),
        templates_dir: config.templates().to_string(),
        bookmarks: Some(config.bookmarks()),
        ..IndexConfig::default()
    }
}

/// `project:<key>`, as a query that keeps the key literal.
fn project_query(key: &str) -> Query {
    Query {
        filter: Some(Expr::Term(Term::Project(ProjectSpec::Named(
            key.to_owned(),
        )))),
        sort: vec![],
        group: None,
    }
}

/// The links and tags of task `index`, as byte spans of its title (R-3.10.5). The title is the
/// text after the checkbox with tokens cut out and the pieces between them trimmed and joined by
/// one space (R-3.1.15); each mark's bytes in the note are mapped into the piece holding them.
fn title_marks(note: &ParsedNote, index: usize) -> Vec<TitleMark> {
    let Some(task) = note.tasks.get(index) else {
        return Vec::new();
    };
    let line_span = task.location.line_span;
    let Some(line) = note.source().get(line_span.range()) else {
        return Vec::new();
    };
    let Some(parsed) = crate::format::parse_task_line(line) else {
        return Vec::new();
    };
    // (start in the line, length, start in the title) of each piece of the title.
    let mut pieces: Vec<(usize, usize, usize)> = Vec::new();
    let mut title_len = 0;
    let mut cursor = (parsed.checkbox + 2).min(line.len());
    let ends = parsed
        .tokens
        .iter()
        .map(|t| (t.span.start, t.span.end))
        .chain([(line.len(), line.len())]);
    for (start, end) in ends {
        let raw = line.get(cursor..start.max(cursor)).unwrap_or("");
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if title_len > 0 {
                title_len += 1;
            }
            let lead = raw.len() - raw.trim_start().len();
            pieces.push((cursor + lead, trimmed.len(), title_len));
            title_len += trimmed.len();
        }
        cursor = end;
    }
    let to_title = |span: Span| -> Option<Span> {
        let start = span.start.checked_sub(line_span.start)?;
        let len = span.len();
        pieces
            .iter()
            .find(|(p, l, _)| *p <= start && start + len <= p + l)
            .map(|(p, _, t)| Span::new(t + start - p, t + start - p + len))
    };
    let mut marks: Vec<TitleMark> = task
        .links
        .iter()
        .filter_map(|l| {
            Some(TitleMark {
                kind: TitleMarkKind::Link,
                span: to_title(l.span)?,
                target: l.target.clone(),
                link: Some(LinkRef {
                    kind: l.kind,
                    syntax: l.syntax,
                    target: l.target.clone(),
                }),
                heading: l.heading.clone(),
                text: l.text.clone(),
            })
        })
        .chain(
            note.tags
                .iter()
                .filter(|o| line_span.contains(o.span))
                .filter_map(|o| {
                    Some(TitleMark {
                        kind: TitleMarkKind::Tag,
                        span: to_title(o.span)?,
                        target: o.tag.as_str().to_owned(),
                        link: None,
                        heading: None,
                        text: None,
                    })
                }),
        )
        .collect();
    marks.sort_by_key(|m| m.span.start);
    marks
}
