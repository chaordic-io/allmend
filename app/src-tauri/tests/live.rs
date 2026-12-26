// SPDX-License-Identifier: AGPL-3.0-or-later
//! Live co-editing in the desktop app (R-3.6.176; R-3.9.15 to R-3.9.17; docs/proposals/app-sync.md
//! §3.15) through Tauri's IPC layer against a real `allmend-server` on a real S3 store
//! (`test-support`, E5): two people's desktop apps on one vault find it among their live targets,
//! open its live stream with their device's sign-in, see each other's presence on the same note,
//! relay a session's messages to each other, and are refused what the server refuses; a stream
//! the server ends is told to the UI. Docker or Podman is required; never skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{Listener, Manager};
use test_support::{Method, Seaweed, Server, api};
use vault_app::core::Vaults;
use vault_app::live::LIVE_EVENT;

#[path = "support/desk.rs"]
#[allow(dead_code)] // Shared with tests/vaults_sync.rs; this file uses no core events.
mod desk;
use desk::Desk;

const OWNER: &str = "owner@example.org";
const SAM: &str = "sam@example.org";
const PASSWORD: &str = "correct horse battery";

/// This page's participant in the owner's app, and in sam's.
const ANA_PAGE: &str = "desktop-ana-0000000001";
const SAM_PAGE: &str = "desktop-sam-0000000001";

/// What a desk's shell told its UI about live streams.
struct Heard(Arc<Mutex<Vec<Value>>>);

impl Heard {
    fn of(desk: &Desk) -> Self {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let into = Arc::clone(&heard);
        desk.app.listen(LIVE_EVENT, move |event| {
            let value: Value = serde_json::from_str(event.payload()).unwrap();
            into.lock().unwrap().push(value);
        });
        Self(heard)
    }

    /// Waits for a message to `participant` that `wanted` accepts, its data read as JSON (null
    /// for `closed`).
    fn until(&self, participant: &str, event: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        self.until_after(0, participant, event, wanted)
    }

    /// How many messages were heard so far: a mark for [`Heard::until_after`].
    fn mark(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// [`Heard::until`], among the messages heard after `mark` only, so the answer to an action
    /// is never taken from what was heard before it (a race seen in the gate on 2026-12-25: the
    /// presence a stream heard when it opened stood in for the reply to a later one).
    fn until_after(
        &self,
        mark: usize,
        participant: &str,
        event: &str,
        wanted: impl Fn(&Value) -> bool,
    ) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let found = self.0.lock().unwrap().iter().skip(mark).find_map(|m| {
                if m["participant"] != participant || m["event"] != event {
                    return None;
                }
                let data = m["data"].as_str().unwrap();
                let data = if data.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_str(data).unwrap()
                };
                wanted(&data).then_some(data)
            });
            if let Some(found) = found {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {event} to {participant}: {:?}",
                self.0.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Everything told to `participant` so far.
    fn to(&self, participant: &str) -> Vec<Value> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m["participant"] == participant)
            .cloned()
            .collect()
    }

    /// Waits for `closed` on `participant`'s stream `stream`.
    fn closed(&self, participant: &str, stream: &Value) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !self
            .to(participant)
            .iter()
            .any(|m| m["event"] == "closed" && m["stream"] == *stream)
        {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {participant}'s stream {stream} to close: {:?}",
                self.to(participant)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn count(&self, event: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m["event"] == event)
            .count()
    }
}

/// Who a presence says has something open, in its order: (participant, note).
fn open_in(presence: &Value) -> Vec<(String, String)> {
    presence["open"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["participant"].as_str().unwrap().to_owned(),
                p["note"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn plan(participants: &[&str]) -> Vec<(String, String)> {
    participants
        .iter()
        .map(|p| ((*p).to_owned(), "Plan.md".to_owned()))
        .collect()
}

/// Signs `desk` up on `url` as `email`, and puts the vault at `folder`, with a plan, on the
/// server: the vault's id.
fn uploaded(desk: &Desk, url: &str, email: &str, folder: &Path) -> String {
    desk.ok(
        "accounts_sign_up",
        json!({"server": url, "email": email, "password": PASSWORD, "deviceName": "a desk"}),
    );
    let id = desk.open(folder);
    std::fs::write(folder.join("Plan.md"), "# Plan\n\n- [ ] Book the venue\n").unwrap();
    let up = desk.ok("sync_upload", json!({"vault": id, "server": url}));
    assert_eq!(up["state"], "synced");
    id
}

/// R-3.6.176: two people's desktop apps co-edit through the shell's live stream and relay.
#[test]
#[allow(clippy::too_many_lines)] // One journey on one server: each step stands on the one before.
fn r_3_6_176_two_desktop_apps_share_presence_and_relay_through_their_shells() {
    let store = Seaweed::start(false);
    let server = Server::start(&store, "live-desktop");
    let url = server.url.clone();
    let homes = tempfile::tempdir().unwrap();
    let ana = Desk::new(&homes.path().join("ana"));
    let sam = Desk::new(&homes.path().join("sam"));
    let work = tempfile::tempdir().unwrap();

    // Ana's vault, on the server; sam, invited as an editor, opens it from there.
    let team = work.path().join("Team");
    let team_id = uploaded(&ana, &url, OWNER, &team);
    let vault_id = ana.ok("sync_server_vaults", json!({"server": url}))[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let login = api(
        Method::POST,
        &format!("{url}/auth/login"),
        None,
        &json!({"email": OWNER, "password": PASSWORD, "device_name": "inviter"}),
    );
    let invite = api(
        Method::POST,
        &format!("{url}/vaults/{vault_id}/invites"),
        login["token"].as_str(),
        &json!({"email": SAM, "role": "editor"}),
    );
    sam.ok(
        "accounts_sign_up",
        json!({"server": url, "email": SAM, "password": PASSWORD, "invite": invite["token"]}),
    );
    sam.ok(
        "accounts_accept_invite",
        json!({"server": url, "token": invite["token"]}),
    );
    let copy = work.path().join("Sam's Team");
    std::fs::create_dir_all(&copy).unwrap();
    sam.app.state::<Vaults>().grant(&copy);
    let opened = sam.ok(
        "sync_open",
        json!({"server": url, "vaultId": vault_id, "folder": copy.display().to_string()}),
    );
    let copy_id = opened["vault"].as_str().unwrap().to_owned();

    // The live targets: each app's vault on the server, keyed by server, vault and device; a
    // vault on this computer only has none.
    let mine = work.path().join("Mine");
    let mine_id = ana.open(&mine);
    let targets = ana.ok("live_targets", json!({}));
    let listed = targets.as_array().unwrap();
    assert_eq!(listed.len(), 1, "{targets}");
    assert_eq!(listed[0]["vault"], team_id.as_str());
    let key = listed[0]["key"].as_str().unwrap();
    assert!(key.starts_with(&format!("{url} {vault_id} ")), "{key}");
    let sam_targets = sam.ok("live_targets", json!({}));
    assert_eq!(sam_targets[0]["vault"], copy_id.as_str());
    assert_ne!(sam_targets[0]["key"], listed[0]["key"]);

    // What the shell refuses before asking the server.
    let bad = ana.refused(
        "live_open",
        json!({"vault": team_id, "participant": "short&x=1"}),
    );
    assert_eq!(
        (bad["code"].as_str(), bad["field"].as_str()),
        (Some("invalid"), Some("participant"))
    );
    let local = ana.refused(
        "live_open",
        json!({"vault": mine_id, "participant": ANA_PAGE}),
    );
    assert_eq!(local["code"], "notConnected");
    // Nothing goes out for a participant without an open stream.
    assert_eq!(
        ana.ok(
            "live_presence",
            json!({"participant": ANA_PAGE, "note": "Plan.md"})
        ),
        false
    );

    // Ana opens the plan: her stream hears herself on it.
    let plan_text = std::fs::read_to_string(team.join("Plan.md")).unwrap();
    let ana_heard = Heard::of(&ana);
    let sam_heard = Heard::of(&sam);
    ana.ok(
        "live_open",
        json!({"vault": team_id, "participant": ANA_PAGE}),
    );
    ana_heard.until(ANA_PAGE, "presence", |p| p["open"] == json!([]));
    assert_eq!(
        ana.ok(
            "live_presence",
            json!({"participant": ANA_PAGE, "note": "Plan.md"})
        ),
        true
    );
    let alone = ana_heard.until(ANA_PAGE, "presence", |p| open_in(p) == plan(&[ANA_PAGE]));
    assert_eq!(alone["open"][0]["editor"], true);

    // Sam can't take ana's participant (another person's, R-3.9.15).
    let taken = sam.refused(
        "live_open",
        json!({"vault": copy_id, "participant": ANA_PAGE}),
    );
    assert_eq!(
        (taken["code"].as_str(), taken["serverCode"].as_str()),
        (Some("refused"), Some("validation_failed")),
        "{taken}"
    );

    // Sam opens the same note: both see both, ana first (she opened it first).
    let sam_stream = sam.ok(
        "live_open",
        json!({"vault": copy_id, "participant": SAM_PAGE}),
    );
    sam_heard.until(SAM_PAGE, "presence", |p| open_in(p) == plan(&[ANA_PAGE]));
    assert_eq!(
        sam.ok(
            "live_presence",
            json!({"participant": SAM_PAGE, "note": "Plan.md"})
        ),
        true
    );
    let both = plan(&[ANA_PAGE, SAM_PAGE]);
    sam_heard.until(SAM_PAGE, "presence", |p| open_in(p) == both);
    let seen = ana_heard.until(ANA_PAGE, "presence", |p| open_in(p) == both);
    assert_ne!(seen["open"][0]["actor"], seen["open"][1]["actor"]);

    // A session's messages go to the other, in order, never back to who sent them.
    for (i, data) in ["AQID", "BAUG"].iter().enumerate() {
        assert_eq!(
            ana.ok(
                "live_relay",
                json!({"participant": ANA_PAGE, "note": "Plan.md", "data": data})
            ),
            true,
            "message {i}"
        );
    }
    sam_heard.until(SAM_PAGE, "relay", |r| {
        *r == json!({"note": "Plan.md", "from": ANA_PAGE, "data": "AQID"})
    });
    sam_heard.until(SAM_PAGE, "relay", |r| r["data"] == "BAUG");
    let order: Vec<String> = sam_heard
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m["event"] == "relay")
        .map(|m| m["data"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        order[0].contains("AQID") && order[1].contains("BAUG"),
        "{order:?}"
    );
    assert_eq!(
        sam.ok(
            "live_relay",
            json!({"participant": SAM_PAGE, "note": "Plan.md", "data": "Bw=="})
        ),
        true
    );
    ana_heard.until(ANA_PAGE, "relay", |r| r["from"] == SAM_PAGE);
    assert_eq!(ana_heard.count("relay"), 1);
    // A note the participant doesn't have open: refused, as the server refuses it.
    assert_eq!(
        sam.ok(
            "live_relay",
            json!({"participant": SAM_PAGE, "note": "Other.md", "data": "AA=="})
        ),
        false
    );

    // Presence and the relay live in memory only: nothing reached the vault.
    assert_eq!(
        std::fs::read_to_string(team.join("Plan.md")).unwrap(),
        plan_text
    );

    // Sam closes the note and his stream: ana sees her alone again; nothing of sam's goes out.
    // Only what ana hears after sam left counts: she was alone once before sam joined.
    let left = ana_heard.mark();
    assert_eq!(
        sam.ok(
            "live_presence",
            json!({"participant": SAM_PAGE, "note": null})
        ),
        true
    );
    ana_heard.until_after(left, ANA_PAGE, "presence", |p| {
        open_in(p) == plan(&[ANA_PAGE]) && p["open"].as_array().unwrap().len() == 1
    });
    sam.ok(
        "live_close",
        json!({"participant": SAM_PAGE, "stream": sam_stream}),
    );
    assert_eq!(
        sam.ok(
            "live_relay",
            json!({"participant": SAM_PAGE, "note": "Plan.md", "data": "AA=="})
        ),
        false
    );

    // The server going away ends ana's stream, and the UI hears it so it opens it again.
    drop(server);
    ana_heard.until(ANA_PAGE, "closed", Value::is_null);
    assert_eq!(sam_heard.count("closed"), 0);
}

/// R-3.9.15: one participant's streams on the desktop. A newer stream takes the older one's
/// place, which is told closed; the older one's late close leaves the newer one open; a closed
/// stream tells the UI nothing more; and closing the vault closes its streams.
#[test]
fn r_3_9_15_a_participants_newest_stream_stays_and_a_closed_vault_ends_its_streams() {
    const PAGE: &str = "desktop-bo-00000000001";
    const OTHER_PAGE: &str = "desktop-bo-00000000002";
    let store = Seaweed::start(false);
    let server = Server::start(&store, "live-streams");
    let homes = tempfile::tempdir().unwrap();
    let bo = Desk::new(&homes.path().join("bo"));
    let work = tempfile::tempdir().unwrap();
    let folder = work.path().join("Team");
    let team = uploaded(&bo, &server.url, OWNER, &folder);
    let heard = Heard::of(&bo);
    let open = |participant: &str| {
        bo.ok(
            "live_open",
            json!({"vault": team, "participant": participant}),
        )
    };
    let presence = |participant: &str, note: Value| {
        bo.ok(
            "live_presence",
            json!({"participant": participant, "note": note}),
        )
    };

    // The same participant opened again (the UI's target changed while it opened): the older
    // stream is told closed, the newer one hears the presence.
    let first = open(PAGE);
    let second = open(PAGE);
    assert!(second.as_u64() > first.as_u64(), "{first} {second}");
    heard.closed(PAGE, &first);
    // The older stream's close, late, leaves the newer one open.
    bo.ok("live_close", json!({"participant": PAGE, "stream": first}));
    assert_eq!(presence(PAGE, json!("Plan.md")), true);
    heard.until(PAGE, "presence", |p| open_in(p) == plan(&[PAGE]));
    // Once the older stream is told closed, the UI hears only the newer one.
    let told = heard.to(PAGE);
    let after = told
        .iter()
        .skip_while(|m| !(m["event"] == "closed" && m["stream"] == first));
    assert!(after.skip(1).all(|m| m["stream"] == second), "{told:?}");

    // Closed: nothing it hears from now on reaches the UI, and it is not told closed.
    let mark = heard.mark();
    assert_eq!(presence(PAGE, Value::Null), true);
    heard.until_after(mark, PAGE, "presence", |p| open_in(p).is_empty());
    bo.ok("live_close", json!({"participant": PAGE, "stream": second}));
    let told = heard.to(PAGE).len();
    let other = open(OTHER_PAGE);
    assert_eq!(presence(OTHER_PAGE, json!("Plan.md")), true);
    heard.until(OTHER_PAGE, "presence", |p| {
        open_in(p) == plan(&[OTHER_PAGE])
    });
    // The server says the change to every stream of the vault at once; give a stray one time.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(heard.to(PAGE).len(), told, "{:?}", heard.to(PAGE));

    // Closing the vault closes its stream, told to the UI, and it is no longer a target.
    bo.ok("core_close_vault", json!({"vault": team}));
    heard.closed(OTHER_PAGE, &other);
    assert_eq!(presence(OTHER_PAGE, json!("Plan.md")), false);
    assert_eq!(bo.ok("live_targets", json!({})), json!([]));

    // Opened again, its stream refused because the server no longer takes this computer's
    // sign-in: signed out, and the vault's sync follows at once (R-3.4.35), which is what asks
    // the UI for its live targets again.
    let team = bo.open(&folder);
    assert_eq!(
        bo.ok("live_targets", json!({})).as_array().unwrap().len(),
        1
    );
    let device = bo.ok("accounts_list", json!({}))[0]["deviceId"].clone();
    let login = api(
        Method::POST,
        &format!("{}/auth/login", server.url),
        None,
        &json!({"email": OWNER, "password": PASSWORD, "device_name": "elsewhere"}),
    );
    api(
        Method::DELETE,
        &format!("{}/me/devices/{}", server.url, device.as_str().unwrap()),
        login["token"].as_str(),
        &Value::Null,
    );
    let refused = bo.refused("live_open", json!({"vault": team, "participant": PAGE}));
    assert_eq!(refused["code"], "signedOut", "{refused}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !bo.events.lock().unwrap().iter().any(|e| {
        e["kind"] == "syncStatus" && e["vault"] == team && e["status"]["reason"] == "signedOut"
    }) {
        assert!(
            Instant::now() < deadline,
            "no signed-out status for the vault"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(bo.ok("live_targets", json!({})), json!([]));
}

// The race the gate met on 2026-12-25: a wait for the answer to an action is never met by a
// message heard before it.
#[test]
fn a_wait_after_a_mark_skips_what_was_heard_before() {
    let message = |data: &str| json!({"participant": "p", "event": "presence", "data": data});
    let heard = Heard(Arc::new(Mutex::new(vec![message("[]")])));
    let mark = heard.mark();
    let later = Arc::clone(&heard.0);
    let feeder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        later.lock().unwrap().push(message("[1]"));
    });
    assert_eq!(
        heard.until_after(mark, "p", "presence", |_| true),
        json!([1])
    );
    feeder.join().unwrap();
    assert_eq!(heard.until("p", "presence", |_| true), json!([]));
}
