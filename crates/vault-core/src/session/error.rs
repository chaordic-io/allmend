// SPDX-License-Identifier: AGPL-3.0-or-later
//! Errors a session returns: a language-neutral code from the app's set
//! (`app/src/core/errors.ts`), a message for logs and, for a refusal the app says in its own
//! words, what it is about (R-3.10.3).

use crate::ops::OpError;
use crate::vault::{FsError, VaultError};
use serde::Serialize;

/// An error with one of the app's codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ApiError {
    /// `notFound`, `conflict`, `invalid`, `io`, `unavailable` or `internal`.
    pub code: &'static str,
    /// What happened, in English, for logs.
    pub message: String,
    /// The request field the error is about, when it is about one (`bytes` for an attachment
    /// over the size limit, R-3.10.9); left out of the JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<&'static str>,
    /// What a refusal is about, when the app says it in its own words (R-3.10.3); left out of
    /// the JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
}

/// A refusal the app words itself (R-3.10.3): a language-neutral `kind` and the names its
/// message needs, as `{ kind, ... }` in the JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Refusal {
    /// A save names a project that does not exist without saying whether to create it or drop
    /// it (`unknown_project`; docs/proposals/open-vaults-and-unknown-projects.md): `name` is
    /// the name typed, or the value of the typed `@project(...)` token when `token`. Nothing
    /// was written.
    UnknownProject {
        /// The name typed, or the token's value.
        name: String,
        /// Whether a typed `@project(...)` token names it.
        token: bool,
    },
    /// A file op's new path is what a link that points at another file would then resolve to,
    /// so the link would switch to the moved file (R-3.10.25, review answer Q3 of 2026-12-21):
    /// `note` holds the link, `link` is its target as written. A link that points nowhere and
    /// would point at the file is no refusal: the op repairs it (review answer Q1).
    LinkTakenOver {
        /// The note's path.
        note: String,
        /// The link's target as written in the note.
        link: String,
    },
    /// A blocker's `@id` is one more than one task has, so the `@blocked-by` would not name it
    /// alone (R-3.10.29): `id` is that id.
    DuplicateBlockerId {
        /// The duplicate id.
        id: String,
    },
    /// A claim or a release was refused (R-3.10.30): `reason` says why, with the `hold` for a
    /// task someone else holds.
    ClaimRefused {
        /// Why.
        #[serde(flatten)]
        reason: Box<crate::ops::ClaimRefusal>,
    },
    /// An agent undoes and restores only its own changes (R-3.10.42; version-history §Q-a 6
    /// (a)): `change` is a change by someone else, `actor`, that the request would take back.
    /// Nothing was written.
    NotOwnChange {
        /// The other actor's change.
        change: String,
        /// Who made it.
        actor: String,
    },
    /// An agent asked to undo another actor's changes, `actor` (or a kind of actor), since a
    /// time (R-3.10.42). Nothing was written.
    NotOwnActor {
        /// The actor or kind named.
        actor: String,
    },
    /// A procedure's input value cannot go into the run (R-3.1.78, R-3.10.44): `input` is the
    /// input as the procedure names it, empty when the values together are refused. Nothing was
    /// written.
    InvalidInput {
        /// The input's name, or empty.
        input: String,
    },
    /// A name the "/" menu's Input field gave cannot be added as an input of the procedure being
    /// written (R-3.1.77, R-3.10.53): `reason` says why. Nothing was edited.
    InputName {
        /// Why.
        reason: InputNameProblem,
    },
    /// A file the app would write is read-only (or, on Unix, in a read-only folder, such as the
    /// Nix store), so it was left as it is (R-3.6.76, R-3.6.81): `path` is that file.
    ReadOnly {
        /// The file, at the end of its symbolic links.
        path: String,
    },
    /// The app's record of what Connect changed (`connections.json`) can't be changed now, so
    /// Connect, Disconnect, Undo and Forget wrote nothing (R-3.6.77): `path` is that file, `why`
    /// says why.
    ConnectionsLocked {
        /// The file.
        path: String,
        /// Why it can't be changed.
        why: Locked,
    },
    /// The vault is on a sync server, so its people are its members: a collaborator can't be
    /// added or renamed (R-3.10.46).
    SyncedVault,
    /// The collaborators file can't be read, so it is never saved over until "Start a new
    /// list" moves it aside (R-3.1.82, R-3.10.46).
    DamagedMembersFile,
    /// "No project" for a subtask that has its parent task's project (R-3.1.40, R-3.7.15): it
    /// belongs to that project for as long as it is the parent's subtask. Nothing was written.
    ParentsProject,
    /// A comment is edited or deleted only by its author (R-3.1.89, R-3.10.51): comment `index`
    /// is `author`'s (`None` for a work log entry without one). Nothing was written.
    NotOwnComment {
        /// The comment's index.
        index: usize,
        /// Its author.
        author: Option<String>,
    },
}

/// Why a name cannot be added as a procedure's input (R-3.1.77, R-3.10.53).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InputNameProblem {
    /// Nothing but spaces.
    Empty,
    /// It holds a `:`, `{`, `}` or a line break.
    Character,
    /// It is a template variable (`title`, `date`, `time`, `cursor`, R-3.1.76), which it would hide.
    Variable,
    /// The note's `inputs:` is no list or name (a mapping), so no name can be added to it.
    Inputs,
    /// The name could not be written so that it reads back as that input.
    Unwritable,
}

/// Why the app's record of connections can't be changed now (R-3.6.77).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Locked {
    /// It exists but can't be read (permissions, a folder in its place, a link that loops).
    Unreadable,
    /// A newer version of the app wrote it.
    NewerVersion,
}

impl ApiError {
    /// Something the request names does not exist.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            code: "notFound",
            message: message.into(),
            field: None,
            refusal: None,
        }
    }

    /// The request is malformed or not allowed.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: "invalid",
            message: message.into(),
            field: None,
            refusal: None,
        }
    }

    /// A file changed underneath.
    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: "conflict",
            message: message.into(),
            field: None,
            refusal: None,
        }
    }

    /// The storage failed.
    pub fn io(message: impl Into<String>) -> Self {
        Self {
            code: "io",
            message: message.into(),
            field: None,
            refusal: None,
        }
    }

    /// Not supported by the web client (yet).
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            code: "unavailable",
            message: message.into(),
            field: None,
            refusal: None,
        }
    }

    /// A bug.
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "internal",
            message: message.into(),
            field: None,
            refusal: None,
        }
    }
}

impl ApiError {
    /// An agent asked to undo or restore `change`, which `actor` made (R-3.10.42): `invalid`,
    /// with the refusal [`Refusal::NotOwnChange`].
    #[must_use]
    pub fn not_own_change(
        change: &crate::history::ChangeId,
        actor: &crate::history::Actor,
    ) -> Self {
        Self::invalid(format!(
            "`{change}` was made by `{actor}`: an agent undoes and restores only its own changes"
        ))
        .with_refusal(Refusal::NotOwnChange {
            change: change.to_string(),
            actor: actor.to_string(),
        })
    }
}

impl ApiError {
    /// The same error, about the request field `field`.
    #[must_use]
    pub fn with_field(mut self, field: &'static str) -> Self {
        self.field = Some(field);
        self
    }

    /// The same error, with what the refusal is about.
    #[must_use]
    pub fn with_refusal(mut self, refusal: Refusal) -> Self {
        self.refusal = Some(refusal);
        self
    }

    /// A claim or release refused (R-3.6.70), or an agent's completion refused as its claim
    /// would be (R-3.3.79): `conflict` with the refusal `claimRefused`, which the app words.
    #[must_use]
    pub fn claim_refused(reason: crate::ops::ClaimRefusal) -> Self {
        Self::conflict(reason.to_string()).with_refusal(Refusal::ClaimRefused {
            reason: Box::new(reason),
        })
    }
}

impl From<FsError> for ApiError {
    fn from(e: FsError) -> Self {
        match e {
            // A path the vault refuses (R-3.3.1), not a failure of the storage.
            FsError::Symlink(_) | FsError::NoEmptyFolders(_) => Self::invalid(e.to_string()),
            _ => Self::io(e.to_string()),
        }
    }
}

impl From<VaultError> for ApiError {
    fn from(e: VaultError) -> Self {
        match e {
            VaultError::Fs(f) => f.into(),
            VaultError::UnknownChange(_) | VaultError::NotInitialised => {
                Self::not_found(e.to_string())
            }
            // R-3.13.2: history past its bound (or edited by hand) no longer holds the content an
            // undo needs; that is an expected outcome, not a bug.
            VaultError::MissingBlob(_) => Self::unavailable(e.to_string()),
            VaultError::Path(_)
            | VaultError::AlreadyInitialised
            | VaultError::NotUtf8(_)
            | VaultError::Edit(_)
            | VaultError::EditMissing(_)
            | VaultError::LocalPath(_)
            | VaultError::FolderCaseOnly { .. }
            | VaultError::FolderCaseKept { .. }
            | VaultError::Config(_) => Self::invalid(e.to_string()),
            VaultError::Random(_) => Self::internal(e.to_string()),
            VaultError::Busy(_) => Self::conflict(e.to_string()),
        }
    }
}

impl From<super::SessionError> for ApiError {
    fn from(e: super::SessionError) -> Self {
        use super::SessionError as S;
        match e {
            S::RevMismatch { .. } | S::Conflict | S::PartialWrite { .. } => {
                Self::conflict(e.to_string())
            }
            S::Op(op) => op.into(),
            S::Edit(_) => Self::invalid(e.to_string()),
            S::Vault(v) => v.into(),
        }
    }
}

impl From<OpError> for ApiError {
    fn from(e: OpError) -> Self {
        match e {
            OpError::NoSuchNote(_)
            | OpError::NoSuchFile(_)
            | OpError::NoSuchTask { .. }
            | OpError::NoTaskWithId(_)
            | OpError::UnknownProject(_) => Self::not_found(e.to_string()),
            OpError::Exists(_) | OpError::CommentChanged(_) => Self::conflict(e.to_string()),
            OpError::InvalidComment(crate::format::CommentError::NoSuchComment(_)) => {
                Self::not_found(e.to_string())
            }
            OpError::NotOwnComment { index, ref author } => {
                let refusal = Refusal::NotOwnComment {
                    index,
                    author: author.clone(),
                };
                Self::invalid(e.to_string()).with_refusal(refusal)
            }
            OpError::NoTasks(_) => Self::invalid(e.to_string()).with_field("template"),
            OpError::NotAProcedure(_) => Self::invalid(e.to_string()).with_field("procedure"),
            OpError::IntoProcedure(_) => Self::invalid(e.to_string()).with_field("target"),
            OpError::UnknownInput(_) => Self::invalid(e.to_string()).with_field("inputs"),
            OpError::InvalidInput(_, _) | OpError::InvalidInputs(_) => {
                // No one input is the cause of `InvalidInputs`: the app words an empty name as
                // the values together (R-3.10.43).
                let input = match e {
                    OpError::InvalidInput(ref input, _) => input.clone(),
                    _ => String::new(),
                };
                let refusal = Refusal::InvalidInput { input };
                Self::invalid(e.to_string())
                    .with_field("inputs")
                    .with_refusal(refusal)
            }
            OpError::NoSuchOption(_) => Self::invalid(e.to_string()).with_field("option"),
            OpError::OtherBookmark { .. } => Self::invalid(e.to_string()).with_field("link"),
            OpError::DuplicateBlockerId(ref id) => {
                let refusal = Refusal::DuplicateBlockerId { id: id.clone() };
                Self::invalid(e.to_string()).with_refusal(refusal)
            }
            // R-3.3.79: an agent's completion of a task not ready yet, refused as its claim
            // would be.
            OpError::NotReady(n) => Self::claim_refused(crate::ops::ClaimRefusal::NotReady(*n)),
            // R-3.3.79: an agent's completion of a task it has not claimed.
            OpError::NotClaimed(hold) => {
                Self::claim_refused(crate::ops::ClaimRefusal::NotClaimed {
                    hold: hold.map(|h| *h),
                })
            }
            _ => Self::invalid(e.to_string()),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::{ApiError, Refusal};
    use crate::paths::VaultPath;
    use crate::vault::{ContentHash, FsError, VaultError};

    #[test]
    fn r_3_3_79_a_completion_not_ready_is_a_claim_refusal() {
        // R-3.3.79 (owner 2026-12-07): the refusal the app's shapes give, as a claim's.
        let n = crate::ops::NotReady {
            ready_at: jiff::Timestamp::constant(1_798_761_600, 0),
            local: "2027-01-01".into(),
            timezone: "UTC".into(),
            from: crate::ops::ReadyFrom::Due,
        };
        let e: ApiError = crate::ops::OpError::NotReady(Box::new(n.clone())).into();
        assert_eq!(e.code, "conflict");
        assert_eq!(
            e.refusal,
            Some(Refusal::ClaimRefused {
                reason: Box::new(crate::ops::ClaimRefusal::NotReady(n)),
            })
        );
        assert!(e.message.contains("2027-01-01"), "{}", e.message);
    }

    #[test]
    fn r_3_13_2_undo_without_its_history_content_is_unavailable() {
        // R-3.13.2 (docs/decisions/2026-11-27-remote-mcp-undo-history-is-bounded.md)
        let hash = ContentHash::of(b"gone");
        let e: ApiError = VaultError::MissingBlob(hash).into();
        assert_eq!(e.code, "unavailable");
    }

    #[test]
    fn r_3_3_1_a_path_through_a_symlink_is_invalid_not_io() {
        // R-3.3.1 (docs/decisions/2026-11-27-paths-through-a-symlink-are-refused.md): a path the
        // vault refuses is the caller's, not a failure of the storage.
        let path = || VaultPath::new("a/b.png").unwrap();
        let e: ApiError = VaultError::Fs(FsError::Symlink(path())).into();
        assert_eq!(e.code, "invalid");
        let e: ApiError = FsError::Symlink(path()).into();
        assert_eq!(e.code, "invalid");
        let e: ApiError = FsError::NotFound(path()).into();
        assert_eq!(e.code, "io");
    }

    #[test]
    fn r_3_3_1_an_empty_folder_on_files_only_storage_is_invalid() {
        // R-3.3.1, R-3.10.15: the server's store keeps files only; asking it for an empty
        // folder is the caller's to change, not a storage failure.
        let e: ApiError = FsError::NoEmptyFolders(VaultPath::new("a").unwrap()).into();
        assert_eq!(e.code, "invalid");
        assert!(e.message.contains("not empty folders"), "{}", e.message);
    }

    #[test]
    fn r_3_10_3_a_refusal_the_app_words_is_in_the_json_and_left_out_otherwise() {
        let plain = serde_json::to_value(ApiError::invalid("no")).unwrap();
        assert_eq!(
            plain,
            serde_json::json!({ "code": "invalid", "message": "no" })
        );
        let e = ApiError::invalid("no").with_refusal(Refusal::LinkTakenOver {
            note: "Plan.md".into(),
            link: "logo.png".into(),
        });
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            serde_json::json!({
                "code": "invalid",
                "message": "no",
                "refusal": { "kind": "linkTakenOver", "note": "Plan.md", "link": "logo.png" },
            })
        );
        // R-3.10.29: a duplicate blocker id is an `invalid` the app words, naming the id.
        let e: ApiError = crate::ops::OpError::DuplicateBlockerId("t-dupe".into()).into();
        assert_eq!(e.code, "invalid");
        assert_eq!(
            serde_json::to_value(e).unwrap()["refusal"],
            serde_json::json!({ "kind": "duplicateBlockerId", "id": "t-dupe" })
        );
        // R-3.10.43: a refused input value is named; values refused together name none.
        let e: ApiError = crate::ops::OpError::InvalidInput("client".into(), "no").into();
        assert_eq!(
            serde_json::to_value(e).unwrap()["refusal"],
            serde_json::json!({ "kind": "invalidInput", "input": "client" })
        );
        let e: ApiError = crate::ops::OpError::InvalidInputs("no").into();
        assert_eq!(e.field, Some("inputs"));
        assert_eq!(
            serde_json::to_value(e).unwrap()["refusal"],
            serde_json::json!({ "kind": "invalidInput", "input": "" })
        );
        // R-3.6.76: a read-only file left as it is, named.
        let e = ApiError::conflict("no").with_refusal(Refusal::ReadOnly {
            path: "/home/a/.cursor/mcp.json".into(),
        });
        assert_eq!(
            serde_json::to_value(e).unwrap()["refusal"],
            serde_json::json!({ "kind": "readOnly", "path": "/home/a/.cursor/mcp.json" })
        );
    }
}
