// SPDX-License-Identifier: AGPL-3.0-or-later
//! `stats` blocks (R-3.1.85): a fenced code block whose info string's first word is `stats`,
//! holding `key: value` lines that name the stats a note shows (docs/proposals/insights.md
//! §3.6). The block is read here, the one parser of the format; the session answers it.

use serde::Serialize;

use crate::model::Span;

/// Which stats a block shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsBlockKind {
    /// The link graph's counts.
    Notes,
    /// Tasks by status, overdue, and done per day (the default).
    Tasks,
    /// Per actor, from history.
    Actors,
}

/// What a valid `stats` block asks for: the session's stats request, as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatsSpec {
    /// `show:`; `tasks` when the block names none.
    pub kind: StatsBlockKind,
    /// `days:`, a whole number (the session checks its range).
    pub days: Option<u32>,
    /// `project:`, only with `tasks`.
    pub project: Option<String>,
    /// `actor:`, only with `actors`.
    pub actor: Option<String>,
}

/// Why a `stats` block is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsBlockErrorCode {
    /// A line that is no known `key: value`.
    UnknownKey,
    /// A known key with a value it does not take.
    BadValue,
    /// A key written twice.
    Repeated,
    /// `project:` without `show: tasks`, or `actor:` without `show: actors`.
    NotForKind,
}

/// The first problem of a `stats` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatsBlockError {
    /// The 1-based line in the note.
    pub line: u32,
    /// What is wrong.
    pub code: StatsBlockErrorCode,
    /// The key as written (the whole line, trimmed, for a line that has none).
    pub key: String,
}

/// A `stats` block (R-3.1.85): exactly one of `request` and `error` is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatsBlock {
    /// 1-based first line (the opening fence).
    pub line: u32,
    /// The whole block, line-aligned, last terminator included.
    pub span: Span,
    /// The body's bytes.
    pub content_span: Span,
    /// What the block asks for, when it reads.
    pub request: Option<StatsSpec>,
    /// Its first problem, when it does not.
    pub error: Option<StatsBlockError>,
}

/// The `stats` blocks among a note's code blocks (R-3.1.85): fenced, the info string's first
/// word exactly `stats`.
pub(crate) fn stats_blocks(code_blocks: &[super::CodeBlock]) -> Vec<StatsBlock> {
    code_blocks
        .iter()
        .filter(|c| {
            c.fenced && c.info.as_deref().and_then(|i| i.split_whitespace().next()) == Some("stats")
        })
        .map(|c| {
            let (request, error) = match read_stats_body(&c.code, c.line + 1) {
                Ok(spec) => (Some(spec), None),
                Err(e) => (None, Some(e)),
            };
            StatsBlock {
                line: c.line,
                span: c.span,
                content_span: c.content_span,
                request,
                error,
            }
        })
        .collect()
}

/// Reads a block's body (`code`, its first line being note line `first_line`): the spec, or
/// the first error in the note's line order (R-3.1.85). A line's own error (an unknown key, a
/// bad value, a repeated key) and a `project:` or `actor:` line the block's kind does not take
/// are weighed alike, so a later line never hides an earlier one's error.
pub(crate) fn read_stats_body(code: &str, first_line: u32) -> Result<StatsSpec, StatsBlockError> {
    let mut kind: Option<StatsBlockKind> = None;
    let mut days: Option<u32> = None;
    let mut project: Option<(String, u32)> = None;
    let mut actor: Option<(String, u32)> = None;
    let mut seen: Vec<&str> = Vec::new();
    // The first line that is wrong on its own; the lines after it are still read, for the kind.
    let mut first: Option<StatsBlockError> = None;
    for (i, raw) in code.lines().enumerate() {
        let line = first_line.saturating_add(u32::try_from(i).unwrap_or(u32::MAX));
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        let err = |code, key: &str| StatsBlockError {
            line,
            code,
            key: key.to_owned(),
        };
        let read = (|| {
            let Some((key, value)) = text.split_once(':') else {
                return Err(err(StatsBlockErrorCode::UnknownKey, text));
            };
            let key = key.trim();
            let value = value.trim();
            if !matches!(key, "show" | "days" | "project" | "actor") {
                return Err(err(StatsBlockErrorCode::UnknownKey, key));
            }
            if seen.contains(&key) {
                return Err(err(StatsBlockErrorCode::Repeated, key));
            }
            seen.push(key);
            let bad = || err(StatsBlockErrorCode::BadValue, key);
            match key {
                "show" => {
                    kind = Some(match value {
                        "notes" => StatsBlockKind::Notes,
                        "tasks" => StatsBlockKind::Tasks,
                        "actors" => StatsBlockKind::Actors,
                        _ => return Err(bad()),
                    });
                }
                "days" => {
                    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(bad());
                    }
                    days = Some(value.parse().map_err(|_| bad())?);
                }
                _ => {
                    if value.is_empty() || value.contains(char::is_whitespace) {
                        return Err(bad());
                    }
                    let slot = if key == "project" {
                        &mut project
                    } else {
                        &mut actor
                    };
                    *slot = Some((value.to_owned(), line));
                }
            }
            Ok(())
        })();
        if let Err(e) = read {
            first.get_or_insert(e);
        }
    }
    let kind = kind.unwrap_or(StatsBlockKind::Tasks);
    let not_for = |line: u32, key: &str| StatsBlockError {
        line,
        code: StatsBlockErrorCode::NotForKind,
        key: key.to_owned(),
    };
    let wrong_project = project
        .as_ref()
        .filter(|_| kind != StatsBlockKind::Tasks)
        .map(|(_, line)| not_for(*line, "project"));
    let wrong_actor = actor
        .as_ref()
        .filter(|_| kind != StatsBlockKind::Actors)
        .map(|(_, line)| not_for(*line, "actor"));
    if let Some(e) = [first, wrong_project, wrong_actor]
        .into_iter()
        .flatten()
        .min_by_key(|e| e.line)
    {
        return Err(e);
    }
    Ok(StatsSpec {
        kind,
        days,
        project: project.map(|(p, _)| p),
        actor: actor.map(|(a, _)| a),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::fmt::Write as _;

    use proptest::prelude::*;

    use super::*;
    use crate::format::ParsedNote;
    use crate::paths::VaultPath;

    fn parse(text: &str) -> ParsedNote {
        ParsedNote::parse(VaultPath::new("a.md").unwrap(), text.to_owned())
    }

    fn error(body: &str) -> StatsBlockError {
        read_stats_body(body, 2).unwrap_err()
    }

    #[test]
    fn r_3_1_85_stats_blocks_are_read() {
        // R-3.1.85
        let text = "# P\n```stats\nshow: tasks\ndays: 14\n\nproject: web\n```\n```stats extra\n```\n```statsx\nshow: notes\n```\n";
        let n = parse(text);
        assert_eq!(n.stats_blocks.len(), 2);
        let b = &n.stats_blocks[0];
        assert_eq!(b.line, 2);
        assert_eq!(
            &text[b.span.range()],
            "```stats\nshow: tasks\ndays: 14\n\nproject: web\n```\n"
        );
        assert_eq!(
            b.request,
            Some(StatsSpec {
                kind: StatsBlockKind::Tasks,
                days: Some(14),
                project: Some("web".into()),
                actor: None
            })
        );
        assert_eq!(b.error, None);
        // An empty block shows the default: tasks over the default window.
        assert_eq!(
            n.stats_blocks[1].request,
            Some(StatsSpec {
                kind: StatsBlockKind::Tasks,
                days: None,
                project: None,
                actor: None
            })
        );
        // A stats block is a code block, never a query block.
        assert_eq!(n.query_blocks, []);
        assert_eq!(n.code_blocks.len(), 3);
        // Quoted, it reads without its markers.
        let q = parse("> ```stats\n> show: actors\n> actor: agent:claude\n> ```\n");
        assert_eq!(
            q.stats_blocks[0].request.as_ref().unwrap().actor.as_deref(),
            Some("agent:claude")
        );
    }

    #[test]
    fn r_3_1_85_the_first_error_is_reported_with_its_note_line() {
        // R-3.1.85
        let n = parse("text\n```stats\nshow: notes\ncolour: red\ndays: x\n```\n");
        let b = &n.stats_blocks[0];
        assert_eq!(b.request, None);
        assert_eq!(
            b.error,
            Some(StatsBlockError {
                line: 4,
                code: StatsBlockErrorCode::UnknownKey,
                key: "colour".into()
            })
        );
        let json = serde_json::to_value(b).unwrap();
        assert_eq!(json["error"]["code"], "unknown_key");
        assert!(json["request"].is_null());
    }

    #[test]
    fn r_3_1_85_each_error_code() {
        // R-3.1.85
        assert_eq!(error("tasks").code, StatsBlockErrorCode::UnknownKey);
        assert_eq!(error("tasks").key, "tasks");
        assert_eq!(error("Show: tasks").code, StatsBlockErrorCode::UnknownKey);
        assert_eq!(error("show: graphs").code, StatsBlockErrorCode::BadValue);
        assert_eq!(error("days: -3").code, StatsBlockErrorCode::BadValue);
        assert_eq!(
            error("days: 99999999999").code,
            StatsBlockErrorCode::BadValue
        );
        assert_eq!(
            error("project: two words").code,
            StatsBlockErrorCode::BadValue
        );
        assert_eq!(error("actor:").code, StatsBlockErrorCode::BadValue);
        let repeated = error("days: 7\n\ndays: 8");
        assert_eq!(
            (repeated.code, repeated.line, repeated.key.as_str()),
            (StatsBlockErrorCode::Repeated, 4, "days")
        );
        let e = error("project: web\nshow: notes");
        assert_eq!(
            (e.code, e.line, e.key.as_str()),
            (StatsBlockErrorCode::NotForKind, 2, "project")
        );
        assert_eq!(error("actor: app").code, StatsBlockErrorCode::NotForKind);
        // A key the kind does not take is the first error when its line comes first, before
        // a later line's own error.
        for body in [
            "show: notes\nproject: web\ncolour: red",
            "project: web\nshow: notes\ncolour: red",
        ] {
            let e = error(body);
            let at =
                2 + u32::try_from(body.lines().position(|l| l.starts_with("project")).unwrap())
                    .unwrap();
            assert_eq!(
                (e.code, e.line, e.key.as_str()),
                (StatsBlockErrorCode::NotForKind, at, "project"),
                "{body}"
            );
        }
        // And the other way round.
        let e = error("colour: red\nshow: notes\nproject: web");
        assert_eq!((e.code, e.line), (StatsBlockErrorCode::UnknownKey, 2));
        // A day count of 0 reads; the session refuses it (R-3.2.38).
        assert_eq!(read_stats_body("days: 0", 1).unwrap().days, Some(0));
    }

    fn render(spec: &StatsSpec) -> String {
        let mut out = String::new();
        let kind = match spec.kind {
            StatsBlockKind::Notes => "notes",
            StatsBlockKind::Tasks => "tasks",
            StatsBlockKind::Actors => "actors",
        };
        let _ = writeln!(out, "show: {kind}");
        if let Some(d) = spec.days {
            let _ = writeln!(out, "days: {d}");
        }
        if let Some(p) = &spec.project {
            let _ = writeln!(out, "project: {p}");
        }
        if let Some(a) = &spec.actor {
            let _ = writeln!(out, "actor: {a}");
        }
        out
    }

    #[test]
    fn r_3_1_85_a_bad_show_is_the_first_error_even_when_a_repeated_show_follows() {
        // R-3.1.85: `show: x` is a bad value and the `show: notes` after it is repeated, so the
        // block has no `show:`, its kind is `tasks`, and `project:` above them is no error: the
        // first error is the bad value (a case the property test found, with its oracle fixed).
        let err = read_stats_body("project: web\nshow: x\nshow: notes\n", 3).unwrap_err();
        assert_eq!(
            (err.line, err.code, err.key.as_str()),
            (4, StatsBlockErrorCode::BadValue, "show")
        );
    }

    const PIECES: [&str; 14] = [
        "show: tasks",
        "show: notes",
        "show: actors",
        "show: x",
        "days: 7",
        "days: 3660",
        "days: ",
        "project: web",
        "actor: agent:claude",
        "",
        "  ",
        "nonsense",
        "colour: red",
        "```",
    ];

    proptest! {
        /// R-3.1.85: any body parses without a panic, to exactly one of a request and an error;
        /// the note's text is kept byte for byte (nothing is rewritten); a request read back from
        /// its canonical text is the same request.
        #[test]
        fn r_3_1_85_any_body_reads_to_one_answer(
            lines in proptest::collection::vec(prop_oneof![
                proptest::sample::select(&PIECES[..]).prop_map(str::to_owned),
                "[ -~]{0,16}",
            ], 0..8),
            crlf in any::<bool>(),
        ) {
            // R-3.1.85
            let eol = if crlf { "\r\n" } else { "\n" };
            let mut text = format!("# T{eol}```stats{eol}");
            for l in &lines {
                text.push_str(l);
                text.push_str(eol);
            }
            text.push_str("```");
            text.push_str(eol);
            let n = parse(&text);
            prop_assert_eq!(n.source(), text.as_str());
            for b in &n.stats_blocks {
                prop_assert!(b.request.is_some() != b.error.is_some());
                if let Some(spec) = &b.request {
                    prop_assert_eq!(&read_stats_body(&render(spec), 1).unwrap(), spec);
                }
                if let Some(e) = &b.error {
                    prop_assert!(e.line > b.line);
                    // It is the first: with its line blanked, no earlier line is refused. The
                    // later lines with its key, each a `repeated` error after it, are blanked too:
                    // left in, one would take the key's place and give an earlier line a meaning
                    // it didn't have (R-3.1.85: `show: x` then `show: notes` reads as no `show:`,
                    // so a `project:` above them is no error).
                    let body_first = b.line + 1;
                    let skip = usize::try_from(e.line - body_first).unwrap();
                    let key_of = |l: &str| l.trim().split_once(':').map_or(l.trim(), |(k, _)| k.trim()).to_owned();
                    let blanked: Vec<&str> = text[b.content_span.range()]
                        .lines()
                        .enumerate()
                        .map(|(i, l)| if i == skip || (i > skip && key_of(l) == e.key) { "" } else { l })
                        .collect();
                    if let Err(after) = read_stats_body(&blanked.join("\n"), body_first) {
                        prop_assert!(after.line > e.line, "{:?} then {:?}", e, after);
                    }
                }
            }
        }
    }
}
