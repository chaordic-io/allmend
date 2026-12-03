// SPDX-License-Identifier: AGPL-3.0-or-later
//! The minimal YAML edit Connect makes in Hermes Agent's and Goose's `config.yaml` (R-3.6.76):
//! one entry in one top-level block mapping (`mcp_servers`, `extensions`) is inserted, replaced
//! or removed by lines, and every other line stays as written, comments included. The result is
//! parsed back (`yaml-rust2`) and must be the file's own data with only that entry changed, or
//! the edit is refused.

use std::fmt::Write as _;

use serde_json::{Map, Value};

use super::format::Entry;
use yaml_rust2::{Yaml, YamlLoader};

/// Why an edit was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum YamlEditError {
    /// The text isn't one YAML document whose top level is a mapping.
    #[error("not a YAML mapping Connect can edit: {0}")]
    NotYaml(String),
    /// The table is there but isn't a block mapping Connect can edit by lines.
    #[error("`{0}` isn't a mapping Connect can edit")]
    Table(String),
}

/// A YAML document as JSON data, for comparing: mappings with string keys, sequences,
/// scalars. Anything else (aliases, other keys) is refused.
fn to_json(yaml: &Yaml) -> Result<Value, YamlEditError> {
    Ok(match yaml {
        Yaml::Null => Value::Null,
        Yaml::Boolean(b) => Value::Bool(*b),
        Yaml::Integer(n) => Value::from(*n),
        Yaml::Real(r) => Value::String(format!("real:{r}")),
        Yaml::String(s) => Value::String(s.clone()),
        Yaml::Array(items) => Value::Array(items.iter().map(to_json).collect::<Result<_, _>>()?),
        Yaml::Hash(hash) => {
            let mut map = Map::new();
            for (k, v) in hash {
                let key = match k {
                    Yaml::String(s) => s.clone(),
                    Yaml::Integer(n) => n.to_string(),
                    Yaml::Boolean(b) => b.to_string(),
                    _ => return Err(YamlEditError::NotYaml("a key that isn't a scalar".into())),
                };
                map.insert(key, to_json(v)?);
            }
            Value::Object(map)
        }
        Yaml::Alias(_) | Yaml::BadValue => {
            return Err(YamlEditError::NotYaml("an alias or a bad value".into()));
        }
    })
}

/// The document's data: an empty text is an empty mapping.
fn parse(text: &str) -> Result<Map<String, Value>, YamlEditError> {
    let docs =
        YamlLoader::load_from_str(text).map_err(|e| YamlEditError::NotYaml(e.to_string()))?;
    match docs.as_slice() {
        [] => Ok(Map::new()),
        [doc] => match to_json(doc)? {
            Value::Object(map) => Ok(map),
            Value::Null => Ok(Map::new()),
            _ => Err(YamlEditError::NotYaml(
                "the top level isn't a mapping".into(),
            )),
        },
        _ => Err(YamlEditError::NotYaml("more than one document".into())),
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// A line holding a key or a value (not blank, not only a comment).
fn is_content(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && !t.starts_with('#')
}

/// Whether `line` (after its indentation) starts the key `key`.
fn starts_key(line: &str, key: &str) -> bool {
    let t = line.trim_start_matches(' ');
    t.strip_prefix(key)
        .and_then(|rest| rest.strip_prefix(':'))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\r', '\n']))
}

/// A plain key as written, or quoted when it needs to be.
fn key_text(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        key.to_owned()
    } else {
        Value::String(key.to_owned()).to_string()
    }
}

/// The entry's lines: `key:` at `indent`, each field one line below it, its value in flow style
/// (JSON is valid YAML flow).
fn render(key: &str, value: &Entry, indent: usize, unit: usize, nl: &str) -> String {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + unit);
    if value.0.is_empty() {
        return format!("{pad}{}: {{}}{nl}", key_text(key));
    }
    let mut out = format!("{pad}{}:{nl}", key_text(key));
    for (k, v) in &value.0 {
        let _ = write!(out, "{inner}{}: {v}{nl}", key_text(k));
    }
    out
}

/// The file's indentation unit: the first indented content line's, else two spaces.
fn unit_of(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|l| is_content(l))
        .map(|l| indent_of(l))
        .find(|&n| n > 0)
        .unwrap_or(2)
}

/// Where the table's lines are: its `key:` line, and the lines after it up to the next
/// top-level content line.
struct Block {
    head: usize,
    end: usize,
    /// The children's indentation, when it has any.
    child: Option<usize>,
}

fn block(lines: &[&str], table: &str) -> Result<Option<Block>, YamlEditError> {
    let Some(head) = lines
        .iter()
        .position(|l| indent_of(l) == 0 && starts_key(l, table))
    else {
        return Ok(None);
    };
    // After `table:` only nothing, a comment, `{}`, `~` or `null` may follow (an empty table);
    // a flow mapping with entries is not edited by lines.
    let after = lines[head][table.len() + 1..].trim();
    let after = after.split(" #").next().unwrap_or("").trim();
    if !(after.is_empty() || after.starts_with('#') || matches!(after, "{}" | "~" | "null")) {
        return Err(YamlEditError::Table(table.to_owned()));
    }
    let mut end = head + 1;
    while end < lines.len() {
        let l = lines[end];
        if is_content(l) && indent_of(l) == 0 {
            break;
        }
        end += 1;
    }
    let child = lines[head + 1..end]
        .iter()
        .find(|l| is_content(l))
        .map(|l| indent_of(l));
    if child.is_some() && !after.is_empty() && !after.starts_with('#') {
        return Err(YamlEditError::Table(table.to_owned()));
    }
    Ok(Some(Block { head, end, child }))
}

/// Our entry's lines in the block: from its key line to its last content line.
fn entry_span(lines: &[&str], block: &Block, key: &str) -> Option<(usize, usize)> {
    let child = block.child?;
    let start = (block.head + 1..block.end).find(|&i| {
        is_content(lines[i]) && indent_of(lines[i]) == child && starts_key(lines[i], key)
    })?;
    let mut last = start;
    for (i, line) in lines.iter().enumerate().take(block.end).skip(start + 1) {
        if is_content(line) {
            if indent_of(line) <= child {
                break;
            }
            last = i;
        }
    }
    Some((start, last + 1))
}

fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The lines of `text`, each with its line ending.
fn lines_of(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The text with `table.key` set to `value` (the table created when missing), every other line
/// kept. An empty or missing file (`None`) holds only the table.
///
/// # Errors
/// When the text isn't a YAML mapping, the table isn't a block mapping, or the result wouldn't
/// be the original data with only that entry changed.
pub fn set(
    text: Option<&str>,
    table: &str,
    key: &str,
    value: &Entry,
) -> Result<String, YamlEditError> {
    let text = text.unwrap_or("");
    let original = parse(text)?;
    if !matches!(
        original.get(table),
        None | Some(Value::Null | Value::Object(_))
    ) {
        return Err(YamlEditError::Table(table.to_owned()));
    }
    let nl = newline(text);
    let lines = lines_of(text);
    let unit = unit_of(&lines);
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    // A line gets its line ending before anything is added after it (a file's last line may
    // have none).
    let end_line = |out: &mut Vec<String>, at: usize| {
        if let Some(line) = out.get_mut(at)
            && !line.ends_with('\n')
        {
            line.push_str(nl);
        }
    };
    match block(&lines, table)? {
        None => {
            end_line(&mut out, lines.len().wrapping_sub(1));
            out.push(format!("{}:{nl}", key_text(table)));
            out.push(render(key, value, unit, unit, nl));
        }
        Some(b) => match (b.child, entry_span(&lines, &b, key)) {
            (Some(child), Some((start, end))) => {
                out.splice(start..end, [render(key, value, child, unit, nl)]);
            }
            (Some(child), None) => {
                let last = (b.head + 1..b.end)
                    .rev()
                    .find(|&i| is_content(lines[i]))
                    .unwrap_or(b.head);
                end_line(&mut out, last);
                out.insert(last + 1, render(key, value, child, unit, nl));
            }
            (None, _) => {
                out[b.head] = format!("{}:{nl}", key_text(table));
                out.insert(b.head + 1, render(key, value, unit, unit, nl));
            }
        },
    }
    let result = out.concat();
    let mut expected = original;
    let inner = expected
        .entry(table.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if inner.is_null() {
        *inner = Value::Object(Map::new());
    }
    if let Value::Object(map) = inner {
        map.insert(key.to_owned(), value.value());
    }
    check(&result, &expected)?;
    Ok(result)
}

/// The text with `table.key` removed (`None` when there is none), every other line kept; a table
/// left without entries becomes `table: {}`.
///
/// # Errors
/// As [`set`].
pub fn remove(text: &str, table: &str, key: &str) -> Result<Option<String>, YamlEditError> {
    let original = parse(text)?;
    let has = original
        .get(table)
        .and_then(Value::as_object)
        .is_some_and(|m| m.contains_key(key));
    if !has {
        return Ok(None);
    }
    let lines = lines_of(text);
    let nl = newline(text);
    let b = block(&lines, table)?.ok_or_else(|| YamlEditError::Table(table.to_owned()))?;
    let (start, end) =
        entry_span(&lines, &b, key).ok_or_else(|| YamlEditError::Table(table.to_owned()))?;
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
    out.drain(start..end);
    let left = out[b.head + 1..b.end - (end - start)]
        .iter()
        .any(|l| is_content(l));
    if !left {
        out[b.head] = format!("{}: {{}}{nl}", key_text(table));
    }
    let result = out.concat();
    let mut expected = original;
    if let Some(Value::Object(map)) = expected.get_mut(table) {
        map.remove(key);
    }
    check(&result, &expected)?;
    Ok(Some(result))
}

/// The value of `table.key`, if the text has one.
///
/// # Errors
/// When the text isn't a YAML mapping.
pub fn get(text: &str, table: &str, key: &str) -> Result<Option<Value>, YamlEditError> {
    Ok(parse(text)?
        .get(table)
        .and_then(Value::as_object)
        .and_then(|m| m.get(key))
        .cloned())
}

fn check(result: &str, expected: &Map<String, Value>) -> Result<(), YamlEditError> {
    if &parse(result)? == expected {
        Ok(())
    } else {
        Err(YamlEditError::NotYaml(
            "the edit would change more than one entry".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn hermes() -> Entry {
        Entry::command_args(
            "/opt/allmend",
            &["mcp", "--vault", "/v", "--as", "agent:hermes"],
        )
    }

    #[test]
    fn r_3_6_76_a_new_file_holds_only_the_table() {
        let text = set(None, "mcp_servers", "allmend-v", &hermes()).unwrap();
        assert_eq!(
            text,
            "mcp_servers:\n  allmend-v:\n    command: \"/opt/allmend\"\n    args: [\"mcp\",\"--vault\",\"/v\",\"--as\",\"agent:hermes\"]\n"
        );
        assert_eq!(
            get(&text, "mcp_servers", "allmend-v").unwrap(),
            Some(hermes().value())
        );
    }

    #[test]
    fn r_3_6_76_inserting_keeps_comments_and_other_entries_and_removing_restores_the_file() {
        let original = "# Hermes\nmodel: gpt-x   # mine\nmcp_servers:\n    github:\n        command: npx\n        args: [\"-y\", \"gh\"]\n\n    # a comment\nother:\n  - 1\n";
        let text = set(Some(original), "mcp_servers", "allmend-v", &hermes()).unwrap();
        assert_eq!(
            text,
            "# Hermes\nmodel: gpt-x   # mine\nmcp_servers:\n    github:\n        command: npx\n        args: [\"-y\", \"gh\"]\n    allmend-v:\n        command: \"/opt/allmend\"\n        args: [\"mcp\",\"--vault\",\"/v\",\"--as\",\"agent:hermes\"]\n\n    # a comment\nother:\n  - 1\n"
        );
        assert_eq!(
            remove(&text, "mcp_servers", "allmend-v").unwrap().unwrap(),
            original
        );
        assert_eq!(
            set(Some(&text), "mcp_servers", "allmend-v", &hermes()).unwrap(),
            text,
            "idempotent"
        );
        // A changed entry is replaced in place.
        let changed = set(
            Some(&text),
            "mcp_servers",
            "allmend-v",
            &Entry::from(json!({"command": "y"})),
        )
        .unwrap();
        assert!(
            changed.contains("    allmend-v:\n        command: \"y\"\n\n    # a comment"),
            "{changed}"
        );
        assert_eq!(remove("a: 1\n", "mcp_servers", "x").unwrap(), None);
    }

    #[test]
    fn r_3_6_76_goose_extensions_and_empty_tables() {
        let goose = Entry(
            [
                ("type", json!("stdio")),
                ("name", json!("allmend-v")),
                ("enabled", json!(true)),
                ("cmd", json!("/a")),
                ("args", json!([])),
                ("env_keys", json!([])),
                ("envs", json!({})),
                ("timeout", json!(300)),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
        );
        let text = set(
            Some("extensions: {}\nGOOSE_MODEL: x"),
            "extensions",
            "allmend-v",
            &goose,
        )
        .unwrap();
        assert!(
            text.starts_with("extensions:\n  allmend-v:\n    type: \"stdio\"\n"),
            "{text}"
        );
        assert!(text.ends_with("GOOSE_MODEL: x"), "{text}");
        assert_eq!(
            get(&text, "extensions", "allmend-v").unwrap(),
            Some(goose.value())
        );
        // Removing the only entry leaves an empty table, the same data as before.
        let back = remove(&text, "extensions", "allmend-v").unwrap().unwrap();
        assert_eq!(back, "extensions: {}\nGOOSE_MODEL: x");
        // A file without a final line ending gets one before the new table.
        let text = set(
            Some("a: 1"),
            "mcp_servers",
            "k",
            &Entry::from(json!({"command": "c"})),
        )
        .unwrap();
        assert_eq!(text, "a: 1\nmcp_servers:\n  k:\n    command: \"c\"\n");
    }

    #[test]
    fn r_3_6_76_what_cannot_be_edited_by_lines_is_refused() {
        assert!(matches!(
            set(
                Some("mcp_servers: {a: {command: x}}\n"),
                "mcp_servers",
                "k",
                &hermes()
            ),
            Err(YamlEditError::Table(_))
        ));
        assert!(matches!(
            set(Some("mcp_servers:\n  - a\n"), "mcp_servers", "k", &hermes()),
            Err(YamlEditError::Table(_))
        ));
        assert!(matches!(
            set(Some("- a\n"), "mcp_servers", "k", &hermes()),
            Err(YamlEditError::NotYaml(_))
        ));
        assert!(matches!(
            set(Some("a: 1\n---\nb: 2\n"), "mcp_servers", "k", &hermes()),
            Err(YamlEditError::NotYaml(_))
        ));
        assert!(set(Some("a: [\n"), "mcp_servers", "k", &hermes()).is_err());
    }

    #[test]
    fn r_3_6_76_crlf_files_keep_crlf() {
        let text = set(
            Some("mcp_servers:\r\n  a:\r\n    command: x\r\n"),
            "mcp_servers",
            "k",
            &Entry::from(json!({"command": "c"})),
        )
        .unwrap();
        assert_eq!(
            text,
            "mcp_servers:\r\n  a:\r\n    command: x\r\n  k:\r\n    command: \"c\"\r\n"
        );
    }

    proptest! {
        #[test]
        fn r_3_6_76_property_set_then_remove_gives_the_file_back(
            names in prop::collection::btree_set("[a-z]{1,8}", 0..4),
            indent in 1usize..5,
            command in "[ -~é]{0,12}",
            args in prop::collection::vec("[ -~]{0,8}", 0..4),
            trailing in prop::sample::select(vec!["", "\n", "other: 1\n", "# end\n"]),
        ) {
            let pad = " ".repeat(indent);
            let mut original = String::from("model: m\nmcp_servers:\n");
            for n in &names {
                let _ = write!(original, "{pad}{n}:\n{pad}{pad}command: {n}\n");
            }
            if names.is_empty() {
                original = String::from("model: m\nmcp_servers: {}\n");
            }
            original.push_str(trailing);
            let value = Entry::command_args(&command, &args);
            let text = set(Some(&original), "mcp_servers", "allmend-test", &value).unwrap();
            prop_assert_eq!(get(&text, "mcp_servers", "allmend-test").unwrap(), Some(value.value()));
            prop_assert_eq!(set(Some(&text), "mcp_servers", "allmend-test", &value).unwrap(), text.clone());
            prop_assert_eq!(remove(&text, "mcp_servers", "allmend-test").unwrap(), Some(original));
        }
    }
}
