// SPDX-License-Identifier: AGPL-3.0-or-later
//! Timing for the release-build benchmarks (`make scale`): an operation's bound is checked on
//! its warm run, its first run is reported beside it.
//!
//! Why: a benchmark's first call of a code path can wait on the operating system, not on our
//! code: the test binary's pages of that code read back from disk after other processes pushed
//! them out of the page cache (major page faults). On a busy machine that wait reached 127 ms on
//! a search whose work takes 5 ms; evicting the binary from the page cache reproduces it. The
//! spec's bounds (SPEC R-3.2.28, R-3.2.29, R-3.2.48: "a search answers in under 50 ms in a release
//! build") are on the work the code does, so they are checked against a second, warm run, and
//! the first run must answer the same, so warming changes nothing a user sees.

use std::fmt::Debug;
use std::time::{Duration, Instant};

/// The variable that makes [`within`] report a time over its budget instead of failing: set to
/// `report` by CI, whose shared runners are not the machine the budgets were set on (the gate's
/// `scale` step on GitHub's runner was 1.2 to 2 times slower, 2026-12-08). The benchmarks' results
/// are checked either way; the budgets are enforced in `make check` on the reference machine, at
/// every verified point (decision 2026-12-08-ci-reports-the-scale-benchmarks-times-the-budgets-are-enforc).
pub const BUDGETS: &str = "ALLMEND_SCALE_BUDGETS";

/// Checks the time `took` of `what` against its `budget` (a spec's bound): over it fails, unless
/// [`BUDGETS`] is `report`, when a `perf: over budget (reported only)` line is printed instead.
///
/// # Panics
/// Over the budget when budgets are enforced, and when [`BUDGETS`] holds anything but `report`
/// (a typo must not turn the check off).
pub fn within(what: &str, took: Duration, budget: Duration) {
    let mode = std::env::var(BUDGETS).ok();
    match verdict(what, took, budget, mode.as_deref()) {
        Ok(Some(line)) => eprintln!("{line}"),
        Ok(None) => {}
        Err(failure) => panic!("{failure}"),
    }
}

/// [`within`]'s decision: `Ok(None)` within the budget, `Ok(Some(line))` over it when only
/// reported, `Err` over it when enforced or for an unknown mode.
fn verdict(
    what: &str,
    took: Duration,
    budget: Duration,
    mode: Option<&str>,
) -> Result<Option<String>, String> {
    let report = match mode {
        None => false,
        Some("report") => true,
        Some(other) => return Err(format!("{BUDGETS} is `{other}`: only `report` is known")),
    };
    if took < budget {
        Ok(None)
    } else if report {
        Ok(Some(format!(
            "perf: over budget (reported only): {what} took {took:?}, budget {budget:?}"
        )))
    } else {
        Err(format!("{what} took {took:?}, budget {budget:?}"))
    }
}

/// The slowest first and warm runs of a set of operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timings {
    /// The slowest first run: the code's work plus whatever the machine made it wait for.
    pub first: Duration,
    /// The slowest warm run: the one a bound is checked against.
    pub warm: Duration,
}

/// Runs `op` on each of `inputs` once (the first run), then on each again (the warm run), timing
/// each run and printing both as `perf: {what} `{input}` first …, warm … ({answer:?})`.
///
/// # Panics
/// When a warm run answers otherwise than the first run of the same input.
pub fn first_and_warm<T: PartialEq + Debug>(
    what: &str,
    inputs: &[&str],
    mut op: impl FnMut(&str) -> T,
) -> Timings {
    timed(what, inputs, |i| format!("`{i}`"), |i| op(i))
}

/// [`first_and_warm`] for an operation that is not keyed by a query string: `op` gets each of
/// `inputs` (a page cursor, a path, a case name, or `()` for one operation), shown as `{input:?}`
/// in the `perf:` line. An operation that changes what it works on (an edit, an append) keeps
/// its own count in `op`, so its warm run does the same work on a fresh target, not a no-op.
///
/// # Panics
/// When a warm run answers otherwise than the first run of the same input.
pub fn first_and_warm_of<I: Debug, T: PartialEq + Debug>(
    what: &str,
    inputs: &[I],
    op: impl FnMut(&I) -> T,
) -> Timings {
    timed(what, inputs, |i| format!("{i:?}"), op)
}

fn timed<I: ?Sized, R: std::borrow::Borrow<I>, T: PartialEq + Debug>(
    what: &str,
    inputs: &[R],
    label: impl Fn(&I) -> String,
    mut op: impl FnMut(&I) -> T,
) -> Timings {
    let mut run = |input: &I| {
        let start = Instant::now();
        let answer = op(input);
        (start.elapsed(), answer)
    };
    let first: Vec<(Duration, T)> = inputs.iter().map(|i| run(i.borrow())).collect();
    let mut worst = Timings {
        first: Duration::ZERO,
        warm: Duration::ZERO,
    };
    for (input, (cold, answer)) in inputs.iter().zip(first) {
        let input = input.borrow();
        let (warm, again) = run(input);
        let label = label(input);
        assert_eq!(
            again, answer,
            "{what} {label}: the warm run answers otherwise"
        );
        eprintln!("perf: {what} {label} first {cold:?}, warm {warm:?} ({answer:?})");
        worst.first = worst.first.max(cold);
        worst.warm = worst.warm.max(warm);
    }
    worst
}

/// [`first_and_warm_of`] with the warm time the fastest of `runs` warm runs of each input, for an
/// operation that reads only (each run does the same work and answers the same). On a machine
/// busy with other jobs one warm run measures the machine as much as the code: a 100,000-note
/// neighbourhood took about 260 ms against its 200 ms bound beside other jobs, well under it
/// alone. Interference only ever adds time, so the fastest run is nearest the code's own cost
/// (SPEC R-3.6.154; decision 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
///
/// # Panics
/// When a warm run answers otherwise than the first run of the same input, or `runs` is 0.
pub fn first_and_best_of<I: Debug, T: PartialEq + Debug>(
    what: &str,
    inputs: &[I],
    runs: usize,
    mut op: impl FnMut(&I) -> T,
) -> Timings {
    assert!(runs > 0, "{what}: at least one warm run");
    let mut worst = Timings {
        first: Duration::ZERO,
        warm: Duration::ZERO,
    };
    for input in inputs {
        let start = Instant::now();
        let answer = op(input);
        let cold = start.elapsed();
        let mut best = Duration::MAX;
        for _ in 0..runs {
            let start = Instant::now();
            let again = op(input);
            best = best.min(start.elapsed());
            assert_eq!(
                again, answer,
                "{what} {input:?}: the warm run answers otherwise"
            );
        }
        eprintln!(
            "perf: {what} {input:?} first {cold:?}, best of {runs} warm {best:?} ({answer:?})"
        );
        worst.first = worst.first.max(cold);
        worst.warm = worst.warm.max(best);
    }
    worst
}

#[cfg(test)]
mod tests {

    /// The budgets are enforced unless CI says `report`; a typo never turns them off.
    #[test]
    fn a_budget_fails_unless_only_reported() {
        let ms = Duration::from_millis;
        assert_eq!(verdict("x", ms(10), ms(50), None), Ok(None));
        assert_eq!(verdict("x", ms(10), ms(50), Some("report")), Ok(None));
        assert_eq!(
            verdict("search", ms(66), ms(50), None),
            Err("search took 66ms, budget 50ms".to_owned())
        );
        assert_eq!(
            verdict("search", ms(50), ms(50), None),
            Err("search took 50ms, budget 50ms".to_owned())
        );
        assert_eq!(
            verdict("search", ms(66), ms(50), Some("report")),
            Ok(Some(
                "perf: over budget (reported only): search took 66ms, budget 50ms".to_owned()
            ))
        );
        for typo in ["", "Report", "off", "reported"] {
            assert!(verdict("x", ms(1), ms(50), Some(typo)).is_err(), "{typo}");
        }
    }

    use super::*;

    #[test]
    fn the_best_warm_run_is_the_warm_time() {
        // The first run slow; of the warm runs, only the second is quick.
        let mut n = 0;
        let t = first_and_best_of("op", &["a"], 3, |input| {
            n += 1;
            if n != 3 {
                std::thread::sleep(Duration::from_millis(30));
            }
            input.len()
        });
        assert_eq!(n, 4);
        assert!(t.first >= Duration::from_millis(30), "{t:?}");
        assert!(t.warm < Duration::from_millis(30), "{t:?}");
    }

    #[test]
    #[should_panic(expected = "op \"a\": the warm run answers otherwise")]
    fn a_best_of_warm_run_must_answer_as_the_first() {
        let mut n = 0;
        first_and_best_of("op", &["a"], 2, |_| {
            n += 1;
            n
        });
    }

    #[test]
    fn the_warm_time_is_the_second_run_s() {
        // The first run of each input is slow, its second fast.
        let mut seen: Vec<String> = Vec::new();
        let t = first_and_warm("op", &["a", "b"], |input| {
            if !seen.iter().any(|s| s == input) {
                std::thread::sleep(Duration::from_millis(30));
            }
            seen.push(input.to_owned());
            input.len()
        });
        assert_eq!(seen, ["a", "b", "a", "b"]);
        assert!(t.first >= Duration::from_millis(30), "{t:?}");
        assert!(t.warm < Duration::from_millis(30), "{t:?}");
    }

    #[test]
    #[should_panic(expected = "op `a`: the warm run answers otherwise")]
    fn a_warm_run_must_answer_as_the_first() {
        let mut n = 0;
        first_and_warm("op", &["a"], |_| {
            n += 1;
            n
        });
    }

    #[test]
    fn inputs_other_than_strings_are_timed_the_same_way() {
        // A page cursor as the input, and an operation that edits: it keeps its own count, so
        // each of its runs does the work again and answers the same.
        let mut runs = 0;
        let t = first_and_warm_of("page", &[None, Some(3_u32)], |cursor| {
            runs += 1;
            if runs <= 2 {
                std::thread::sleep(Duration::from_millis(30));
            }
            cursor.map_or(0, |c| c + 1)
        });
        assert_eq!(runs, 4);
        assert!(t.first >= Duration::from_millis(30), "{t:?}");
        assert!(t.warm < Duration::from_millis(30), "{t:?}");
        // One operation with no input.
        let mut calls = 0;
        first_and_warm_of("one", &[()], |()| {
            calls += 1;
            7
        });
        assert_eq!(calls, 2);
    }

    #[test]
    #[should_panic(expected = "op Some(2): the warm run answers otherwise")]
    fn a_warm_run_of_any_input_must_answer_as_the_first() {
        let mut n = 0;
        first_and_warm_of("op", &[Some(2)], |_| {
            n += 1;
            n
        });
    }
}
