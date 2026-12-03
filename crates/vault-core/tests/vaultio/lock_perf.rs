// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the write lock costs (R-3.3.7): a single write and 1,000 sequential captures through
//! the session API on a real folder, the numbers printed. Not a pass/fail check (timings vary
//! by machine), so it is ignored by default; run it with
//! `cargo test --release -p vault-core --test vaultio lock_perf -- --ignored --nocapture`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use vault_core::history::Actor;
use vault_core::session::Session;
use vault_core::session::api::CaptureRequest;
use vault_core::vault::{Fs, NativeFs, NewContent, VaultConfig, VaultEnv, WriteOutcome};

use super::{native_vault, p};

const SINGLE_WRITES: usize = 500;
const CAPTURES: usize = 1_000;

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}

#[test]
#[ignore = "a measurement, not a check: run by hand with --release --nocapture"]
fn lock_perf_single_write_and_1000_captures() {
    // A single compare-and-swap write of a small note, repeated: the median and the first.
    let (_dir, vault) = native_vault();
    let note = p("Note.md");
    let mut expected = None;
    let mut samples = Vec::with_capacity(SINGLE_WRITES);
    for i in 0..SINGLE_WRITES {
        let text = format!("# Note\n\nversion {i}\n");
        let start = Instant::now();
        let out = vault
            .write(
                &note,
                expected.as_ref(),
                &NewContent::Text(text),
                &Actor::Cli,
            )
            .unwrap();
        samples.push(start.elapsed());
        let WriteOutcome::Written(record) = out else {
            panic!("{out:?}")
        };
        expected = record.after;
    }
    let first = samples[0];
    println!(
        "single write: first {first:?}, median {:?} over {SINGLE_WRITES}",
        median(samples)
    );

    // The lock alone, taken and released with nothing inside.
    let dir = tempfile::tempdir().unwrap();
    let fs = NativeFs::new(dir.path());
    let mut samples = Vec::with_capacity(SINGLE_WRITES);
    for _ in 0..SINGLE_WRITES {
        let start = Instant::now();
        fs.with_lock(&mut || Ok(())).unwrap();
        samples.push(start.elapsed());
    }
    println!(
        "empty lock: median {:?} over {SINGLE_WRITES}",
        median(samples)
    );

    // 1,000 captures into the Inbox, one after another, as `allmend add` makes them.
    let dir = tempfile::tempdir().unwrap();
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(dir.path()));
    let mut s = Session::init(
        "v1",
        fs,
        VaultConfig::new("Perf", "UTC"),
        &Actor::System,
        VaultEnv::system().unwrap(),
    )
    .unwrap();
    let start = Instant::now();
    for i in 0..CAPTURES {
        let request: CaptureRequest = serde_json::from_value(serde_json::json!({
            "vault": "v1",
            "text": format!("perf task {i}"),
            "ignored": [],
            "locale": "en-US",
        }))
        .unwrap();
        s.capture(&request, &Actor::Cli).unwrap();
    }
    let total = start.elapsed();
    println!(
        "{CAPTURES} captures: total {total:?}, {:?} each",
        total / u32::try_from(CAPTURES).unwrap()
    );
}
