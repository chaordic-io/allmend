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
