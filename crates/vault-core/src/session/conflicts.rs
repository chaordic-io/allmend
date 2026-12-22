// SPDX-License-Identifier: AGPL-3.0-or-later
//! The open conflicts of a vault and their resolution (R-3.6.24; docs/proposals/app-sync.md
//! §3.5, §4.6): the conflict callouts in its notes (R-3.4.13), with both sides' text, who and
//! when, from the files and the merge records in history (R-3.4.24); and the conflict copies of
//! files that are not notes (R-3.4.15). [`Session::conflicts`] lists them; `resolve_conflict`
//! (an [`Op`]) writes one choice.

use super::api::{ApplyResult, Conflict, ConflictKeep, ConflictKind, ConflictSide, Op};
use super::{ApiError, Session};
use crate::format::ParsedNote;
use crate::history::{Actor, ChangeFilter, ChangeRecord};
use crate::merge::callout::{self, Callout, parse_label};
use crate::merge::{ConflictInfo, conflict_copy_of};
use crate::model::Span;
use crate::paths::VaultPath;
use crate::vault::{ContentHash, NewContent};

/// How many hex digits of a hash a conflict's id carries.
const ID_DIGITS: usize = 12;

/// A callout found in a note, with what is known of it.
struct Found {
    conflict: Conflict,
    callout: Callout,
    kind: crate::merge::ConflictKind,
    /// What the merge's record kept for it.
    record: Option<ConflictInfo>,
}

/// Whether `text` may hold a callout: `[!conflict]` in any letter case.
fn may_hold_callout(text: &str) -> bool {
    text.match_indices("[!").any(|(at, _)| {
        text.get(at..at + 11)
            .is_some_and(|t| t.eq_ignore_ascii_case("[!conflict]"))
    })
}

/// The newest merge record of the note that wrote `c`, and its entry.
fn recorded<'r>(records: &'r [ChangeRecord], c: &Callout) -> Option<(usize, &'r ConflictInfo)> {
    records.iter().enumerate().rev().find_map(|(i, r)| {
        r.conflicts
            .iter()
            .find(|e| c.is_written_by(e))
            .map(|e| (i, e))
    })
}

fn hex_id(prefix: &str, bytes: &[u8], n: usize) -> String {
    let hex = ContentHash::of(bytes).to_hex();
    let short = &hex[..ID_DIGITS.min(hex.len())];
    if n == 0 {
        format!("{prefix}-{short}")
    } else {
        format!("{prefix}-{short}-{n}")
    }
}

impl Session {
    /// The open conflicts across the vault (R-3.6.24): each conflict callout in its notes, in
    /// path and line order, then each conflict copy of a file that is not a note, with both
    /// sides' text, who and when, and whether "Keep theirs" can be done. Who and when come
    /// from history: the merge record that wrote a callout (R-3.4.24) and the change it merged
    /// onto; the remote side's from the callout's header. Without a record, the note's last
    /// change stands for the local side.
    ///
    /// # Errors
    /// Storage errors.
    pub fn conflicts(&self) -> Result<Vec<Conflict>, ApiError> {
        let mut out = Vec::new();
        for note in self.notes.values() {
            if !may_hold_callout(note.source()) {
                continue;
            }
            out.extend(self.found_in(note)?.into_iter().map(|f| f.conflict));
        }
        out.extend(self.copy_conflicts()?.into_iter().map(|(c, _)| c));
        out.sort_by(|a, b| (&a.path, a.line, &a.copy).cmp(&(&b.path, b.line, &b.copy)));
        Ok(out)
    }

    /// The records of the note now at `path`, across its renames and moves (R-3.3.79), oldest
    /// first: a callout's merge record stays under the path the note had then.
    fn lineage_of(&self, path: &VaultPath) -> Result<Vec<ChangeRecord>, ApiError> {
        Ok(self.vault.history().note_lineage(path, None)?)
    }

    /// The records of `path`, oldest first.
    fn records_of(&self, path: &VaultPath) -> Result<Vec<ChangeRecord>, ApiError> {
        Ok(self.vault.history().list(&ChangeFilter {
            path: Some(path.clone()),
            ..ChangeFilter::default()
        })?)
    }

    /// Who wrote the last change of `records` and when; `external` now when there is none.
    fn last_writer(&self, records: &[ChangeRecord]) -> (String, jiff::Timestamp) {
        records.last().map_or_else(
            || (Actor::External.to_string(), self.vault.clock().now()),
            |r| (r.actor.to_string(), r.time),
        )
    }

    /// The callouts in `note` as it is parsed now.
    fn found_in(&self, note: &ParsedNote) -> Result<Vec<Found>, ApiError> {
        let text = note.source();
        let callouts = callout::callouts(note);
        if callouts.is_empty() {
            return Ok(Vec::new());
        }
        let records = self.lineage_of(&note.path)?;
        // The merge wrote the callouts' times in this zone (R-3.4.24).
        let zone = self.vault.merge_zone();
        let title = self.title_or_name(&note.path);
        let mut seen: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for c in &callouts {
            let hit = recorded(&records, c);
            // In a fenced code block, only a callout a merge record names is a conflict (a
            // clash on a line of code); any other is an example of the format, which a choice
            // would destroy.
            if c.in_code && hit.is_none() {
                continue;
            }
            let block = &text[c.span.clone()];
            let n = seen.iter().filter(|b| **b == block).count();
            seen.push(block);
            let kind = hit.map_or_else(|| callout::guess_kind(text, note, c), |(_, e)| e.kind);
            let record = hit.map(|(_, e)| e.clone());
            let (mine_by, mine_at) = match hit {
                Some((i, _)) => {
                    let merge = &records[i];
                    records[..i]
                        .iter()
                        .rev()
                        .find(|r| r.after.is_some() && r.after == merge.before)
                        .map_or((merge.actor.to_string(), merge.time), |r| {
                            (r.actor.to_string(), r.time)
                        })
                }
                None => self.last_writer(&records),
            };
            let (theirs_by, when) = parse_label(&c.label);
            let theirs_at = when
                .and_then(|w| w.to_zoned_datetime(zone.clone()).ok())
                .map(|z| z.timestamp())
                .or_else(|| hit.map(|(i, _)| records[i].time))
                .unwrap_or(mine_at);
            let keep_theirs =
                callout::plan(text, note, c, kind, ConflictKeep::Theirs, record.as_ref()).is_ok();
            out.push(Found {
                conflict: Conflict {
                    id: hex_id("k", block.as_bytes(), n),
                    vault: self.id.clone(),
                    path: note.path.clone(),
                    note_title: title.clone(),
                    kind: kind.into(),
                    span: Span::new(c.span.start, c.span.end),
                    line: c.line,
                    mine: ConflictSide {
                        text: callout::mine_text(text, note, c, kind, record.as_ref()),
                        actor: mine_by,
                        at: mine_at,
                    },
                    theirs: ConflictSide {
                        text: c.quoted.iter().flat_map(|l| [l.as_str(), "\n"]).collect(),
                        actor: theirs_by,
                        at: theirs_at,
                    },
                    keep_theirs,
                    copy: None,
                },
                callout: c.clone(),
                kind,
                record,
            });
        }
        Ok(out)
    }

    /// The conflict copies of files that are not notes (R-3.4.15) whose file is there too,
    /// each with its copy.
    fn copy_conflicts(&self) -> Result<Vec<(Conflict, VaultPath)>, ApiError> {
        let mut out = Vec::new();
        for copy in self.files.paths() {
            let Some(original) = conflict_copy_of(copy) else {
                continue;
            };
            if original.is_markdown() || !self.files.contains(&original) {
                continue;
            }
            let (mine_by, mine_at) = self.last_writer(&self.records_of(&original)?);
            let (theirs_by, theirs_at) = self.last_writer(&self.records_of(copy)?);
            out.push((
                Conflict {
                    id: hex_id("f", copy.as_str().as_bytes(), 0),
                    vault: self.id.clone(),
                    path: original.clone(),
                    note_title: original.file_name().to_owned(),
                    kind: ConflictKind::Copy,
                    span: Span::default(),
                    line: 0,
                    mine: ConflictSide {
                        text: String::new(),
                        actor: mine_by,
                        at: mine_at,
                    },
                    theirs: ConflictSide {
                        text: String::new(),
                        actor: theirs_by,
                        at: theirs_at,
                    },
                    keep_theirs: true,
                    copy: Some(copy.clone()),
                },
                copy.clone(),
            ));
        }
        Ok(out)
    }

    /// `resolve_conflict` (R-3.6.24); `false` for the other ops.
    pub(super) fn apply_conflict_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        let Op::ResolveConflict {
            vault,
            path,
            conflict,
            keep,
        } = op
        else {
            return Ok(false);
        };
        self.check_vault(vault)?;
        if conflict.starts_with("f-") {
            self.resolve_copy(path, conflict, *keep, actor, result)?;
        } else {
            self.resolve_callout(path, conflict, *keep, actor, result)?;
        }
        Ok(true)
    }

    fn resolve_callout(
        &mut self,
        path: &VaultPath,
        id: &str,
        keep: ConflictKeep,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let gone = || ApiError::not_found(format!("no open conflict `{id}` in `{path}`"));
        let current = self.vault.read(path)?.ok_or_else(gone)?;
        // The file as it is now, not as the session last read it.
        let note = ParsedNote::parse(path.clone(), current.content.clone());
        let found = self
            .found_in(&note)?
            .into_iter()
            .find(|f| f.conflict.id == id)
            .ok_or_else(gone)?;
        let text = callout::resolve(
            note.source(),
            &note,
            &found.callout,
            found.kind,
            keep,
            found.record.as_ref(),
        )
        .map_err(|_| {
            ApiError::conflict(format!(
                "the text in `{path}` that the conflict stands against changed since the \
                 merge; edit the note to choose"
            ))
            .with_field("keep")
        })?;
        self.cas(path, &current.hash, &NewContent::Text(text), actor, result)?;
        self.reread_written(std::slice::from_ref(path));
        Ok(())
    }

    fn resolve_copy(
        &mut self,
        path: &VaultPath,
        id: &str,
        keep: ConflictKeep,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let (_, copy) = self
            .copy_conflicts()?
            .into_iter()
            .find(|(c, _)| c.id == id && &c.path == path)
            .ok_or_else(|| ApiError::not_found(format!("no conflict copy `{id}` of `{path}`")))?;
        let bytes = self
            .vault
            .read_bytes(&copy)?
            .ok_or_else(|| ApiError::not_found(format!("`{copy}` is gone")))?;
        let copy_hash = ContentHash::of(&bytes);
        let changes_before = result.changes.len();
        let written = match keep {
            ConflictKeep::Both => {
                return Err(ApiError::invalid(
                    "a conflict copy is kept by keeping one version or renaming the copy",
                )
                .with_field("keep"));
            }
            ConflictKeep::Mine => Ok(()),
            ConflictKeep::Theirs => {
                let now = self
                    .vault
                    .read_bytes(path)?
                    .ok_or_else(|| ApiError::not_found(format!("`{path}` is gone")))?;
                self.cas(
                    path,
                    &ContentHash::of(&now),
                    &NewContent::Bytes(bytes),
                    actor,
                    result,
                )
            }
        };
        // The copy goes last, once the file holds what was chosen.
        let removed =
            written.and_then(|()| self.cas(&copy, &copy_hash, &NewContent::Delete, actor, result));
        self.reread_files(&[path.clone(), copy]);
        super::sync_conflicts::copy_removed(removed, result.changes.len() > changes_before)
    }
}
