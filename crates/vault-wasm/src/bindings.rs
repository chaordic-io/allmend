// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `wasm-bindgen` exports (R-3.12.1 to R-3.12.5). Every request is a synchronous call on the
//! in-memory session; `flush` and `refresh` are the only asynchronous calls, and the only ones
//! that touch the browser storage. Values cross as JSON-compatible JavaScript values in the
//! serde shapes of [`crate::api`]; errors are `{ code, message }` objects.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use js_sys::{Function, Promise, Uint8Array};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use vault_core::capture::DateOrder;
use vault_core::model::Span;
use vault_core::paths::VaultPath;
use vault_core::query::Assignee;
use vault_core::vault::{Clock, Fs, OsIdGen, VaultConfig, VaultEnv};

use vault_core::history::Actor;
use vault_core::index::LinkRef;
use vault_core::session::api::{
    CaptureRequest, ChangeEntry, HistoryFilter, NoteIntent, Op, SearchKind, SearchRequest,
    SearchResult, StatusChoice, TaskAddress, TaskQuery, TaskQueryResult,
};
use vault_core::session::{ApiError, ContextOptions, Session, merge};

use crate::mirror::{Flush, FlushReport, Known, Listed, MirrorFs, Pending, RefreshReport, Verdict};

mod web_sync;

/// Every write the web client makes is the app's (R-3.12.5).
const APP: Actor = Actor::App;

#[wasm_bindgen(typescript_custom_section)]
const STORAGE_TS: &'static str = r#"
/** The browser storage a vault lives in: see js/storage.ts (`VaultStorage`). */
export interface VaultStorageLike {
  list(): Promise<{ path: string; size: number; modified: number }[]>;
  scan(): Promise<{ files: { path: string; size: number; modified: number }[]; emptyFolders: string[] }>;
  read(path: string): Promise<Uint8Array | null>;
  write(path: string, data: Uint8Array): Promise<void>;
  append(path: string, data: Uint8Array): Promise<void>;
  rename(from: string, to: string): Promise<void>;
  remove(path: string): Promise<void>;
  createFolder(path: string): Promise<void>;
  removeFolder(path: string): Promise<void>;
  emptyFolders(): Promise<string[]>;
  acquire(): Promise<() => Promise<void> | void>;
}
"#;

#[wasm_bindgen(typescript_custom_section)]
const REPORTS_TS: &'static str = crate::mirror::REPORTS_TS;

#[wasm_bindgen]
extern "C" {
    /// The JavaScript storage adapter (`VaultStorage` in `js/storage.ts`).
    #[wasm_bindgen(typescript_type = "VaultStorageLike")]
    pub type JsStorage;

    #[wasm_bindgen(method, catch)]
    async fn scan(this: &JsStorage) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn read(this: &JsStorage, path: &str) -> Result<JsValue, JsValue>;
    // `data` is a JS-owned copy: a `&[u8]` would reach JS as a view into this module's memory,
    // which Rust may reuse or grow while the storage awaits, so the storage could write other
    // bytes than these (WebKit wrote memory garbage into notes).
    #[wasm_bindgen(method, catch)]
    async fn write(this: &JsStorage, path: &str, data: Uint8Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn append(this: &JsStorage, path: &str, data: Uint8Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn rename(this: &JsStorage, from: &str, to: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn remove(this: &JsStorage, path: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = createFolder)]
    async fn create_folder(this: &JsStorage, path: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = removeFolder)]
    async fn remove_folder(this: &JsStorage, path: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn acquire(this: &JsStorage) -> Result<JsValue, JsValue>;
}

/// The browser's clock.
struct WebClock;

impl Clock for WebClock {
    fn now(&self) -> Timestamp {
        #[allow(clippy::cast_possible_truncation)] // milliseconds since 1970 fit an i64
        let ms = js_sys::Date::now() as i64;
        Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH)
    }
}

/// The browser's time zone (R-3.6.32): its IANA name from `Intl`, else the fixed offset the
/// browser reports for now ([`crate::zone::zone_from`]).
fn browser_zone(now: &js_sys::Date) -> TimeZone {
    let format = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &js_sys::Object::new());
    let name = js_sys::Reflect::get(&format.resolved_options(), &JsValue::from_str("timeZone"))
        .ok()
        .and_then(|v| v.as_string());
    crate::zone::zone_from(name.as_deref(), now.get_timezone_offset())
}

/// The viewer's current moment in the browser's zone (R-3.2.5, R-3.1.62).
fn local_now() -> ZonedDateTime {
    let d = js_sys::Date::new_0();
    #[allow(clippy::cast_possible_truncation)] // milliseconds since 1970 fit an i64
    let ms = d.get_time() as i64;
    Timestamp::from_millisecond(ms)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(browser_zone(&d))
}

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsValue> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| err(&ApiError::internal(e.to_string())))
}

/// `value` as JSON text parsed by the browser: for the large answers (a task list's thousands of
/// rows), one string across and one `JSON.parse` instead of an object built field by field
/// across the boundary (R-3.6.154: a list of 4,000 rows took tens of milliseconds that way). The
/// same values as [`to_js`] gives for types without byte arrays, which this is used for only.
fn to_js_json<T: Serialize>(value: &T) -> Result<JsValue, JsValue> {
    let text = serde_json::to_string(value).map_err(|e| err(&ApiError::internal(e.to_string())))?;
    js_sys::JSON::parse(&text).map_err(|e| err(&ApiError::internal(format!("{e:?}"))))
}

fn from_js<T: DeserializeOwned>(value: JsValue) -> Result<T, JsValue> {
    serde_wasm_bindgen::from_value(value).map_err(|e| err(&ApiError::invalid(e.to_string())))
}

/// `value` read as its JSON: a key whose value is `undefined` is absent, as the desktop shell's
/// IPC (JSON) has it, where serde-wasm-bindgen would read it as present. For a change whose
/// absent keys mean "leave it" (`AgentChange`, R-3.10.33), so `{ label: undefined }` never removes.
fn from_json<T: DeserializeOwned>(value: &JsValue) -> Result<T, JsValue> {
    let invalid = |m: String| err(&ApiError::invalid(m));
    let json = js_sys::JSON::stringify(value)
        .ok()
        .and_then(|s| s.as_string())
        .ok_or_else(|| invalid("not a JSON value".to_owned()))?;
    serde_json::from_str(&json).map_err(|e| invalid(e.to_string()))
}

fn err(e: &ApiError) -> JsValue {
    e.serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .unwrap_or_else(|_| JsValue::from_str(&e.to_string()))
}

fn js_err(e: &JsValue) -> JsValue {
    let message = e
        .dyn_ref::<js_sys::Error>()
        .map(|x| String::from(x.message()))
        .or_else(|| e.as_string())
        .unwrap_or_else(|| "storage error".to_owned());
    err(&ApiError::io(message))
}

fn path(s: &str) -> Result<VaultPath, JsValue> {
    VaultPath::new(s).map_err(|e| err(&ApiError::invalid(e.to_string())))
}

fn bytes(v: &JsValue) -> Option<Vec<u8>> {
    v.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec)
}

/// What the walks saw of the file `s` lists, whose vault path is `p`.
fn known(s: &Listed, p: &VaultPath) -> Known {
    Known {
        size: s.size,
        modified: s.modified,
        path: p.clone(),
    }
}

/// One walk of the storage (`scan`): its files and its empty folders.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scan {
    files: Vec<Listed>,
    empty_folders: Vec<String>,
}

/// The storage's files and its empty folders (R-3.10.15) that are vault paths, from one walk:
/// a refresh reads them every few seconds, and the browser's calls are slow (R-3.2.28).
async fn scan(storage: &JsStorage) -> Result<(Vec<Listed>, Vec<VaultPath>), JsValue> {
    let scan: Scan = from_js(storage.scan().await.map_err(|e| js_err(&e))?)?;
    let folders = scan
        .empty_folders
        .iter()
        .filter_map(|p| VaultPath::new(p).ok().filter(|v| v.as_str() == p))
        .collect();
    Ok((scan.files, folders))
}

#[derive(serde::Deserialize, Default)]
struct OpenOptions {
    /// Create the vault with this name and timezone if the storage holds none.
    init: Option<InitOptions>,
}

#[derive(serde::Deserialize)]
struct InitOptions {
    name: String,
    timezone: String,
    /// The new vault's statuses in the user's language (R-3.1.65), written into its config;
    /// without them, the English defaults.
    #[serde(default)]
    statuses: Option<Vec<String>>,
    /// The UI's locale (`de-CH`): the starter templates' language (R-3.3.3, R-3.1.88); without
    /// it, en-US.
    #[serde(default)]
    locale: Option<String>,
    /// `false` when the user unticked "Add starter templates" (R-3.6.149): no starter templates
    /// and no templates folder; absent or `true` writes them.
    #[serde(default)]
    starters: Option<bool>,
}

struct State {
    /// The vault's sync with the server that serves the app, while it runs (R-3.12.8).
    sync: RefCell<Option<Rc<web_sync::Syncing>>>,
    mirror: Arc<MirrorFs>,
    session: RefCell<Session>,
    storage: JsStorage,
    /// What the walks saw of each file, by its name in the storage ([`MirrorFs::plan_refresh`]).
    stats: RefCell<BTreeMap<String, Known>>,
    /// Local files this tab appended to (history's log), with their size right after: a refresh
    /// that finds that size knows only this tab wrote them and need not read them again.
    appended: RefCell<BTreeMap<String, f64>>,
    busy: Cell<bool>,
    /// Moves when a flush starts and when it ends, and when a refresh has applied a walk: a walk
    /// of the folder made beside the calls ([`WebVault::list_folder`]) is applied only while it
    /// has not moved, so it never takes a note this tab was writing for one removed (R-3.12.3).
    generation: Cell<u64>,
}

/// An open vault in the browser.
#[wasm_bindgen]
pub struct WebVault {
    state: Rc<State>,
}

/// How many files a vault's open reads at once.
const LOAD_BATCH: usize = 64;

async fn load(
    storage: &JsStorage,
    listed: Vec<Listed>,
) -> Result<(Vec<(VaultPath, Vec<u8>)>, BTreeMap<String, Known>), JsValue> {
    let listed: Vec<(VaultPath, Listed)> = listed
        .into_iter()
        .filter_map(|s| Some((VaultPath::new(&s.path).ok()?, s)))
        .collect();
    let mut files = Vec::new();
    let mut stats = BTreeMap::new();
    // Read in batches, not one file after another: the browser storage's calls are slow one by
    // one, and opening a vault of 10,000 notes must stay within the open budget (R-3.2.28).
    for batch in listed.chunks(LOAD_BATCH) {
        let reads = batch.iter().map(|(_, s)| storage.read(&s.path));
        let read = futures_util::future::join_all(reads).await;
        for ((p, s), data) in batch.iter().zip(read) {
            if let Some(data) = bytes(&data.map_err(|e| js_err(&e))?) {
                files.push((p.clone(), data));
                stats.insert(s.path.clone(), known(s, p));
            }
        }
    }
    Ok((files, stats))
}

/// `contentHash`: the SHA-256 of `bytes` as the core names content (64 lowercase hex digits),
/// the PDF cache's key (R-3.2.48).
#[wasm_bindgen(js_name = contentHash)]
#[must_use]
pub fn content_hash(bytes: &[u8]) -> String {
    vault_core::vault::ContentHash::of(bytes).to_hex()
}

/// `pdfEntryNew`: a cache entry with nothing read (R-3.2.48).
///
/// # Errors
/// Never in practice.
#[wasm_bindgen(js_name = pdfEntryNew)]
pub fn pdf_entry_new() -> Result<JsValue, JsValue> {
    to_js(&vault_core::pdf::cache::CacheEntry::new())
}

/// `pdfEntryApply`: a cache entry after one line of the extractor's output (R-3.2.48); a line
/// that is not one changes nothing.
///
/// # Errors
/// When `entry` is not a cache entry.
#[wasm_bindgen(js_name = pdfEntryApply)]
pub fn pdf_entry_apply(entry: JsValue, line: &str) -> Result<JsValue, JsValue> {
    let mut e: vault_core::pdf::cache::CacheEntry = from_js(entry)?;
    if let Some(l) = vault_core::pdf::protocol::parse(line.as_bytes()) {
        e.apply(l);
    }
    to_js(&e)
}

/// `pdfEntrySkip`: a cache entry after the extractor ended without its last line for `reason`
/// (`time`, `memory`, `crash`; `too-much-text` is only ever a page's, set by its line): its next
/// page skipped once the document was `opened`; before,
/// the document too large to open (time, memory) or unreadable (a crash). The core's rule
/// (`CacheEntry::ended`), as the native runner applies it (R-3.2.48).
///
/// # Errors
/// When `entry` is not a cache entry or `reason` no reason.
#[wasm_bindgen(js_name = pdfEntrySkip)]
pub fn pdf_entry_skip(entry: JsValue, reason: &str, opened: bool) -> Result<JsValue, JsValue> {
    let mut e: vault_core::pdf::cache::CacheEntry = from_js(entry)?;
    let reason = vault_core::pdf::SkipReason::from_name(reason)
        .ok_or_else(|| err(&ApiError::invalid(format!("no skip reason `{reason}`"))))?;
    e.ended(reason, opened);
    to_js(&e)
}

/// `pdfEntryCurrent`: whether `entry` is a cache entry of this extractor and cache version; one
/// that is not (an older extractor, another shape) is read again, as on disk (R-3.2.48).
#[wasm_bindgen(js_name = pdfEntryCurrent)]
#[must_use]
pub fn pdf_entry_current(entry: JsValue) -> bool {
    from_js::<vault_core::pdf::cache::CacheEntry>(entry).is_ok_and(|e| e.is_current())
}

/// `mergeTaskResults`: every open vault's answer for one query (`queryTasksText`) with its id,
/// in the order the vaults were opened, as one (`vault_core::session::merge`, the rule the
/// desktop shell uses too). JSON text in and out (R-3.6.154): a list of thousands of rows read
/// as objects field by field took tens of milliseconds each way.
///
/// # Errors
/// When the two lists differ in length or a text is no `TaskQueryResult`.
#[wasm_bindgen(js_name = mergeTaskResults)]
#[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes string lists by value.
pub fn merge_task_results(vaults: Vec<String>, results: Vec<String>) -> Result<JsValue, JsValue> {
    if vaults.len() != results.len() {
        return Err(err(&ApiError::invalid(format!(
            "{} vaults and {} results",
            vaults.len(),
            results.len()
        ))));
    }
    let mut parsed = Vec::with_capacity(results.len());
    for (vault, text) in vaults.into_iter().zip(&results) {
        let result: TaskQueryResult =
            serde_json::from_str(text).map_err(|e| err(&ApiError::invalid(e.to_string())))?;
        parsed.push((vault, Ok(result)));
    }
    to_js_json(&merge::task_results(parsed).map_err(|e| err(&e))?)
}

/// `mergeAssignees`: every open vault's assignee handles, sorted, each once.
#[wasm_bindgen(js_name = mergeAssignees)]
pub fn merge_assignees(lists: JsValue) -> Result<JsValue, JsValue> {
    let lists: Vec<Vec<String>> = from_js(lists)?;
    to_js(&merge::assignees(lists))
}

/// `mergeHistory`: every open vault's Changes feed, newest first by time, at most `limit`.
#[wasm_bindgen(js_name = mergeHistory)]
pub fn merge_history(lists: JsValue, limit: Option<u32>) -> Result<JsValue, JsValue> {
    let lists: Vec<Vec<ChangeEntry>> = from_js(lists)?;
    let limit = limit.map(|l| usize::try_from(l).unwrap_or(usize::MAX));
    to_js(&merge::history(lists, limit))
}

/// `mergeSearchResults`: every open vault's ranked search answer as one, by score, at most
/// `limit` (20 when absent; `merge::search_results`, R-3.2.29).
#[wasm_bindgen(js_name = mergeSearchResults)]
pub fn merge_search_results(results: JsValue, limit: Option<u32>) -> Result<JsValue, JsValue> {
    let results: Vec<SearchResult> = from_js(results)?;
    let limit = limit.map(|l| usize::try_from(l).unwrap_or(usize::MAX));
    to_js(&merge::search_results(results, limit))
}

/// `parseNote`: the core's parse of text the editor holds, not yet saved (R-3.6.49,
/// `vault_core::session::parse_note`). Needs no vault.
#[wasm_bindgen(js_name = parseNote)]
pub fn parse_note(note: &str, text: String) -> Result<JsValue, JsValue> {
    to_js(&vault_core::session::parse_note(note, text).map_err(|e| err(&e))?)
}

/// `procedureCheck`: the check of a procedure being written (R-3.10.52, R-3.6.165): null for
/// text that is no procedure, else its parts and per-note problems
/// (`vault_core::session::procedure_check`). Needs no vault.
///
/// # Errors
/// `invalid` when `note` is not a vault path.
#[wasm_bindgen(js_name = procedureCheck)]
pub fn procedure_check(note: &str, text: String) -> Result<JsValue, JsValue> {
    to_js(&vault_core::session::procedure_check(note, text).map_err(|e| err(&e))?)
}

/// `editProcedure`: one of the "/" menu's procedure items (`{ kind: "decision", question, yes,
/// no, section }`, `{ kind: "section" }`, `{ kind: "input", name, column }`) on a procedure the
/// editor holds, the cursor on `line`, as `{ changes: [{ span, insert }], selection }`
/// (R-3.10.53, R-3.6.99; `vault_core::session::edit_procedure`). Needs no vault.
///
/// # Errors
/// `invalid` as `edit_procedure` refuses, a name that can be no input with its refusal.
#[wasm_bindgen(js_name = editProcedure)]
pub fn edit_procedure(text: &str, line: u32, op: JsValue) -> Result<JsValue, JsValue> {
    let op: vault_core::session::api::ProcedureOp = from_js(op)?;
    to_js(&vault_core::session::edit_procedure(text, line, &op).map_err(|e| err(&e))?)
}

/// `editTable`: one table op (`{ kind: "set_cell", row, col, text }`, …) on the table whose first
/// line is `tableLine` in text the editor holds, as `{ span, insert, caret }` (R-3.1.69, R-3.6.65;
/// `vault_core::session::edit_table`). Needs no vault.
#[wasm_bindgen(js_name = editTable)]
pub fn edit_table(text: &str, table_line: u32, op: JsValue) -> Result<JsValue, JsValue> {
    let op: vault_core::format::TableOp = from_js(op)?;
    to_js(&vault_core::session::edit_table(text, table_line, &op).map_err(|e| err(&e))?)
}

/// `newTable`: a new pipe table of `columns` × `rows`, the header row counted, without a line
/// break after its last row (R-3.1.69, R-3.6.66; `vault_core::session::new_table`). Needs no
/// vault.
#[wasm_bindgen(js_name = newTable)]
pub fn new_table(columns: u32, rows: u32) -> Result<String, JsValue> {
    let size = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    vault_core::session::new_table(size(columns), size(rows)).map_err(|e| err(&e))
}

/// `captureDateOrder`: the order the capture grammar for `locale` reads numeric dates in
/// (`"dmy"`, `"mdy"`, `"ymd"`; R-3.7.12), which the date field follows with "Follow language"
/// (R-3.6.7). Needs no vault.
#[wasm_bindgen(js_name = captureDateOrder)]
pub fn capture_date_order(locale: &str) -> Result<JsValue, JsValue> {
    to_js(&vault_core::session::capture_date_order(locale).map_err(|e| err(&e))?)
}

/// `contextText`: what a text for whoever works on a task would be written as in its `Context:`
/// list (R-3.1.72), which "Add a note for the agent" asks before listing it (R-3.6.85;
/// `vault_core::session::context_text_check`). Needs no vault.
///
/// # Errors
/// None in practice: the verdict always serialises.
#[wasm_bindgen(js_name = contextText)]
pub fn context_text(text: &str) -> Result<JsValue, JsValue> {
    to_js(&vault_core::session::context_text_check(text))
}

/// `vaultDir`: a vault's own folder (`vault_core::vault::VAULT_DIR`), which the storage adapters'
/// `VAULT_DIR` must equal (their test checks it). Needs no vault.
#[wasm_bindgen(js_name = vaultDir)]
#[must_use]
pub fn vault_dir() -> String {
    vault_core::vault::VAULT_DIR.to_owned()
}

/// Opens the vault kept in `storage` (a `VaultStorage`), loading every file into memory.
/// `options.init = { name, timezone, statuses?, locale?, starters? }` creates a vault when the
/// storage holds none, with the starter templates in `locale` (R-3.3.3), or with none and no
/// templates folder when `starters` is `false` (R-3.6.149).
/// `id` is how the app names the vault. Resolves to a `WebVault`.
#[wasm_bindgen(js_name = openVault)]
pub fn open_vault(id: String, storage: JsStorage, options: JsValue) -> Promise {
    future_to_promise(async move {
        let options: OpenOptions = if options.is_undefined() || options.is_null() {
            OpenOptions::default()
        } else {
            from_js(options)?
        };
        let (listed, folders) = scan(&storage).await?;
        let (files, stats) = load(&storage, listed).await?;
        let fs = Arc::new(MirrorFs::load(files, folders).map_err(|e| err(&e.into()))?);
        let session = match Session::open(&id, fs.clone(), web_env()?) {
            Ok(s) => s,
            Err(e) if e.code == "notFound" => match options.init {
                Some(init) => {
                    let mut config = VaultConfig::new(init.name, init.timezone);
                    config.statuses = init.statuses;
                    let locale = init.locale.unwrap_or_default();
                    let starters = (init.starters != Some(false)).then_some(locale.as_str());
                    Session::init_choosing_starters(
                        &id,
                        fs.clone(),
                        config,
                        starters,
                        &APP,
                        web_env()?,
                    )
                    .map_err(|e| err(&e))?
                }
                None => return Err(err(&e)),
            },
            Err(e) => return Err(err(&e)),
        };
        Ok(JsValue::from(WebVault::over(fs, session, storage, stats)))
    })
}

/// The browser's clock and randomness, for a vault opened here.
fn web_env() -> Result<VaultEnv, JsValue> {
    let id_gen = OsIdGen::new().map_err(|e| err(&ApiError::internal(e.to_string())))?;
    Ok(VaultEnv {
        clock: Arc::new(WebClock),
        id_gen: Box::new(id_gen),
    })
}

impl WebVault {
    /// The vault open in `session` on `mirror`, kept in `storage`, whose walks saw `stats`.
    fn over(
        mirror: Arc<MirrorFs>,
        session: Session,
        storage: JsStorage,
        stats: BTreeMap<String, Known>,
    ) -> Self {
        Self {
            state: Rc::new(State {
                sync: RefCell::new(None),
                mirror,
                session: RefCell::new(session.with_now(Box::new(local_now))),
                storage,
                stats: RefCell::new(stats),
                appended: RefCell::new(BTreeMap::new()),
                busy: Cell::new(false),
                generation: Cell::new(0),
            }),
        }
    }
}

macro_rules! read_session {
    ($self:ident, |$s:ident| $body:expr) => {{
        let $s = $self
            .state
            .session
            .try_borrow()
            .map_err(|_| err(&ApiError::unavailable("busy")))?;
        $body
    }};
}

macro_rules! write_session {
    ($self:ident, |$s:ident| $body:expr) => {{
        let mut $s = $self
            .state
            .session
            .try_borrow_mut()
            .map_err(|_| err(&ApiError::unavailable("busy")))?;
        $body
    }};
}

#[wasm_bindgen]
impl WebVault {
    /// The vault's summary (`VaultSummary`).
    pub fn summary(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.summary()))
    }

    /// `queryTasks`: a `TaskQuery`, the status choice (`"open"`, `"done"`, `"all"`, or
    /// `null`/`undefined` for what the query asks for, R-3.10.18) and the "Assigned to" choice
    /// (`"me"`, `"none"`, `{ handle }`, or `null`/`undefined` for everyone, R-3.10.28) to a
    /// `TaskQueryResult`.
    #[wasm_bindgen(js_name = queryTasks)]
    pub fn query_tasks(
        &self,
        query: JsValue,
        status: Option<JsValue>,
        assign: Option<JsValue>,
    ) -> Result<JsValue, JsValue> {
        to_js_json(&self.task_query(query, status, assign)?)
    }

    /// `queryTasksText`: [`WebVault::query_tasks`]'s answer as JSON text, for
    /// `mergeTaskResults`: with several vaults their answers go into the merge as text and never
    /// become objects in between (R-3.6.154: five vaults of ~500 rows each took ~65 ms to read
    /// back into WebAssembly as objects).
    #[wasm_bindgen(js_name = queryTasksText)]
    pub fn query_tasks_text(
        &self,
        query: JsValue,
        status: Option<JsValue>,
        assign: Option<JsValue>,
    ) -> Result<String, JsValue> {
        let result = self.task_query(query, status, assign)?;
        serde_json::to_string(&result).map_err(|e| err(&ApiError::internal(e.to_string())))
    }

    fn task_query(
        &self,
        query: JsValue,
        status: Option<JsValue>,
        assign: Option<JsValue>,
    ) -> Result<TaskQueryResult, JsValue> {
        let q: TaskQuery = from_js(query)?;
        let status: Option<StatusChoice> = match status {
            Some(v) if !v.is_null() && !v.is_undefined() => Some(from_js(v)?),
            _ => None,
        };
        let assign: Option<Assignee> = match assign {
            Some(v) if !v.is_null() && !v.is_undefined() => Some(from_js(v)?),
            _ => None,
        };
        read_session!(self, |s| s
            .query_tasks_for(&q, status, assign.as_ref())
            .map_err(|e| err(&e)))
    }

    /// `listFolders`: the notes tree (R-3.10.14), or one folder's subtree with `root`.
    #[wasm_bindgen(js_name = listFolders)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn list_folders(&self, root: Option<String>) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js_json(
            &s.list_folders(root.as_deref()).map_err(|e| err(&e))?
        ))
    }

    /// `getTask`: a `TaskRef` to a `TaskDetail`.
    #[wasm_bindgen(js_name = getTask)]
    pub fn get_task(&self, task: JsValue) -> Result<JsValue, JsValue> {
        let t: TaskAddress = from_js(task)?;
        read_session!(self, |s| to_js(&s.get_task(&t).map_err(|e| err(&e))?))
    }

    /// `getTaskContext`: a `TaskRef` and `ContextOptions` to the task's `ContextPack`
    /// (R-3.10.34).
    #[wasm_bindgen(js_name = getTaskContext)]
    pub fn get_task_context(&self, task: JsValue, options: JsValue) -> Result<JsValue, JsValue> {
        let t: TaskAddress = from_js(task)?;
        let o: ContextOptions = from_js(options)?;
        read_session!(self, |s| to_js(
            &s.get_task_context(&t, &o).map_err(|e| err(&e))?
        ))
    }

    /// `listProjects`.
    #[wasm_bindgen(js_name = listProjects)]
    pub fn list_projects(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.list_projects()))
    }

    /// `listNotes`: every note in path order, or the first `limit`.
    #[wasm_bindgen(js_name = listNotes)]
    pub fn list_notes(&self, limit: Option<u32>) -> Result<JsValue, JsValue> {
        let limit = limit.map(|n| usize::try_from(n).unwrap_or(usize::MAX));
        read_session!(self, |s| to_js(&s.list_notes(limit)))
    }

    /// `listViews`.
    #[wasm_bindgen(js_name = listViews)]
    pub fn list_views(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.list_views()))
    }

    /// `listAssignees`.
    #[wasm_bindgen(js_name = listAssignees)]
    pub fn list_assignees(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.list_assignees()))
    }

    /// `listAgents`: every agent known in the vault, with its card (R-3.10.33).
    #[wasm_bindgen(js_name = listAgents)]
    pub fn list_agents(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.list_agents().map_err(|e| err(&e))?))
    }

    /// `agentActivity`: each agent's activity by local day (R-3.10.37).
    #[wasm_bindgen(js_name = agentActivity)]
    pub fn agent_activity(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.agent_activity().map_err(|e| err(&e))?))
    }

    /// `agentReads`: the read log grouped for the Agents timeline (R-3.10.36); the web keeps
    /// none, so it is always empty there, but the shape is the desktop's.
    #[wasm_bindgen(js_name = agentReads)]
    pub fn agent_reads(&self, filter: &JsValue) -> Result<JsValue, JsValue> {
        let f: vault_core::session::api::ReadsFilter = from_json(filter)?;
        read_session!(self, |s| to_js(&s.agent_reads(&f).map_err(|e| err(&e))?))
    }

    /// `setAgent`: an agent's `label`, `color` or `claim` in `config.toml`, as the app
    /// (R-3.3.88); call `flush` afterwards.
    #[wasm_bindgen(js_name = setAgent)]
    pub fn set_agent(&self, name: &str, change: &JsValue) -> Result<(), JsValue> {
        let c: vault_core::vault::AgentChange = from_json(change)?;
        write_session!(self, |s| s.set_agent(name, &c, &APP).map_err(|e| err(&e)))
    }

    /// `people`: whom a task can be assigned to (R-3.10.45).
    pub fn people(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.people().map_err(|e| err(&e))?))
    }

    /// `peopleFile`: the collaborators file for Settings → People (R-3.10.45).
    #[wasm_bindgen(js_name = peopleFile)]
    pub fn people_file(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.people_file().map_err(|e| err(&e))?))
    }

    /// `defaultPersonHandle`: the handle a collaborator named `name` would get now (R-3.10.45).
    #[wasm_bindgen(js_name = defaultPersonHandle)]
    pub fn default_person_handle(&self, name: &str) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(
            &s.default_person_handle(name).map_err(|e| err(&e))?
        ))
    }

    /// `addPerson`: adds a collaborator as the app (R-3.10.46); the handle written. Call
    /// `flush` afterwards.
    #[wasm_bindgen(js_name = addPerson)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn add_person(&self, name: &str, handle: Option<String>) -> Result<JsValue, JsValue> {
        write_session!(self, |s| to_js(
            &s.add_person(name, handle.as_deref(), &APP)
                .map_err(|e| err(&e))?
        ))
    }

    /// `setPerson`: a collaborator's display name, as the app (R-3.10.46); call `flush`
    /// afterwards.
    #[wasm_bindgen(js_name = setPerson)]
    pub fn set_person(&self, handle: &str, name: &str) -> Result<(), JsValue> {
        write_session!(self, |s| s
            .set_person(handle, name, &APP)
            .map_err(|e| err(&e)))
    }

    /// `removePerson`: removes a collaborator, as the app (R-3.10.46); call `flush` afterwards.
    #[wasm_bindgen(js_name = removePerson)]
    pub fn remove_person(&self, handle: &str) -> Result<(), JsValue> {
        write_session!(self, |s| s.remove_person(handle, &APP).map_err(|e| err(&e)))
    }

    /// `setAsideMembersFile`: "Start a new list" (R-3.10.46); where the damaged file went.
    /// Call `flush` afterwards.
    #[wasm_bindgen(js_name = setAsideMembersFile)]
    pub fn set_aside_members_file(&self) -> Result<JsValue, JsValue> {
        write_session!(self, |s| to_js(
            &s.set_aside_members_file(&APP).map_err(|e| err(&e))?
        ))
    }

    /// `registerAgent`: records a connected agent in `config.toml` (R-3.10.46); whether
    /// anything was written. Call `flush` afterwards.
    #[wasm_bindgen(js_name = registerAgent)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn register_agent(&self, name: &str, label: Option<String>) -> Result<JsValue, JsValue> {
        write_session!(self, |s| to_js(
            &s.register_agent(name, label.as_deref(), &APP)
                .map_err(|e| err(&e))?
        ))
    }

    /// `readNote`: a note's text, hash and `ParsedNote`.
    #[wasm_bindgen(js_name = readNote)]
    pub fn read_note(&self, note: &str) -> Result<JsValue, JsValue> {
        let p = path(note)?;
        read_session!(self, |s| to_js(&s.read_note(&p).map_err(|e| err(&e))?))
    }

    /// `backlinks` of a note.
    pub fn backlinks(&self, note: &str) -> Result<JsValue, JsValue> {
        let p = path(note)?;
        read_session!(self, |s| to_js(&s.backlinks(&p)))
    }

    /// `resolveLink`: what a link (`{kind, syntax, target}`) written in the note `from` points
    /// at (R-3.2.22), `{note: path}`, `{task: [path, index]}`, `{file: path}` (a file that is not
    /// a note, R-3.1.59) or `null`.
    #[wasm_bindgen(js_name = resolveLink)]
    pub fn resolve_link(&self, from: &str, link: JsValue) -> Result<JsValue, JsValue> {
        let p = path(from)?;
        let l: LinkRef = from_js(link)?;
        read_session!(self, |s| to_js(&s.resolve_link(&p, &l)))
    }

    /// `linkFor`: the text of a link from the note `from` to `to` (`{kind: "note", path,
    /// heading?}`, `{kind: "task", id}`, `{kind: "web", address}`), with `text` when it adds
    /// something, none in a table cell; checked to resolve back (R-3.10.38).
    #[wasm_bindgen(js_name = linkFor)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn link_for(
        &self,
        from: &str,
        to: JsValue,
        text: Option<String>,
        in_table_cell: bool,
    ) -> Result<JsValue, JsValue> {
        let p = path(from)?;
        let t: vault_core::session::api::LinkTo = from_js(to)?;
        read_session!(self, |s| to_js(
            &s.link_for(&p, &t, text.as_deref(), in_table_cell)
                .map_err(|e| err(&e))?
        ))
    }

    /// `linkStates`: what each link (`{kind, syntax, target, heading?}`) written in `from`
    /// points at now, for chips (R-3.10.38).
    #[wasm_bindgen(js_name = linkStates)]
    pub fn link_states(&self, from: &str, links: JsValue) -> Result<JsValue, JsValue> {
        let p = path(from)?;
        let l: Vec<vault_core::session::api::LinkQuery> = from_js(links)?;
        read_session!(self, |s| to_js(&s.link_states(&p, &l)))
    }

    /// `linkPreview`: what a link's preview card shows (R-3.10.38), or `null`.
    #[wasm_bindgen(js_name = linkPreview)]
    pub fn link_preview(&self, from: &str, link: JsValue) -> Result<JsValue, JsValue> {
        let p = path(from)?;
        let l: vault_core::session::api::LinkQuery = from_js(link)?;
        read_session!(self, |s| to_js(&s.link_preview(&p, &l)))
    }

    /// `embed`: what a note embed (`{kind, syntax, target, heading?}`) written in `from` draws
    /// (R-3.10.40): the note or its section, nested embeds resolved.
    #[wasm_bindgen(js_name = embed)]
    pub fn embed(&self, from: &str, link: JsValue) -> Result<JsValue, JsValue> {
        let p = path(from)?;
        let l: vault_core::session::api::LinkQuery = from_js(link)?;
        read_session!(self, |s| to_js(&s.embed(&p, &l)))
    }

    /// `bookmarks`: the vault's bookmarks, each with its line and state (R-3.3.99).
    #[wasm_bindgen(js_name = bookmarks)]
    pub fn bookmarks(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.bookmarks()))
    }

    /// `templates`: the template notes by title (R-3.10.39).
    #[wasm_bindgen(js_name = templates)]
    pub fn templates(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.templates()))
    }

    /// `procedures`: the vault's procedures by title, each with its project and inputs
    /// (R-3.10.43).
    #[wasm_bindgen(js_name = procedures)]
    pub fn procedures(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.procedures()))
    }

    /// `offeredProcedures`: the procedures offered where a run is started (R-3.10.44, §Q4 (a)):
    /// in the project `project`, its own first, then the vault-wide ones; with `null`, only the
    /// vault-wide ones.
    #[wasm_bindgen(js_name = offeredProcedures)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn offered_procedures(&self, project: Option<String>) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.offered_procedures(project.as_deref())))
    }

    /// `previewRun` (R-3.10.54, R-3.6.118): a `RunPreviewRequest` to the `RunPreview` of what
    /// starting the procedure would write; nothing is written. Refused as `start_procedure` is.
    #[wasm_bindgen(js_name = previewRun)]
    pub fn preview_run(&self, request: JsValue) -> Result<JsValue, JsValue> {
        let r: vault_core::session::api::RunPreviewRequest = from_js(request)?;
        read_session!(self, |s| to_js(&s.preview_run(&r).map_err(|e| err(&e))?))
    }

    /// `templateText`: what "Insert template" puts at the cursor of the note `into`,
    /// `{text, cursor}` (R-3.10.39).
    #[wasm_bindgen(js_name = templateText)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn template_text(&self, template: &str, into: Option<String>) -> Result<JsValue, JsValue> {
        let t = path(template)?;
        let i = into.as_deref().map(path).transpose()?;
        read_session!(self, |s| to_js(
            &s.template_text(&t, i.as_ref()).map_err(|e| err(&e))?
        ))
    }

    /// `addAttachment`: copies a file into the attachments folder (R-3.10.10) and returns
    /// `{path, link}`; the note is not changed (the editor inserts `link`). Writes to memory;
    /// call `flush` afterwards.
    #[wasm_bindgen(js_name = addAttachment)]
    pub fn add_attachment(
        &self,
        note: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<JsValue, JsValue> {
        let p = path(note)?;
        write_session!(self, |s| to_js(
            &s.add_attachment(&p, file_name, bytes, &APP)
                .map_err(|e| err(&e))?
        ))
    }

    /// `attachToTask`: copies a file into the attachments folder and attaches it to the task at
    /// the address `task`, its link in the task's `Context:` list (R-3.6.39), as the app;
    /// returns `{path, link}`. Writes to memory; call `flush` afterwards.
    #[wasm_bindgen(js_name = attachToTask)]
    pub fn attach_to_task(
        &self,
        task: JsValue,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<JsValue, JsValue> {
        let t: TaskAddress = from_js(task)?;
        write_session!(self, |s| to_js(
            &s.attach_to_task_at(&t, file_name, bytes, &APP)
                .map_err(|e| err(&e))?
        ))
    }

    /// `addFile`: writes a file into a folder (`""`: the root) as the app (R-3.10.26) and returns
    /// `{path, link}`; a taken name is refused, never overwritten. Writes to memory; call
    /// `flush` afterwards.
    #[wasm_bindgen(js_name = addFile)]
    pub fn add_file(
        &self,
        folder: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<JsValue, JsValue> {
        write_session!(self, |s| to_js(
            &s.add_file(folder, file_name, bytes, &APP)
                .map_err(|e| err(&e))?
        ))
    }

    /// `readFile`: the bytes of a vault file that is not a note (R-3.10.11), as a `Uint8Array`.
    #[wasm_bindgen(js_name = readFile)]
    pub fn read_file(&self, file: &str) -> Result<Vec<u8>, JsValue> {
        let p = path(file)?;
        read_session!(self, |s| s.read_file(&p).map_err(|e| err(&e)))
    }

    /// `listAttachments`: the files that are not notes, with `{path, size, linkedFrom}`
    /// (R-3.10.11); with `note` (a path, or `null`/`undefined` for all), only those it links to.
    #[wasm_bindgen(js_name = listAttachments)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn list_attachments(&self, note: Option<String>) -> Result<JsValue, JsValue> {
        let p = note.as_deref().map(path).transpose()?;
        read_session!(self, |s| to_js(
            &s.list_attachments(p.as_ref()).map_err(|e| err(&e))?
        ))
    }

    /// `fileInfo`: one file that is not a note, for its page (R-3.6.63), as `{path, size,
    /// linkedFrom: [{vault, path, title}]}`; `notFound` when the vault has no such file.
    #[wasm_bindgen(js_name = fileInfo)]
    pub fn file_info(&self, file: &str) -> Result<JsValue, JsValue> {
        let p = path(file)?;
        read_session!(self, |s| to_js(&s.file_info(&p).map_err(|e| err(&e))?))
    }

    /// `suggest`: the suggestion search (R-3.2.24); `kinds` is a list of `notes`, `headings`,
    /// `tasks`; `from`, the note a link is being written in, is left out of the notes; with
    /// `limit`, only the first that many hits.
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn suggest(
        &self,
        text: &str,
        kinds: JsValue,
        from: Option<String>,
        limit: Option<u32>,
    ) -> Result<JsValue, JsValue> {
        let k: Vec<SearchKind> = from_js(kinds)?;
        let from = from.as_deref().map(path).transpose()?;
        let limit = limit.map(|l| usize::try_from(l).unwrap_or(usize::MAX));
        read_session!(self, |s| to_js(&s.suggest_at_most(
            text,
            &k,
            from.as_ref(),
            limit
        )))
    }

    /// `search`: ranked search (R-3.2.29), a `SearchRequest` to a `SearchResult`. The web build
    /// matches as the suggestion search does, unranked (R-3.2.29).
    pub fn search(&self, request: JsValue) -> Result<JsValue, JsValue> {
        let r: SearchRequest = from_js(request)?;
        read_session!(self, |s| to_js(&s.search(&r).map_err(|e| err(&e))?))
    }

    /// `searchIndexStatus` (R-3.3.76, R-3.2.48): the vault's search state on this device, with
    /// how far its PDFs were read.
    #[wasm_bindgen(js_name = searchIndexStatus)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an owned string
    pub fn search_index_status(&self, locale: Option<String>) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(
            &s.search_index_status(locale.as_deref())
                .map_err(|e| err(&e))?
        ))
    }

    /// `readPdfsAgain` (R-3.2.48): forgets the PDF text taken in; answers how many PDFs there
    /// are. The worker's cache in `IndexedDB` is emptied by the caller.
    #[wasm_bindgen(js_name = readPdfsAgain)]
    pub fn read_pdfs_again(&self) -> Result<usize, JsValue> {
        read_session!(self, |s| s.read_pdfs_again().map_err(|e| err(&e)))
    }

    /// `pdfPlan` (R-3.2.48): every PDF of the vault as `{ path, len, hash }` (`hash` null: the
    /// web build keeps no stamps, the caller hashes), as `{ items }`.
    #[wasm_bindgen(js_name = pdfPlan)]
    pub fn pdf_plan(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| {
            let plan = s.pdf_plan().map_err(|e| err(&e))?;
            to_js(&serde_json::json!({ "items": plan.items }))
        })
    }

    /// `pdfRecord` (R-3.2.48): every PDF's `{ path, hash, len }`; answers the PDFs still to read,
    /// smallest first, one per content.
    #[wasm_bindgen(js_name = pdfRecord)]
    pub fn pdf_record(&self, hashed: JsValue, retry: bool) -> Result<JsValue, JsValue> {
        let h: Vec<vault_core::session::Hashed> = from_js(hashed)?;
        read_session!(self, |s| to_js(
            &s.pdf_record(&h, retry).map_err(|e| err(&e))?
        ))
    }

    /// `setPdfScanning` (R-3.2.48): whether the worker is reading PDFs now, for the status.
    #[wasm_bindgen(js_name = setPdfScanning)]
    pub fn set_pdf_scanning(&self, scanning: bool) -> Result<(), JsValue> {
        read_session!(self, |s| {
            s.set_pdf_scanning(scanning);
            Ok(())
        })
    }

    /// `pdfTakeIn` (R-3.2.48): what was read of the PDF with content hash `hash` (a cache entry),
    /// searchable at once.
    #[wasm_bindgen(js_name = pdfTakeIn)]
    pub fn pdf_take_in(&self, hash: &str, entry: JsValue) -> Result<(), JsValue> {
        let e: vault_core::pdf::cache::CacheEntry = from_js(entry)?;
        read_session!(self, |s| s.pdf_take_in(hash, &e).map_err(|e| err(&e)))
    }

    /// `graph` (R-3.10.47): a `GraphRequest` to a `Subgraph`, a note's neighbourhood or an
    /// overview.
    pub fn graph(&self, request: JsValue) -> Result<JsValue, JsValue> {
        let r: vault_core::session::api::GraphRequest = from_js(request)?;
        read_session!(self, |s| to_js(&s.graph(&r).map_err(|e| err(&e))?))
    }

    /// `noteHealth` (R-3.10.47): a `HealthRequest` to a `HealthPage`.
    #[wasm_bindgen(js_name = noteHealth)]
    pub fn note_health(&self, request: JsValue) -> Result<JsValue, JsValue> {
        let r: vault_core::session::api::HealthRequest = from_js(request)?;
        read_session!(self, |s| to_js(&s.note_health(&r).map_err(|e| err(&e))?))
    }

    /// `stats` (R-3.10.47): a `StatsRequest` to `Stats`.
    pub fn stats(&self, request: JsValue) -> Result<JsValue, JsValue> {
        let r: vault_core::session::api::StatsRequest = from_js(request)?;
        read_session!(self, |s| to_js(&s.stats(&r).map_err(|e| err(&e))?))
    }

    /// `historyUnreviewedCount`: how many of the vault's changes are unreviewed (R-3.6.23), the
    /// sidebar's count, without building the feed's entries.
    #[wasm_bindgen(js_name = historyUnreviewedCount)]
    pub fn history_unreviewed_count(&self) -> Result<u32, JsValue> {
        read_session!(self, |s| {
            let n = s.unreviewed_count().map_err(|e| err(&e))?;
            Ok(u32::try_from(n).unwrap_or(u32::MAX))
        })
    }

    /// `history`: a `HistoryFilter` to `ChangeEntry`s, newest first.
    pub fn history(&self, filter: JsValue) -> Result<JsValue, JsValue> {
        let f: HistoryFilter = if filter.is_undefined() {
            HistoryFilter::default()
        } else {
            from_js(filter)?
        };
        read_session!(self, |s| to_js_json(&s.history(&f).map_err(|e| err(&e))?))
    }

    /// `capturePreview`; `date_order` is the user's date format (`"dmy"`, `"mdy"`, `"ymd"`), which
    /// numeric dates are read in, or `null`/`undefined` for the locale's order (R-3.7.12).
    #[wasm_bindgen(js_name = capturePreview)]
    pub fn capture_preview(
        &self,
        text: &str,
        ignored: JsValue,
        locale: &str,
        date_order: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let ig: Vec<Span> = from_js(ignored)?;
        let order: Option<DateOrder> = date_order
            .map(|o| from_js(JsValue::from_str(&o)))
            .transpose()?;
        read_session!(self, |s| to_js(
            &s.capture_preview(text, &ig, locale, order)
                .map_err(|e| err(&e))?
        ))
    }

    /// `titleProject`: a `TaskRef` and the title typed for it to the project its first new
    /// `#Name` names (`CaptureProject`), or `null` (R-3.7.15).
    #[wasm_bindgen(js_name = titleProject)]
    pub fn title_project(&self, task: JsValue, title: &str) -> Result<JsValue, JsValue> {
        let t: TaskAddress = from_js(task)?;
        read_session!(self, |s| to_js(
            &s.title_project(&t, title).map_err(|e| err(&e))?
        ))
    }

    /// `applyOps`: writes to memory; call `flush` to write them to the storage.
    #[wasm_bindgen(js_name = applyOps)]
    pub fn apply_ops(&self, ops: JsValue) -> Result<JsValue, JsValue> {
        let list: Vec<Op> = from_js(ops)?;
        write_session!(self, |s| to_js(
            &s.apply_ops(&list, &APP).map_err(|e| err(&e))?
        ))
    }

    /// `undo` of one change; call `flush` afterwards.
    pub fn undo(&self, change: &str) -> Result<JsValue, JsValue> {
        write_session!(self, |s| to_js(&s.undo(change, &APP).map_err(|e| err(&e))?))
    }

    /// `undoSince` as the app (R-3.10.42): an actor's changes since a time, newest first, what
    /// is clean undone and the rest reported; `dryRun` writes nothing. Call `flush` afterwards.
    #[wasm_bindgen(js_name = undoSince)]
    pub fn undo_since(&self, request: JsValue, dry_run: bool) -> Result<JsValue, JsValue> {
        let r: vault_core::session::api::UndoSince = from_js(request)?;
        write_session!(self, |s| to_js(
            &s.undo_since(&r, &APP, dry_run).map_err(|e| err(&e))?
        ))
    }

    /// `undoChanges` as the app (R-3.10.42): these changes, newest first, as `undoSince` does
    /// them. Call `flush` afterwards.
    #[wasm_bindgen(js_name = undoChanges)]
    pub fn undo_changes(&self, changes: JsValue, dry_run: bool) -> Result<JsValue, JsValue> {
        let ids: Vec<String> = from_js(changes)?;
        write_session!(self, |s| to_js(
            &s.undo_changes(&ids, &APP, dry_run).map_err(|e| err(&e))?
        ))
    }

    /// `restore` of what an outside write overwrote (R-3.10.32); call `flush` afterwards.
    pub fn restore(&self, change: &str) -> Result<JsValue, JsValue> {
        write_session!(self, |s| to_js(
            &s.restore(change, &APP).map_err(|e| err(&e))?
        ))
    }

    /// `noteVersions`: a note's versions, newest first (R-3.10.41).
    #[wasm_bindgen(js_name = noteVersions)]
    pub fn note_versions(&self, note: &str, limit: Option<u32>) -> Result<JsValue, JsValue> {
        let p = path(note)?;
        let limit = limit.map(|l| usize::try_from(l).unwrap_or(usize::MAX));
        read_session!(self, |s| to_js(
            &s.note_versions(&p, limit).map_err(|e| err(&e))?
        ))
    }

    /// `readVersion`: one version's text (R-3.10.41).
    #[wasm_bindgen(js_name = readVersion)]
    pub fn read_version(&self, note: &str, change: &str) -> Result<JsValue, JsValue> {
        let p = path(note)?;
        read_session!(self, |s| to_js(
            &s.read_version(&p, change).map_err(|e| err(&e))?
        ))
    }

    /// `restoreVersion` as the app (R-3.10.41); `expected` is the note's hash as read, `null`
    /// for a deleted note; call `flush` afterwards.
    #[wasm_bindgen(js_name = restoreVersion)]
    pub fn restore_version(
        &self,
        note: &str,
        change: &str,
        expected: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let p = path(note)?;
        let expected = expected
            .map(|h| {
                h.parse::<vault_core::vault::ContentHash>()
                    .map_err(|e| err(&ApiError::invalid(e.to_string())))
            })
            .transpose()?;
        write_session!(self, |s| to_js(
            &s.restore_version(&p, change, expected, &APP)
                .map_err(|e| err(&e))?
        ))
    }

    /// `deletedNotes`: the notes deleted within the retention period, or since `since`
    /// (R-3.10.41).
    #[wasm_bindgen(js_name = deletedNotes)]
    #[allow(clippy::needless_pass_by_value)] // wasm-bindgen passes an optional string by value.
    pub fn deleted_notes(&self, since: Option<String>) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(
            &s.deleted_notes(since.as_deref()).map_err(|e| err(&e))?
        ))
    }

    /// `conflicts`: the open conflicts (R-3.6.24), conflict callouts and conflict copies, by
    /// path and line; each is resolved with the `resolve_conflict` op.
    pub fn conflicts(&self) -> Result<JsValue, JsValue> {
        read_session!(self, |s| to_js(&s.conflicts().map_err(|e| err(&e))?))
    }

    /// `capture`; call `flush` afterwards.
    pub fn capture(&self, request: JsValue) -> Result<JsValue, JsValue> {
        let r: CaptureRequest = from_js(request)?;
        write_session!(self, |s| to_js(&s.capture(&r, &APP).map_err(|e| err(&e))?))
    }

    /// The notes changed since the last completed flush, as `NoteIntent`s: store them durably
    /// before calling `flush`, and pass them to `replay` after a reopen (R-3.12.6).
    #[wasm_bindgen(js_name = walEntries, unchecked_return_type = "NoteIntent[]")]
    pub fn wal_entries(&self) -> Result<JsValue, JsValue> {
        to_js(&self.state.mirror.intents())
    }

    /// Replays write-ahead `NoteIntent`s left by a flush that did not complete (R-3.10.9); call
    /// `flush` afterwards. Returns the notes written, with any merge conflict callouts.
    pub fn replay(&self, intents: JsValue) -> Result<JsValue, JsValue> {
        let list: Vec<NoteIntent> = from_js(intents)?;
        write_session!(self, |s| {
            let done = s.replay(&list, &APP).map_err(|e| err(&e.into()))?;
            to_js(&done)
        })
    }

    /// Whether changes wait to be flushed.
    #[wasm_bindgen(js_name = hasPending)]
    pub fn has_pending(&self) -> bool {
        self.state.mirror.has_pending()
    }

    /// Writes the pending changes to the storage under its lock (R-3.12.2). Resolves to a
    /// `FlushReport`.
    #[wasm_bindgen(unchecked_return_type = "Promise<FlushReport>")]
    pub fn flush(&self) -> Promise {
        let state = self.state.clone();
        future_to_promise(async move {
            let report = exclusive(&state, flush(&state)).await?;
            to_js(&report)
        })
    }

    /// Takes in changes made to the storage outside this tab (R-3.12.3). Resolves to a
    /// `RefreshReport`.
    #[wasm_bindgen(unchecked_return_type = "Promise<RefreshReport>")]
    pub fn refresh(&self) -> Promise {
        let state = self.state.clone();
        future_to_promise(async move {
            let report = exclusive(&state, refresh(&state)).await?;
            to_js(&report)
        })
    }

    /// Walks the storage for [`WebVault::refresh_from`], beside other calls: the walk only reads,
    /// and with large vaults it is the slow part of a refresh, which would otherwise hold up
    /// every read queued behind it (R-3.6.154). Resolves to a `Listing`.
    #[wasm_bindgen(js_name = listFolder, unchecked_return_type = "Promise<Listing>")]
    pub fn list_folder(&self) -> Promise {
        let state = self.state.clone();
        future_to_promise(async move {
            let generation = state.generation.get();
            let (files, folders) = scan(&state.storage).await?;
            Ok(Listing {
                files,
                folders,
                generation,
            }
            .into())
        })
    }

    /// Takes in changes made outside this tab, as [`WebVault::refresh`] does, from a walk made
    /// by [`WebVault::list_folder`]. A walk made while this tab wrote, or with changes pending,
    /// may miss a note this tab was writing, so it is not used: the storage is walked again
    /// here (R-3.12.3). Resolves to a `RefreshReport`.
    #[wasm_bindgen(js_name = refreshFrom, unchecked_return_type = "Promise<RefreshReport>")]
    pub fn refresh_from(&self, listing: Listing) -> Promise {
        let state = self.state.clone();
        future_to_promise(async move {
            let current =
                listing.generation == state.generation.get() && !state.mirror.has_pending();
            let report = if current {
                exclusive(
                    &state,
                    apply_refresh(&state, listing.files, listing.folders),
                )
                .await?
            } else {
                exclusive(&state, refresh(&state)).await?
            };
            to_js(&report)
        })
    }
}

/// A walk of the storage made beside other calls ([`WebVault::list_folder`]), with the
/// generation it was made at.
#[wasm_bindgen]
pub struct Listing {
    files: Vec<Listed>,
    folders: Vec<VaultPath>,
    generation: u64,
}

/// Runs `f` unless a flush or refresh is already running.
async fn exclusive<T>(
    state: &State,
    f: impl Future<Output = Result<T, JsValue>>,
) -> Result<T, JsValue> {
    if state.busy.replace(true) {
        return Err(err(&ApiError::unavailable("busy")));
    }
    let out = f.await;
    state.busy.set(false);
    out
}

async fn flush(state: &State) -> Result<FlushReport, JsValue> {
    // Moved at the start and at the end, so a walk that overlaps any part of it is stale.
    state.generation.set(state.generation.get() + 1);
    let out = flush_unmarked(state).await;
    state.generation.set(state.generation.get() + 1);
    out
}

async fn flush_unmarked(state: &State) -> Result<FlushReport, JsValue> {
    let mirror = state.mirror.clone();
    let release: Function = state
        .storage
        .acquire()
        .await
        .map_err(|e| js_err(&e))?
        .unchecked_into();
    let outcome = flush_locked(state, &mirror).await;
    let released = release
        .call0(&JsValue::NULL)
        .map(|p| p.dyn_into::<Promise>().ok());
    if let Ok(Some(p)) = released {
        wasm_bindgen_futures::JsFuture::from(p)
            .await
            .map_err(|e| js_err(&e))?;
    }
    outcome
}

async fn run_steps(
    state: &State,
    mirror: &MirrorFs,
    flush: &mut Flush,
    report: &mut FlushReport,
) -> Result<(), JsValue> {
    while let Some(step) = flush.next_step() {
        let mut now = None;
        if let Some(p) = &step.check {
            now = bytes(
                &state
                    .storage
                    .read(p.as_str())
                    .await
                    .map_err(|e| js_err(&e))?,
            );
        }
        let mut target = None;
        if let Some(t) = &step.check_target {
            target = bytes(
                &state
                    .storage
                    .read(t.as_str())
                    .await
                    .map_err(|e| js_err(&e))?,
            );
        }
        match flush
            .check(mirror, now.as_deref(), target.as_deref())
            .map_err(|e| err(&e.into()))?
        {
            Verdict::Write => {}
            Verdict::Conflict | Verdict::Skip => continue,
        }
        let s = &state.storage;
        let written = match &step.change {
            Pending::Write { path, data } => {
                s.write(path.as_str(), Uint8Array::from(&data[..])).await
            }
            Pending::Append { path, data } => {
                s.append(path.as_str(), Uint8Array::from(&data[..])).await
            }
            Pending::Rename { from, to } => s.rename(from.as_str(), to.as_str()).await,
            Pending::Remove { path } => s.remove(path.as_str()).await,
            Pending::CreateFolder { path } => s.create_folder(path.as_str()).await,
            Pending::RemoveFolder { path } => s.remove_folder(path.as_str()).await,
        };
        written.map_err(|e| js_err(&e))?;
        flush.done(mirror);
        report.written += 1;
        if let Pending::Append { path, .. } = &step.change
            && let Ok(Some(all)) = mirror.read(path)
        {
            #[allow(clippy::cast_precision_loss)] // file sizes stay far below 2^52 bytes
            let size = all.len() as f64;
            state
                .appended
                .borrow_mut()
                .insert(path.as_str().to_owned(), size);
        }
    }
    Ok(())
}

async fn flush_locked(state: &State, mirror: &Arc<MirrorFs>) -> Result<FlushReport, JsValue> {
    let mut report = FlushReport::default();
    // A conflict adopts the stored note and records it in history, which journals more
    // changes; those are flushed in the next round (bounded: they are history appends).
    for _ in 0..3 {
        if !mirror.has_pending() {
            break;
        }
        let mut flush = mirror.begin_flush();
        let ran = run_steps(state, mirror, &mut flush, &mut report).await;
        // What the flush decided before any failure still stands: the conflicts it found were
        // adopted into the mirror already, so the session and history must take them in, and
        // the caller must hear of them (R-3.12.2), whether or not a later step failed.
        let settled = settle(state, mirror, &flush, &mut report).await;
        if let Err(e) = ran {
            // The steps not done go back to the journal; the write-ahead copy still holds them.
            mirror.requeue(flush);
            return Err(with_conflicts(e, &report.conflicts));
        }
        settled.map_err(|e| with_conflicts(e, &report.conflicts))?;
    }
    Ok(report)
}

/// Takes the storage's version of the flush's follow-ups into the mirror and records its
/// conflicts and follow-ups as outside changes, adding them to `report`.
async fn settle(
    state: &State,
    mirror: &MirrorFs,
    flush: &Flush,
    report: &mut FlushReport,
) -> Result<(), JsValue> {
    for p in flush.follow_ups() {
        let now = bytes(
            &state
                .storage
                .read(p.as_str())
                .await
                .map_err(|e| js_err(&e))?,
        );
        mirror
            .adopt(p, now.as_deref())
            .map_err(|e| err(&e.into()))?;
    }
    let conflicts: Vec<VaultPath> = flush
        .conflicts()
        .iter()
        .chain(flush.follow_ups())
        .cloned()
        .collect();
    if !conflicts.is_empty() {
        report.conflicts.extend(conflicts.iter().cloned());
        state
            .session
            .try_borrow_mut()
            .map_err(|_| err(&ApiError::unavailable("busy")))?
            .external_changes(&conflicts, &Actor::External)
            .map_err(|e| err(&e))?;
    }
    Ok(())
}

/// A flush's error with the conflicts it found before failing, as `conflicts` on the error
/// object, so the client can report them (R-3.12.2, R-3.12.4).
fn with_conflicts(e: JsValue, conflicts: &[VaultPath]) -> JsValue {
    if !conflicts.is_empty() && e.is_object() {
        let list: js_sys::Array = conflicts
            .iter()
            .map(|p| JsValue::from_str(p.as_str()))
            .collect();
        // Setting a property on a plain error object cannot fail.
        let _ = js_sys::Reflect::set(&e, &JsValue::from_str("conflicts"), &list);
    }
    e
}

async fn refresh(state: &State) -> Result<RefreshReport, JsValue> {
    if state.mirror.has_pending() {
        flush(state).await?;
    }
    let (listed, folders) = scan(&state.storage).await?;
    apply_refresh(state, listed, folders).await
}

/// Takes in what a walk of the storage found (R-3.12.3); the walk is one made since the last
/// flush began.
async fn apply_refresh(
    state: &State,
    listed: Vec<Listed>,
    folders: Vec<VaultPath>,
) -> Result<RefreshReport, JsValue> {
    // An earlier walk applied after this one would undo what this one saw.
    state.generation.set(state.generation.get() + 1);
    let mirror = state.mirror.clone();
    let mut changed = Vec::new();
    // Planned before any read, with what the earlier walks saw; the borrow ends before the reads.
    let plan = mirror.plan_refresh(listed, &state.stats.borrow());
    for (s, p) in plan.read {
        // An append-only local file at the size this tab's own appends left it: unchanged by
        // anyone else, so not read again (it grows with history, R-3.3.12).
        let own_size = state.appended.borrow_mut().remove(&s.path);
        if own_size == Some(s.size) {
            state
                .stats
                .borrow_mut()
                .insert(s.path.clone(), known(&s, &p));
            continue;
        }
        let data = bytes(&state.storage.read(&s.path).await.map_err(|e| js_err(&e))?);
        if mirror
            .observe(&p, data.as_deref())
            .map_err(|e| err(&e.into()))?
        {
            changed.push(p.clone());
        }
        state
            .stats
            .borrow_mut()
            .insert(s.path.clone(), known(&s, &p));
    }
    // Every name mapping to a removed path is dropped in one walk of the stats, so a mass
    // deletion costs one pass rather than one per path.
    let mut removed = std::collections::BTreeSet::new();
    for p in plan.gone {
        if mirror.observe(&p, None).map_err(|e| err(&e.into()))? {
            removed.insert(p.clone());
            changed.push(p);
        }
    }
    if !removed.is_empty() {
        state
            .stats
            .borrow_mut()
            .retain(|_, k| !removed.contains(&k.path));
    }
    if !changed.is_empty() {
        state
            .session
            .try_borrow_mut()
            .map_err(|_| err(&ApiError::unavailable("busy")))?
            .external_changes(&changed, &Actor::External)
            .map_err(|e| err(&e))?;
        flush(state).await?;
    }
    changed.retain(|p| !vault_core::vault::is_local(p.as_str()));
    // Empty folders made or removed outside this tab (R-3.10.15), from the same walk; the
    // journal is empty here.
    let folders_changed = mirror
        .observe_folders(folders)
        .map_err(|e| err(&e.into()))?;
    Ok(RefreshReport {
        changed,
        folders_changed,
    })
}
