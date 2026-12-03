// SPDX-License-Identifier: AGPL-3.0-or-later
//! git's conflict markers in a note (R-3.1.87): the two versions, and the base when git wrote
//! one (`merge.conflictStyle` `diff3` or `zdiff3`), read back from a note that has them, so the
//! app shows them as the same card as a sync tool's conflict copy.
//!
//! A conflict is a line starting with exactly seven `<`, then lines of the first version, an
//! optional line of seven `|` with the base's lines, a line of exactly seven `=`, the second
//! version's lines and a line starting with exactly seven `>`. Only whole blocks count: a lone
//! `=======` is a heading's underline, and a note whose block never ends is read as text.

use serde::Serialize;

/// The versions git's markers hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarkerConflict {
    /// The note with every block replaced by its first version (git's `HEAD`, "ours").
    pub ours: String,
    /// The note with every block replaced by its second version ("theirs").
    pub theirs: String,
    /// The note with every block replaced by its base, when every block has one.
    pub base: Option<String>,
    /// The labels git wrote after the first and the last marker (`HEAD`, `a1b2c3 (message)`).
    pub ours_label: String,
    /// See `ours_label`.
    pub theirs_label: String,
    /// How many blocks the note has.
    pub blocks: usize,
    /// The byte offset of the first block's opening marker, where lint reports it (R-3.1.87).
    pub start: usize,
}

/// Whether `line` (with or without its terminator) is a marker of `ch`: exactly seven of it,
/// then the end or a space and a label.
fn marker(line: &str, ch: char) -> Option<&str> {
    let body = line.trim_end_matches(['\n', '\r']);
    let rest = body.strip_prefix(&ch.to_string().repeat(7))?;
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix(' ')
    }
}

fn is_separator(line: &str) -> bool {
    line.trim_end_matches(['\n', '\r']) == "======="
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Text,
    Ours,
    Base,
    Theirs,
}

/// Which version of a marked note a line inside a block belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The first version (git's `HEAD`, "ours").
    Ours,
    /// The base, between `|||||||` and `=======`.
    Base,
    /// The second version ("theirs").
    Theirs,
}

/// The versions in `text`'s conflict markers; `None` when it has no whole block.
#[must_use]
pub fn read_markers(text: &str) -> Option<MarkerConflict> {
    parse(text).map(|(m, _)| m)
}

/// The byte ranges of the lines inside `text`'s blocks with the side each is on, in order;
/// empty when it has no whole block. The markers themselves and the lines outside the blocks
/// are in no range: they are in every version.
#[must_use]
pub fn sides(text: &str) -> Vec<SideLine> {
    parse(text).map_or_else(Vec::new, |(_, s)| s)
}

/// The byte range of one line inside a block, with its side.
pub type SideLine = (std::ops::Range<usize>, Side);

/// `text`'s conflict markers read: the versions, and the side of every line inside a block.
fn parse(text: &str) -> Option<(MarkerConflict, Vec<SideLine>)> {
    let mut sides = Vec::new();
    let (mut ours, mut theirs, mut base) = (String::new(), String::new(), String::new());
    let (mut ours_label, mut theirs_label) = (None::<String>, None::<String>);
    let mut state = State::Text;
    let mut blocks = 0;
    let mut every_base = true;
    let mut this_base = false;
    let (mut offset, mut start) = (0, None);
    for line in text.split_inclusive('\n') {
        let at = offset;
        offset += line.len();
        match state {
            State::Text => {
                if let Some(label) = marker(line, '<') {
                    ours_label.get_or_insert_with(|| label.to_owned());
                    start.get_or_insert(at);
                    state = State::Ours;
                    this_base = false;
                } else {
                    ours.push_str(line);
                    theirs.push_str(line);
                    base.push_str(line);
                }
            }
            State::Ours => {
                if marker(line, '|').is_some() {
                    state = State::Base;
                    this_base = true;
                } else if is_separator(line) {
                    state = State::Theirs;
                } else if marker(line, '<').is_some() {
                    return None; // a block inside a block: not git's
                } else {
                    ours.push_str(line);
                    sides.push((at..offset, Side::Ours));
                }
            }
            State::Base => {
                if is_separator(line) {
                    state = State::Theirs;
                } else if marker(line, '<').is_some() {
                    return None;
                } else {
                    base.push_str(line);
                    sides.push((at..offset, Side::Base));
                }
            }
            State::Theirs => {
                if let Some(label) = marker(line, '>') {
                    theirs_label = Some(label.to_owned());
                    blocks += 1;
                    every_base &= this_base;
                    state = State::Text;
                } else if marker(line, '<').is_some() {
                    return None;
                } else {
                    theirs.push_str(line);
                    sides.push((at..offset, Side::Theirs));
                }
            }
        }
    }
    if state != State::Text || blocks == 0 {
        return None;
    }
    let conflict = MarkerConflict {
        ours,
        theirs,
        base: every_base.then_some(base),
        ours_label: ours_label.unwrap_or_default(),
        theirs_label: theirs_label.unwrap_or_default(),
        blocks,
        start: start.unwrap_or_default(),
    };
    Some((conflict, sides))
}

/// Whether `text` has a whole block of git's conflict markers.
#[must_use]
pub fn has_markers(text: &str) -> bool {
    // Cheap first: no line starting with seven `<`, no block.
    (text.starts_with("<<<<<<<") || text.contains("\n<<<<<<<")) && read_markers(text).is_some()
}
