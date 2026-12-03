// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend stats` and `allmend graph` (R-3.3.108): MCP `vault_stats` and `get_graph`'s
//! answers (R-3.3.107), as plain text or, with `--json`, as they are.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};
use vault_core::history::Actor;

use crate::commands::{Failure, open, print};

/// `allmend stats` without a kind: the notes and tasks summaries together, each called with
/// `args` (`vault_stats`' arguments) and its own `kind`.
///
/// # Errors
/// 1 for an argument out of range or an unknown project.
pub fn summary(
    given: Option<&Path>,
    args: &Value,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let call = |kind: &str| {
        let mut args = args.clone();
        args["kind"] = json!(kind);
        service.call("vault_stats", args, &Actor::Cli, false)
    };
    let value = json!({ "notes": call("notes")?, "tasks": call("tasks")? });
    print(out, json, &value, |v| {
        format!("{}{}", stats_text(&v["notes"]), stats_text(&v["tasks"]))
    })?;
    Ok(0)
}

fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// One stats or health answer as text.
pub(crate) fn stats_text(v: &Value) -> String {
    let mut out = String::new();
    match s(&v["kind"]) {
        "notes" => {
            let _ = writeln!(
                out,
                "Notes: {}, links: {}, broken links: {}, orphans: {}",
                n(&v["notes"]),
                n(&v["links"]),
                n(&v["broken"]),
                n(&v["orphans"])
            );
        }
        "tasks" => {
            let t = &v["totals"];
            let project = v["project"]
                .as_str()
                .map_or_else(String::new, |p| format!(" in project {p}"));
            let _ = writeln!(
                out,
                "Tasks{project}: {} open ({} overdue), {} done, {} cancelled",
                n(&t["open"]),
                n(&t["overdue"]),
                n(&t["done"]),
                n(&t["cancelled"])
            );
            let days: Vec<String> = v["done_per_day"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| n(&d["count"]) > 0)
                .map(|d| format!("{} {}", s(&d["day"]), n(&d["count"])))
                .collect();
            let _ = writeln!(
                out,
                "Done {} to {}: {}",
                s(&v["from"]),
                s(&v["to"]),
                if days.is_empty() {
                    "none".to_owned()
                } else {
                    days.join(", ")
                }
            );
        }
        "actors" => actors_text(v, &mut out),
        "agents" => agents_text(v, &mut out),
        kind => health_text(kind, v, &mut out),
    }
    out
}

/// A node as text: a note's path, a task's note and title, a folder cluster's folder and size.
fn node_label(node: &Value) -> String {
    match s(&node["kind"]) {
        "task" => format!("{} › {}", s(&node["path"]), s(&node["title"])),
        "cluster" => format!("{}/ ({} notes)", s(&node["path"]), n(&node["notes"])),
        _ => s(&node["path"]).to_owned(),
    }
}

/// A graph answer as text: its nodes, then its edges as `a -> b (n)`.
pub(crate) fn graph_text(v: &Value) -> String {
    let nodes = v["nodes"].as_array().cloned().unwrap_or_default();
    let edges = v["edges"].as_array().cloned().unwrap_or_default();
    let mut out = format!(
        "{} nodes, {} edges, {} notes matched",
        nodes.len(),
        edges.len(),
        n(&v["matched"])
    );
    if v["clustered"] == true {
        out.push_str(", clustered by folder");
    }
    if v["truncated"] == true {
        out.push_str(", cut to the bound");
    }
    out.push('\n');
    for node in &nodes {
        let _ = writeln!(out, "{}", node_label(node));
    }
    let label = |i: &Value| {
        usize::try_from(n(i))
            .ok()
            .and_then(|i| nodes.get(i))
            .map_or_else(String::new, node_label)
    };
    for e in &edges {
        let kind = match s(&e["kind"]) {
            "link" => String::new(),
            other => format!(", {other}"),
        };
        let _ = writeln!(
            out,
            "{} -> {} ({}{kind})",
            label(&e["from"]),
            label(&e["to"]),
            n(&e["count"])
        );
    }
    out
}

/// `actors` as text: one line per actor, its changes and what it did to tasks.
fn actors_text(v: &Value, out: &mut String) {
    let actors = v["actors"].as_array().cloned().unwrap_or_default();
    if actors.is_empty() {
        let _ = writeln!(
            out,
            "No changes from {} to {} (UTC)",
            s(&v["from"]),
            s(&v["to"])
        );
    }
    for a in &actors {
        let t = &a["totals"];
        let mut line = format!("{}  {} changes", s(&a["actor"]), n(&t["changes"]));
        for (key, label) in [
            ("created", "created"),
            ("completed", "completed"),
            ("reopened", "reopened"),
            ("cancelled", "cancelled"),
            ("removed", "removed"),
            ("claimed", "claimed"),
            ("released", "released"),
            ("outcomes", "outcomes"),
            ("undone_by_others", "undone by others"),
        ] {
            if n(&t[key]) > 0 {
                let _ = write!(line, ", {} {label}", n(&t[key]));
            }
        }
        let _ = writeln!(out, "{line}");
    }
}

/// A rate as text (R-3.2.44): its counts, and the rate with its range under 30 cases, the rate
/// alone from 30, nothing but "too few to say" under 5.
fn rate_text(r: &Value, of: &str) -> String {
    let pct = |x: &Value| (x.as_f64().unwrap_or(0.0) * 100.0).round();
    let counts = format!("{} of {} {of}", n(&r["hits"]), n(&r["n"]));
    match s(&r["show"]) {
        "range" => format!(
            "{counts} ({}%, likely {}–{}%)",
            pct(&r["rate"]),
            pct(&r["low"]),
            pct(&r["high"])
        ),
        "rate" => format!("{counts} ({}%)", pct(&r["rate"])),
        _ => format!("{counts} (too few to say)"),
    }
}

/// Minutes as text: `42 min`, `3 h 5 min`, `2 d 4 h`.
fn minutes_text(m: i64) -> String {
    match m {
        m if m < 60 => format!("{m} min"),
        m if m < 24 * 60 => match m % 60 {
            0 => format!("{} h", m / 60),
            r => format!("{} h {r} min", m / 60),
        },
        m => match (m / 60) % 24 {
            0 => format!("{} d", m / (24 * 60)),
            h => format!("{} d {h} h", m / (24 * 60)),
        },
    }
}

/// An agent's claim mode (R-3.3.79) as text: `unassigned` also claims tasks nobody is
/// assigned to.
fn claim_text(mode: &str) -> &'static str {
    match mode {
        "unassigned" => "claims tasks assigned to it or to nobody",
        _ => "claims tasks assigned to it",
    }
}

/// A row's model line (R-3.3.114): its model, or the models stated in its work, "as stated by
/// the agent", or "Model not stated"; with its client and version when it is a client's row.
fn model_text(a: &Value) -> String {
    let models: Vec<&str> = a["models"]
        .as_array()
        .map_or_else(Vec::new, |m| m.iter().map(s).collect());
    let mut text = match (a["model"].as_str(), models.as_slice()) {
        (Some(m), _) => format!("Model: {m}, as stated by the agent"),
        (None, []) => "Model not stated".to_owned(),
        (None, [one]) if a["model_unstated"] != true => {
            format!("Model: {one}, as stated by the agent")
        }
        (None, several) => format!("Models, as stated by the agent: {}", several.join(", ")),
    };
    if a["model"].is_null() && !models.is_empty() && a["model_unstated"] == true {
        text.push_str("; not stated for some work");
    }
    if let Some(c) = a["client"].as_str() {
        let _ = write!(text, "; client {c}");
        if let Some(v) = a["client_version"].as_str() {
            let _ = write!(text, " {v}");
        }
    }
    text
}

/// A row's first lines: the agent with its claim mode, then its model (R-3.3.110, R-3.3.114).
fn head_text(a: &Value, out: &mut String) {
    let _ = writeln!(out, "{} ({})", s(&a["agent"]), claim_text(s(&a["claim"])));
    let _ = writeln!(out, "  {}", model_text(a));
}

/// `agents` as text (R-3.3.110): per agent, what it took and how it went, every rate with its
/// counts; no overall score.
fn agents_text(v: &Value, out: &mut String) {
    let agents = v["agents"].as_array().cloned().unwrap_or_default();
    let _ = writeln!(
        out,
        "Agents from {} to {} (UTC)",
        s(&v["from"]),
        s(&v["to"])
    );
    if let Some(groups) = v["same_work"].as_array() {
        let names: Vec<&str> = groups.iter().map(s).collect();
        let _ = writeln!(
            out,
            "Compared on the same work: {}",
            if names.is_empty() {
                "no project or tag where each agent took 5 or more tasks".to_owned()
            } else {
                names.join(", ")
            }
        );
    }
    if agents.is_empty() {
        let _ = writeln!(out, "No agent changed anything or took a task");
    }
    for a in &agents {
        let w = &a["work"];
        head_text(a, out);
        let _ = writeln!(
            out,
            "  Took {}: finished {}, handed back {} ({} released by someone else, {} closed by someone else), still open {}, closed with their parent {}; {} without a claim; {} went stale",
            n(&w["taken"]),
            n(&w["finished"]),
            n(&w["handed_back"]),
            n(&w["released_by_others"]),
            n(&w["closed_by_others"]),
            n(&w["still_open"]),
            n(&w["closed_with_parent"]),
            n(&w["unclaimed"]),
            n(&w["went_stale"]),
        );
        let _ = writeln!(
            out,
            "  Finished: {}",
            rate_text(&a["finish_rate"], "finished or handed back")
        );
        if let Some(c) = a["claim_to_done"].as_object() {
            let m = |k: &str| minutes_text(c.get(k).and_then(Value::as_i64).unwrap_or(0));
            let _ = writeln!(
                out,
                "  Claim to done: median {}, 80% within {}; waited {} on people",
                m("median_minutes"),
                m("p80_minutes"),
                minutes_text(a["waiting_minutes"].as_i64().unwrap_or(0))
            );
        }
        let answer = a["answer_time"]["median_minutes"]
            .as_i64()
            .map_or_else(String::new, |m| {
                format!(", median answer time {}", minutes_text(m))
            });
        let _ = writeln!(
            out,
            "  Questions: {} asked, {} answered{answer}",
            n(&a["questions"]),
            n(&a["answered"])
        );
        let _ = writeln!(out, "  Outcomes: {}", rate_text(&a["outcomes"], "given"));
        let _ = writeln!(
            out,
            "  Reopened: {}; {} pending, {} so far",
            rate_text(&a["reopened"], "finished tasks"),
            n(&a["reopened_pending"]),
            n(&a["reopened_count"])
        );
        let _ = writeln!(
            out,
            "  Undone: {}; {} pending, {} so far",
            rate_text(&a["undone"], "changes"),
            n(&a["undone_pending"]),
            n(&a["undone_count"])
        );
        let _ = writeln!(
            out,
            "  Reworked: {}; {} pending, {} so far",
            rate_text(&a["reworked"], "lines added"),
            n(&a["reworked_pending"]),
            n(&a["reworked_count"])
        );
        let _ = writeln!(
            out,
            "  Lint introduced: {}",
            rate_text(&a["lint"], "changes to notes")
        );
        if let Some(c) = a["coverage"].as_object() {
            let _ = writeln!(
                out,
                "  The comparison covers {} of its {} tasks",
                c.get("hits").map_or(0, n),
                c.get("n").map_or(0, n)
            );
        }
    }
}

/// A note-health page as text: one line per entry.
fn health_text(kind: &str, v: &Value, out: &mut String) {
    let items = v["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        let _ = writeln!(out, "None");
    }
    for i in &items {
        let path = s(&i["path"]);
        let _ = match kind {
            "hubs" => writeln!(out, "{path}  {} links in", n(&i["backlinks"])),
            "broken" => writeln!(
                out,
                "{path}:{}  {}",
                n(&i["link"]["line"]),
                s(&i["link"]["target"])
            ),
            "untouched" => match i["last_change"].as_str() {
                Some(at) => {
                    writeln!(out, "{path}  last changed {}", &at[..at.len().min(10)])
                }
                None => writeln!(out, "{path}  no change in history"),
            },
            _ => writeln!(out, "{path}"),
        };
    }
    if !v["next"].is_null() {
        let _ = writeln!(out, "More: the next page's cursor is `next` in --json");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn r_3_3_110_minutes_read_as_minutes_hours_and_days() {
        for (m, text) in [
            (0, "0 min"),
            (59, "59 min"),
            (60, "1 h"),
            (61, "1 h 1 min"),
            (185, "3 h 5 min"),
            (1439, "23 h 59 min"),
            (1440, "1 d"),
            (1500, "1 d 1 h"),
            (2 * 1440 + 4 * 60 + 30, "2 d 4 h"),
        ] {
            assert_eq!(minutes_text(m), text, "{m}");
        }
    }

    #[test]
    fn r_3_3_110_each_rate_reads_as_the_spec_spells_it() {
        let range = json!({"hits": 19, "n": 22, "rate": 0.8636, "low": 0.6664, "high": 0.9527, "show": "range"});
        assert_eq!(
            rate_text(&range, "finished or handed back"),
            "19 of 22 finished or handed back (86%, likely 67–95%)"
        );
        let rate = json!({"hits": 30, "n": 35, "rate": 0.857_14, "low": 0.7, "high": 0.94, "show": "rate"});
        assert_eq!(rate_text(&rate, "given"), "30 of 35 given (86%)");
        let few = json!({"hits": 1, "n": 2, "rate": 0.5, "low": 0.09, "high": 0.9, "show": "few"});
        assert_eq!(
            rate_text(&few, "changes"),
            "1 of 2 changes (too few to say)"
        );
    }

    #[test]
    fn r_3_3_110_an_agent_s_lines() {
        let rate = |hits: u32, n: u32| json!({"hits": hits, "n": n, "rate": f64::from(hits) / f64::from(n), "low": 0.6664, "high": 0.9527, "show": "range"});
        let agent = |claim: &str| {
            json!({
                "agent": "agent:claude",
                "claim": claim,
                "work": {"taken": 22, "finished": 19, "handed_back": 3, "released_by_others": 1,
                         "closed_by_others": 1, "still_open": 0, "closed_with_parent": 0,
                         "unclaimed": 2, "went_stale": 1},
                "finish_rate": rate(19, 22),
                "claim_to_done": {"n": 17, "median_minutes": 42, "p80_minutes": 185},
                "waiting_minutes": 1500,
                "questions": 4,
                "answered": 3,
                "answer_time": {"n": 3, "median_minutes": 61, "p80_minutes": 90},
                "outcomes": rate(19, 22),
                "reopened": rate(19, 22),
                "reopened_pending": 2,
                "reopened_count": 3,
                "undone": rate(19, 22),
                "undone_pending": 4,
                "undone_count": 5,
                "reworked": rate(19, 22),
                "reworked_pending": 6,
                "reworked_count": 7,
                "lint": rate(19, 22),
                "coverage": {"hits": 15, "n": 22, "show": "range"},
            })
        };
        let v = json!({
            "kind": "agents", "from": "2026-11-01", "to": "2026-11-28",
            "same_work": ["#ops", "project:web"],
            "agents": [agent("assigned"), agent("unassigned")],
        });
        let text = stats_text(&v);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Agents from 2026-11-01 to 2026-11-28 (UTC)");
        assert_eq!(lines[1], "Compared on the same work: #ops, project:web");
        assert_eq!(lines[2], "agent:claude (claims tasks assigned to it)");
        // R-3.3.114: the model line follows the agent's line.
        assert_eq!(lines[3], "  Model not stated");
        assert_eq!(
            lines[5],
            "  Finished: 19 of 22 finished or handed back (86%, likely 67–95%)"
        );
        assert_eq!(
            lines[6],
            "  Claim to done: median 42 min, 80% within 3 h 5 min; waited 1 d 1 h on people"
        );
        assert_eq!(
            lines[7],
            "  Questions: 4 asked, 3 answered, median answer time 1 h 1 min"
        );
        assert!(lines.contains(&"  The comparison covers 15 of its 22 tasks"));
        assert!(lines.contains(&"agent:claude (claims tasks assigned to it or to nobody)"));
        let none = json!({"kind": "agents", "from": "a", "to": "b", "same_work": [], "agents": []});
        // R-3.3.114: a row's model, its work's models, or "not stated"; a client row's client.
        for (row, line) in [
            (
                json!({"model": "opus", "models": ["opus"]}),
                "Model: opus, as stated by the agent",
            ),
            (
                json!({"model": null, "models": ["opus"], "model_unstated": false}),
                "Model: opus, as stated by the agent",
            ),
            (
                json!({"model": null, "models": ["opus"], "model_unstated": true}),
                "Models, as stated by the agent: opus; not stated for some work",
            ),
            (
                json!({"model": null, "models": ["a", "b"], "model_unstated": false}),
                "Models, as stated by the agent: a, b",
            ),
            (
                json!({"model": null, "models": [], "model_unstated": true}),
                "Model not stated",
            ),
            (
                json!({"model": "opus", "models": ["opus"], "client": "claude-code", "client_version": "2.1.3"}),
                "Model: opus, as stated by the agent; client claude-code 2.1.3",
            ),
        ] {
            assert_eq!(model_text(&row), line, "{row}");
        }
        assert_eq!(
            stats_text(&none),
            "Agents from a to b (UTC)\nCompared on the same work: no project or tag where each agent took 5 or more tasks\nNo agent changed anything or took a task\n"
        );
    }
}
