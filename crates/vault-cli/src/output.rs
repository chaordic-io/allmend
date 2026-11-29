//! Text output for people (English; R-3.3.55). `--json` prints the values themselves.

use std::fmt::Write as _;

use serde_json::Value;
use vault_core::query::{Assignee, StatusSpec, Term};

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn checkbox(status: &Value) -> &'static str {
    match status.as_str() {
        Some("done") => "[x]",
        Some("cancelled") => "[-]",
        _ => "[ ]",
    }
}

/// `attachments`: one file per line, with its size and the notes linking to it.
pub fn attachments(v: &Value) -> String {
    let mut out = String::new();
    for f in v["attachments"].as_array().into_iter().flatten() {
        let from: Vec<&str> = f["linked_from"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let _ = write!(out, "{}  {} bytes", s(&f["path"]), f["size"]);
        if from.is_empty() {
            let _ = writeln!(out, "  (no note links to it)");
        } else {
            let _ = writeln!(out, "  linked from {}", from.join(", "));
        }
    }
    if out.is_empty() {
        out.push_str("No attachments\n");
    }
    out
}

/// `ls`: one task per line.
pub fn tasks(v: &Value) -> String {
    let mut out = String::new();
    for t in v["tasks"].as_array().into_iter().flatten() {
        let _ = write!(
            out,
            "{} {:<10} {}",
            checkbox(&t["status"]),
            s(&t["id"]),
            s(&t["title"])
        );
        // The day and time in the system's zone; a floating time as written (R-3.1.62).
        match (t["due_local"].as_str(), t["due"].as_str()) {
            (Some(local), _) => {
                let _ = write!(out, "  due {}", local.replacen('T', " ", 1));
            }
            (None, Some(due)) => {
                let _ = write!(out, "  due {due}");
            }
            (None, None) => {}
        }
        // As the query terms that find them (R-3.3.57).
        if let Some(p) = t["priority"].as_str() {
            let _ = write!(out, "  p:{p}");
        }
        if let Some(status) = t["status_name"].as_str() {
            // vault-core's printer quotes what the parser would read otherwise (`none`, spaces,
            // quotes, parentheses).
            let term = Term::StatusName(StatusSpec::Named(status.to_owned()));
            let _ = write!(out, "  {term}");
        }
        for handle in t["assignees"].as_array().into_iter().flatten() {
            let term = Term::Assign(Assignee::Handle(s(handle).to_owned()));
            let _ = write!(out, "  {term}");
        }
        // Waiting on an open blocker (R-3.2.34, R-3.3.78), as the term that finds it.
        if t["blocked"].as_bool() == Some(true) {
            let _ = write!(out, "  {}", Term::Blocked);
        }
        // The task tree (R-3.2.32): a parent's closed subtasks of how many, a subtask's parent.
        if let (Some(done), Some(total)) = (
            t["progress"]["done"].as_u64(),
            t["progress"]["total"].as_u64(),
        ) {
            let _ = write!(out, "  subtasks {done}/{total}");
        }
        if let Some(parent) = t["parent"]["title"].as_str() {
            let _ = write!(out, "  in: {parent}");
        }
        let _ = writeln!(out, "  ({}:{})", s(&t["path"]), t["line"]);
    }
    let shown = v["tasks"].as_array().map_or(0, Vec::len);
    let total = v["total"].as_u64().unwrap_or(0);
    if u64::try_from(shown).unwrap_or(u64::MAX) < total {
        let _ = writeln!(out, "… {shown} of {total} shown");
    }
    out
}

/// `show`: one task in detail.
pub fn task(v: &Value) -> String {
    let t = &v["task"];
    let mut out = format!("{} {}\n", checkbox(&t["status"]), s(&t["title"]));
    let _ = writeln!(out, "  at {}:{}", s(&v["path"]), t["location"]["line"]);
    // Each `Z` or offset time also in the system's zone (R-3.1.62), in token order.
    let mut local: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
    for (key, v) in v["local"].as_object().into_iter().flatten() {
        let shown = local.entry(key.as_str()).or_default();
        match v {
            Value::Array(xs) => shown.extend(xs.iter().filter_map(Value::as_str)),
            other => shown.extend(other.as_str()),
        }
    }
    for k in t["tokens"].as_array().into_iter().flatten() {
        let instant = k["value"]
            .as_str()
            .and_then(|v| v.parse::<vault_core::model::DateValue>().ok())
            .is_some_and(|d| d.instant().is_some());
        let shown = if instant {
            local
                .get_mut(s(&k["key"]))
                .and_then(|xs| (!xs.is_empty()).then(|| xs.remove(0)))
        } else {
            None
        };
        match (k["value"].as_str(), shown) {
            (Some(value), Some(at)) => {
                let _ = writeln!(
                    out,
                    "  {}: {value} ({} local)",
                    s(&k["key"]),
                    at.replacen('T', " ", 1)
                );
            }
            (Some(value), None) => {
                let _ = writeln!(out, "  {}: {value}", s(&k["key"]));
            }
            (None, _) => {
                let _ = writeln!(out, "  {}", s(&k["key"]));
            }
        }
    }
    if let Some(key) = v["project"]["key"].as_str() {
        let _ = writeln!(out, "  project: {key}");
    }
    for d in t["description"].as_array().into_iter().flatten() {
        let _ = writeln!(out, "  | {}", s(&d["text"]));
    }
    for sub in v["subtasks"].as_array().into_iter().flatten() {
        let _ = writeln!(out, "  {} {}", checkbox(&sub["status"]), s(&sub["title"]));
    }
    // What it waits on and what waits on it (R-3.3.78).
    for b in v["blocked_by"].as_array().into_iter().flatten() {
        match b["state"].as_str() {
            Some("missing") | None => {
                let _ = writeln!(out, "  blocked by: (missing) {}", s(&b["id"]));
            }
            Some(_) => {
                let _ = writeln!(
                    out,
                    "  blocked by: {} {} ({})",
                    checkbox(&b["state"]),
                    s(&b["title"]),
                    s(&b["id"])
                );
                // Its answer (R-3.3.80): the Outcome, the ticked options, the linked notes.
                if let Some(text) = b["outcome"].as_str() {
                    let _ = writeln!(out, "    outcome: {text}");
                }
                for o in b["ticked"].as_array().into_iter().flatten() {
                    let _ = writeln!(out, "    ticked: {}", s(&o["title"]));
                }
                for n in b["notes"].as_array().into_iter().flatten() {
                    let _ = writeln!(out, "    note: {} ({})", s(&n["title"]), s(&n["path"]));
                }
            }
        }
    }
    for b in v["blocks"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "  blocks: {} {} ({})",
            checkbox(&b["status"]),
            s(&b["title"]),
            if b["id"].is_null() {
                format!("{}:{}", s(&b["path"]), b["line"])
            } else {
                s(&b["id"]).to_owned()
            }
        );
    }
    for b in v["backlinks"].as_array().into_iter().flatten() {
        let _ = writeln!(out, "  linked from {}", s(&b["source"]));
    }
    out
}

/// `search`.
pub fn hits(v: &Value) -> String {
    let mut out = String::new();
    for h in v["hits"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "{:<4} {}  ({}:{})",
            s(&h["kind"]),
            s(&h["title"]),
            s(&h["path"]),
            h["line"]
        );
        let snippet = s(&h["snippet"]);
        if !snippet.is_empty() {
            let _ = writeln!(out, "     {snippet}");
        }
    }
    let shown = v["hits"].as_array().map_or(0, Vec::len) as u64;
    let total = v["total"].as_u64().unwrap_or(0);
    if total > shown {
        let _ = writeln!(out, "{shown} of {total} hits");
    } else if total == 0 {
        let _ = writeln!(out, "no hits");
    }
    out
}

/// `index status`, `index rebuild` (R-3.3.76).
pub fn index_status(v: &Value) -> String {
    format!(
        "{} notes, {} tasks, {} bytes, {} ({}), updated {}\n",
        v["notes"],
        v["tasks"],
        v["bytes"],
        s(&v["storage"]),
        s(&v["language"]),
        v["updated"].as_str().unwrap_or("never")
    )
}

/// `lint`.
pub fn diagnostics(v: &Value) -> String {
    let mut out = String::new();
    for d in v["diagnostics"].as_array().into_iter().flatten() {
        let at = d["line"].as_u64().map_or_else(
            || s(&d["path"]).to_owned(),
            |l| format!("{}:{l}", s(&d["path"])),
        );
        let _ = writeln!(
            out,
            "{at}: {} {}: {}",
            s(&d["severity"]),
            s(&d["code"]),
            s(&d["message"])
        );
    }
    let _ = writeln!(out, "{} problem(s)", v["problems"]);
    out
}

/// `history`.
pub fn changes(v: &Value) -> String {
    let mut out = String::new();
    for c in v["changes"].as_array().into_iter().flatten() {
        let _ = writeln!(
            out,
            "{}  {}  {:<8} {:<7} {}",
            s(&c["time"]),
            s(&c["id"]),
            s(&c["actor"]),
            s(&c["op"]),
            s(&c["path"])
        );
    }
    out
}

/// `add`.
pub fn added(v: &Value) -> String {
    format!("Added {} {}\n", s(&v["task_id"]), s(&v["title"]))
}

/// `done`.
pub fn done(v: &Value) -> String {
    match v["created_id"].as_str() {
        Some(next) => format!("Done {}; next instance {next}\n", s(&v["task_id"])),
        None => format!("Done {}\n", s(&v["task_id"])),
    }
}

/// `edit`.
pub fn updated(v: &Value) -> String {
    format!("Updated {}\n", s(&v["task_id"]))
}
