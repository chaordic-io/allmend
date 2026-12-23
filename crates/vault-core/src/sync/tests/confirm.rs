// SPDX-License-Identifier: AGPL-3.0-or-later
//! Server-confirmed claims (R-3.4.30) over the in-process server: of two devices claiming one
//! task, exactly one wins; a claim the server refuses as out of date is put back and decided
//! again on the server's version; offline, nothing is claimed. The same flow against a real
//! `allmend-server` is in `crates/vault-cli/tests/claims.rs`.

use std::sync::Arc;

use super::*;
use crate::history::{Actor, ChangeFilter, ClaimAction};
use crate::ids::TaskId;
use crate::ops::{ClaimRefusal, Claimant, TaskRef};
use crate::session::{ClaimResult, ReleaseResult, Session};
use crate::vault::{ClaimMode, NewContent};

const TASKS: &str = "# Inbox\n- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n";

/// A device of [`super::device`] with a session over its vault, as the CLI has one.
struct Device {
    session: Session,
    client: Arc<SyncClient>,
    transport: MemoryTransport,
}

fn device(server: &MemoryServer, name: &str, init: bool) -> Device {
    let d = super::device(server, name, init);
    Device {
        session: Session::from_vault("v1", d.vault.clone()),
        client: d.client,
        transport: d.transport,
    }
}

fn instance(name: &str) -> Claimant {
    Claimant {
        by: Some("agent:claude".into()),
        instance: Some(name.into()),
        mode: Some(ClaimMode::Assigned),
    }
}

fn bug(s: &Session) -> TaskRef {
    let t = s
        .index()
        .task_by_id(&TaskId::parse("t-bugs").unwrap())
        .unwrap();
    TaskRef {
        path: t.note_path().clone(),
        index: t.position(),
    }
}

/// A local claim as the CLI runs it inside a confirmed write: re-read, claim, report the change.
fn local_claim(
    s: &mut Session,
    who: &Claimant,
) -> Result<(ClaimResult, Option<crate::history::ChangeRecord>), crate::session::SessionError> {
    s.refresh().unwrap();
    let r = s.claim(&bug(s), who, false, &Actor::Agent("claude".into()))?;
    let change = match &r {
        ClaimResult::Claimed { change, .. } => Some((**change).clone()),
        _ => None,
    };
    Ok((r, change))
}

/// A local release as the CLI runs it inside a confirmed write.
fn local_release(
    s: &mut Session,
    who: &Claimant,
) -> Result<(ReleaseResult, Option<crate::history::ChangeRecord>), crate::session::SessionError> {
    s.refresh().unwrap();
    let r = s.release(&bug(s), who, &Actor::Agent("claude".into()))?;
    let change = match &r {
        ReleaseResult::Released { change, .. } => Some((**change).clone()),
        _ => None,
    };
    Ok((r, change))
}

/// A client on `d`'s vault over a [`super::Hooked`] transport, to interfere with its pushes.
fn hooked(d: &Device) -> (Arc<super::Hooked>, SyncClient) {
    let t = super::Hooked::new(d.transport.clone());
    let client = SyncClient::new(
        d.session.vault().clone(),
        t.clone(),
        SyncOptions::new("a".parse().unwrap(), "a's device"),
    );
    (t, client)
}

fn inbox(d: &Device) -> String {
    d.session
        .vault()
        .read(&p("Inbox.md"))
        .unwrap()
        .unwrap()
        .content
}

/// The claim notes of `d`'s history, in order.
fn notes(d: &Device) -> Vec<ClaimAction> {
    d.session
        .changes(&ChangeFilter::default())
        .unwrap()
        .iter()
        .filter_map(|r| r.claim.as_ref().map(|c| c.action))
        .collect()
}

/// Replaces `vault`'s Inbox.md with `text`, as the CLI writes.
fn write_text(
    vault: &crate::vault::Vault,
    text: &str,
) -> Result<crate::vault::WriteOutcome, crate::vault::VaultError> {
    let current = vault.read(&p("Inbox.md")).unwrap().map(|v| v.hash);
    vault.write(
        &p("Inbox.md"),
        current.as_ref(),
        &NewContent::Text(text.into()),
        &Actor::Cli,
    )
}

/// Replaces `d`'s Inbox.md with `text`, as the CLI writes.
fn put_inbox(d: &Device, text: &str) {
    write_text(d.session.vault(), text).unwrap();
}

/// Inbox.md as the server has it.
fn on_server(server: &MemoryServer) -> String {
    let (_, manifest) = server.snapshot();
    let blob = server
        .blob(&manifest.get(&"Inbox.md".parse().unwrap()).unwrap())
        .unwrap();
    String::from_utf8(blob).unwrap()
}

/// `d`'s claim of the task as instance `one` through `client`, which must win.
fn claimed_by_one(client: &SyncClient, d: &mut Device) {
    let one = instance("one");
    let won = client
        .confirmed(&mut || local_claim(&mut d.session, &one))
        .unwrap();
    assert!(matches!(won, ClaimResult::Claimed { .. }), "{won:?}");
}

/// Two devices synced with the task on both.
fn two_devices() -> (MemoryServer, Device, Device) {
    two_devices_with(TASKS)
}

/// Two devices synced with `tasks` as Inbox.md on both.
fn two_devices_with(tasks: &str) -> (MemoryServer, Device, Device) {
    let server = MemoryServer::new();
    let mut a = device(&server, "a", true);
    let inbox = p("Inbox.md");
    let current = a.session.vault().read(&inbox).unwrap().map(|v| v.hash);
    a.session
        .vault()
        .write(
            &inbox,
            current.as_ref(),
            &NewContent::Text(tasks.into()),
            &Actor::Cli,
        )
        .unwrap();
    a.client.sync().unwrap();
    let mut b = device(&server, "b", false);
    b.client.sync().unwrap();
    a.session.refresh().unwrap();
    b.session.refresh().unwrap();
    (server, a, b)
}

#[test]
fn r_3_4_30_of_two_devices_claiming_one_task_one_wins() {
    // R-3.4.30: A's claim is committed by the server; B pulls first, sees it held, is refused
    // with the holder, and writes nothing.
    let (server, mut a, mut b) = two_devices();
    let one = instance("one");
    let won = a
        .client
        .confirmed(&mut || local_claim(&mut a.session, &one))
        .unwrap();
    assert!(matches!(won, ClaimResult::Claimed { .. }), "{won:?}");
    assert!(on_server(&server).contains("@status(In progress)"));
    let two = instance("two");
    let lost = b
        .client
        .confirmed(&mut || local_claim(&mut b.session, &two))
        .unwrap();
    let ClaimResult::Refused(ClaimRefusal::Held { hold }) = lost else {
        panic!("{lost:?}")
    };
    assert_eq!(hold.by, vec!["agent:claude".to_owned()]);
}

#[test]
fn r_3_4_30_a_claim_the_server_refuses_as_out_of_date_is_put_back_and_decided_again() {
    // R-3.4.30: B decides on its old version (A's claim lands on the server between B's pull
    // and B's push); the server refuses B's push, B's claim is put back (history: a release),
    // the pull brings A's version and B decides again: refused, held by A's instance.
    let (_server, mut a, mut b) = two_devices();
    let two = instance("two");
    let mut first = true;
    let result = b.client.confirmed(&mut || {
        if first {
            first = false;
            let one = instance("one");
            let won = a
                .client
                .confirmed(&mut || local_claim(&mut a.session, &one))
                .unwrap();
            assert!(matches!(won, ClaimResult::Claimed { .. }));
            // B's view is still from before A's claim.
            let r = b.session.claim(
                &bug(&b.session),
                &two,
                false,
                &Actor::Agent("claude".into()),
            )?;
            let change = match &r {
                ClaimResult::Claimed { change, .. } => Some((**change).clone()),
                _ => None,
            };
            return Ok((r, change));
        }
        local_claim(&mut b.session, &two)
    });
    let ClaimResult::Refused(ClaimRefusal::Held { .. }) = result.unwrap() else {
        panic!()
    };
    let notes: Vec<ClaimAction> = b
        .session
        .changes(&ChangeFilter::default())
        .unwrap()
        .iter()
        .filter_map(|r| r.claim.as_ref().map(|c| c.action))
        .collect();
    assert_eq!(notes, vec![ClaimAction::Claim, ClaimAction::Release]);
    let text = b.session.read_note(&p("Inbox.md")).unwrap().text;
    assert_eq!(text.matches("@assign(").count(), 1, "{text}");
    assert!(text.contains("@status(In progress)"), "{text}");
}

#[test]
fn r_3_4_30_offline_nothing_is_claimed() {
    // R-3.4.30: the server cannot be reached: the claim is refused and the file is as it was.
    let (_server, mut a, _b) = two_devices();
    a.transport.set_online(false);
    let before = a.session.read_note(&p("Inbox.md")).unwrap().text;
    let one = instance("one");
    let err = a
        .client
        .confirmed(&mut || local_claim(&mut a.session, &one))
        .unwrap_err();
    let ConfirmError::Sync(e) = err else {
        panic!("{err:?}")
    };
    assert!(is_offline(&e), "{e:?}");
    a.session.refresh().unwrap();
    assert_eq!(a.session.read_note(&p("Inbox.md")).unwrap().text, before);
    // Offline after the write (the push cannot reach the server): the change is put back.
    a.transport.set_online(true);
    let transport = a.transport.clone();
    let err = a
        .client
        .confirmed(&mut || {
            let r = local_claim(&mut a.session, &one);
            transport.set_online(false);
            r
        })
        .unwrap_err();
    assert!(
        matches!(&err, ConfirmError::Sync(e) if is_offline(e)),
        "{err:?}"
    );
    a.session.refresh().unwrap();
    assert_eq!(a.session.read_note(&p("Inbox.md")).unwrap().text, before);
    assert!(a.session.hold(&p("Inbox.md"), 0).is_none());
}

/// A task nobody is assigned to, for claims in the `unassigned` mode, which add the assignee.
const FREE: &str = "# Inbox\n- [ ] Fix bug @id(t-bugs)\n- [ ] Other @id(t-othr)\n";

fn unassigned(name: &str) -> Claimant {
    Claimant {
        mode: Some(ClaimMode::Unassigned),
        ..instance(name)
    }
}

/// A's confirmed claim of the free task, by instance `one` in the `unassigned` mode.
fn claimed_free() -> (MemoryServer, Device, Device) {
    let (server, mut a, mut b) = two_devices_with(FREE);
    claim_free_by_one(&mut a);
    b.client.sync().unwrap();
    b.session.refresh().unwrap();
    (server, a, b)
}

/// `d`'s confirmed claim of the free task by instance `one` in the `unassigned` mode, which
/// adds it to `@assign`.
fn claim_free_by_one(d: &mut Device) {
    let one = unassigned("one");
    let won = d
        .client
        .confirmed(&mut || local_claim(&mut d.session, &one))
        .unwrap();
    assert!(matches!(won, ClaimResult::Claimed { .. }), "{won:?}");
    assert!(inbox(d).contains("@assign(agent:claude)"), "{}", inbox(d));
}

/// `d`'s history has the claim and its release, and the task is no longer held.
fn assert_claim_ended(d: &mut Device) {
    assert_eq!(notes(d), vec![ClaimAction::Claim, ClaimAction::Release]);
    d.session.refresh().unwrap();
    let at = bug(&d.session);
    assert!(d.session.hold(&at.path, at.index).is_none());
}

#[test]
fn r_3_4_30_a_release_the_server_refuses_as_out_of_date_is_decided_again_on_the_claim() {
    // R-3.4.30, R-3.3.79: regression, putting a release back wrote a second release note, so
    // the restored claim no longer stood and the retried release left the assignee the claim
    // had added. B edits another task of the note between A's pull and A's push.
    let (_server, mut a, b) = claimed_free();
    let one = unassigned("one");
    let mut first = true;
    let client = a.client.clone();
    let released = client
        .confirmed(&mut || {
            if first {
                first = false;
                put_inbox(&b, &inbox(&b).replace("Other", "Other, edited"));
                b.client.sync().unwrap();
            }
            local_release(&mut a.session, &one)
        })
        .unwrap();
    assert!(
        matches!(released, ReleaseResult::Released { .. }),
        "{released:?}"
    );
    let text = inbox(&a);
    assert!(!text.contains("@assign("), "{text}");
    assert!(!text.contains("@status("), "{text}");
    assert!(text.contains("Other, edited"), "{text}");
    assert_eq!(
        notes(&a),
        vec![
            ClaimAction::Claim,
            ClaimAction::Release,
            ClaimAction::Claim,
            ClaimAction::Release
        ]
    );
}

#[test]
fn r_3_4_30_offline_a_release_is_put_back_and_the_claim_still_stands() {
    // R-3.4.30: the release cannot reach the server: the claimed text is back, and history
    // shows the claim standing for the same instance, so the release can be retried.
    let (_server, mut a, _b) = claimed_free();
    let claimed = inbox(&a);
    let one = unassigned("one");
    let transport = a.transport.clone();
    let client = a.client.clone();
    let err = client
        .confirmed(&mut || {
            let r = local_release(&mut a.session, &one);
            transport.set_online(false);
            r
        })
        .unwrap_err();
    assert!(
        matches!(&err, ConfirmError::Sync(e) if is_offline(e)),
        "{err:?}"
    );
    assert_eq!(inbox(&a), claimed);
    a.session.refresh().unwrap();
    let hold = a.session.hold(&p("Inbox.md"), 0).unwrap();
    assert_eq!(hold.instance.as_deref(), Some("one"));
    a.transport.set_online(true);
    let released = client
        .confirmed(&mut || local_release(&mut a.session, &one))
        .unwrap();
    assert!(
        matches!(released, ReleaseResult::Released { .. }),
        "{released:?}"
    );
    assert!(!inbox(&a).contains("@assign("), "{}", inbox(&a));
}

#[test]
fn r_3_4_30_a_committed_claim_counts_when_the_pull_after_it_fails() {
    // R-3.4.30: regression, a pull failing right after the server committed the claim was
    // reported as a failed claim, though it stood everywhere.
    let (server, mut a, _b) = two_devices();
    let (t, client) = hooked(&a);
    let inner = t.inner.clone();
    *t.after_push.lock().unwrap() = Some(Box::new(move || inner.set_online(false)));
    claimed_by_one(&client, &mut a);
    assert_eq!(on_server(&server), inbox(&a));
    a.session.refresh().unwrap();
    let hold = a.session.hold(&p("Inbox.md"), 0).unwrap();
    assert_eq!(hold.instance.as_deref(), Some("one"));
}

#[test]
fn r_3_4_25_a_claim_whose_answer_was_lost_is_retried_with_the_same_change_id() {
    // R-3.4.25, R-3.4.30: regression, a push the server committed whose answer was lost was put
    // back locally, leaving the claim on the server; the retry with the saved change id is
    // answered with the committed revision.
    let (server, mut a, _b) = two_devices();
    let (t, client) = hooked(&a);
    t.lose_answer_once
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let head = server.snapshot().0;
    claimed_by_one(&client, &mut a);
    let ids = t.change_ids.lock().unwrap().clone();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(ids[0], ids[1]);
    assert_eq!(server.snapshot().0.get(), head.get() + 1);
    assert_eq!(notes(&a), vec![ClaimAction::Claim]);
}

#[test]
fn r_3_4_25_a_claim_whose_blob_the_server_misses_is_uploaded_and_pushed_again() {
    // R-3.4.25: the server answers blobs_missing to the claim's push.
    let (_server, mut a, _b) = two_devices();
    let (t, client) = hooked(&a);
    t.hide_missing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    claimed_by_one(&client, &mut a);
    assert_eq!(t.blobs_missing.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(t.pushes(), 2);
}

#[test]
fn r_3_4_30_a_claim_the_server_refuses_as_too_large_is_put_back() {
    // R-3.4.22, R-3.4.30: a file the server cannot hold can never be committed.
    let (server, mut a, _b) = two_devices();
    let before = inbox(&a);
    server.set_max_blob_bytes(Some(8));
    let one = instance("one");
    let err = a
        .client
        .confirmed(&mut || local_claim(&mut a.session, &one))
        .unwrap_err();
    assert!(
        matches!(&err, ConfirmError::Sync(SyncError::Busy(_))),
        "{err:?}"
    );
    assert_eq!(inbox(&a), before);
    a.session.refresh().unwrap();
    assert!(a.session.hold(&p("Inbox.md"), 0).is_none());
}

#[test]
fn r_3_4_30_a_claim_that_conflicts_every_time_is_put_back_and_busy() {
    // R-3.4.30: the file kept moving for every attempt.
    let (_server, mut a, _b) = two_devices();
    let before = inbox(&a);
    let (t, client) = hooked(&a);
    t.always_conflict
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let one = instance("one");
    let err = client
        .confirmed(&mut || local_claim(&mut a.session, &one))
        .unwrap_err();
    assert_eq!(err, ConfirmError::Sync(SyncError::Busy("claim".into())));
    assert_eq!(inbox(&a), before);
    a.session.refresh().unwrap();
    assert!(a.session.hold(&p("Inbox.md"), 0).is_none());
}

#[test]
fn r_3_4_23_a_claim_over_wrong_bases_starts_from_the_head_and_wins() {
    // R-3.4.23, R-3.4.30: regression, with wrong bases every claim push conflicted and the
    // pull brought nothing new, so the claim ended busy where a round recovers.
    let (_server, mut a, _b) = two_devices();
    let mut state = a.client.state().unwrap();
    state.bases = wire::Manifest::new();
    state.save(a.session.vault().fs().as_ref()).unwrap();
    let one = instance("one");
    let client = a.client.clone();
    let won = client
        .confirmed(&mut || local_claim(&mut a.session, &one))
        .unwrap();
    assert!(matches!(won, ClaimResult::Claimed { .. }), "{won:?}");
}

#[test]
fn r_3_4_30_a_later_edit_stays_when_the_claim_is_put_back() {
    // R-3.4.30: the file was edited between the claim's write and its put-back: the later
    // edit stays, for a claim and for a plain write alike.
    let (_server, mut a, _b) = two_devices();
    let edited = TASKS.replace("Fix bug", "Fix the bug");
    for claim in [true, false] {
        let (t, client) = hooked(&a);
        let inner = t.inner.clone();
        let vault = a.session.vault().clone();
        let text = edited.clone();
        *t.before_push.lock().unwrap() = Some(Box::new(move || {
            inner.set_online(false);
            write_text(&vault, &text).unwrap();
        }));
        let one = instance("one");
        let err = if claim {
            client
                .confirmed(&mut || local_claim(&mut a.session, &one).map(|(_, c)| ((), c)))
                .unwrap_err()
                .to_string()
        } else {
            let vault = a.session.vault().clone();
            client
                .confirmed(&mut || {
                    let out = write_text(&vault, "# Inbox\n")?;
                    Ok::<_, crate::vault::VaultError>(((), out.change().cloned()))
                })
                .unwrap_err()
                .to_string()
        };
        assert_ne!(err, "");
        assert_eq!(inbox(&a), edited, "claim: {claim}");
        a.transport.set_online(true);
        put_inbox(&a, TASKS);
        a.client.sync().unwrap();
    }
}

#[test]
fn r_3_4_30_offline_a_plain_confirmed_write_is_put_back() {
    // R-3.4.30: a confirmed write without a claim note is put back as it was, with no note.
    let (_server, a, _b) = two_devices();
    let vault = a.session.vault().clone();
    let transport = a.transport.clone();
    let err = a
        .client
        .confirmed(&mut || {
            let out = write_text(&vault, "# Inbox\n")?;
            transport.set_online(false);
            Ok::<_, crate::vault::VaultError>(((), out.change().cloned()))
        })
        .unwrap_err();
    assert!(
        matches!(&err, ConfirmError::Sync(e) if is_offline(e)),
        "{err:?}"
    );
    assert_eq!(inbox(&a), TASKS);
    assert_eq!(notes(&a), Vec::<ClaimAction>::new());
}

/// Two devices synced with [`TASKS`] in a vault with `statuses = []`.
fn two_devices_without_statuses() -> (MemoryServer, Device, Device) {
    two_devices_without_statuses_with(TASKS)
}

/// Two devices synced with `tasks` as Inbox.md in a vault with `statuses = []`.
fn two_devices_without_statuses_with(tasks: &str) -> (MemoryServer, Device, Device) {
    let server = MemoryServer::new();
    let new = |name: &str, init: bool| {
        let d = super::device_with(&server, name, init, Vec::new());
        Device {
            session: Session::from_vault("v1", d.vault.clone()),
            client: d.client,
            transport: d.transport,
        }
    };
    let mut a = new("a", true);
    put_inbox(&a, tasks);
    a.client.sync().unwrap();
    let mut b = new("b", false);
    b.client.sync().unwrap();
    a.session.refresh().unwrap();
    b.session.refresh().unwrap();
    assert_eq!(inbox(&b), tasks);
    (server, a, b)
}

#[test]
fn r_3_4_30_two_devices_claiming_without_a_file_change_are_both_refused() {
    // R-3.4.30 (confirmed 2026-12-08; kept over Q11's known limit, assumed 2026-12-22): without
    // statuses and with the claimant already assigned, a claim changes nothing in the file, so
    // the server cannot settle it. Each device is refused before it writes: no file change, no
    // claim note, nothing on the server.
    let (server, mut a, mut b) = two_devices_without_statuses();
    for (d, name) in [(&mut a, "one"), (&mut b, "two")] {
        let who = instance(name);
        let session = &mut d.session;
        let r = d
            .client
            .confirmed(&mut || {
                session.refresh().unwrap();
                let at = bug(session);
                let r =
                    session.claim_for_server(&at, &who, false, &Actor::Agent("claude".into()))?;
                Ok::<_, crate::session::SessionError>((r, None))
            })
            .unwrap();
        assert_eq!(
            r,
            ClaimResult::Refused(ClaimRefusal::Unconfirmable),
            "{name}"
        );
        assert!(r_text(&r).contains("can't confirm"), "{name}");
        // The message users and agents see is the one R-3.4.30 quotes, word for word.
        assert!(
            SPEC.contains(&format!("\"{}\"", r_text(&r))),
            "{name}: R-3.4.30 quotes a different message than {:?}",
            r_text(&r)
        );
        assert_eq!(inbox(d), TASKS, "{name}");
        assert_eq!(notes(d), Vec::<ClaimAction>::new(), "{name}");
    }
    assert_eq!(on_server(&server), TASKS);
}

/// The spec, whose R-3.4.30 quotes the `unconfirmable` refusal.
const SPEC: &str = include_str!("../../../../../docs/SPEC.md");

fn r_text(r: &ClaimResult) -> String {
    match r {
        ClaimResult::Refused(reason) => reason.to_string(),
        other => format!("{other:?}"),
    }
}

#[test]
fn r_3_4_30_a_confirmed_write_that_changes_nothing_in_the_file_does_not_count() {
    // R-3.4.30 (owner 2026-12-21, Q11: push_one says so): a record whose file is what the server
    // has already reaches no server, so it is not reported as committed: it is put back (its
    // claim note turned into a release, so no claim stands) and the write is unconfirmed.
    let (server, mut a, _b) = two_devices_without_statuses();
    let one = instance("one");
    let err = a
        .client
        .confirmed(&mut || local_claim(&mut a.session, &one))
        .unwrap_err();
    assert!(
        matches!(&err, ConfirmError::Sync(SyncError::Unconfirmed(path)) if path == "Inbox.md"),
        "{err:?}"
    );
    assert_eq!(inbox(&a), TASKS);
    assert_claim_ended(&mut a);
    assert_eq!(on_server(&server), TASKS);
}

#[test]
fn r_3_4_30_a_release_with_nothing_to_push_ends_the_local_only_claim() {
    // R-3.4.30 (owner 2026-12-21, Q12 of docs/proposals/review-answers-2026-12-21.md):
    // regression, a confirmed release whose file has nothing to push was put back (its note
    // turned back into the claim) and failed as unconfirmed, on every retry, so the task stayed
    // held until stale. The claim it ends changed nothing in the file and never reached the
    // server: made here as the old code path made it, locally before a server confirmed claims
    // (no statuses, the claimant already assigned, so it assigned no one). The release counts
    // locally: its note is kept, the hold ends, the file and the server are unchanged.
    let (server, mut a, _b) = two_devices_without_statuses();
    let one = instance("one");
    let (claimed, _) = local_claim(&mut a.session, &one).unwrap();
    assert!(
        matches!(claimed, ClaimResult::Claimed { .. }),
        "{claimed:?}"
    );
    assert_eq!(inbox(&a), TASKS);
    a.session.refresh().unwrap();
    let at = bug(&a.session);
    let hold = a.session.hold(&at.path, at.index).unwrap();
    assert_eq!(hold.instance.as_deref(), Some("one"));
    // A round now: the claim note has no file change to push.
    a.client.sync().unwrap();
    assert_eq!(on_server(&server), TASKS);

    let released = a
        .client
        .confirmed(&mut || local_release(&mut a.session, &one))
        .unwrap();
    assert!(
        matches!(released, ReleaseResult::Released { .. }),
        "{released:?}"
    );
    assert_claim_ended(&mut a);
    assert_eq!(inbox(&a), TASKS);
    assert_eq!(on_server(&server), TASKS);
    // Released, the agent can release again only as not held.
    let again = a
        .client
        .confirmed(&mut || local_release(&mut a.session, &one))
        .unwrap();
    assert_eq!(again, ReleaseResult::NotHeld);
}

#[test]
fn r_3_4_30_a_claim_that_changes_nothing_in_the_file_is_held_only_in_its_own_folder() {
    // R-3.4.30, docs/spec/04-sync.md "Claims" (review question Q11, the known limit,
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): a claim that
    // changes nothing in the file, made without the server (as before a server was set), never
    // reaches it. Its own device holds the task; the other device sees it free, and a person's
    // claim there, which assigns them and so is confirmed by the server, wins as well.
    let (server, mut a, mut b) = two_devices_without_statuses();
    let (claimed, _) = local_claim(&mut a.session, &instance("one")).unwrap();
    assert!(
        matches!(claimed, ClaimResult::Claimed { .. }),
        "{claimed:?}"
    );
    a.client.sync().unwrap();
    assert_eq!(on_server(&server), TASKS);
    b.client.sync().unwrap();
    b.session.refresh().unwrap();
    let at = bug(&b.session);
    assert!(b.session.hold(&at.path, at.index).is_none());

    let sam = Claimant {
        by: Some("sam".into()),
        instance: None,
        mode: None,
    };
    let session = &mut b.session;
    let won = b
        .client
        .confirmed(&mut || {
            session.refresh().unwrap();
            let at = bug(session);
            let r = session.claim_for_server(&at, &sam, false, &Actor::Cli)?;
            let change = match &r {
                ClaimResult::Claimed { change, .. } => Some((**change).clone()),
                _ => None,
            };
            Ok::<_, crate::session::SessionError>((r, change))
        })
        .unwrap();
    assert!(matches!(won, ClaimResult::Claimed { .. }), "{won:?}");
    let both = TASKS.replace(
        "@assign(agent:claude)",
        "@assign(agent:claude) @assign(sam)",
    );
    assert_eq!(on_server(&server), both);

    a.client.sync().unwrap();
    a.session.refresh().unwrap();
    assert_eq!(inbox(&a), both);
    let at = bug(&a.session);
    let hold = a.session.hold(&at.path, at.index).expect("still held on a");
    assert_eq!(hold.by, vec!["agent:claude".to_owned()]);
    assert_eq!(hold.instance.as_deref(), Some("one"));
}

#[test]
fn r_3_4_30_without_statuses_a_release_that_changes_the_file_goes_through_the_server() {
    // R-3.4.30: only a release with nothing to push counts locally. A claim in the `unassigned`
    // mode adds the claimant to `@assign`, so its release takes it off again: that release is
    // pushed and committed, and the other device sees it.
    let (server, mut a, b) = two_devices_without_statuses_with(FREE);
    claim_free_by_one(&mut a);
    assert_eq!(on_server(&server), inbox(&a));
    let one = unassigned("one");

    let released = a
        .client
        .confirmed(&mut || local_release(&mut a.session, &one))
        .unwrap();
    assert!(
        matches!(released, ReleaseResult::Released { .. }),
        "{released:?}"
    );
    assert_eq!(inbox(&a), FREE);
    assert_eq!(on_server(&server), FREE);
    b.client.sync().unwrap();
    assert_eq!(inbox(&b), FREE);
    assert_claim_ended(&mut a);
}

#[test]
fn r_3_4_30_offline_a_release_with_nothing_to_push_is_still_refused() {
    // R-3.4.30: a release with nothing to push counts locally only once the server answered
    // the pull; offline, it is refused as any confirmed write is, and the claim still stands.
    let (_server, mut a, _b) = two_devices_without_statuses();
    let one = instance("one");
    local_claim(&mut a.session, &one).unwrap();
    a.transport.set_online(false);
    let err = a
        .client
        .confirmed(&mut || local_release(&mut a.session, &one))
        .unwrap_err();
    assert!(
        matches!(&err, ConfirmError::Sync(e) if is_offline(e)),
        "{err:?}"
    );
    assert_eq!(notes(&a), vec![ClaimAction::Claim]);
    a.session.refresh().unwrap();
    let at = bug(&a.session);
    assert!(a.session.hold(&at.path, at.index).is_some());
}

#[test]
fn r_3_4_30_a_viewer_s_confirmed_write_is_put_back_as_read_only() {
    // R-3.4.30, R-3.4.26 (assumed 2026-12-21, not confirmed; review question
    // vault-core-sync#2): the server refuses a viewer's write after the pull succeeded; it
    // does not count, is put back, and fails as read-only, not as access lost.
    let (_server, a, _b) = two_devices();
    a.transport.set_role(Some(crate::sync::MemberRole::Viewer));
    let vault = a.session.vault().clone();
    let err = a
        .client
        .confirmed(&mut || {
            let out = write_text(&vault, "# Inbox\n")?;
            Ok::<_, crate::vault::VaultError>(((), out.change().cloned()))
        })
        .unwrap_err();
    assert!(
        matches!(err, ConfirmError::Sync(SyncError::ReadOnly)),
        "{err:?}"
    );
    assert_eq!(inbox(&a), TASKS);
}

#[test]
fn r_3_9_14_an_agent_s_confirmed_claim_is_pushed_as_the_agent() {
    // The claim is the agent's write alone: the device vouches for it (R-3.9.14).
    let (server, mut a, _) = two_devices();
    claimed_by_one(&a.client.clone(), &mut a);
    assert_eq!(
        super::attribution::recorded(&server, "Inbox.md"),
        ("agent:claude".into(), Some("a".into()))
    );
}

#[test]
fn r_3_4_30_a_claim_by_place_never_lands_on_a_task_another_device_put_there() {
    // app-sync §3.6: the app names a task without an `@id` by its line. B adds a task above it
    // and pushes; A's claim pulls B's version first, where that line holds B's task: nothing
    // is claimed (a conflict, the app's "changed somewhere else"), and B's task stays free.
    let (server, mut a, b) = two_devices_with("# Inbox\n- [ ] Book the venue\n");
    put_inbox(&b, "# Inbox\n- [ ] Sam's new task\n- [ ] Book the venue\n");
    b.client.sync().unwrap();
    let op = crate::session::api::Op::ClaimTask {
        task: crate::session::api::TaskAddress {
            vault: "v1".into(),
            path: p("Inbox.md"),
            line: 2,
            id: None,
        },
        force: false,
    };
    let place = a.session.claim_place(&op).unwrap();
    assert_eq!(place.as_deref(), Some("Book the venue"));
    let out = a.client.confirmed(&mut || {
        a.session.refresh()?;
        a.session
            .decide_claim_for_server(&op, &Actor::App, Some("bo"), place.as_deref())
    });
    let Err(crate::sync::ConfirmError::Write(e)) = out else {
        panic!("{out:?}")
    };
    assert_eq!(e.code, "conflict");
    assert!(!on_server(&server).contains("@assign"));
    assert!(!inbox(&a).contains("@assign"));
}

#[test]
fn r_3_6_177_a_confirmed_claim_of_a_session_s_text_pushes_its_session() {
    // The task list was last written in a live session, not synced yet; the claim's confirmed
    // push carries the file's change from its base, so it names the session and its co-authors.
    let (server, mut a, _b) = two_devices();
    let credit = crate::history::Coauthorship::new(
        None,
        vec![Actor::User("sam".into())],
        Some("s-6".into()),
    )
    .unwrap();
    let inbox = p("Inbox.md");
    let current = a.session.vault().read(&inbox).unwrap().map(|v| v.hash);
    a.session
        .vault()
        .write_credited(
            &inbox,
            current.as_ref(),
            &NewContent::Text(format!("{TASKS}- [ ] Typed with Sam\n")),
            &Actor::App,
            &credit,
        )
        .unwrap();
    let won = a
        .client
        .confirmed(&mut || local_claim(&mut a.session, &instance("one")))
        .unwrap();
    assert!(matches!(won, ClaimResult::Claimed { .. }), "{won:?}");
    let change = super::attribution::newest_change(&server, "Inbox.md");
    assert_eq!(change.session.as_deref(), Some("s-6"));
    assert_eq!(
        change.coauthors,
        vec!["user:sam".parse::<wire::Actor>().unwrap()]
    );
    assert!(on_server(&server).contains("Typed with Sam"));
}
