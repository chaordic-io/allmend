// SPDX-License-Identifier: AGPL-3.0-or-later
//! Field-level merge of one task line (R-3.4.4 to R-3.4.8).
//!
//! A task line is taken apart into fields: the prefix (indentation, list marker and the space
//! before the checkbox), the completion (status with `@done` and `@cancelled`), the title and
//! every other token key. Each field is merged 3-way on its own; the merged fields are then
//! written onto one of the input lines with the format's single-line helpers, so bytes that no
//! field change touches are kept.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{FieldResolution, Side, WinnerRule};
use crate::diff::{Chunk, diff3};
use crate::format::{
    Edit, TaskLine, add_token_in_line, apply_edits, parse_task_line, remove_token_in_line,
    set_status_in_line, set_token_in_line,
};
use crate::model::{DateValue, KnownKey, Span, TaskStatus};

/// Each side's edit time, for the "later edit wins" rules.
#[derive(Debug, Clone, Copy)]
pub(super) struct Clock {
    pub local: jiff::Timestamp,
    pub remote: jiff::Timestamp,
}

impl Clock {
    /// The later edit's side; on a tie the side whose value sorts higher, so the result does
    /// not depend on which side is local (R-3.4.6).
    fn later(self, local_value: &str, remote_value: &str) -> Side {
        if (self.local, local_value) >= (self.remote, remote_value) {
            Side::Local
        } else {
            Side::Remote
        }
    }
}

type Values = Vec<Option<String>>;

/// The status with its completion tokens: merged as one field so a winning status brings its
/// own `@done` / `@cancelled` along (R-3.4.5).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Completion {
    status: TaskStatus,
    done: Values,
    cancelled: Values,
}

impl Completion {
    fn text(&self) -> String {
        let mut s = format!("[{}]", self.status.marker());
        for (key, values) in [("done", &self.done), ("cancelled", &self.cancelled)] {
            s.push_str(&tokens_text(key, values));
        }
        s
    }
}

/// A task line's fields (R-3.4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fields {
    prefix: String,
    completion: Completion,
    title: String,
    /// Every other token key with its values in written order.
    tokens: BTreeMap<String, Values>,
}

fn tokens_text(key: &str, values: &Values) -> String {
    values
        .iter()
        .map(|v| match v {
            Some(v) => format!(" @{key}({v})"),
            None => format!(" @{key}"),
        })
        .collect()
}

fn values_of(tl: &TaskLine, key: &str) -> Values {
    tl.tokens
        .iter()
        .filter(|t| t.key == key)
        .map(|t| t.value.clone())
        .collect()
}

/// The fields of a task line, or `None` if it is not one.
pub(super) fn fields(line: &str) -> Option<Fields> {
    let tl = parse_task_line(line)?;
    let mut tokens: BTreeMap<String, Values> = BTreeMap::new();
    for t in &tl.tokens {
        if t.key != "done" && t.key != "cancelled" {
            tokens
                .entry(t.key.clone())
                .or_default()
                .push(t.value.clone());
        }
    }
    for (key, values) in &mut tokens {
        if is_set_key(key) {
            values.sort();
            values.dedup();
        }
    }
    Some(Fields {
        prefix: line[..tl.checkbox - 1].to_owned(),
        completion: Completion {
            status: tl.status,
            done: values_of(&tl, "done"),
            cancelled: values_of(&tl, "cancelled"),
        },
        title: tl.title,
        tokens,
    })
}

/// A 3-way pick of one field: agreed, or changed differently on both sides.
enum Pick<T> {
    Agreed(T),
    Clash(T, T),
}

fn three<T: PartialEq + Clone>(base: Option<&T>, local: &T, remote: &T) -> Pick<T> {
    if local == remote || base == Some(remote) {
        Pick::Agreed(local.clone())
    } else if base == Some(local) {
        Pick::Agreed(remote.clone())
    } else {
        Pick::Clash(local.clone(), remote.clone())
    }
}

/// Whether a key's values are a set: repeatable known keys (`@remind`, `@assign`) and
/// unknown keys (R-3.4.7). Their order and repetitions carry no meaning.
fn is_set_key(key: &str) -> bool {
    key.parse::<KnownKey>().map_or(true, KnownKey::repeatable)
}

/// Values either side removed are removed, values either side added are added (R-3.4.7).
/// All three are sorted sets; so is the result.
fn set_merge(base: &Values, local: &Values, remote: &Values) -> Values {
    let mut out: Values = local
        .iter()
        .filter(|v| !base.contains(v) || remote.contains(v))
        .cloned()
        .collect();
    out.extend(remote.iter().filter(|v| !base.contains(v)).cloned());
    out.sort();
    out.dedup();
    out
}

fn first_date(values: &Values) -> Option<DateValue> {
    values.first()?.as_deref()?.parse().ok()
}

/// Orders date values by calendar date, then time (a date without time first).
/// How two `@done` values compare (R-3.4.5): an instant by its date and time in UTC, so `Z`
/// and offset values compare as instants; a date or floating time as written; a date sorts
/// before the same date with a time.
fn date_key(d: DateValue) -> (jiff::civil::Date, Option<jiff::civil::Time>) {
    match d {
        DateValue::Fixed(..) => d.local(&jiff::tz::TimeZone::UTC),
        _ => (d.date(), d.time()),
    }
}

/// What merging one task line gave.
#[derive(Debug, Clone)]
pub(super) struct TaskOutcome {
    /// The merged line, without terminator.
    pub line: String,
    /// Fields both sides changed, with the rule that decided each.
    pub resolutions: Vec<FieldResolution>,
    /// The remote line, when the title (or the line as a whole) could not be merged; it is
    /// kept in a conflict callout under the task (R-3.4.8).
    pub conflict: Option<String>,
}

impl TaskOutcome {
    fn plain(line: &str) -> Self {
        Self {
            line: line.to_owned(),
            resolutions: Vec::new(),
            conflict: None,
        }
    }
}

/// Merges one task's line (R-3.4.4). Lines are without terminators; `base` is `None` when
/// both sides added the task.
pub(super) fn merge_line(
    base: Option<&str>,
    local: &str,
    remote: &str,
    clock: Clock,
    name: &str,
) -> TaskOutcome {
    if local == remote || base == Some(remote) {
        return TaskOutcome::plain(local);
    }
    if base == Some(local) {
        return TaskOutcome::plain(remote);
    }
    let (Some(lf), Some(rf)) = (fields(local), fields(remote)) else {
        return conflict(local, remote);
    };
    let bf = base.and_then(fields);
    let mut m = FieldMerge {
        clock,
        name,
        resolutions: Vec::new(),
    };
    let prefix = m.scalar(
        "indent",
        bf.as_ref().map(|f| &f.prefix),
        &lf.prefix,
        &rf.prefix,
        String::clone,
    );
    let completion = m.completion(bf.as_ref(), &lf, &rf);
    let tokens = m.tokens(bf.as_ref(), &lf, &rf);
    let (title, title_clash) = match three(bf.as_ref().map(|f| &f.title), &lf.title, &rf.title) {
        Pick::Agreed(t) => (t, false),
        Pick::Clash(lt, rt) => {
            let bt = bf.as_ref().map_or("", |f| f.title.as_str());
            merge_words(bt, &lt, &rt).map_or((lt, true), |t| (t, false))
        }
    };
    let merged = Fields {
        prefix,
        completion,
        title,
        tokens,
    };
    match render(base, bf.as_ref(), local, &lf, remote, &rf, &merged) {
        Some(line) => TaskOutcome {
            line,
            resolutions: m.resolutions,
            conflict: title_clash.then(|| remote.to_owned()),
        },
        // The remote line is quoted whole and the local one stays: no field was resolved.
        None => conflict(local, remote),
    }
}

/// Merges the fields of one task, recording each clash a rule decided.
struct FieldMerge<'n> {
    clock: Clock,
    name: &'n str,
    resolutions: Vec<FieldResolution>,
}

impl FieldMerge<'_> {
    fn record<T>(
        &mut self,
        field: &str,
        (local, remote): (T, T),
        texts: (String, String),
        rule: WinnerRule,
        winner: Side,
    ) -> T {
        let (lt, rt) = texts;
        let (kept, lost, value) = match winner {
            Side::Local => (lt, rt, local),
            Side::Remote => (rt, lt, remote),
        };
        self.resolutions.push(FieldResolution {
            task: self.name.to_owned(),
            field: field.to_owned(),
            winner,
            rule,
            kept,
            lost,
        });
        value
    }

    /// A single-valued field: a clash goes to the later edit (R-3.4.6).
    fn scalar<T: PartialEq + Clone>(
        &mut self,
        field: &str,
        base: Option<&T>,
        local: &T,
        remote: &T,
        text: impl Fn(&T) -> String,
    ) -> T {
        match three(base, local, remote) {
            Pick::Agreed(v) => v,
            Pick::Clash(lv, rv) => {
                let texts = (text(&lv), text(&rv));
                let winner = self.clock.later(&texts.0, &texts.1);
                self.record(field, (lv, rv), texts, WinnerRule::LaterEdit, winner)
            }
        }
    }

    /// Status with `@done` / `@cancelled`: closing beats reopening, then the later `@done`,
    /// then the later edit (R-3.4.5).
    fn completion(&mut self, bf: Option<&Fields>, lf: &Fields, rf: &Fields) -> Completion {
        let (lc, rc) = (&lf.completion, &rf.completion);
        let (lv, rv) = match three(bf.map(|f| &f.completion), lc, rc) {
            Pick::Agreed(v) => return v,
            Pick::Clash(lv, rv) => (lv, rv),
        };
        let texts = (lv.text(), rv.text());
        let closed = (lv.status != TaskStatus::Open, rv.status != TaskStatus::Open);
        let both_done = lv.status == TaskStatus::Done && rv.status == TaskStatus::Done;
        let dates = (
            first_date(&lv.done).map(date_key),
            first_date(&rv.done).map(date_key),
        );
        let (rule, winner) = match (closed, dates) {
            ((true, false), _) => (WinnerRule::CompletionOverReopen, Side::Local),
            ((false, true), _) => (WinnerRule::CompletionOverReopen, Side::Remote),
            (_, (Some(ld), Some(rd))) if both_done && ld > rd => {
                (WinnerRule::LaterDone, Side::Local)
            }
            (_, (Some(ld), Some(rd))) if both_done && ld < rd => {
                (WinnerRule::LaterDone, Side::Remote)
            }
            _ => (WinnerRule::LaterEdit, self.clock.later(&texts.0, &texts.1)),
        };
        self.record("status", (lv, rv), texts, rule, winner)
    }

    /// Every other token key: single-valued keys as [`Self::scalar`], sets merged (R-3.4.7).
    fn tokens(
        &mut self,
        bf: Option<&Fields>,
        lf: &Fields,
        rf: &Fields,
    ) -> BTreeMap<String, Values> {
        let mut out = BTreeMap::new();
        let keys: BTreeSet<&String> = lf
            .tokens
            .keys()
            .chain(rf.tokens.keys())
            .chain(bf.iter().flat_map(|f| f.tokens.keys()))
            .collect();
        for key in keys {
            let get = |f: &Fields| f.tokens.get(key).cloned().unwrap_or_default();
            let (lv, rv, bv) = (get(lf), get(rf), bf.map(get));
            let merged = if is_set_key(key) {
                match three(bv.as_ref(), &lv, &rv) {
                    Pick::Agreed(v) => v,
                    Pick::Clash(lv, rv) => set_merge(&bv.unwrap_or_default(), &lv, &rv),
                }
            } else {
                // `@status` is reported as `@status`: `status` is the checkbox's field
                // (R-3.4.5), and history must tell the two apart (R-3.4.6).
                let field = if key == KnownKey::Status.as_str() {
                    "@status"
                } else {
                    key.as_str()
                };
                self.scalar(field, bv.as_ref(), &lv, &rv, |v| tokens_text(key, v))
            };
            if !merged.is_empty() {
                out.insert(key.clone(), merged);
            }
        }
        out
    }
}

fn conflict(local: &str, remote: &str) -> TaskOutcome {
    TaskOutcome {
        line: local.to_owned(),
        resolutions: Vec::new(),
        conflict: Some(remote.to_owned()),
    }
}

/// How many fields of `f` differ from `merged`.
fn distance(f: &Fields, merged: &Fields) -> usize {
    let keys: BTreeSet<&String> = f.tokens.keys().chain(merged.tokens.keys()).collect();
    usize::from(f.prefix != merged.prefix)
        + usize::from(f.completion != merged.completion)
        + usize::from(f.title != merged.title)
        + keys
            .into_iter()
            .filter(|k| f.tokens.get(*k) != merged.tokens.get(*k))
            .count()
}

/// Writes the merged fields onto the input line that needs the fewest field edits (the base
/// on a tie, then the smaller line, so the result does not depend on which side is local).
/// Returns `None` if the line cannot carry the fields.
fn render(
    base: Option<&str>,
    bf: Option<&Fields>,
    local: &str,
    lf: &Fields,
    remote: &str,
    rf: &Fields,
    merged: &Fields,
) -> Option<String> {
    let mut candidates: Vec<(usize, u8, &str)> = vec![
        (distance(lf, merged), 1, local),
        (distance(rf, merged), 1, remote),
    ];
    if let (Some(b), Some(f)) = (base, bf) {
        candidates.push((distance(f, merged), 0, b));
    }
    let (_, _, start) = candidates.into_iter().min()?;
    let line = apply(start, merged)?;
    (fields(&line).as_ref() == Some(merged)).then_some(line)
}

/// Replaces a task line's title: the checkbox, then the title, then the line's tokens in their
/// written order.
fn set_title(line: &str, title: &str) -> Option<String> {
    let tl = parse_task_line(line)?;
    let mut out = line[..tl.checkbox + 2].to_owned();
    if !title.is_empty() {
        out.push(' ');
        out.push_str(title);
    }
    for t in &tl.tokens {
        out.push(' ');
        out.push_str(&line[t.span.range()]);
    }
    Some(out)
}

/// Applies the merged fields to `line` with the format's single-line edits.
fn apply(line: &str, merged: &Fields) -> Option<String> {
    let current = fields(line)?;
    let mut line = if current.title == merged.title {
        line.to_owned()
    } else {
        set_title(line, &merged.title)?
    };
    if current.prefix != merged.prefix {
        line = format!("{}{}", merged.prefix, &line[current.prefix.len()..]);
    }
    if current.completion.status != merged.completion.status {
        line = set_status_in_line(&line, merged.completion.status).ok()?;
    }
    let mut wanted: BTreeMap<&str, &Values> =
        merged.tokens.iter().map(|(k, v)| (k.as_str(), v)).collect();
    wanted.insert("done", &merged.completion.done);
    wanted.insert("cancelled", &merged.completion.cancelled);
    let mut have: HashMap<&str, &Values> = current
        .tokens
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    have.insert("done", &current.completion.done);
    have.insert("cancelled", &current.completion.cancelled);
    let empty = Vec::new();
    let keys: BTreeSet<&str> = wanted.keys().chain(have.keys()).copied().collect();
    for key in keys {
        let want = wanted.get(key).copied().unwrap_or(&empty);
        let had = have.get(key).copied().unwrap_or(&empty);
        if had == want {
            continue;
        }
        line = if is_set_key(key) {
            let mut l = retain_values(&line, key, want)?;
            for v in want.iter().filter(|v| !had.contains(v)) {
                l = add_token_in_line(&l, key, v.as_deref()).ok()?;
            }
            l
        } else {
            match want.as_slice() {
                [] => remove_token_in_line(&line, key).ok()?,
                [one] => set_token_in_line(&line, key, one.as_deref()).ok()?,
                many => {
                    let mut l = remove_token_in_line(&line, key).ok()?;
                    for v in many {
                        l = add_token_in_line(&l, key, v.as_deref()).ok()?;
                    }
                    l
                }
            }
        };
    }
    Some(line)
}

/// Removes the `key` tokens whose value is not in `keep`, and repeated ones, each with the
/// spaces before it.
fn retain_values(line: &str, key: &str, keep: &Values) -> Option<String> {
    let tl = parse_task_line(line)?;
    let mut seen: Vec<&Option<String>> = Vec::new();
    let mut edits = Vec::new();
    for t in tl.tokens.iter().filter(|t| t.key == key) {
        if keep.contains(&t.value) && !seen.contains(&&t.value) {
            seen.push(&t.value);
            continue;
        }
        let blanks =
            line[..t.span.start].len() - line[..t.span.start].trim_end_matches([' ', '\t']).len();
        edits.push(Edit::delete(Span::new(t.span.start - blanks, t.span.end)));
    }
    apply_edits(line, &edits).ok()
}

/// 3-way merges a title word by word; `None` if both sides changed the same words
/// differently (R-3.4.8).
pub(super) fn merge_words(base: &str, local: &str, remote: &str) -> Option<String> {
    let split = |s: &'_ str| -> Vec<String> {
        if s.is_empty() {
            Vec::new()
        } else {
            s.split(' ').map(str::to_owned).collect()
        }
    };
    let (bw, lw, rw) = (split(base), split(local), split(remote));
    let mut table: HashMap<String, u32> = HashMap::new();
    let mut id_of = |w: &[String]| -> Vec<u32> {
        w.iter()
            .map(|x| {
                let n = u32::try_from(table.len()).unwrap_or(u32::MAX);
                *table.entry(x.clone()).or_insert(n)
            })
            .collect()
    };
    let (bi, li, ri) = (id_of(&bw), id_of(&lw), id_of(&rw));
    let mut out: Vec<&str> = Vec::new();
    for chunk in diff3(&bi, &li, &ri) {
        match chunk {
            Chunk::Stable(_, y, _) => out.push(&lw[y]),
            Chunk::Unstable {
                base: b,
                local: l,
                remote: r,
            } => {
                if li[l.clone()] == bi[b.clone()] {
                    out.extend(rw[r].iter().map(String::as_str));
                } else if ri[r.clone()] == bi[b] || li[l.clone()] == ri[r] {
                    out.extend(lw[l].iter().map(String::as_str));
                } else {
                    return None;
                }
            }
        }
    }
    Some(out.join(" "))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn clock() -> Clock {
        let t: jiff::Timestamp = "2026-11-25T10:00:00Z".parse().unwrap();
        Clock {
            local: t,
            remote: t,
        }
    }

    #[test]
    fn a_line_that_cannot_be_merged_keeps_both() {
        let o = merge_line(Some("- [ ] a"), "not a task", "- [x] a", clock(), "a");
        assert_eq!(o.line, "not a task");
        assert_eq!(o.conflict.as_deref(), Some("- [x] a"));
        // Fields that no line can carry.
        let mut f = fields("- [ ] a @p(high)").unwrap();
        f.tokens.insert("p".into(), vec![Some("1)".into())]);
        assert_eq!(apply("- [ ] a @p(high)", &f), None);
        assert_eq!(set_title("nope", "x"), None);
        assert_eq!(apply("nope", &f), None);
        assert_eq!(retain_values("nope", "p", &vec![]), None);
    }

    #[test]
    fn a_line_no_input_can_carry_reports_no_resolution() {
        // Regression: `p` clashed and was resolved, then no line could carry the merged fields
        // (the backticks parse differently); the outcome quoted the remote line but still
        // reported the resolution, which history then recorded although the file keeps local.
        let (base, local, remote) = (
            "- [ ] ` [[ `",
            "- [ ] @p(medium) ` @p(high) [[ `",
            "- [x] ` @p(high) [[",
        );
        let later = Clock {
            local: clock().local,
            remote: clock().local + jiff::SignedDuration::from_secs(60),
        };
        for c in [clock(), later] {
            let o = merge_line(Some(base), local, remote, c, "t");
            assert_eq!(o.line, local);
            assert_eq!(o.conflict.as_deref(), Some(remote));
            assert!(o.resolutions.is_empty(), "{:?}", o.resolutions);
        }
    }

    #[test]
    fn a_non_repeatable_key_written_twice_is_rewritten_in_order() {
        let base = "- [ ] a @due(2026-11-01)";
        let local = "- [ ] a @due(2026-11-02) @due(2026-11-03) @x";
        let remote = "- [ ] a @due(2026-11-01) @p(high)";
        let o = merge_line(Some(base), local, remote, clock(), "a");
        assert_eq!(
            o.line,
            "- [ ] a @due(2026-11-02) @due(2026-11-03) @p(high) @x"
        );
    }

    #[test]
    fn titles_merge_or_report_a_clash() {
        assert_eq!(
            merge_words("a b c", "x a b c", "a b c y").as_deref(),
            Some("x a b c y")
        );
        assert_eq!(merge_words("a b", "a c", "a d"), None);
        assert_eq!(merge_words("", "", "a").as_deref(), Some("a"));
        assert_eq!(merge_words("a", "b", "b").as_deref(), Some("b"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4000))]

        /// Any three task-ish lines: never panics; the result is a task line carrying the
        /// merged fields, or the local line with the remote one kept for a callout.
        #[test]
        fn merge_line_never_loses_a_side(
            base in "- \\[[ x-]\\]( (a|b|`|\\\\|\\[\\[|\\]\\]|@p\\((high|low)\\)|@status\\((Blocked|On hold)\\)|@due\\(2026-1[12]-0[1-9]\\)|@assign\\((sam|kim)\\)|@x|@id\\(t-aaaa\\))){0,6}",
            local in "- \\[[ x-]\\]( (a|b|c|`|\\\\|\\[\\[|\\]\\]|@p\\((high|low)\\)|@status\\((Blocked|On hold)\\)|@due\\(2026-1[12]-0[1-9]\\)|@assign\\((sam|kim)\\)|@x|@id\\(t-aaaa\\))){0,6}",
            remote in "- \\[[ x-]\\]( (a|b|d|`|\\\\|\\[\\[|\\]\\]|@p\\((high|low)\\)|@status\\((Blocked|On hold)\\)|@due\\(2026-1[12]-0[1-9]\\)|@assign\\((sam|kim)\\)|@x|@id\\(t-aaaa\\))){0,6}",
        ) {
            let o = merge_line(Some(&base), &local, &remote, clock(), "t");
            prop_assert!(parse_task_line(&o.line).is_some());
            if let Some(r) = &o.conflict {
                prop_assert_eq!(r, &remote);
            }
        }
    }
}
