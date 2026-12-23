// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync wire types: revisions, blob hashes, store paths, actors, changes and manifests
//! (`docs/spec/04-sync.md` "Model", `docs/SPEC.md` 3.4.1 and 3.5). One definition (E2) used by
//! the sync client here, by `vault-store` (which re-exports them under the same names) and by
//! `allmend-server`. Pure data and checks: no IO, so it builds for `wasm32`.
//!
//! # JSON shapes
//!
//! A log object `log/<rev>.json` holds one [`Change`]:
//!
//! ```json
//! {
//!   "rev": 5,
//!   "parent": 4,
//!   "actor": "user:u_1",
//!   "device": "laptop-1",
//!   "timestamp": "2026-11-25T14:02:00Z",
//!   "ops": [
//!     {"op": "put", "path": "notes/a.md", "hash": "<sha256 hex>", "base_hash": null},
//!     {"op": "delete", "path": "old.md", "base_hash": "<sha256 hex>"},
//!     {"op": "rename", "from": "x.md", "to": "y.md", "base_hash": "<sha256 hex>"}
//!   ]
//! }
//! ```
//!
//! `device` is `null` when the write did not come from a device. `base_hash` of a put is `null`
//! when the file is new. A live co-editing session's write also has `"coauthors": ["user:…"]`
//! (everyone else whose typing went into it) and `"session": "<id>"` (R-3.6.177); both are left
//! out when there are none.
//!
//! # Actors on the wire and in local history
//!
//! The wire [`Actor`] has the three kinds the server records (`user:`, `device:`, `agent:`);
//! [`crate::history::Actor`] adds the local-only `app`, `cli`, `system` and `external`. The
//! mapping is [`crate::history::Actor::from_wire`] (one to one) and
//! [`crate::history::Actor::to_wire`]: the local-only kinds become the pushing device
//! (`device:<id>`), which is also how the server attributes a device token's push (R-3.4.27).
//!
//! The wire [`VaultPath`] is the store's structural minimum; [`crate::paths::VaultPath`] is the
//! portable path of the format. [`VaultPath::from_portable`] and [`VaultPath::to_portable`]
//! convert.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Why a value could not be parsed into one of this module's types.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// A revision above [`Rev::MAX`] (it would not fit 12 digits).
    #[error("revision {0} is above the maximum of {max}", max = Rev::MAX.get())]
    RevTooLarge(u64),
    /// A vault id outside `[A-Za-z0-9_-]{1,64}`.
    #[error("vault id must be 1 to 64 characters of A-Z, a-z, 0-9, '_' or '-'")]
    VaultId,
    /// A path that is not a relative, `/`-separated vault path.
    #[error("invalid vault path: {0}")]
    VaultPath(&'static str),
    /// An actor that is not `user:<id>`, `device:<id>` or `agent:<name>`.
    #[error("actor must be user:<id>, device:<id> or agent:<name>")]
    Actor,
    /// An empty device id.
    #[error("device id must not be empty")]
    DeviceId,
}

/// A revision number. Revision 0 is the empty vault before its first change; the first change
/// is revision 1. Stored in keys as 12 zero-padded digits (R-3.5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Rev(u64);

impl Rev {
    /// The empty vault.
    pub const ZERO: Self = Self(0);
    /// The largest revision that fits in 12 digits.
    pub const MAX: Self = Self(999_999_999_999);

    /// A revision from its number.
    ///
    /// # Errors
    /// [`ParseError::RevTooLarge`] above [`Rev::MAX`].
    pub const fn new(n: u64) -> Result<Self, ParseError> {
        if n > Self::MAX.0 {
            Err(ParseError::RevTooLarge(n))
        } else {
            Ok(Self(n))
        }
    }

    /// The revision number.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The revision after this one, or `None` at [`Rev::MAX`].
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        if self.0 >= Self::MAX.0 {
            None
        } else {
            Some(Self(self.0 + 1))
        }
    }

    /// The revision before this one, or `None` at [`Rev::ZERO`].
    #[must_use]
    pub const fn prev(self) -> Option<Self> {
        match self.0.checked_sub(1) {
            Some(n) => Some(Self(n)),
            None => None,
        }
    }
}

impl fmt::Display for Rev {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Serialize for Rev {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(self.0)
    }
}

impl<'de> Deserialize<'de> for Rev {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = u64::deserialize(d)?;
        Self::new(n).map_err(serde::de::Error::custom)
    }
}

/// The SHA-256 of a blob's content, its address in the store (R-3.5.2). The same type as a
/// file's content hash: one definition of the digest, its spelling and its parsing (R-3.4.20, E2).
pub type BlobHash = crate::vault::ContentHash;

/// A vault's identifier in the store: 1 to 64 characters of `A-Z a-z 0-9 _ -`, used as one key
/// segment. `allmend-server` chooses the ids.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VaultId(String);

impl VaultId {
    /// The id as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VaultId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for VaultId {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let ok = (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(ParseError::VaultId)
        }
    }
}

serde_as_text!(VaultId);

/// A file's path inside a vault: relative, `/`-separated, no empty, `.` or `..` segments, no
/// backslash or NUL. This is the structural minimum the store needs to replay a log safely; the
/// portable-path rules of the vault format (`docs/spec/01-vault-format.md`) are checked by
/// `vault-core` before a change reaches the store.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VaultPath(String);

impl VaultPath {
    /// The path as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VaultPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for VaultPath {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.is_empty() {
            return Err(ParseError::VaultPath("empty"));
        }
        if s.contains('\0') || s.contains('\\') {
            return Err(ParseError::VaultPath("contains NUL or backslash"));
        }
        if s.split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
        {
            return Err(ParseError::VaultPath(
                "absolute, or an empty, '.' or '..' segment",
            ));
        }
        Ok(Self(s.to_owned()))
    }
}

serde_as_text!(VaultPath);

impl VaultPath {
    /// The wire form of a portable vault path (every portable path is a valid wire path).
    #[must_use]
    pub fn from_portable(path: &crate::paths::VaultPath) -> Self {
        Self(path.as_str().to_owned())
    }

    /// The portable vault path, if this wire path is one (R-3.1.1, R-3.1.2: already NFC).
    #[must_use]
    pub fn to_portable(&self) -> Option<crate::paths::VaultPath> {
        crate::paths::VaultPath::new(&self.0)
            .ok()
            .filter(|p| p.as_str() == self.0)
    }
}

/// What kind of actor made a change (`docs/spec/03-agents-mcp-cli.md` "Attribution").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActorKind {
    /// A signed-in person: `user:<id>`.
    User,
    /// A device acting on its own (for example `allmend watch`): `device:<id>`.
    Device,
    /// An agent token: `agent:<token-name>`.
    Agent,
}

/// Who made a change: `user:<id>`, `device:<id>` or `agent:<token-name>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Actor {
    kind: ActorKind,
    id: String,
}

impl Actor {
    /// An actor of `kind` with a non-empty `id`.
    ///
    /// # Errors
    /// [`ParseError::Actor`] when `id` is empty or contains a control character.
    pub fn new(kind: ActorKind, id: &str) -> Result<Self, ParseError> {
        if id.is_empty() || id.chars().any(char::is_control) {
            return Err(ParseError::Actor);
        }
        Ok(Self {
            kind,
            id: id.to_owned(),
        })
    }

    /// The actor's kind.
    #[must_use]
    pub const fn kind(&self) -> ActorKind {
        self.kind
    }

    /// The actor's id or token name.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            ActorKind::User => "user",
            ActorKind::Device => "device",
            ActorKind::Agent => "agent",
        };
        write!(f, "{kind}:{}", self.id)
    }
}

impl FromStr for Actor {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (kind, id) = s.split_once(':').ok_or(ParseError::Actor)?;
        let kind = match kind {
            "user" => ActorKind::User,
            "device" => ActorKind::Device,
            "agent" => ActorKind::Agent,
            _ => return Err(ParseError::Actor),
        };
        Self::new(kind, id)
    }
}

serde_as_text!(Actor);

/// The device a change came from: a non-empty opaque id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceId(String);

impl DeviceId {
    /// The id as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for DeviceId {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.is_empty() || s.chars().any(char::is_control) {
            Err(ParseError::DeviceId)
        } else {
            Ok(Self(s.to_owned()))
        }
    }
}

serde_as_text!(DeviceId);

/// One operation of a change. Each carries the hash the writer based it on, for the per-file
/// compare-and-swap (`docs/spec/04-sync.md` "Protocol").
///
/// Read leniently: a field this version does not know is ignored, so changes and log objects
/// from a newer server still sync (docs/decisions/2026-11-27-sync-ops-tolerate-unknown-fields-when-read-pushes-stay-stric.md).
/// What a server accepts in a push is read with [`strict_ops`] instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Write `path` with the blob `hash`. `base_hash` is the content it replaces, `None` for a
    /// new file.
    Put {
        /// The file.
        path: VaultPath,
        /// The new content.
        hash: BlobHash,
        /// The content it replaces; `None` when the file must not exist yet.
        base_hash: Option<BlobHash>,
    },
    /// Delete `path`, whose content must be `base_hash`.
    Delete {
        /// The file.
        path: VaultPath,
        /// Its current content.
        base_hash: BlobHash,
    },
    /// Move `from` to `to` (which must not exist), keeping the content `base_hash`.
    Rename {
        /// The current path.
        from: VaultPath,
        /// The new path.
        to: VaultPath,
        /// The content at `from`.
        base_hash: BlobHash,
    },
}

/// [`Op`] as a push body must spell it: an unknown field is refused, so a client cannot push an
/// op with meaning this server would drop (the same decision as [`Op`]).
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum StrictOp {
    Put {
        path: VaultPath,
        hash: BlobHash,
        base_hash: Option<BlobHash>,
    },
    Delete {
        path: VaultPath,
        base_hash: BlobHash,
    },
    Rename {
        from: VaultPath,
        to: VaultPath,
        base_hash: BlobHash,
    },
}

impl From<StrictOp> for Op {
    fn from(op: StrictOp) -> Self {
        match op {
            StrictOp::Put {
                path,
                hash,
                base_hash,
            } => Self::Put {
                path,
                hash,
                base_hash,
            },
            StrictOp::Delete { path, base_hash } => Self::Delete { path, base_hash },
            StrictOp::Rename {
                from,
                to,
                base_hash,
            } => Self::Rename {
                from,
                to,
                base_hash,
            },
        }
    }
}

/// Reads a push body's ops strictly, refusing any field [`Op`] does not have (for a server's
/// request type: `#[serde(deserialize_with = "strict_ops")]`).
///
/// # Errors
/// The ops are not well formed, or one has an unknown field.
pub fn strict_ops<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Op>, D::Error> {
    let ops = Vec::<StrictOp>::deserialize(d)?;
    Ok(ops.into_iter().map(Op::from).collect())
}

/// One revision of a vault: the log object `log/<rev>.json` (R-3.5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// This revision.
    pub rev: Rev,
    /// The revision it was applied on: always `rev - 1`.
    pub parent: Rev,
    /// Who made it.
    pub actor: Actor,
    /// The device it came from, if any.
    pub device: Option<DeviceId>,
    /// When it was made, by the committer's clock.
    pub timestamp: Timestamp,
    /// The operations, applied in order.
    pub ops: Vec<Op>,
    /// The id the client gave this change when it pushed it, so a retried push is recognised
    /// and not applied twice (docs/SPEC.md R-3.9.13). Absent in changes from older clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_change_id: Option<String>,
    /// For a live co-editing session's write: everyone else whose typing went into it,
    /// `user:` members of the vault (R-3.6.177, R-3.9.14). Absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coauthors: Vec<Actor>,
    /// For a live co-editing session's write: the session's id (R-3.6.177). Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// Whom a push states (R-3.9.14, R-3.6.177): the actor it is recorded under when not the
/// caller's own (an agent its device vouches for), and, for a live session's write, its
/// co-authors and session. The default states nothing: the caller's own change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct PushedBy {
    /// The actor stated, `None` for the caller's own.
    pub actor: Option<Actor>,
    /// Everyone else whose typing went into the change, sorted by their text, each once.
    pub coauthors: Vec<Actor>,
    /// The live session the change was written in.
    pub session: Option<String>,
}

impl PushedBy {
    /// A push stating `actor` alone (`None`: the caller's own).
    #[must_use]
    pub fn actor(actor: Option<Actor>) -> Self {
        Self {
            actor,
            ..Self::default()
        }
    }
}

/// Why a [`Change`] is not well formed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangeError {
    /// Revision 0 is the empty vault and has no change.
    #[error("a change cannot have revision 0")]
    RevZero,
    /// `parent` is not `rev - 1`.
    #[error("parent {parent} of revision {rev} is not rev - 1")]
    Parent {
        /// The change's revision.
        rev: Rev,
        /// The parent it named.
        parent: Rev,
    },
    /// A change with no operations.
    #[error("a change needs at least one operation")]
    NoOps,
}

impl Change {
    /// Checks the change is well formed: `rev >= 1`, `parent == rev - 1`, at least one op.
    ///
    /// # Errors
    /// The first [`ChangeError`] found.
    pub fn validate(&self) -> Result<(), ChangeError> {
        let Some(expected_parent) = self.rev.prev() else {
            return Err(ChangeError::RevZero);
        };
        if self.parent != expected_parent {
            return Err(ChangeError::Parent {
                rev: self.rev,
                parent: self.parent,
            });
        }
        if self.ops.is_empty() {
            return Err(ChangeError::NoOps);
        }
        Ok(())
    }

    /// Every blob the change's puts write (deduplicated, sorted).
    #[must_use]
    pub fn put_hashes(&self) -> Vec<BlobHash> {
        let mut out: Vec<BlobHash> = self
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Put { hash, .. } => Some(*hash),
                Op::Delete { .. } | Op::Rename { .. } => None,
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// An op whose base hash does not match the manifest it is applied to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpConflict {
    /// The path whose content differs (for a rename: `from`, or `to` when it already exists).
    pub path: VaultPath,
    /// What the op expected there (`None`: absent).
    pub expected: Option<BlobHash>,
    /// What the manifest has (`None`: absent).
    pub found: Option<BlobHash>,
}

/// A change that does not apply to a manifest: every conflicting op, in order.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} op(s) conflict with the manifest", conflicts.len())]
pub struct ApplyError {
    /// The conflicts.
    pub conflicts: Vec<OpConflict>,
}

/// The vault's files at one revision: path → blob hash.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Manifest(BTreeMap<VaultPath, BlobHash>);

impl Manifest {
    /// The empty manifest (revision 0).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The content of `path`, if it exists.
    #[must_use]
    pub fn get(&self, path: &VaultPath) -> Option<BlobHash> {
        self.0.get(path).copied()
    }

    /// The number of files.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no files.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The files in path order.
    pub fn iter(&self) -> impl Iterator<Item = (&VaultPath, &BlobHash)> {
        self.0.iter()
    }

    /// Sets `path` to `hash`, or removes it for `None`, without any check: for a client that
    /// keeps its own base for a path it could not take in.
    pub(crate) fn set(&mut self, path: &VaultPath, hash: Option<BlobHash>) {
        match hash {
            Some(h) => {
                self.0.insert(path.clone(), h);
            }
            None => {
                self.0.remove(path);
            }
        }
    }

    /// Applies `ops` in order, checking each op's base hash against the content at that point
    /// (the per-file compare-and-swap). All or nothing: on a conflict the manifest is unchanged
    /// and every conflicting op is reported.
    ///
    /// # Errors
    /// [`ApplyError`] listing each conflicting op.
    pub fn apply(&mut self, ops: &[Op]) -> Result<(), ApplyError> {
        let mut next = self.0.clone();
        let mut conflicts = Vec::new();
        for op in ops {
            match op {
                Op::Put {
                    path,
                    hash,
                    base_hash,
                } => {
                    let found = next.get(path).copied();
                    if found == *base_hash {
                        next.insert(path.clone(), *hash);
                    } else {
                        conflicts.push(OpConflict {
                            path: path.clone(),
                            expected: *base_hash,
                            found,
                        });
                    }
                }
                Op::Delete { path, base_hash } => {
                    let found = next.get(path).copied();
                    if found == Some(*base_hash) {
                        next.remove(path);
                    } else {
                        conflicts.push(OpConflict {
                            path: path.clone(),
                            expected: Some(*base_hash),
                            found,
                        });
                    }
                }
                Op::Rename {
                    from,
                    to,
                    base_hash,
                } => {
                    let found = next.get(from).copied();
                    if found != Some(*base_hash) {
                        conflicts.push(OpConflict {
                            path: from.clone(),
                            expected: Some(*base_hash),
                            found,
                        });
                    } else if let Some(existing) = next.get(to).copied() {
                        conflicts.push(OpConflict {
                            path: to.clone(),
                            expected: None,
                            found: Some(existing),
                        });
                    } else {
                        next.remove(from);
                        next.insert(to.clone(), *base_hash);
                    }
                }
            }
        }
        if conflicts.is_empty() {
            self.0 = next;
            Ok(())
        } else {
            Err(ApplyError { conflicts })
        }
    }
}

/// The largest push or missing-blobs body the server takes, in bytes (1 MiB, decision
/// 2026-11-25-vaultd-sync-api-in-memory-head-cache-streamed-blobs-sse-even); clients keep each
/// push within it.
pub const MAX_PUSH_BODY_BYTES: usize = 1024 * 1024;

/// The size of the push body `{"ops":[…],"client_change_id":"…"}` for `ops` and `change_id`.
#[must_use]
pub fn push_body_len(ops: &[Op], change_id: &str) -> usize {
    push_body(ops, change_id, &PushedBy::default()).len()
}

/// The push body `{"ops":[…],"client_change_id":"…","actor":"…","coauthors":[…],"session":"…"}`
/// (R-3.9.3, R-3.9.13), with `actor` only when the push states one (R-3.9.14), and
/// `coauthors` and `session` only for a live session's write (R-3.6.177).
#[must_use]
pub fn push_body(ops: &[Op], change_id: &str, by: &PushedBy) -> Vec<u8> {
    let mut body = serde_json::json!({ "ops": ops, "client_change_id": change_id });
    if let Some(actor) = &by.actor {
        body["actor"] = serde_json::Value::String(actor.to_string());
    }
    if !by.coauthors.is_empty() {
        body["coauthors"] = serde_json::json!(by.coauthors);
    }
    if let Some(session) = &by.session {
        body["session"] = serde_json::Value::String(session.clone());
    }
    // Ops, ids and actors always serialise; a failure would be a bug, and an endless body
    // is refused as too large.
    serde_json::to_vec(&body).unwrap_or_else(|_| vec![0; MAX_PUSH_BODY_BYTES + 1])
}

/// A path a change would create that the vault cannot hold (R-3.9.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidPath {
    /// The path as the op names it.
    pub path: String,
    /// Why it is refused.
    pub reason: String,
}

/// The paths a change brings into being: new files and rename targets.
fn new_paths(ops: &[Op]) -> impl Iterator<Item = &VaultPath> {
    ops.iter().filter_map(|op| match op {
        Op::Put {
            path,
            base_hash: None,
            ..
        } => Some(path),
        Op::Rename { to, .. } => Some(to),
        _ => None,
    })
}

/// Checks the paths `ops` create against the vault-format rules, given `result`, the files
/// after the ops (R-3.9.5): a valid [`crate::paths::VaultPath`] (R-3.1.1), already NFC
/// (R-3.1.2), not under `.allmend/local/`, no other file differing only in letter case (R-3.1.3),
/// and neither a folder of another file nor inside a path that is a file. The one definition,
/// for `allmend-server`'s push and the clients that must not push what it refuses.
#[must_use]
pub fn invalid_new_paths(result: &Manifest, ops: &[Op]) -> Vec<InvalidPath> {
    /// The case keys of the result's files (with how many files share each) and of every
    /// folder they are in.
    struct Keys {
        files: std::collections::HashMap<String, usize>,
        folders: std::collections::HashSet<String>,
    }
    let mut keys: Option<Keys> = None;
    let mut out = Vec::new();
    for path in new_paths(ops) {
        let raw = path.as_str();
        let mut refuse = |reason: &str| {
            out.push(InvalidPath {
                path: raw.to_owned(),
                reason: reason.to_owned(),
            });
        };
        let core = match crate::paths::VaultPath::new(raw) {
            Ok(core) => core,
            Err(e) => {
                refuse(&e.to_string());
                continue;
            }
        };
        if core.as_str() != raw {
            refuse("not in Unicode NFC");
            continue;
        }
        // `.allmend/local/` is each device's own and never synced, in any letter case (on a
        // case-insensitive filesystem `.allmend/Local/` is the same folder).
        if crate::vault::is_local(raw) {
            refuse(concat!(
                "is under ",
                vault_dir!(),
                "/local/, which is never synced"
            ));
            continue;
        }
        let keys = keys.get_or_insert_with(|| {
            let mut k = Keys {
                files: std::collections::HashMap::new(),
                folders: std::collections::HashSet::new(),
            };
            for (p, _) in result.iter() {
                if let Ok(p) = crate::paths::VaultPath::new(p.as_str()) {
                    let key = p.case_key();
                    let mut folder = key.as_str();
                    while let Some((parent, _)) = folder.rsplit_once('/') {
                        k.folders.insert(parent.to_owned());
                        folder = parent;
                    }
                    *k.files.entry(key).or_insert(0) += 1;
                }
            }
            k
        });
        let key = core.case_key();
        if keys.files.get(&key).copied().unwrap_or(0) > 1 {
            refuse("differs only in letter case from another file");
            continue;
        }
        // A file where another file needs a folder, or the reverse, cannot be on one device
        // (E13: it would stop every device's sync).
        if keys.folders.contains(&key) {
            refuse("is a folder of another file");
            continue;
        }
        let mut folder = key.as_str();
        while let Some((parent, _)) = folder.rsplit_once('/') {
            if keys.files.contains_key(parent) {
                refuse("is inside a path that is a file");
                break;
            }
            folder = parent;
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn p(s: &str) -> VaultPath {
        s.parse().unwrap()
    }

    fn h(s: &str) -> BlobHash {
        BlobHash::of(s.as_bytes())
    }

    #[test]
    fn rev_bounds() {
        assert_eq!(Rev::new(999_999_999_999).unwrap(), Rev::MAX);
        assert_eq!(
            Rev::new(1_000_000_000_000),
            Err(ParseError::RevTooLarge(1_000_000_000_000))
        );
        assert_eq!(Rev::MAX.next(), None);
        assert_eq!(Rev::ZERO.prev(), None);
        assert_eq!(Rev::ZERO.next().unwrap().get(), 1);
        assert_eq!(Rev::new(7).unwrap().to_string(), "7");
        assert!(serde_json::from_str::<Rev>("1000000000000").is_err());
        assert_eq!(serde_json::from_str::<Rev>("12").unwrap().get(), 12);
    }

    #[test]
    fn blob_hash_spelling() {
        let hash = BlobHash::of(b"hello");
        let s = hash.to_string();
        assert_eq!(
            s,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(s.parse::<BlobHash>().unwrap(), hash);
        assert_eq!(hash.as_bytes().len(), 32);
        assert!(format!("{hash:?}").contains(&s));
        // R-3.4.20: one definition of blob hashes, the content hash's, with its parse error.
        let upper = s.to_uppercase();
        assert_eq!(
            upper.parse::<BlobHash>(),
            Err(crate::vault::HashParseError(upper.clone()))
        );
        assert_eq!(
            "abc".parse::<BlobHash>(),
            Err(crate::vault::HashParseError("abc".to_owned()))
        );
        assert!(serde_json::from_str::<BlobHash>("\"zz\"").is_err());
    }

    #[test]
    fn vault_ids() {
        assert_eq!("v_1-A".parse::<VaultId>().unwrap().as_str(), "v_1-A");
        for bad in ["", "a/b", "a b", &"x".repeat(65)] {
            assert_eq!(bad.parse::<VaultId>(), Err(ParseError::VaultId), "{bad}");
        }
        assert_eq!("ok".parse::<VaultId>().unwrap().to_string(), "ok");
    }

    #[test]
    fn r_3_4_20_conversions_to_the_core_types() {
        // R-3.4.20: one definition; store paths and blob hashes convert to the format's types.
        let portable = crate::paths::VaultPath::new("notes/a.md").unwrap();
        let wire = VaultPath::from_portable(&portable);
        assert_eq!(wire.as_str(), "notes/a.md");
        assert_eq!(wire.to_portable(), Some(portable));
        assert_eq!(p("what?.md").to_portable(), None);
        assert_eq!(p("cafe\u{301}.md").to_portable(), None, "not NFC");
        // A blob hash is the content hash: the same type (E2).
        let hash: crate::vault::ContentHash = BlobHash::of(b"x");
        assert_eq!(hash, crate::vault::ContentHash::of(b"x"));
    }

    #[test]
    fn vault_paths() {
        assert_eq!(p("notes/a.md").as_str(), "notes/a.md");
        assert_eq!(p("a").to_string(), "a");
        for bad in ["", "/a", "a/", "a//b", "./a", "a/../b", "a\\b", "a\0b"] {
            assert!(bad.parse::<VaultPath>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn actors() {
        for (s, kind) in [
            ("user:u1", ActorKind::User),
            ("device:d1", ActorKind::Device),
            ("agent:claude", ActorKind::Agent),
        ] {
            let actor: Actor = s.parse().unwrap();
            assert_eq!(actor.kind(), kind);
            assert_eq!(actor.to_string(), s);
            assert_eq!(actor.id(), &s[s.find(':').unwrap() + 1..]);
        }
        for bad in ["user", "user:", "robot:x", "user:a\nb"] {
            assert_eq!(bad.parse::<Actor>(), Err(ParseError::Actor), "{bad:?}");
        }
        assert_eq!("laptop".parse::<DeviceId>().unwrap().to_string(), "laptop");
        assert_eq!("laptop".parse::<DeviceId>().unwrap().as_str(), "laptop");
        assert_eq!("".parse::<DeviceId>(), Err(ParseError::DeviceId));
    }

    fn change(rev: u64, ops: Vec<Op>) -> Change {
        Change {
            rev: Rev::new(rev).unwrap(),
            parent: Rev::new(rev.saturating_sub(1)).unwrap(),
            actor: "user:u1".parse().unwrap(),
            device: Some("laptop".parse().unwrap()),
            timestamp: "2026-11-25T14:02:00Z".parse().unwrap(),
            ops,
            client_change_id: None,
            coauthors: Vec::new(),
            session: None,
        }
    }

    #[test]
    fn change_json_shape_is_the_documented_one() {
        let c = change(
            5,
            vec![
                Op::Put {
                    path: p("notes/a.md"),
                    hash: h("a"),
                    base_hash: None,
                },
                Op::Delete {
                    path: p("old.md"),
                    base_hash: h("o"),
                },
                Op::Rename {
                    from: p("x.md"),
                    to: p("y.md"),
                    base_hash: h("x"),
                },
            ],
        );
        let json = serde_json::to_value(&c).unwrap();
        let expected = serde_json::json!({
            "rev": 5, "parent": 4, "actor": "user:u1", "device": "laptop",
            "timestamp": "2026-11-25T14:02:00Z",
            "ops": [
                {"op": "put", "path": "notes/a.md", "hash": h("a").to_string(), "base_hash": null},
                {"op": "delete", "path": "old.md", "base_hash": h("o").to_string()},
                {"op": "rename", "from": "x.md", "to": "y.md", "base_hash": h("x").to_string()},
            ]
        });
        assert_eq!(json, expected);
        let back: Change = serde_json::from_value(json).unwrap();
        assert_eq!(back, c);
        assert_eq!(back.put_hashes(), vec![h("a")]);
    }

    #[test]
    fn r_3_6_177_a_session_s_change_names_its_coauthors_and_session() {
        let mut c = change(
            6,
            vec![Op::Put {
                path: p("notes/a.md"),
                hash: h("a"),
                base_hash: None,
            }],
        );
        let plain = serde_json::to_value(&c).unwrap();
        assert!(plain.get("coauthors").is_none() && plain.get("session").is_none());
        c.coauthors = vec!["user:sam".parse().unwrap()];
        c.session = Some("s-1".into());
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!(json["coauthors"], serde_json::json!(["user:sam"]));
        assert_eq!(json["session"], "s-1");
        assert_eq!(serde_json::from_value::<Change>(json).unwrap(), c);
        // A change from before the fields existed reads with none.
        let back: Change = serde_json::from_value(plain).unwrap();
        assert!(back.coauthors.is_empty() && back.session.is_none());
        // The push body states them only for a session's write.
        let ops = c.ops.clone();
        let body = |by: &PushedBy| -> serde_json::Value {
            serde_json::from_slice(&push_body(&ops, "id", by)).unwrap()
        };
        let none = body(&PushedBy::default());
        assert!(none.get("coauthors").is_none() && none.get("session").is_none());
        assert!(none.get("actor").is_none());
        let live = body(&PushedBy {
            actor: None,
            coauthors: c.coauthors.clone(),
            session: c.session.clone(),
        });
        assert_eq!(live["coauthors"], serde_json::json!(["user:sam"]));
        assert_eq!(live["session"], "s-1");
        assert_eq!(
            push_body_len(&ops, "id"),
            push_body(&ops, "id", &PushedBy::default()).len()
        );
    }

    #[derive(Debug, Deserialize)]
    struct Push {
        #[serde(deserialize_with = "strict_ops")]
        ops: Vec<Op>,
    }

    #[test]
    fn r_3_4_20_ops_read_leniently_but_pushes_strictly() {
        // docs/decisions/2026-11-27-sync-ops-tolerate-unknown-fields-when-read-pushes-stay-stric.md:
        // a change from a newer server with an op field this version does not know still reads;
        // a push body with one is refused.
        let json = serde_json::json!({
            "rev": 1, "parent": 0, "actor": "user:u1", "device": null,
            "timestamp": "2026-11-25T14:02:00Z",
            "ops": [{"op": "put", "path": "a.md", "hash": h("a").to_string(), "base_hash": null,
                     "mode": "0644"}]
        });
        let read: Change = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(read.put_hashes(), vec![h("a")]);
        let err = serde_json::from_value::<Push>(json.clone()).unwrap_err();
        assert!(err.to_string().contains("mode"), "{err}");
        let ok: Push = serde_json::from_value(serde_json::json!({"ops": [
            {"op": "put", "path": "a.md", "hash": h("a").to_string(), "base_hash": null},
            {"op": "delete", "path": "b.md", "base_hash": h("b").to_string()},
            {"op": "rename", "from": "c.md", "to": "d.md", "base_hash": h("c").to_string()},
        ]}))
        .unwrap();
        assert_eq!(
            ok.ops,
            serde_json::from_value::<Vec<Op>>(serde_json::json!([
                {"op": "put", "path": "a.md", "hash": h("a").to_string(), "base_hash": null},
                {"op": "delete", "path": "b.md", "base_hash": h("b").to_string()},
                {"op": "rename", "from": "c.md", "to": "d.md", "base_hash": h("c").to_string()},
            ]))
            .unwrap()
        );
        assert!(
            serde_json::from_value::<Push>(serde_json::json!({"ops": [{"op": "copy"}]})).is_err()
        );
    }

    #[test]
    fn change_validation() {
        let put = Op::Put {
            path: p("a"),
            hash: h("a"),
            base_hash: None,
        };
        assert_eq!(change(1, vec![put.clone()]).validate(), Ok(()));
        assert_eq!(
            change(0, vec![put.clone()]).validate(),
            Err(ChangeError::RevZero)
        );
        assert_eq!(change(3, vec![]).validate(), Err(ChangeError::NoOps));
        let mut bad = change(3, vec![put]);
        bad.parent = Rev::new(1).unwrap();
        assert!(matches!(bad.validate(), Err(ChangeError::Parent { .. })));
        assert!(bad.validate().unwrap_err().to_string().contains("parent 1"));
    }

    #[test]
    fn manifest_apply_checks_base_hashes() {
        let mut m = Manifest::new();
        assert!(m.is_empty());
        m.apply(&[Op::Put {
            path: p("a"),
            hash: h("a1"),
            base_hash: None,
        }])
        .unwrap();
        assert_eq!(m.get(&p("a")), Some(h("a1")));

        // A put on an existing file with the wrong base, a delete of a missing file, a rename
        // onto an existing file and a rename from the wrong base: all reported, nothing applied.
        m.apply(&[Op::Put {
            path: p("b"),
            hash: h("b1"),
            base_hash: None,
        }])
        .unwrap();
        let before = m.clone();
        let err = m
            .apply(&[
                Op::Put {
                    path: p("a"),
                    hash: h("a2"),
                    base_hash: None,
                },
                Op::Delete {
                    path: p("zz"),
                    base_hash: h("zz"),
                },
                Op::Rename {
                    from: p("a"),
                    to: p("b"),
                    base_hash: h("a1"),
                },
                Op::Rename {
                    from: p("b"),
                    to: p("c"),
                    base_hash: h("wrong"),
                },
                Op::Put {
                    path: p("ok"),
                    hash: h("ok"),
                    base_hash: None,
                },
            ])
            .unwrap_err();
        assert_eq!(m, before);
        let paths: Vec<_> = err.conflicts.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["a", "zz", "b", "b"]);
        assert_eq!(err.conflicts[0].found, Some(h("a1")));
        assert_eq!(err.to_string(), "4 op(s) conflict with the manifest");

        // Then the valid sequence: update, rename, delete.
        m.apply(&[
            Op::Put {
                path: p("a"),
                hash: h("a2"),
                base_hash: Some(h("a1")),
            },
            Op::Rename {
                from: p("a"),
                to: p("c"),
                base_hash: h("a2"),
            },
            Op::Delete {
                path: p("b"),
                base_hash: h("b1"),
            },
        ])
        .unwrap();
        let files: Vec<_> = m.iter().map(|(k, v)| (k.as_str().to_owned(), *v)).collect();
        assert_eq!(files, vec![("c".to_owned(), h("a2"))]);
        assert_eq!(m.len(), 1);
    }

    fn arb_path() -> impl Strategy<Value = VaultPath> {
        prop::sample::select(vec!["a", "b", "c", "d/e", "d/f"]).prop_map(|s| s.parse().unwrap())
    }

    fn arb_hash() -> impl Strategy<Value = BlobHash> {
        (0u8..4).prop_map(|n| BlobHash::of(&[n]))
    }

    fn arb_op() -> impl Strategy<Value = Op> {
        prop_oneof![
            (arb_path(), arb_hash(), prop::option::of(arb_hash())).prop_map(
                |(path, hash, base_hash)| Op::Put {
                    path,
                    hash,
                    base_hash
                }
            ),
            (arb_path(), arb_hash()).prop_map(|(path, base_hash)| Op::Delete { path, base_hash }),
            (arb_path(), arb_path(), arb_hash()).prop_map(|(from, to, base_hash)| Op::Rename {
                from,
                to,
                base_hash
            }),
        ]
    }

    proptest! {
        /// Applying a batch is all-or-nothing, and equals applying its ops one at a time when
        /// every op applies.
        #[test]
        fn apply_is_atomic_and_sequential(
            start in prop::collection::vec(arb_op(), 0..8),
            ops in prop::collection::vec(arb_op(), 1..8),
        ) {
            let mut m = Manifest::new();
            for op in &start {
                let _ = m.apply(std::slice::from_ref(op));
            }
            let before = m.clone();
            let mut batch = m.clone();
            let mut one_by_one = m.clone();
            let each_ok = ops.iter().all(|op| one_by_one.apply(std::slice::from_ref(op)).is_ok());
            match batch.apply(&ops) {
                Ok(()) => { prop_assert!(each_ok); prop_assert_eq!(batch, one_by_one); }
                Err(e) => { prop_assert!(!e.conflicts.is_empty()); prop_assert_eq!(batch, before); }
            }
        }

        /// Every manifest and change round-trips through JSON.
        #[test]
        fn json_round_trip(ops in prop::collection::vec(arb_op(), 1..8), rev in 1u64..=Rev::MAX.get()) {
            let c = change(rev, ops);
            let back: Change = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
            prop_assert_eq!(back, c);
        }

        #[test]
        fn blob_hash_round_trip(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
            let hash = BlobHash::of(&bytes);
            prop_assert_eq!(hash.to_string().parse::<BlobHash>().unwrap(), hash);
        }
    }
}
