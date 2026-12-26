// SPDX-License-Identifier: AGPL-3.0-or-later
//! Open conflicts and their resolution (R-3.6.24, R-3.4.24; docs/proposals/app-sync.md §3.5,
//! §4.6, §Q10): `Session::conflicts` lists the callouts and conflict copies with both sides,
//! who and when, from the files and the merge records; `resolve_conflict` keeps mine, theirs or
//! both as one undoable write of only the callout's lines; "theirs" is refused once the local
//! text moved on.

use proptest::prelude::*;

use super::*;
use crate::history::MergeNote;
use crate::merge::{MergeContext, MergeResult, SideInfo, merge3};
use crate::session::ApiError;
use crate::vault::NewContent;

const N: &str = "n.md";

/// The remote side's edit time, as a sync round's merge gets it from the change.
const REMOTE_AT: Timestamp = Timestamp::constant(1_795_615_320, 0); // 2026-11-25 14:02 UTC

/// `n.md` merged as a sync round merges it (R-3.4.24): `base` was synced, this device's app
/// wrote `local`, `device:phone` wrote `remote` at 14:02; the merge is written as this device
/// with its history record. The session has re-read the note.
fn synced(base: &str, local: &str, remote: &str) -> (Session, Arc<MemoryFs>, MergeResult) {
    synced_in("UTC", base, local, remote)
}

/// [`synced`] in a vault whose `timezone` is `zone` (the viewer's stays UTC).
fn synced_in(
    zone: &str,
    base: &str,
    local: &str,
    remote: &str,
) -> (Session, Arc<MemoryFs>, MergeResult) {
    let (mut s, fs) = session_configured(
        Arc::new(MemoryFs::new()),
        VaultConfig::new("Personal", zone),
        &[(N, base)],
    );
    let at = s.read_note(&vp(N)).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp(N),
            expected: Some(at),
            text: local.into(),
        }],
        &APP,
    )
    .unwrap();
    let ctx = MergeContext {
        path: vp(N),
        local: SideInfo {
            actor: "Laptop".into(),
            at: NOW,
        },
        remote: SideInfo {
            actor: "device:phone".into(),
            at: REMOTE_AT,
        },
        // As the sync client writes it (R-3.4.24).
        time_zone: s.vault.merge_zone(),
    };
    let merged = merge3(base, local, remote, &ctx);
    s.vault
        .write_merge(
            &vp(N),
            Some(&ContentHash::of(local.as_bytes())),
            &merged.text,
            &Actor::Device("laptop".into()),
            &MergeNote::of(&merged),
            &merged.conflicts,
        )
        .unwrap();
    s.reload().unwrap();
    (s, fs, merged)
}

fn text_of(fs: &MemoryFs, path: &str) -> String {
    String::from_utf8(fs.read(&vp(path)).unwrap().unwrap()).unwrap()
}

fn resolve(s: &mut Session, c: &Conflict, keep: ConflictKeep) -> Result<ApplyResult, ApiError> {
    s.apply_ops(
        &[Op::ResolveConflict {
            vault: "v1".into(),
            path: c.path.clone(),
            conflict: c.id.clone(),
            keep,
        }],
        &APP,
    )
}

const BASE: &str = "# Plan\n\nIntro\nThe venue is open\nOutro\n";
const LOCAL: &str = "# Plan\n\nIntro\nThe venue is booked\nOutro\n";
const REMOTE: &str = "# Plan\n\nIntro\nThe venue is cancelled\nOutro\n";
const MERGED: &str = "# Plan\n\nIntro\nThe venue is booked\n\
    > [!conflict] Remote version — device:phone, 2026-11-25 14:02\n\
    > The venue is cancelled\n\nOutro\n";

#[test]
fn r_3_4_24_the_merge_record_keeps_each_callout_with_its_local_text() {
    // R-3.4.24, app-sync §4.6: the record carries the callout's kind, line, local and remote
    // text (convention: history, no format change).
    let (s, _, merged) = synced(BASE, LOCAL, REMOTE);
    assert_eq!(merged.text, MERGED);
    let records = s.vault.history().records().unwrap();
    let record = records.last().unwrap();
    assert_eq!(record.conflicts, merged.conflicts);
    assert_eq!(record.conflicts[0].local, "The venue is booked\n");
    assert_eq!(record.conflicts[0].remote, "The venue is cancelled\n");
    // The merge put a blank line after the callout to end its quote (`Outro` followed).
    assert!(record.conflicts[0].separated);
}

#[test]
fn r_3_6_24_a_callout_is_listed_with_both_sides_who_and_when() {
    // R-3.6.24: both versions with who and when; mine is the change the merge was made onto.
    let (s, _, _) = synced(BASE, LOCAL, REMOTE);
    let list = s.conflicts().unwrap();
    assert_eq!(list.len(), 1, "{list:#?}");
    let c = &list[0];
    assert_eq!(
        (
            c.vault.as_str(),
            &c.path,
            c.note_title.as_str(),
            c.kind,
            c.line
        ),
        ("v1", &vp(N), "Plan", ConflictKind::Text, 5)
    );
    assert_eq!(
        &MERGED[c.span.start..c.span.end],
        "> [!conflict] Remote version — device:phone, 2026-11-25 14:02\n> The venue is cancelled\n"
    );
    assert_eq!(
        c.mine,
        ConflictSide {
            text: "The venue is booked\n".into(),
            actor: "app".into(),
            at: NOW,
        }
    );
    assert_eq!(
        c.theirs,
        ConflictSide {
            text: "The venue is cancelled\n".into(),
            actor: "device:phone".into(),
            at: REMOTE_AT,
        }
    );
    assert!(c.keep_theirs);
    assert_eq!(c.copy, None);
    // The shape the app reads (app/src/core/types.ts).
    assert_eq!(json_fields(c), app_type_fields("Conflict"));
    assert_eq!(json_fields(&c.mine), app_type_fields("ConflictSide"));
    let kinds: Vec<String> = ["text", "title", "frontmatter", "copy"]
        .iter()
        .map(|k| {
            serde_json::to_value(
                serde_json::from_value::<ConflictKind>(serde_json::json!(k)).unwrap(),
            )
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
        })
        .collect();
    assert_eq!(
        app_type_body("ConflictKind"),
        format!(
            "export type ConflictKind = {}",
            kinds
                .iter()
                .map(|k| format!("\"{k}\""))
                .collect::<Vec<_>>()
                .join(" | ")
        )
    );
}

#[test]
fn r_3_6_24_keep_mine_removes_only_the_callout_and_can_be_undone() {
    // R-3.6.24, R-3.3.11: one write of the callout's lines by the app, undoable.
    let (mut s, fs, _) = synced(BASE, LOCAL, REMOTE);
    let c = s.conflicts().unwrap().remove(0);
    let done = resolve(&mut s, &c, ConflictKeep::Mine).unwrap();
    // The blank line the merge added after the callout goes with it (R-3.6.24, assumed
    // 2026-12-22, not confirmed): neither side had it.
    assert_eq!(text_of(&fs, N), LOCAL);
    assert_eq!(s.conflicts().unwrap(), Vec::<Conflict>::new());
    let record = s.vault.history().records().unwrap().pop().unwrap();
    assert_eq!(
        (record.actor, Some(record.id.clone())),
        (APP, done.change.clone())
    );
    s.undo(&done.change.unwrap().to_string(), &APP).unwrap();
    assert_eq!(text_of(&fs, N), MERGED);
    assert_eq!(s.conflicts().unwrap().len(), 1);
}

#[test]
fn r_3_6_24_keep_theirs_replaces_the_local_text_with_the_quote() {
    // R-3.6.24, app-sync §3.5: the local text right before the callout gives way to the quote.
    let (mut s, fs, _) = synced(BASE, LOCAL, REMOTE);
    let c = s.conflicts().unwrap().remove(0);
    resolve(&mut s, &c, ConflictKeep::Theirs).unwrap();
    // With the blank line the merge added (R-3.6.24, assumed 2026-12-22, not confirmed).
    assert_eq!(text_of(&fs, N), REMOTE);
}

#[test]
fn r_3_6_24_keep_both_turns_the_quote_into_plain_text_below() {
    // R-3.6.24: nothing of either side is lost.
    let (mut s, fs, _) = synced(BASE, LOCAL, REMOTE);
    let c = s.conflicts().unwrap().remove(0);
    resolve(&mut s, &c, ConflictKeep::Both).unwrap();
    assert_eq!(
        text_of(&fs, N),
        "# Plan\n\nIntro\nThe venue is booked\nThe venue is cancelled\n\nOutro\n"
    );
}

#[test]
fn r_3_6_24_keep_theirs_is_refused_once_the_local_text_moved_on() {
    // §Q10 (a): disabled with "Edit the note to choose"; Keep mine and Keep both still work.
    let (mut s, fs, _) = synced(BASE, LOCAL, REMOTE);
    let edited = MERGED.replace("The venue is booked", "The venue is booked for Friday");
    let at = s.read_note(&vp(N)).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp(N),
            expected: Some(at),
            text: edited.clone(),
        }],
        &APP,
    )
    .unwrap();
    let c = s.conflicts().unwrap().remove(0);
    assert!(!c.keep_theirs);
    let refused = resolve(&mut s, &c, ConflictKeep::Theirs).unwrap_err();
    assert_eq!((refused.code, refused.field), ("conflict", Some("keep")));
    assert_eq!(text_of(&fs, N), edited, "nothing was written");
    resolve(&mut s, &c, ConflictKeep::Both).unwrap();
    assert!(text_of(&fs, N).contains("The venue is booked for Friday\nThe venue is cancelled\n"));
}

#[test]
fn r_3_6_24_without_a_merge_record_keep_theirs_of_text_is_off() {
    // App-sync §3.5: another device merged, or history was compacted away: the local text is
    // not known, so only Keep mine and Keep both; mine shows the lines right above.
    let (mut s, fs) = session(&[(N, MERGED)]);
    let c = s.conflicts().unwrap().remove(0);
    assert!(!c.keep_theirs);
    assert_eq!(c.kind, ConflictKind::Text);
    assert_eq!(c.mine.text, "Intro\nThe venue is booked\n");
    assert_eq!((c.mine.actor.as_str(), c.mine.at), ("app", NOW));
    assert_eq!(
        (c.theirs.actor.as_str(), c.theirs.at),
        ("device:phone", REMOTE_AT)
    );
    assert_eq!(
        resolve(&mut s, &c, ConflictKeep::Theirs).unwrap_err().code,
        "conflict"
    );
    resolve(&mut s, &c, ConflictKeep::Mine).unwrap();
    assert_eq!(
        text_of(&fs, N),
        "# Plan\n\nIntro\nThe venue is booked\n\nOutro\n"
    );
}

#[test]
fn r_3_6_24_a_title_callout_knows_its_task_line() {
    // R-3.4.8, app-sync §3.5: a task-title callout always knows its local side.
    let base = "- [ ] Call Bob @id(t-aaaa)\n- [ ] next @id(t-nnnn)\n";
    let local = "- [ ] Call Robert @id(t-aaaa)\n- [ ] next @id(t-nnnn)\n";
    let remote = "- [ ] Call Bobby @id(t-aaaa) @p(high)\n- [ ] next @id(t-nnnn)\n";
    let (s, _, merged) = synced(base, local, remote);
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(c.kind, ConflictKind::Title);
    assert_eq!(c.mine.text, "- [ ] Call Robert @id(t-aaaa) @p(high)");
    assert_eq!(c.theirs.text, "- [ ] Call Bobby @id(t-aaaa) @p(high)\n");
    assert!(c.keep_theirs);
    for (keep, want) in [
        (
            ConflictKeep::Mine,
            "- [ ] Call Robert @id(t-aaaa) @p(high)\n\n- [ ] next @id(t-nnnn)\n",
        ),
        (
            ConflictKeep::Theirs,
            "- [ ] Call Bobby @id(t-aaaa) @p(high)\n\n- [ ] next @id(t-nnnn)\n",
        ),
        // The remote title as a line of the task's description: no second `@id`.
        (
            ConflictKeep::Both,
            "- [ ] Call Robert @id(t-aaaa) @p(high)\n  Call Bobby\n\n- [ ] next @id(t-nnnn)\n",
        ),
    ] {
        let (mut s, fs) = session(&[(N, merged.text.as_str())]);
        let c = s.conflicts().unwrap().remove(0);
        assert_eq!(c.kind, ConflictKind::Title, "found without a record too");
        resolve(&mut s, &c, keep).unwrap();
        assert_eq!(text_of(&fs, N), want, "{keep:?}");
    }
}

#[test]
fn r_3_6_24_a_frontmatter_callout_knows_its_key() {
    // R-3.4.11, app-sync §3.5: Keep theirs replaces the entry with the same key.
    let base = "---\nstatus: draft\ntags: [a]\n---\n# N\n";
    let local = "---\nstatus: review\ntags: [a]\n---\n# N\n";
    let remote = "---\nstatus: done\ntags: [a]\n---\n# N\n";
    let (mut s, fs, merged) = synced(base, local, remote);
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(c.kind, ConflictKind::Frontmatter);
    assert_eq!(
        (c.mine.text.as_str(), c.theirs.text.as_str()),
        ("status: review\n", "status: done\n")
    );
    assert!(c.keep_theirs);
    resolve(&mut s, &c, ConflictKeep::Theirs).unwrap();
    // With the blank line the merge added (R-3.6.24, assumed 2026-12-22, not confirmed).
    assert_eq!(text_of(&fs, N), remote, "from\n{}", merged.text);
    // Found without a record as well.
    let (s, _) = session(&[(N, merged.text.as_str())]);
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!((c.kind, c.keep_theirs), (ConflictKind::Frontmatter, true));
}

#[test]
fn r_3_6_24_a_conflict_is_named_by_its_lines_wherever_they_move() {
    // The id stays while the callout's lines do; a resolved or changed one is `notFound`.
    let (mut s, fs, _) = synced(BASE, LOCAL, REMOTE);
    let before = s.conflicts().unwrap().remove(0);
    let moved = format!("A new first line\n{MERGED}");
    let at = s.read_note(&vp(N)).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp(N),
            expected: Some(at),
            text: moved,
        }],
        &APP,
    )
    .unwrap();
    let after = s.conflicts().unwrap().remove(0);
    assert_eq!(
        (after.id.as_str(), after.line),
        (before.id.as_str(), before.line + 1)
    );
    assert!(after.keep_theirs, "the local text is still right before it");
    resolve(&mut s, &after, ConflictKeep::Theirs).unwrap();
    // With the blank line the merge added (R-3.6.24, assumed 2026-12-22, not confirmed).
    assert_eq!(text_of(&fs, N), format!("A new first line\n{REMOTE}"));
    assert_eq!(
        resolve(&mut s, &after, ConflictKeep::Mine)
            .unwrap_err()
            .code,
        "notFound"
    );
    // Two callouts with the same lines are told apart by their order.
    let twice = format!("{MERGED}{MERGED}");
    let (s, _) = session(&[(N, twice.as_str())]);
    let both = s.conflicts().unwrap();
    assert_eq!(both.len(), 2);
    assert_ne!(both[0].id, both[1].id);
    // Another vault's id is refused.
    let (mut s, _) = session(&[(N, MERGED)]);
    let c = s.conflicts().unwrap().remove(0);
    let other = s.apply_ops(
        &[Op::ResolveConflict {
            vault: "v2".into(),
            path: vp(N),
            conflict: c.id,
            keep: ConflictKeep::Mine,
        }],
        &APP,
    );
    assert_eq!(other.unwrap_err().code, "notFound");
}

#[test]
fn r_3_6_24_a_conflict_copy_of_a_file_is_listed_and_resolved() {
    // R-3.4.15, app-sync §3.5: "Keep this version" (theirs) and "Delete the copy" (mine).
    let (mut s, fs) = session(&[(N, "# N\n")]);
    let photo = vp("img/photo.png");
    let copy = vp("img/photo (conflict 2026-11-25).png");
    for (p, bytes) in [(&photo, &b"mine"[..]), (&copy, &b"theirs"[..])] {
        s.vault
            .write(
                p,
                None,
                &NewContent::Bytes(bytes.to_vec()),
                &Actor::Device("laptop".into()),
            )
            .unwrap();
    }
    // A file named like a copy whose original is missing is no conflict.
    s.vault
        .write(
            &vp("img/lone (conflict 2026-11-25).png"),
            None,
            &NewContent::Bytes(b"x".to_vec()),
            &APP,
        )
        .unwrap();
    s.reload().unwrap();
    let list = s.conflicts().unwrap();
    assert_eq!(list.len(), 1, "{list:#?}");
    let c = &list[0];
    assert_eq!(
        (
            c.kind,
            &c.path,
            c.copy.as_ref(),
            c.note_title.as_str(),
            c.keep_theirs
        ),
        (ConflictKind::Copy, &photo, Some(&copy), "photo.png", true)
    );
    assert_eq!(c.mine.actor, "device:laptop");
    assert_eq!(
        resolve(&mut s, c, ConflictKeep::Both).unwrap_err().code,
        "invalid"
    );
    let done = resolve(&mut s, c, ConflictKeep::Theirs).unwrap();
    assert_eq!(fs.read(&photo).unwrap().as_deref(), Some(&b"theirs"[..]));
    assert_eq!(fs.read(&copy).unwrap(), None);
    assert_eq!(done.changes.len(), 2);
    assert_eq!(s.conflicts().unwrap(), Vec::<Conflict>::new());
    // Delete the copy: the file stays as it is.
    s.vault
        .write(&copy, None, &NewContent::Bytes(b"again".to_vec()), &APP)
        .unwrap();
    s.reload().unwrap();
    let c = s.conflicts().unwrap().remove(0);
    resolve(&mut s, &c, ConflictKeep::Mine).unwrap();
    assert_eq!(fs.read(&photo).unwrap().as_deref(), Some(&b"theirs"[..]));
    assert_eq!(fs.read(&copy).unwrap(), None);
}

#[test]
fn r_3_4_15_a_copy_name_gives_its_file_back() {
    // R-3.4.15: the names `conflict_copy_path` makes, read back.
    use crate::merge::{conflict_copy_of, conflict_copy_path};
    let day = date(2026, 11, 25);
    for name in ["photo.png", "a/b/report.tar.gz", ".hidden", "no-ext"] {
        let p = vp(name);
        let copy = conflict_copy_path(&p, day, &|_| false).unwrap();
        assert_eq!(conflict_copy_of(&copy), Some(p.clone()), "{copy}");
        let second = conflict_copy_path(&p, day, &|q| *q == copy).unwrap();
        assert_eq!(conflict_copy_of(&second), Some(p), "{second}");
    }
    for name in [
        "photo.png",
        "photo (conflict).png",
        "photo (conflict 2026-13-01).png",
        "photo (conflict 2026-11-25 1).png",
        "(conflict 2026-11-25).png",
    ] {
        assert_eq!(conflict_copy_of(&vp(name)), None, "{name}");
    }
}

/// Writes `text` over `n.md` as the app.
fn rewrite(s: &mut Session, text: &str) {
    let at = s.read_note(&vp(N)).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp(N),
            expected: Some(at),
            text: text.into(),
        }],
        &APP,
    )
    .unwrap();
}

#[test]
fn r_3_6_24_keep_theirs_of_a_title_never_overwrites_a_line_typed_under_the_task() {
    // Regression (never lose an edit): a subtask typed between the task and its title callout
    // was taken for the task, overwritten with the remote task line (a second `@id`).
    let base = "- [ ] Call Bob @id(t-aaaa)\n- [ ] next @id(t-nnnn)\n";
    let local = "- [ ] Call Robert @id(t-aaaa)\n- [ ] next @id(t-nnnn)\n";
    let remote = "- [ ] Call Bobby @id(t-aaaa)\n- [ ] next @id(t-nnnn)\n";
    let (mut s, fs, merged) = synced(base, local, remote);
    assert_eq!(merged.conflicts[0].kind, crate::merge::ConflictKind::Title);
    let with_subtask =
        merged
            .text
            .replacen("@id(t-aaaa)\n", "@id(t-aaaa)\n  - [ ] Book venue\n", 1);
    rewrite(&mut s, &with_subtask);
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(c.kind, ConflictKind::Title);
    assert!(!c.keep_theirs, "{with_subtask}");
    let refused = resolve(&mut s, &c, ConflictKeep::Theirs).unwrap_err();
    assert_eq!((refused.code, refused.field), ("conflict", Some("keep")));
    assert_eq!(text_of(&fs, N), with_subtask, "nothing was written");
}

#[test]
fn r_3_6_24_a_title_callout_without_ids_knows_its_task_by_the_record() {
    // Without an `@id` on either line, the record's task line decides; without a record, the
    // task is not known.
    use crate::merge::callout::{Keep, Refused, callouts, plan};
    let record = crate::merge::ConflictInfo {
        kind: crate::merge::ConflictKind::Title,
        line: 2,
        local: "- [ ] Call Robert".into(),
        remote: "- [ ] Call Bobby".into(),
        separated: false,
    };
    let kind = crate::merge::ConflictKind::Title;
    let callout = "  > [!conflict] Remote version — x\n  > - [ ] Call Bobby\n";
    for (above, with_record, ok) in [
        ("- [ ] Call Robert\n", true, true),
        ("- [ ] Call Robert\n  - [ ] Book venue\n", true, false),
        ("- [ ] Call Robert\n", false, false),
    ] {
        let text = format!("{above}{callout}");
        let note = crate::format::ParsedNote::parse(vp(N), text.clone());
        let c = callouts(&note).remove(0);
        let planned = plan(
            &text,
            &note,
            &c,
            kind,
            Keep::Theirs,
            with_record.then_some(&record),
        );
        assert_eq!(planned.is_ok(), ok, "{text}");
        if !ok {
            assert_eq!(planned, Err(Refused::LocalUnknown));
        }
    }
}

#[test]
fn r_3_6_24_a_callout_in_a_fenced_code_block_is_an_example_not_a_conflict() {
    // Regression: a guide quoting the callout format in a code block was listed as a conflict,
    // and Keep mine deleted the example.
    let text =
        "# Guide\n\n```\n> [!conflict] Remote version — Sam's phone\n> Original paragraph\n```\n";
    let (s, _) = session(&[(N, text)]);
    assert_eq!(s.conflicts().unwrap(), Vec::<Conflict>::new());
    // The same lines outside the block are a callout.
    let open = text.replace("```\n", "");
    let (s, _) = session(&[(N, open.as_str())]);
    assert_eq!(s.conflicts().unwrap().len(), 1);
}

#[test]
fn r_3_6_24_a_clash_on_a_line_of_code_is_a_conflict_by_its_merge_record() {
    // Both sides changed a line inside a fenced block: the merge's callout is in the block,
    // and its record says it is a conflict, not an example.
    let base = "# Code\n\n```\nlet x = 1;\n```\n";
    let (s, _, merged) = synced(base, &base.replace("1;", "2;"), &base.replace("1;", "3;"));
    assert_eq!(merged.conflicts.len(), 1, "{}", merged.text);
    let note = crate::format::ParsedNote::parse(vp(N), merged.text.clone());
    assert!(
        crate::merge::callout::callouts(&note)[0].in_code,
        "{}",
        merged.text
    );
    let list = s.conflicts().unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].keep_theirs);
}

#[test]
fn r_3_6_24_a_callout_right_after_a_byte_order_mark_is_found() {
    // The callout reader uses the format's line table (R-3.1.4): a leading BOM is not part of
    // the first line, as for lint.
    let text = "\u{FEFF}> [!conflict] Remote version — device:phone\n> theirs\n\nmine\n";
    let note = crate::format::ParsedNote::parse(vp(N), text.to_owned());
    let found = crate::merge::callout::callouts(&note);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].line, found[0].quoted.as_slice()),
        (1, &["theirs".to_owned()][..])
    );
}

#[test]
fn r_3_6_24_keep_theirs_in_broken_frontmatter_replaces_only_whole_lines() {
    // Regression: the record's local lines were found anywhere in the frontmatter, so
    // `tags: x` matched the end of `subtags: x` and Keep theirs wrote into the middle of it.
    use crate::merge::callout::{Keep, Refused, callouts, plan};
    let record = |local: &str| crate::merge::ConflictInfo {
        kind: crate::merge::ConflictKind::Frontmatter,
        line: 5,
        local: local.into(),
        remote: "tags: y\n".into(),
        separated: true,
    };
    let text = "---\nsubtags: x\n---\n# N\n> [!conflict] Remote version — x\n> tags: y\n\nmore\n";
    let note = crate::format::ParsedNote::parse(vp(N), text.to_owned());
    let c = callouts(&note).remove(0);
    let kind = crate::merge::ConflictKind::Frontmatter;
    assert_eq!(
        plan(
            text,
            &note,
            &c,
            kind,
            Keep::Theirs,
            Some(&record("tags: x\n"))
        ),
        Err(Refused::LocalUnknown)
    );
    // A whole line inside the YAML still is.
    let ok = text.replace("subtags: x", "a: 1\ntags: x");
    let note = crate::format::ParsedNote::parse(vp(N), ok.clone());
    let c = callouts(&note).remove(0);
    let out = crate::merge::callout::resolve(
        &ok,
        &note,
        &c,
        kind,
        Keep::Theirs,
        Some(&record("tags: x\n")),
    )
    .unwrap();
    assert_eq!(out, "---\na: 1\ntags: y\n---\n# N\nmore\n");
}

#[test]
fn r_3_6_24_keep_theirs_on_a_title_whose_id_one_side_lost() {
    // Regression (proptest r_3_6_24_every_callout_resolves_after_raw_line_edits, 2026-12-25):
    // a raw edit put an id-less task line where `t-1003` was, the other side retitled `t-1003`,
    // and the merge's title callout could not be resolved by Keep theirs, because the line above
    // had no `@id` and the quote had one. The merge record names the line, so it decides. The
    // mirrored case, a raw edit on the remote side that took the id away (the line above keeps
    // `@id(t-1003)`, the quote has none), is decided the same way.
    use crate::merge::callout::{Keep, callouts, resolve};
    for (local, quote) in [
        ("- [ ] report @p(medium)", "- [ ] bug report w3 @id(t-1003)"),
        ("- [ ] report @p(medium) @id(t-1003)", "- [ ] bug report w3"),
    ] {
        let text = format!("{local}\n  > [!conflict] Remote version — x\n  > {quote}\n\nmore\n");
        let record = |local: &str| crate::merge::ConflictInfo {
            kind: crate::merge::ConflictKind::Title,
            line: 2,
            local: local.into(),
            remote: quote.into(),
            separated: true,
        };
        let note = crate::format::ParsedNote::parse(vp(N), text.clone());
        let c = callouts(&note).remove(0);
        let kind = crate::merge::ConflictKind::Title;
        let out = resolve(&text, &note, &c, kind, Keep::Theirs, Some(&record(local))).unwrap();
        assert_eq!(out, format!("{quote}\nmore\n"), "{local}");
        // A record of another line, or none, still leaves it to the ids: refused.
        for other in [Some(record("- [ ] other")), None] {
            assert!(
                resolve(&text, &note, &c, kind, Keep::Theirs, other.as_ref()).is_err(),
                "{local}"
            );
        }
    }
}

#[test]
fn r_3_6_24_a_renamed_note_keeps_its_merge_record() {
    // Regression: the merge record stays under the path the note had then; a rename after the
    // merge turned Keep theirs off and named the renamer as mine (R-3.3.79: a note's records
    // follow its renames).
    let (mut s, fs, _) = synced(BASE, LOCAL, REMOTE);
    let before = s.conflicts().unwrap().remove(0);
    let at = s.read_note(&vp(N)).unwrap().hash;
    s.vault
        .rename(
            &vp(N),
            &vp("Plans/Plan.md"),
            &at,
            &Actor::Device("phone".into()),
        )
        .unwrap();
    s.reload().unwrap();
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(c.path, vp("Plans/Plan.md"));
    assert!(c.keep_theirs);
    assert_eq!(
        (c.mine.clone(), c.theirs.clone()),
        (before.mine, before.theirs)
    );
    assert_eq!((c.mine.actor.as_str(), c.mine.at), ("app", NOW));
    resolve(&mut s, &c, ConflictKeep::Theirs).unwrap();
    assert_eq!(text_of(&fs, "Plans/Plan.md"), REMOTE);
}

#[test]
fn r_3_6_24_callout_times_are_read_in_the_zone_they_were_written_in() {
    // R-3.4.24: a callout's time is written and read in the vault's zone, whatever the
    // viewer's (UTC here): 14:02 UTC is 15:02 in Berlin in November.
    let (s, _, merged) = synced_in("Europe/Berlin", BASE, LOCAL, REMOTE);
    assert!(
        merged.text.contains("device:phone, 2026-11-25 15:02\n"),
        "{}",
        merged.text
    );
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(c.theirs.at, REMOTE_AT);
    // A zone the vault does not know is UTC for writer and reader alike.
    let (s, _, merged) = synced_in("Nowhere/Unknown", BASE, LOCAL, REMOTE);
    assert!(
        merged.text.contains("device:phone, 2026-11-25 14:02\n"),
        "{}",
        merged.text
    );
    assert_eq!(s.conflicts().unwrap()[0].theirs.at, REMOTE_AT);
}

#[test]
fn r_3_6_24_a_sync_tool_merge_writes_its_callout_time_in_the_vault_s_zone() {
    // R-3.6.142's Merge writes a callout without a merge record: its time comes only from the
    // header, so it is written in the vault's zone (Berlin) and not the viewer's (UTC).
    let (mut s, fs) = session_configured(
        Arc::new(MemoryFs::new()),
        VaultConfig::new("Personal", "Europe/Berlin"),
        &[("Plan.md", "# Plan\n\nOnly here\n")],
    );
    let copy = "Plan (Sam's conflicted copy 2026-12-03).md";
    fs.write_atomic(&vp(copy), b"# Plan\n\nOnly there\n")
        .unwrap();
    s.reload().unwrap();
    let card = s.sync_conflicts().unwrap().remove(0);
    s.resolve_sync_conflict(
        &ResolveSyncConflict {
            path: card.path.clone(),
            copy: Some(vp(copy)),
            choice: SyncConflictChoice::Merge,
            this_hash: card.this_hash,
            other_hash: card.other_hash,
        },
        &APP,
    )
    .unwrap();
    let c = s.conflicts().unwrap().remove(0);
    let now = s.vault.clock().now().as_second();
    let minute = Timestamp::from_second(now - now.rem_euclid(60)).unwrap();
    assert_eq!(c.theirs.at, minute, "{}", text_of(&fs, "Plan.md"));
}

#[test]
fn r_3_6_24_a_header_without_a_time_falls_back_to_the_record_then_to_mine() {
    // The remote side's time is the header's; without one, the merge record's; without a
    // record, the local side's.
    let no_time = |t: &str| t.replace(", 2026-11-25 14:02", "");
    let (mut s, _, merged) = synced(BASE, LOCAL, REMOTE);
    rewrite(&mut s, &no_time(&merged.text));
    // The rewrite made a newer record; the merge's is the one that wrote the callout.
    let merge_time = s
        .vault
        .history()
        .records()
        .unwrap()
        .into_iter()
        .rev()
        .find(|r| !r.conflicts.is_empty())
        .unwrap()
        .time;
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(
        (c.theirs.actor.as_str(), c.theirs.at),
        ("device:phone", merge_time)
    );
    let (s, _) = session(&[(N, no_time(MERGED).as_str())]);
    let c = s.conflicts().unwrap().remove(0);
    assert_eq!(c.theirs.at, c.mine.at);
    assert_eq!(c.theirs.actor, "device:phone");
}

#[test]
fn r_3_6_24_a_copy_rewritten_after_keep_theirs_wrote_the_file_keeps_the_file_s_change() {
    // Regression: the copy's delete failed after its content was written over the file, and
    // the error dropped the write's change id: no Undo. Now the write stands, the copy stays
    // and is listed again (as R-3.6.142's Keep other).
    let fs = Arc::new(crate::vault::TestFs::default());
    let (mut s, fs) = session_on(fs, &[(N, "# N\n")]);
    let photo = vp("img/photo.png");
    let copy = "img/photo (conflict 2026-11-25).png";
    for (p, bytes) in [(&photo, &b"mine"[..]), (&vp(copy), &b"theirs"[..])] {
        s.vault
            .write(p, None, &NewContent::Bytes(bytes.to_vec()), &APP)
            .unwrap();
    }
    s.reload().unwrap();
    let c = s.conflicts().unwrap().remove(0);
    // A sync round writes the copy again between the write and the delete: on the copy's
    // second read from here (the first is reading what to write).
    fs.on_later_read(copy, 1, copy, "again");
    let done = resolve(&mut s, &c, ConflictKeep::Theirs).unwrap();
    assert!(
        fs.trigger.lock().unwrap().is_none(),
        "the copy was rewritten"
    );
    assert_eq!(
        fs.inner.read(&photo).unwrap().as_deref(),
        Some(&b"theirs"[..])
    );
    assert_eq!(
        fs.inner.read(&vp(copy)).unwrap().as_deref(),
        Some(&b"again"[..])
    );
    assert_eq!(s.conflicts().unwrap().len(), 1, "the copy is listed again");
    s.undo(&done.change.unwrap().to_string(), &APP).unwrap();
    assert_eq!(
        fs.inner.read(&photo).unwrap().as_deref(),
        Some(&b"mine"[..])
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// R-3.6.24, R-3.4.14, R-3.1.1: through the session, any merged text edit resolved with any
    /// choice leaves no callout, is one write that round-trips through the format, and "both"
    /// keeps every line of both sides.
    #[test]
    fn r_3_6_24_any_choice_resolves_the_callout_and_keeps_what_it_says(
        lines in proptest::collection::vec("[a-z ]{0,8}", 1..5),
        local_edit in "[a-z]{1,6}",
        remote_edit in "[a-z]{1,6}",
        at in 0usize..5,
        keep in prop_oneof![Just(ConflictKeep::Mine), Just(ConflictKeep::Theirs), Just(ConflictKeep::Both)],
    ) {
        let at = at % lines.len();
        let note = |edit: Option<&str>| -> String {
            lines
                .iter()
                .enumerate()
                .map(|(i, l)| match edit {
                    Some(e) if i == at => format!("{l}{e}!\n"),
                    _ => format!("{l}\n"),
                })
                .collect()
        };
        let base = format!("# T\n\n{}", note(None));
        let local = format!("# T\n\n{}", note(Some(&local_edit)));
        let remote = format!("# T\n\n{}", note(Some(&format!("{remote_edit}?"))));
        let (mut s, fs, merged) = synced(&base, &local, &remote);
        let list = s.conflicts().unwrap();
        prop_assert_eq!(list.len(), merged.conflicts.len());
        let Some(c) = list.first() else { return Ok(()) };
        prop_assert!(c.keep_theirs);
        resolve(&mut s, c, keep).unwrap();
        let out = text_of(&fs, N);
        prop_assert!(!out.contains("[!conflict]"), "{}", out);
        let parsed = crate::format::ParsedNote::parse(vp(N), out.clone());
        prop_assert_eq!(parsed.source(), out.as_str());
        let has = |side: &str| side.lines().all(|l| out.lines().any(|o| o == l));
        match keep {
            ConflictKeep::Mine => prop_assert!(has(&local), "{}", out),
            ConflictKeep::Theirs => prop_assert!(has(&remote), "{}", out),
            ConflictKeep::Both => prop_assert!(has(&local) && has(&remote), "{}", out),
        }
    }

    /// The callout reader never panics, whatever the text, and finds what it reads again.
    #[test]
    fn r_3_6_24_reading_callouts_never_panics(prefix in "\\PC{0,40}", quote in proptest::collection::vec("\\PC{0,12}", 0..4), suffix in "\\PC{0,40}", crlf: bool) {
        use crate::merge::callout::{Keep, callouts, resolve};
        let nl = if crlf { "\r\n" } else { "\n" };
        let mut text = format!("{prefix}{nl}> [!conflict] Remote version — x, 2026-11-25 14:02{nl}");
        for q in &quote {
            text.push_str("> ");
            text.push_str(q);
            text.push_str(nl);
        }
        text.push_str(&suffix);
        let note = crate::format::ParsedNote::parse(vp(N), text.clone());
        for c in callouts(&note) {
            let kind = crate::merge::callout::guess_kind(&text, &note, &c);
            let record = crate::merge::ConflictInfo {
                kind,
                line: c.line,
                local: prefix.clone(),
                remote: c.quoted.join("\n"),
                separated: crlf,
            };
            for keep in [Keep::Mine, Keep::Theirs, Keep::Both] {
                let _ = resolve(&text, &note, &c, kind, keep, Some(&record));
            }
        }
    }
}
