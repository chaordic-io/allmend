// SPDX-License-Identifier: AGPL-3.0-or-later
//! Live co-editing's server side (docs/SPEC.md R-3.9.15 to R-3.9.18; docs/proposals/app-sync.md
//! §3.15, step 14): presence on the vault's live event stream, the relay between the
//! participants of one note, who may take part, and what never crosses a vault; with Postgres,
//! across replicas.

use std::time::Duration;

use allmend_server::ids::VaultId;
use serde_json::{Value, json};
use tokio::io::BufReader;

use super::sync::{ends_within, open_events_at, read_event};
use super::web::{cookie_login, with_cookie};
use crate::support::{App, Ctx};

type Lines = tokio::io::Lines<BufReader<tokio::net::TcpStream>>;

const OWNER: &str = "participant-owner-0001";
const EDITOR: &str = "participant-editor-001";
const VIEWER: &str = "participant-viewer-001";

/// A vault with an owner, an editor and a viewer: (vault, (owner id, token), (editor id, token),
/// (viewer id, token)).
async fn people(
    app: &App,
) -> (
    VaultId,
    (String, String),
    (String, String),
    (String, String),
) {
    let (owner_id, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let (editor_id, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let (viewer_id, viewer) = app.member(&owner, &vault, "vi@example.com", "viewer").await;
    (
        vault,
        (owner_id.to_string(), owner),
        (editor_id.to_string(), editor),
        (viewer_id.to_string(), viewer),
    )
}

/// Opens `participant`'s live stream of `vault` as `token` and reads its `head` and first
/// `presence`; the stream and that presence.
async fn live(app: &App, vault: &VaultId, token: &str, participant: &str) -> (Lines, Value) {
    let path = format!("/vaults/{vault}/events?live={participant}");
    let mut lines = open_events_at(app, app.addr, &path, token).await;
    assert_eq!(read_event(&mut lines).await.0, "head");
    let (kind, data) = read_event(&mut lines).await;
    assert_eq!(kind, "presence");
    (lines, serde_json::from_str(&data).unwrap())
}

/// The next event of a stream, as (kind, JSON).
async fn next(lines: &mut Lines) -> (String, Value) {
    let (kind, data) = read_event(lines).await;
    (kind, serde_json::from_str(&data).unwrap())
}

/// Reads `presence` events until one says `participants` (in their order) have something open.
async fn presence_until(lines: &mut Lines, participants: &[&str]) -> Value {
    loop {
        let (kind, data) = next(lines).await;
        assert_eq!(kind, "presence", "{data}");
        let open: Vec<&str> = data["open"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["participant"].as_str().unwrap())
            .collect();
        if open == participants {
            return data;
        }
    }
}

async fn announce(
    app: &App,
    vault: &VaultId,
    token: &str,
    participant: &str,
    note: Option<&str>,
) -> crate::support::Resp {
    app.post(
        &format!("/vaults/{vault}/presence"),
        Some(token),
        json!({ "participant": participant, "note": note }),
    )
    .await
}

async fn relay(
    app: &App,
    vault: &VaultId,
    token: &str,
    participant: &str,
    note: &str,
    data: &str,
) -> crate::support::Resp {
    app.post(
        &format!("/vaults/{vault}/relay"),
        Some(token),
        json!({ "participant": participant, "note": note, "data": data }),
    )
    .await
}

/// Whether a stream says nothing more than keep-alives for a moment.
async fn quiet(lines: &mut Lines) -> bool {
    let heard = tokio::time::timeout(Duration::from_millis(600), async {
        loop {
            match lines.next_line().await {
                Ok(Some(l)) if l.starts_with("event:") => return l,
                Ok(Some(_)) => {}
                _ => return String::new(),
            }
        }
    })
    .await;
    heard.is_err()
}

/// The owner and the editor both say they have `Plan.md` open.
async fn both_open_the_plan(app: &App, vault: &VaultId, owner: &str, editor: &str) {
    announce(app, vault, owner, OWNER, Some("Plan.md"))
        .await
        .expect(204);
    announce(app, vault, editor, EDITOR, Some("Plan.md"))
        .await
        .expect(204);
}

// R-3.9.15: members' live streams hear who has which note open, with when they opened it and
// whether they may write; a plain event stream (every client before live co-editing) never does.
// A heartbeat keeps when the note was opened; `null` ends the presence.
pub async fn presence_reaches_members_live_streams_only(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, (owner_id, owner), (_, editor), (viewer_id, viewer)) = people(&app).await;
    let (mut ed, first) = live(&app, &vault, &editor, EDITOR).await;
    assert_eq!(first, json!({ "open": [] }));
    let mut plain =
        open_events_at(&app, app.addr, &format!("/vaults/{vault}/events"), &viewer).await;
    assert_eq!(read_event(&mut plain).await.0, "head");

    announce(&app, &vault, &owner, OWNER, Some("Plan.md"))
        .await
        .expect(204);
    let seen = presence_until(&mut ed, &[OWNER]).await;
    let p = &seen["open"][0];
    assert_eq!(p["actor"], format!("user:{owner_id}"));
    assert_eq!(p["note"], "Plan.md");
    assert_eq!(p["editor"], true);
    let since = p["since"].as_u64().unwrap();
    // The viewer is there too, as one who may not write.
    announce(&app, &vault, &viewer, VIEWER, Some("Plan.md"))
        .await
        .expect(204);
    let seen = presence_until(&mut ed, &[OWNER, VIEWER]).await;
    assert_eq!(seen["open"][1]["actor"], format!("user:{viewer_id}"));
    assert_eq!(seen["open"][1]["editor"], false);
    // A heartbeat changes nothing anyone sees.
    announce(&app, &vault, &owner, OWNER, Some("Plan.md"))
        .await
        .expect(204);
    assert!(quiet(&mut ed).await, "a heartbeat is not a change");
    announce(&app, &vault, &owner, OWNER, None)
        .await
        .expect(204);
    let seen = presence_until(&mut ed, &[VIEWER]).await;
    assert_eq!(seen["open"].as_array().unwrap().len(), 1);
    announce(&app, &vault, &owner, OWNER, Some("Plan.md"))
        .await
        .expect(204);
    let seen = presence_until(&mut ed, &[VIEWER, OWNER]).await;
    assert!(seen["open"][1]["since"].as_u64().unwrap() > since, "{seen}");

    // The plain stream heard none of it: its next event is the next revision.
    app.write(&owner, &vault, "a.md", "a", None)
        .await
        .expect(201);
    assert_eq!(read_event(&mut plain).await.0, "rev");
}

// R-3.9.16: a relay goes to the note's other participants who may write, and to nobody else: not
// back to its sender, not to a viewer with the note open, not to a participant with another note.
pub async fn the_relay_reaches_the_note_s_other_editors(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, (_, owner), (_, editor), (_, viewer)) = people(&app).await;
    let (mut own, _) = live(&app, &vault, &owner, OWNER).await;
    let (mut ed, _) = live(&app, &vault, &editor, EDITOR).await;
    let (mut vi, _) = live(&app, &vault, &viewer, VIEWER).await;
    let elsewhere = "participant-elsewhere-01";
    let (mut other, _) = live(&app, &vault, &editor, elsewhere).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    announce(&app, &vault, &viewer, VIEWER, Some("Plan.md"))
        .await
        .expect(204);
    announce(&app, &vault, &editor, elsewhere, Some("Notes.md"))
        .await
        .expect(204);
    let all = [elsewhere, OWNER, EDITOR, VIEWER];
    for lines in [&mut own, &mut ed, &mut vi, &mut other] {
        // Ordered by note, then by when each opened it.
        presence_until(lines, &all).await;
    }

    relay(&app, &vault, &owner, OWNER, "Plan.md", "AAEC")
        .await
        .expect(204);
    let (kind, data) = next(&mut ed).await;
    assert_eq!(kind, "relay");
    assert_eq!(
        data,
        json!({ "note": "Plan.md", "from": OWNER, "data": "AAEC" })
    );
    for lines in [&mut own, &mut vi, &mut other] {
        assert!(
            quiet(lines).await,
            "only the note's other editors hear a relay"
        );
    }
    // The editor answers; the owner hears it.
    relay(&app, &vault, &editor, EDITOR, "Plan.md", "AwQ=")
        .await
        .expect(204);
    assert_eq!(next(&mut own).await.1["data"], "AwQ=");

    // Refused: a viewer relays, a relay for a note not open, another person's participant,
    // malformed fields.
    relay(&app, &vault, &viewer, VIEWER, "Plan.md", "AA==")
        .await
        .expect_err(403, "forbidden");
    let refused = relay(&app, &vault, &owner, OWNER, "Notes.md", "AA==")
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(refused.body["field"], "note", "{}", refused.body);
    let refused = relay(&app, &vault, &editor, OWNER, "Plan.md", "AA==")
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(refused.body["field"], "participant", "{}", refused.body);
    // A relay past 1 MiB in all is refused before it is read.
    let large = "A".repeat(allmend_server::live::RELAY_BODY_LIMIT + 4);
    let refused = relay(&app, &vault, &owner, OWNER, "Plan.md", &large).await;
    assert_eq!(refused.status, 413, "{}", refused.text);
    // The live stream's participant is checked as the relay's, on `live`.
    let refused = app
        .send(
            "GET",
            &format!("/vaults/{vault}/events?live=short"),
            Some(&owner),
            None,
        )
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(refused.body["field"], "live", "{}", refused.body);
    relay(&app, &vault, &owner, OWNER, "Plan.md", "not base64!")
        .await
        .expect_err(422, "validation_failed");
    announce(&app, &vault, &editor, OWNER, Some("Plan.md"))
        .await
        .expect_err(422, "validation_failed");
    announce(&app, &vault, &editor, OWNER, None)
        .await
        .expect_err(422, "validation_failed");
    announce(&app, &vault, &owner, "short", Some("Plan.md"))
        .await
        .expect_err(422, "validation_failed");
    announce(&app, &vault, &owner, OWNER, Some("a\u{7}.md"))
        .await
        .expect_err(422, "validation_failed");
    assert!(quiet(&mut ed).await, "nothing refused was relayed");
}

// R-3.9.15: only people take part; an agent token is refused presence, relays and a live stream,
// and keeps its plain stream. The web app's cookie takes part with its client header (R-3.8.17).
pub async fn agents_never_join_and_the_web_session_does(ctx: Ctx) {
    let app = ctx.app("").await;
    // A browser signs up first (sign-up closes after the first account), and is invited below.
    let cookie = cookie_login(&app, "web@example.com").await;
    let (vault, (_, owner), _, _) = people(&app).await;
    let agent = app
        .agent_token(&owner, "scout", "editor", &[&vault])
        .await
        .expect(201);
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    announce(&app, &vault, &agent, OWNER, Some("Plan.md"))
        .await
        .expect_err(403, "user_token_required");
    relay(&app, &vault, &agent, OWNER, "Plan.md", "AA==")
        .await
        .expect_err(403, "user_token_required");
    let refused = app
        .send(
            "GET",
            &format!("/vaults/{vault}/events?live={OWNER}"),
            Some(&agent),
            None,
        )
        .await;
    refused.expect_err(403, "user_token_required");

    // The browser, signed in by cookie, made a member of the vault.
    let invite = app
        .post(
            &format!("/vaults/{vault}/invites"),
            Some(&owner),
            json!({ "email": "web@example.com", "role": "editor" }),
        )
        .await
        .expect(201);
    with_cookie(
        &app,
        "POST",
        "/invites/accept",
        &cookie,
        Some(&json!({ "token": invite.body["token"] })),
        true,
    )
    .await
    .expect(200);
    let web = "participant-browser-01";
    let (mut lines, _) = live(&app, &vault, &cookie, web).await;
    let body = json!({ "participant": web, "note": "Plan.md" });
    // Without the client header, a change the cookie signs in is refused.
    with_cookie(
        &app,
        "POST",
        &format!("/vaults/{vault}/presence"),
        &cookie,
        Some(&body),
        false,
    )
    .await
    .expect_err(403, "client_header_required");
    with_cookie(
        &app,
        "POST",
        &format!("/vaults/{vault}/presence"),
        &cookie,
        Some(&body),
        true,
    )
    .await
    .expect(204);
    presence_until(&mut lines, &[web]).await;
}

// R-3.9.17: a participant's presence ends when its live stream closes (a closed tab, a lost
// connection), so the others' session ends at once.
pub async fn a_closed_stream_ends_the_presence(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, (_, owner), (_, editor), _) = people(&app).await;
    let (mut own, _) = live(&app, &vault, &owner, OWNER).await;
    let (ed, _) = live(&app, &vault, &editor, EDITOR).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    presence_until(&mut own, &[OWNER, EDITOR]).await;
    drop(ed);
    presence_until(&mut own, &[OWNER]).await;
}

// R-3.9.16, R-3.9.17: a live stream is its opener's. One under another person's participant is
// refused while that participant is present (a viewer, or another editor, would hear its relay),
// and one opened under it before it was announced hears none of its relay and, closing, leaves
// its presence.
pub async fn a_live_stream_under_another_s_participant_hears_nothing(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, (_, owner), (_, editor), (_, viewer)) = people(&app).await;
    // Opened first, before the owner announces the participant.
    let (mut early, _) = live(&app, &vault, &editor, OWNER).await;
    let (mut own, _) = live(&app, &vault, &owner, OWNER).await;
    let (mut ed, _) = live(&app, &vault, &editor, EDITOR).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    for lines in [&mut early, &mut own, &mut ed] {
        presence_until(lines, &[OWNER, EDITOR]).await;
    }
    for token in [&viewer, &editor] {
        let refused = app
            .send(
                "GET",
                &format!("/vaults/{vault}/events?live={OWNER}"),
                Some(token),
                None,
            )
            .await
            .expect_err(422, "validation_failed");
        assert_eq!(refused.body["field"], "live", "{}", refused.body);
    }
    relay(&app, &vault, &editor, EDITOR, "Plan.md", "AwQ=")
        .await
        .expect(204);
    assert_eq!(next(&mut own).await.1["data"], "AwQ=");
    assert!(
        quiet(&mut early).await,
        "a stream under another person's participant hears none of its relay"
    );
    // The early stream closes: the owner's presence stays, so nobody hears a change.
    drop(early);
    assert!(
        quiet(&mut ed).await,
        "another person's stream never ends it"
    );
    drop(own);
    presence_until(&mut ed, &[EDITOR]).await;
}

// R-3.9.17: a participant's presence goes when its access goes: the re-check ends its live
// stream, and the others hear the new `presence` (here at once, before any heartbeat expires).
pub async fn a_live_participant_s_presence_ends_with_its_access(ctx: Ctx) {
    let app = ctx.app("[sync]\nevents_recheck_secs = 1").await;
    let (vault, (_, owner), (editor_id, editor), _) = people(&app).await;
    let (mut own, _) = live(&app, &vault, &owner, OWNER).await;
    let (mut ed, _) = live(&app, &vault, &editor, EDITOR).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    presence_until(&mut own, &[OWNER, EDITOR]).await;
    app.delete(&format!("/vaults/{vault}/members/{editor_id}"), &owner)
        .await
        .expect(204);
    assert!(
        ends_within(&mut ed, 10).await,
        "the removed member's stream ended"
    );
    presence_until(&mut own, &[OWNER]).await;
}

// R-3.9.15: a presence not repeated in time is gone, on every replica's own sweep, even with no
// live stream of the participant to close (here `presence_expires_secs` stands in for 45 s).
pub async fn a_presence_not_repeated_expires(ctx: Ctx) {
    let app = ctx.app("[sync]\npresence_expires_secs = 1").await;
    let (vault, (_, owner), (_, editor), _) = people(&app).await;
    let (mut own, _) = live(&app, &vault, &owner, OWNER).await;
    announce(&app, &vault, &editor, EDITOR, Some("Plan.md"))
        .await
        .expect(204);
    presence_until(&mut own, &[EDITOR]).await;
    tokio::time::timeout(Duration::from_secs(10), presence_until(&mut own, &[]))
        .await
        .expect("the presence expired");
}

// R-3.9.17, R-3.9.18: a participant that reconnected to another replica keeps its presence when
// its stale stream on the first replica closes late: its open stream on the second keeps it.
pub async fn a_stale_stream_on_another_replica_leaves_the_presence(ctx: Ctx) {
    if ctx.backend != allmend_server::db::Backend::Postgres {
        return; // One process serves with SQLite.
    }
    let one = ctx.app("").await;
    let two = one.replica().await;
    two.state.sync().relay_listening().await;
    one.state.sync().relay_listening().await;
    let (vault, (_, owner), (_, editor), _) = people(&one).await;
    let (mut watcher, _) = live(&two, &vault, &owner, OWNER).await;
    let (stale, _) = live(&one, &vault, &editor, EDITOR).await;
    announce(&one, &vault, &editor, EDITOR, Some("Plan.md"))
        .await
        .expect(204);
    presence_until(&mut watcher, &[EDITOR]).await;
    // The editor's app reconnects to the second replica and says its presence there.
    let (_fresh, _) = live(&two, &vault, &editor, EDITOR).await;
    announce(&two, &vault, &editor, EDITOR, Some("Plan.md"))
        .await
        .expect(204);
    drop(stale);
    assert!(
        quiet(&mut watcher).await,
        "the presence stays while its stream on this replica is open"
    );
}

// R-3.9.18, E9: a replica that cannot share live messages logs it once per outage, at error, and
// its own live streams keep hearing presence and relays; once sharing works again a new outage is
// logged again.
pub async fn a_live_sharing_outage_is_logged_once(ctx: Ctx) {
    if ctx.backend != allmend_server::db::Backend::Postgres {
        return; // Nothing is shared with SQLite.
    }
    let (db, accounts, dir) = ctx.fresh_db().await;
    // `pg_notify` fails while `notify_broken` has a row: a function of that name in `public`,
    // found before `pg_catalog`'s on the server's connections.
    for statement in [
        "CREATE TABLE notify_broken (broken boolean)",
        "CREATE FUNCTION public.pg_notify(channel text, payload text) RETURNS void AS $$ \
         BEGIN IF EXISTS (SELECT 1 FROM public.notify_broken) THEN \
         RAISE EXCEPTION 'notify is broken'; END IF; \
         PERFORM pg_catalog.pg_notify(channel, payload); END $$ LANGUAGE plpgsql",
    ] {
        sqlx::query(statement).execute(db.pool()).await.unwrap();
    }
    sqlx::query(
        "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET search_path = public, pg_catalog', \
         current_database()); END $$",
    )
    .execute(db.pool())
    .await
    .unwrap();
    // A new pool, whose connections have that search path.
    let config = allmend_server::config::Config::parse(&crate::support::config_text(
        &accounts,
        &ctx.vaults_toml(None),
        "",
    ))
    .unwrap();
    drop(db);
    let db = allmend_server::db::Db::connect(&config.storage.accounts)
        .await
        .unwrap();
    let app = crate::support::launch(
        &config,
        db.clone(),
        &opentelemetry::global::meter("allmend-server"),
        &ctx.prefix,
        dir,
    )
    .await;
    app.state.sync().relay_listening().await;
    let (vault, (_, owner), (_, editor), _) = people(&app).await;
    let (mut own, _) = live(&app, &vault, &owner, OWNER).await;
    let (mut ed, _) = live(&app, &vault, &editor, EDITOR).await;
    let sharing_failed = || {
        crate::support::logs::take_where(|c| {
            c.text
                .contains("sharing live co-editing with other replicas failed")
        })
    };
    let set_broken = |broken: bool| {
        let pool = db.pool().clone();
        async move {
            let statement = if broken {
                "INSERT INTO notify_broken VALUES (true)"
            } else {
                "DELETE FROM notify_broken"
            };
            sqlx::query(statement).execute(&pool).await.unwrap();
        }
    };
    set_broken(true).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    presence_until(&mut own, &[OWNER, EDITOR]).await;
    presence_until(&mut ed, &[OWNER, EDITOR]).await;
    relay(&app, &vault, &owner, OWNER, "Plan.md", "AAEC")
        .await
        .expect(204);
    assert_eq!(next(&mut ed).await.1["data"], "AAEC");
    assert_eq!(sharing_failed().len(), 1, "logged once per outage");
    set_broken(false).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    assert!(sharing_failed().is_empty());
    set_broken(true).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    assert_eq!(sharing_failed().len(), 1, "a new outage is logged again");
}

// R-2.7, R-3.9.12: presence and relays reach only the vault in the path. The same note path and
// a participant in another vault hear nothing; a non-member is refused as for any sync route.
pub async fn live_co_editing_never_crosses_vaults(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, (_, owner), (_, editor), _) = people(&app).await;
    let (_, stranger) = app.user("stranger@example.com").await;
    let other = app.vault(&stranger, "Other").await;
    let (mut theirs, _) = live(&app, &other, &stranger, "participant-stranger-1").await;
    announce(
        &app,
        &other,
        &stranger,
        "participant-stranger-1",
        Some("Plan.md"),
    )
    .await
    .expect(204);
    presence_until(&mut theirs, &["participant-stranger-1"]).await;
    let (mut ed, _) = live(&app, &vault, &editor, EDITOR).await;
    both_open_the_plan(&app, &vault, &owner, &editor).await;
    presence_until(&mut ed, &[OWNER, EDITOR]).await;
    relay(&app, &vault, &owner, OWNER, "Plan.md", "AA==")
        .await
        .expect(204);
    assert_eq!(next(&mut ed).await.0, "relay");
    assert!(quiet(&mut theirs).await, "another vault hears nothing");
    // A participant of this vault is not one of the other vault's, even by the same person.
    relay(&app, &other, &stranger, OWNER, "Plan.md", "AA==")
        .await
        .expect_err(422, "validation_failed");
    // A non-member: as for every sync route, the vault is not there for them.
    announce(&app, &other, &owner, OWNER, Some("Plan.md"))
        .await
        .expect_err(404, "not_found");
    relay(&app, &other, &owner, OWNER, "Plan.md", "AA==")
        .await
        .expect_err(404, "not_found");
    app.send(
        "GET",
        &format!("/vaults/{other}/events?live={OWNER}"),
        Some(&owner),
        None,
    )
    .await
    .expect_err(404, "not_found");
}

// R-3.9.18: with Postgres, a presence and a relay on one replica reach live streams on another,
// a relay longer than one notification takes too; with SQLite one process serves, and a second
// hears nothing.
pub async fn live_co_editing_reaches_other_replicas(ctx: Ctx) {
    let one = ctx.app("").await;
    let two = one.replica().await;
    two.state.sync().relay_listening().await;
    let (vault, (_, owner), (_, editor), _) = people(&one).await;
    let path = format!("/vaults/{vault}/events?live={EDITOR}");
    let mut ed = open_events_at(&two, two.addr, &path, &editor).await;
    assert_eq!(read_event(&mut ed).await.0, "head");
    assert_eq!(read_event(&mut ed).await.0, "presence");
    announce(&two, &vault, &editor, EDITOR, Some("Plan.md"))
        .await
        .expect(204);
    presence_until(&mut ed, &[EDITOR]).await;
    // The owner is on the first replica.
    let (mut own, _) = live(&one, &vault, &owner, OWNER).await;
    announce(&one, &vault, &owner, OWNER, Some("Plan.md"))
        .await
        .expect(204);
    if ctx.backend != allmend_server::db::Backend::Postgres {
        assert!(
            quiet(&mut ed).await,
            "SQLite: one process serves; nothing is relayed"
        );
        return;
    }
    presence_until(&mut ed, &[EDITOR, OWNER]).await;
    presence_until(&mut own, &[EDITOR, OWNER]).await;
    // A session's first state of a large note: cut into notifications and put together again.
    let large = "QUJD".repeat(6000);
    relay(&one, &vault, &owner, OWNER, "Plan.md", &large)
        .await
        .expect(204);
    let (kind, data) = next(&mut ed).await;
    assert_eq!(kind, "relay");
    assert_eq!(data["data"].as_str().unwrap().len(), large.len());
    assert_eq!(data["data"], large.as_str());
    relay(&two, &vault, &editor, EDITOR, "Plan.md", "AA==")
        .await
        .expect(204);
    assert_eq!(next(&mut own).await.1["data"], "AA==");
    // The owner's stream closes on the first replica: the second hears they left.
    drop(own);
    presence_until(&mut ed, &[EDITOR]).await;
    assert!(!ends_within(&mut ed, 1).await, "the stream stays open");
}
