// SPDX-License-Identifier: AGPL-3.0-or-later
//! An agent's activity by local day (R-3.10.37): counted per agent (its name's case folded) and
//! day in the viewer's zone, the week from the vault's `week_start`, within the page's budget.

use std::fmt::Write as _;
use std::time::Instant;

use super::*;
use crate::history::ChangeRecord;
use crate::session::api::ActivityCounts;

/// A session over a fresh vault in `zone` whose clock the test moves, at 2026-11-25 (a
/// Wednesday) 10:00 UTC.
fn clocked(zone: &str) -> (Session, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(NOW));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let mut config = VaultConfig::new("Personal", zone);
    config.week_start = jiff::civil::Weekday::Monday;
    let s = Session::init("v1", Arc::new(MemoryFs::new()), config, &APP, env).unwrap();
    (s, clock)
}

fn counts(completed: usize, created: usize, edited: usize, asked: usize) -> ActivityCounts {
    ActivityCounts {
        completed,
        created,
        edited,
        asked,
    }
}

const DAY: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

#[test]
fn r_3_10_37_counts_per_agent_and_local_day() {
    let (mut s, clock) = clocked("UTC");
    let claude = Actor::Agent("claude".into());
    write_text_as(
        &mut s,
        "Decisions.md",
        "# Decisions\n\n- [ ] Which venue? @id(t-pick)\n",
        &APP,
    );
    // Yesterday: two tasks created in one note, one note edited. Only the newest change below
    // spells the agent `claude`; every older one spells it `Claude`.
    clock.set(NOW - DAY);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [ ] Book @id(t-book)\n- [ ] Pay @id(t-pay1)\n",
        &Actor::Agent("Claude".into()),
    );
    write_text_as(&mut s, "Log.md", "# Log\n", &Actor::Agent("Claude".into()));
    // Today: one completed, one question asked, the same note twice is one note.
    clock.set(NOW - jiff::SignedDuration::from_secs(60));
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [x] Book @id(t-book)\n- [ ] Pay @id(t-pay1)\n",
        &Actor::Agent("Claude".into()),
    );
    clock.set(NOW);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [x] Book @id(t-book)\n- [ ] Pay @blocked-by(t-pick) @id(t-pay1)\n",
        &claude,
    );
    // A person's change counts for nobody.
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [x] Book @id(t-book)\n- [x] Pay @blocked-by(t-pick) @id(t-pay1)\n",
        &APP,
    );
    let all = s.agent_activity().unwrap();
    assert_eq!(all.len(), 1, "{all:?}");
    let a = &all[0];
    // Spelled as its newest change spells it.
    assert_eq!(a.name, "claude");
    assert_eq!(a.days.len(), 7);
    assert_eq!(a.days[6].day, "2026-11-25");
    assert_eq!(a.days[5].day, "2026-11-24");
    assert_eq!(a.days[6].counts, counts(1, 0, 1, 1));
    assert_eq!(a.days[5].counts, counts(0, 2, 2, 0));
    assert_eq!(a.days[0].counts, counts(0, 0, 0, 0));
    // The week started on Monday the 23rd: both days count.
    assert_eq!(a.week, counts(1, 2, 3, 1));
}

#[test]
fn r_3_10_37_days_are_the_viewers_and_the_week_starts_on_its_day() {
    // NOW is Wednesday 2026-11-25 09:46 UTC. Sunday the 22nd 11:46 UTC is in the last 7 days
    // but not this week (it starts on Monday the 23rd); 8 days ago is in neither.
    let sunday = NOW - DAY * 3 + jiff::SignedDuration::from_hours(2);
    let (mut s, clock) = clocked("UTC");
    let claude = Actor::Agent("claude".into());
    clock.set(sunday);
    write_text_as(&mut s, "Sun.md", "- [ ] One\n", &claude);
    clock.set(NOW - DAY * 8);
    write_text_as(&mut s, "Old.md", "- [ ] Old\n", &claude);
    clock.set(NOW);
    let a = &s.agent_activity().unwrap()[0];
    assert_eq!(a.days[3].day, "2026-11-22");
    assert_eq!(a.days[3].counts, counts(0, 1, 1, 0));
    assert_eq!(a.week, counts(0, 0, 0, 0));
    // In Auckland (UTC+13) that instant is already Monday the 23rd, 00:46: this week.
    let (mut s, clock) = clocked("Pacific/Auckland");
    clock.set(sunday);
    write_text_as(
        &mut s,
        "Sun.md",
        "- [ ] One\n",
        &Actor::Agent("claude".into()),
    );
    clock.set(NOW);
    let a = &s.agent_activity().unwrap()[0];
    assert_eq!(a.days.last().unwrap().day, "2026-11-25");
    assert_eq!(a.week, counts(0, 1, 1, 0));
    // Nobody with no change in the span is listed.
    let (s, _) = clocked("UTC");
    assert_eq!(s.agent_activity().unwrap(), []);
}

#[test]
fn r_3_10_37_edited_counts_notes_once_under_their_new_path() {
    let (mut s, _) = clocked("UTC");
    let claude = Actor::Agent("claude".into());
    write_text_as(&mut s, "Plan.md", "# Plan\n", &APP);
    for i in 0..3 {
        write_text_as(&mut s, &format!("Garden/N{i}.md"), "# N\n", &APP);
    }
    // A rename is one note, not its old path and its new one.
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Plan.md"),
            to: vp("Done/Plan.md"),
        }],
        &claude,
    )
    .unwrap();
    let a = &s.agent_activity().unwrap()[0];
    assert_eq!(a.days[6].counts, counts(0, 0, 1, 0));
    assert_eq!(a.week, counts(0, 0, 1, 0));
    // An attachment is not a note: an agent that only adds one edited no note.
    let (mut s, _) = clocked("UTC");
    s.add_file("attachments", "receipt.pdf", b"%PDF", &claude)
        .unwrap();
    let all = s.agent_activity().unwrap();
    assert!(
        all.iter()
            .all(|a| a.week.edited == 0 && a.days.iter().all(|d| d.counts.edited == 0)),
        "{all:?}"
    );
}

#[test]
fn r_3_10_37_asked_is_distinct_over_the_week_and_only_what_asks_a_person() {
    let (mut s, clock) = clocked("UTC");
    let claude = Actor::Agent("claude".into());
    write_text_as(
        &mut s,
        "Decisions.md",
        "# Decisions\n\n- [ ] Which venue? @id(t-pick)\n\
         - [ ] Draft it @assign(agent:bot) @id(t-draft)\n\
         - [x] Settled @id(t-done)\n",
        &APP,
    );
    let free = "# Plan\n\n- [ ] Pay @id(t-pay1)\n";
    let blocked = "# Plan\n\n- [ ] Pay @blocked-by(t-pick) @id(t-pay1)\n";
    // Monday: the agent asks; Tuesday: it takes the blocker off and adds it again.
    clock.set(NOW - DAY * 2);
    write_text_as(&mut s, "Plan.md", free, &claude);
    write_text_as(&mut s, "Plan.md", blocked, &claude);
    clock.set(NOW - DAY);
    write_text_as(&mut s, "Plan.md", free, &claude);
    write_text_as(&mut s, "Plan.md", blocked, &claude);
    // Today: a blocker held by an agent and one already done ask nobody.
    clock.set(NOW);
    write_text_as(
        &mut s,
        "Other.md",
        "# Other\n\n- [ ] A @id(t-a)\n- [ ] B @id(t-b)\n",
        &claude,
    );
    write_text_as(
        &mut s,
        "Other.md",
        "# Other\n\n- [ ] A @blocked-by(t-draft) @id(t-a)\n- [ ] B @blocked-by(t-done) @id(t-b)\n",
        &claude,
    );
    let a = &s.agent_activity().unwrap()[0];
    assert_eq!(a.days[4].counts.asked, 1);
    assert_eq!(a.days[5].counts.asked, 1);
    assert_eq!(a.days[6].counts.asked, 0);
    // One decision waits, so the week asked one question, not two.
    assert_eq!(a.week.asked, 1);
}

#[test]
fn r_3_10_37_a_change_dated_after_now_counts_on_no_day() {
    // A synced device whose clock runs a day ahead.
    let (mut s, clock) = clocked("UTC");
    let claude = Actor::Agent("claude".into());
    clock.set(NOW + DAY);
    write_text_as(&mut s, "Ahead.md", "- [ ] Ahead\n", &claude);
    clock.set(NOW);
    write_text_as(&mut s, "Now.md", "# Now\n", &claude);
    let a = &s.agent_activity().unwrap()[0];
    assert_eq!(a.days[6].day, "2026-11-25");
    assert_eq!(a.days[6].counts, counts(0, 0, 1, 0));
    assert!(a.days[..6].iter().all(|d| d.counts == counts(0, 0, 0, 0)));
    assert_eq!(a.week, counts(0, 0, 1, 0));
}

/// R-3.10.37's budget: the Agents page's first paint from a warm cache, for a week of 5,000
/// changes by one agent over 50 notes of 40 tasks, under 100 ms in a release build (20 times
/// that in a debug build, as the index's benchmarks allow).
#[test]
fn r_3_10_37_a_warm_week_of_one_agent_within_budget() {
    let slack: u32 = if cfg!(debug_assertions) { 20 } else { 1 };
    let (s, _) = clocked("UTC");
    let history = s.vault.history();
    let mut prev: Vec<Option<ContentHash>> = vec![None; 50];
    for i in 0..5_000u32 {
        let n = (i % 50) as usize;
        let mut text = String::from("# Plan\n\n");
        for t in 0..40u32 {
            let done = if (i / 50) % 40 >= t { 'x' } else { ' ' };
            let _ = writeln!(text, "- [{done}] Task {t} of note {n}");
        }
        let after = history.store_blob(text.as_bytes()).unwrap();
        let time = NOW - jiff::SignedDuration::from_secs(i64::from(5_000 - i) * 100);
        history
            .append(&ChangeRecord::test_write(
                time,
                u64::from(i),
                Actor::Agent("claude".into()),
                vp(&format!("Notes/Note {n}.md")),
                prev[n],
                after,
            ))
            .unwrap();
        prev[n] = Some(after);
    }
    // Warm: the cache filled by a first read.
    let cold = s.agent_activity().unwrap();
    assert!(cold[0].week.completed > 1_000, "{:?}", cold[0].week);
    let t0 = Instant::now();
    let warm = s.agent_activity().unwrap();
    let ms = t0.elapsed().as_millis();
    assert_eq!(warm, cold);
    println!("agent_activity of 5,000 changes, warm: {ms} ms");
    assert!(ms < u128::from(100 * slack), "warm {ms} ms");
}
