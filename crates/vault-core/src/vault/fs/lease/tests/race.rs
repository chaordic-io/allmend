// SPDX-License-Identifier: AGPL-3.0-or-later
//! The data-loss regression of spike 7, experiment F: two writer processes on one vault whose
//! kernel locks do not reach each other and whose file system refuses the atomic exchange (a
//! Docker Desktop or VM mount: 9P, virtiofs), each with several sessions adding tasks and
//! claiming the same tasks at once, as `allmend add` and `allmend claim` do. With the lock
//! folder nothing is lost, each task has one claimant, and history is one unbroken chain per
//! file. Without it (the lock as it was, kept as a switch for comparison) adds are lost
//! silently and claims won twice; `legacy_lock_loses_adds_across_kernels` measures how often.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{across_kernels, child, p};
use crate::history::Actor;
use crate::ids::TaskId;
use crate::ops::{Claimant, TaskRef};
use crate::session::{ClaimResult, Session};
use crate::vault::fs::native::Seams;
use crate::vault::{ClaimMode, Fs, NativeFs, Vault, VaultConfig, VaultEnv};

const SIDES: [&str; 2] = ["hostside", "sandbox"];
const THREADS: usize = 3;
const ADDS: usize = 30;
const CLAIMS: usize = 20;

const MODE: &str = "RACE_MODE";
const SIDE: &str = "RACE_SIDE";
const OUT: &str = "RACE_OUT";
const PAUSE: &str = "RACE_PAUSE_US";

/// What one process reports: the adds that succeeded, those that failed other than as a
/// conflict (which says nothing was written), the claims it won, and its errors.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Report {
    added: Vec<String>,
    unsure: Vec<String>,
    claimed: Vec<String>,
    errors: Vec<String>,
}

/// What survived a race.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Outcome {
    /// Adds reported as done whose task is not in the inbox.
    pub lost_adds: usize,
    /// Adds that failed other than as a conflict (an internal error: the session found its
    /// task missing right after writing it) and are not in the inbox.
    pub lost_on_error: usize,
    /// Tasks two claimants were told they won.
    pub double_claims: usize,
    /// History records whose `before` is not the previous record's `after` for that file.
    pub chain_breaks: usize,
    /// Operations that failed (conflicts that outlasted the retries, storage errors).
    pub errors: Vec<String>,
}

fn seams(lock_dir: bool, pause: Duration) -> Seams {
    let mut seams = across_kernels(5_000, 100);
    seams.lock_dir = lock_dir;
    seams.swap_pause = pause;
    seams
}

fn claim_id(n: usize) -> String {
    format!("t-race{n:02}")
}

fn capture(s: &mut Session, text: &str) -> Result<(), String> {
    let request = serde_json::from_value(serde_json::json!({
        "vault": "v1",
        "text": text,
        "ignored": [],
        "locale": "en-US",
    }))
    .unwrap();
    s.capture(&request, &Actor::Cli)
        .map(drop)
        .map_err(|e| e.to_string())
}

fn claim(s: &mut Session, id: &str, me: &Claimant, actor: &Actor) -> Result<bool, String> {
    let task = s
        .index()
        .task_by_id(&TaskId::parse(id).unwrap())
        .map(|t| TaskRef {
            path: t.note_path().clone(),
            index: t.position(),
        })
        .ok_or_else(|| format!("no task {id}"))?;
    match s.claim(&task, me, false, actor) {
        Ok(ClaimResult::Claimed { .. }) => Ok(true),
        Ok(_) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

/// One process of the race: `THREADS` sessions, each adding `ADDS` tasks and claiming every
/// race task, interleaved, as soon as the parent says go.
pub(super) fn run_child(dir: &Path) {
    let side = std::env::var(SIDE).unwrap();
    let lock_dir = std::env::var(MODE).unwrap() == "lock";
    let pause = Duration::from_micros(std::env::var(PAUSE).unwrap().parse().unwrap());
    let out = PathBuf::from(std::env::var(OUT).unwrap());
    let reports: Vec<Report> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..THREADS)
            .map(|t| {
                let side = &side;
                scope.spawn(move || {
                    let fs: Arc<dyn Fs> =
                        Arc::new(NativeFs::portable(dir).with_seams(seams(lock_dir, pause)));
                    let mut s = Session::open("v1", fs, VaultEnv::system().unwrap()).unwrap();
                    let name = format!("{side}{t}");
                    let actor = Actor::Agent(name.clone());
                    let me = Claimant {
                        by: Some(format!("agent:{name}")),
                        instance: Some("i".into()),
                        mode: Some(ClaimMode::Unassigned),
                    };
                    while !dir.join("go").exists() {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    let mut report = Report::default();
                    for i in 0..ADDS.max(CLAIMS) {
                        if i < ADDS {
                            let text = format!("add-{side}-{t}-{i}");
                            match capture(&mut s, &text) {
                                Ok(()) => report.added.push(text),
                                Err(e) => {
                                    if !e.starts_with("conflict") {
                                        report.unsure.push(text.clone());
                                    }
                                    report.errors.push(format!("add {text}: {e}"));
                                }
                            }
                        }
                        if i < CLAIMS {
                            let id = claim_id(i);
                            match claim(&mut s, &id, &me, &actor) {
                                Ok(true) => report.claimed.push(id),
                                Ok(false) => {}
                                Err(e) => report.errors.push(format!("claim {id}: {e}")),
                            }
                        }
                    }
                    report
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let merged = reports.into_iter().fold(Report::default(), |mut all, r| {
        all.added.extend(r.added);
        all.unsure.extend(r.unsure);
        all.claimed.extend(r.claimed);
        all.errors.extend(r.errors);
        all
    });
    std::fs::write(out, serde_json::to_vec(&merged).unwrap()).unwrap();
}

/// Runs one race in a fresh vault: with the lock folder (`lock_dir`) or as before it, with
/// `pause` between the check and the rename of each swap.
pub(super) fn race(lock_dir: bool, pause: Duration) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    let vault = Vault::init(
        fs,
        VaultConfig::new("Race", "UTC"),
        &Actor::System,
        VaultEnv::system().unwrap(),
    )
    .unwrap();
    let mut claims = String::new();
    for n in 0..CLAIMS {
        writeln!(claims, "- [ ] race {n} @id({})", claim_id(n)).unwrap();
    }
    let written = vault
        .write(
            &p("Claims.md"),
            None,
            &crate::vault::NewContent::Text(format!("# Claims\n{claims}")),
            &Actor::System,
        )
        .unwrap();
    assert!(matches!(written, crate::vault::WriteOutcome::Written(_)));
    drop(vault);
    let outs = tempfile::tempdir().unwrap();
    let mut children: Vec<_> = SIDES
        .iter()
        .map(|side| {
            let out = outs.path().join(side);
            let mode = if lock_dir { "lock" } else { "legacy" };
            let child = child(
                "vault::fs::lease::tests::lease_child",
                "race",
                dir.path(),
                &[
                    (MODE, mode.to_owned()),
                    (SIDE, (*side).to_owned()),
                    (OUT, out.display().to_string()),
                    (PAUSE, pause.as_micros().to_string()),
                ],
            )
            .spawn()
            .unwrap();
            (child, out)
        })
        .collect();
    std::fs::write(dir.path().join("go"), b"").unwrap();
    let mut outcome = Outcome::default();
    let mut added = Vec::new();
    let mut unsure = Vec::new();
    let mut claimed: BTreeMap<String, usize> = BTreeMap::new();
    for (child, out) in &mut children {
        assert!(child.wait().unwrap().success(), "a race process failed");
        let report: Report = serde_json::from_slice(&std::fs::read(out).unwrap()).unwrap();
        added.extend(report.added);
        unsure.extend(report.unsure);
        for id in report.claimed {
            *claimed.entry(id).or_default() += 1;
        }
        outcome.errors.extend(report.errors);
    }
    let inbox = std::fs::read_to_string(dir.path().join("Inbox.md")).unwrap_or_default();
    let present: BTreeSet<&str> = inbox
        .lines()
        .filter_map(|l| l.split_whitespace().find(|w| w.starts_with("add-")))
        .collect();
    outcome.lost_adds = added
        .iter()
        .filter(|a| !present.contains(a.as_str()))
        .count();
    outcome.lost_on_error = unsure
        .iter()
        .filter(|a| !present.contains(a.as_str()))
        .count();
    outcome.double_claims = claimed.values().filter(|n| **n > 1).count();
    // Every record's `before` is the previous record's `after` for its file (R-3.3.7).
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    let vault = Vault::open(fs, VaultEnv::system().unwrap()).unwrap();
    let mut last = BTreeMap::new();
    for record in vault.history().records().unwrap() {
        if let Some(prev) = last.insert(record.path.clone(), record.after)
            && prev != record.before
        {
            outcome.chain_breaks += 1;
        }
    }
    outcome
}

/// With the lock folder, the race loses nothing, even with a pause that holds the swap's
/// window open for a millisecond each time.
#[test]
fn r_3_3_7_writers_on_two_kernels_without_exchange_lose_nothing() {
    // R-3.3.7, R-3.3.79 (spike 7, experiment F; docs/decisions/2026-11-30-writers-also-take-a-lock-directory-with-a-lease-so-the-write.md)
    for pause in [Duration::ZERO, Duration::from_millis(1)] {
        let outcome = race(true, pause);
        assert_eq!(outcome, Outcome::default(), "pause {pause:?}");
    }
}

/// The comparison: the lock as it was before the lock folder, on the same mount. Run by hand
/// (`cargo test -p vault-core legacy_lock_loses -- --ignored --nocapture`); it prints how often
/// each kind of damage happened.
#[test]
#[ignore = "measures the old failure rate; slow and, by design, failing"]
fn legacy_lock_loses_adds_across_kernels() {
    let rounds: usize = std::env::var("RACE_ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(10);
    for pause in [Duration::ZERO, Duration::from_millis(1)] {
        let mut damaged = 0;
        let mut totals = (0, 0, 0, 0, 0);
        let mut kinds = BTreeMap::new();
        for _ in 0..rounds {
            let o = race(false, pause);
            if o.lost_adds + o.lost_on_error + o.double_claims + o.chain_breaks > 0 {
                damaged += 1;
            }
            totals.0 += o.lost_adds;
            totals.1 += o.double_claims;
            totals.2 += o.chain_breaks;
            totals.3 += o.errors.len();
            totals.4 += o.lost_on_error;
            for e in &o.errors {
                let kind: String = e.split(": ").skip(1).collect::<Vec<_>>().join(": ");
                *kinds
                    .entry(kind.chars().take(90).collect::<String>())
                    .or_insert(0usize) += 1;
            }
        }
        println!("errors by kind: {kinds:#?}");
        println!(
            "legacy, pause {pause:?}: {damaged}/{rounds} rounds damaged; adds lost {} reported \
             done + {} reported as an internal error, of {}; double claims {} of {}, chain \
             breaks {}, errors {}",
            totals.0,
            totals.4,
            rounds * SIDES.len() * THREADS * ADDS,
            totals.1,
            rounds * CLAIMS,
            totals.2,
            totals.3
        );
        assert!(
            damaged > 0,
            "the old lock lost nothing: the test no longer shows the failure"
        );
    }
}
