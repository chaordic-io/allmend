// SPDX-License-Identifier: AGPL-3.0-or-later
//! The three config formats Connect edits (R-3.6.76): JSON (`json_edit`), TOML (`toml_edit`,
//! which keeps the rest of the document as written) and YAML (`yaml_edit`). One entry under one
//! table is set, read or removed; everything else in the file is kept.

use serde_json::{Map, Value};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table};

use super::{json_edit, yaml_edit};

/// A config file's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// JSON without comments.
    Json,
    /// TOML.
    Toml,
    /// YAML, one document, block mappings.
    Yaml,
}

impl Format {
    /// The name the UI shows the setup block as.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }
}

/// The entry Connect writes: its fields in the order they are written (JSON objects in
/// `serde_json` are sorted; another app's file reads better as the row lists them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry(pub Vec<(String, Value)>);

impl Entry {
    /// The entry as JSON data, for comparing with what a file holds.
    #[must_use]
    pub fn value(&self) -> Value {
        Value::Object(self.0.iter().cloned().collect())
    }
}

impl Entry {
    /// An entry of `command` then `args`, in that order (tests).
    #[cfg(test)]
    pub(crate) fn command_args(command: &str, args: &[impl AsRef<str>]) -> Self {
        let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
        Self(vec![
            ("command".into(), Value::from(command)),
            ("args".into(), Value::from(args)),
        ])
    }
}

impl From<Value> for Entry {
    fn from(value: Value) -> Self {
        match value {
            Value::Object(map) => Self(map.into_iter().collect()),
            _ => Self(Vec::new()),
        }
    }
}

impl serde::Serialize for Entry {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// Why a file can't be edited.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct EditError(pub String);

impl From<json_edit::JsonEditError> for EditError {
    fn from(e: json_edit::JsonEditError) -> Self {
        Self(e.to_string())
    }
}

impl From<yaml_edit::YamlEditError> for EditError {
    fn from(e: yaml_edit::YamlEditError) -> Self {
        Self(e.to_string())
    }
}

/// The text with `table.key` set to `value`; `None` for a file that doesn't exist yet.
///
/// # Errors
/// When the file can't be edited safely (R-3.6.76).
pub fn set(
    format: Format,
    text: Option<&str>,
    table: &str,
    key: &str,
    value: &Entry,
) -> Result<String, EditError> {
    Ok(match format {
        Format::Json => json_edit::set(text, table, key, value)?,
        Format::Yaml => yaml_edit::set(text, table, key, value)?,
        Format::Toml => toml_set(text.unwrap_or(""), table, key, value)?,
    })
}

/// The text with `table.key` removed; `None` when it has no such entry.
///
/// # Errors
/// As [`set`].
pub fn remove(
    format: Format,
    text: &str,
    table: &str,
    key: &str,
) -> Result<Option<String>, EditError> {
    Ok(match format {
        Format::Json => json_edit::remove(text, table, key)?,
        Format::Yaml => yaml_edit::remove(text, table, key)?,
        Format::Toml => toml_remove(text, table, key)?,
    })
}

/// The value of `table.key`, if the file has one.
///
/// # Errors
/// As [`set`].
pub fn get(format: Format, text: &str, table: &str, key: &str) -> Result<Option<Value>, EditError> {
    Ok(match format {
        Format::Json => json_edit::get(text, table, key)?,
        Format::Yaml => yaml_edit::get(text, table, key)?,
        Format::Toml => toml_data(&parse_toml(text)?)
            .get(table)
            .and_then(Value::as_object)
            .and_then(|m| m.get(key))
            .cloned(),
    })
}

/// A file holding only `table.key`: the block Copy setup shows (R-3.6.76).
#[must_use]
pub fn block(format: Format, table: &str, key: &str, value: &Entry) -> String {
    // A new file is always editable.
    set(format, None, table, key, value).unwrap_or_default()
}

fn parse_toml(text: &str) -> Result<DocumentMut, EditError> {
    text.parse::<DocumentMut>()
        .map_err(|e| EditError(format!("not TOML Connect can edit: {e}")))
}

fn toml_value(value: &Value) -> toml_edit::Value {
    match value {
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => n.as_i64().map_or_else(|| n.to_string().into(), Into::into),
        Value::String(s) => s.as_str().into(),
        Value::Array(items) => {
            let mut a = Array::new();
            for item in items {
                a.push(toml_value(item));
            }
            toml_edit::Value::Array(a)
        }
        Value::Object(map) => {
            let mut t = InlineTable::new();
            for (k, v) in map {
                t.insert(k, toml_value(v));
            }
            toml_edit::Value::InlineTable(t)
        }
        // TOML has no null; Connect's entries hold none.
        Value::Null => "".into(),
    }
}

fn from_toml_value(value: &toml_edit::Value) -> Value {
    match value {
        toml_edit::Value::String(s) => Value::String(s.value().clone()),
        toml_edit::Value::Integer(n) => Value::from(*n.value()),
        toml_edit::Value::Float(f) => Value::String(format!("float:{}", f.value())),
        toml_edit::Value::Boolean(b) => Value::Bool(*b.value()),
        toml_edit::Value::Datetime(d) => Value::String(format!("datetime:{}", d.value())),
        toml_edit::Value::Array(a) => Value::Array(a.iter().map(from_toml_value).collect()),
        toml_edit::Value::InlineTable(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_owned(), from_toml_value(v)))
                .collect(),
        ),
    }
}

fn from_toml_item(item: &Item) -> Value {
    match item {
        Item::None => Value::Null,
        Item::Value(v) => from_toml_value(v),
        Item::Table(t) => toml_table(t),
        Item::ArrayOfTables(a) => Value::Array(a.iter().map(toml_table).collect()),
    }
}

fn toml_table(t: &Table) -> Value {
    Value::Object(
        t.iter()
            .map(|(k, v)| (k.to_owned(), from_toml_item(v)))
            .collect(),
    )
}

/// The document's data, for comparing.
fn toml_data(doc: &DocumentMut) -> Map<String, Value> {
    match toml_table(doc.as_table()) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn toml_check(result: &str, expected: &Map<String, Value>) -> Result<(), EditError> {
    if &toml_data(&parse_toml(result)?) == expected {
        Ok(())
    } else {
        Err(EditError(
            "the edit would change more than one entry".into(),
        ))
    }
}

fn toml_set(text: &str, table: &str, key: &str, value: &Entry) -> Result<String, EditError> {
    let mut doc = parse_toml(text)?;
    let mut expected = toml_data(&doc);
    let servers = doc.entry(table).or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    // Inside an inline table (`mcp_servers = { … }`) the entry is inline too; under a table
    // it is a table of its own, `[mcp_servers.<key>]`.
    let inline = servers.is_inline_table();
    let item = if inline {
        let mut t = InlineTable::new();
        for (k, v) in &value.0 {
            t.insert(k, toml_value(v));
        }
        Item::Value(toml_edit::Value::InlineTable(t))
    } else {
        let mut t = Table::new();
        for (k, v) in &value.0 {
            t.insert(k, Item::Value(toml_value(v)));
        }
        Item::Table(t)
    };
    let Some(servers) = servers.as_table_like_mut() else {
        return Err(EditError(format!(
            "`{table}` isn't a table Connect can edit"
        )));
    };
    servers.insert(key, item);
    let result = doc.to_string();
    let inner = expected
        .entry(table.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(map) = inner {
        map.insert(key.to_owned(), value.value());
    }
    toml_check(&result, &expected)?;
    Ok(result)
}

fn toml_remove(text: &str, table: &str, key: &str) -> Result<Option<String>, EditError> {
    let mut doc = parse_toml(text)?;
    let mut expected = toml_data(&doc);
    let Some(servers) = doc.get_mut(table).and_then(Item::as_table_like_mut) else {
        return Ok(None);
    };
    if servers.remove(key).is_none() {
        return Ok(None);
    }
    // A table left empty that was only implied by `[table.key]` headers is no longer written.
    let empty = servers.is_empty();
    let implied = empty
        && doc
            .get(table)
            .is_some_and(|t| t.as_table().is_some_and(Table::is_implicit));
    let result = doc.to_string();
    if implied {
        expected.remove(table);
    } else if let Some(Value::Object(map)) = expected.get_mut(table) {
        map.remove(key);
    }
    toml_check(&result, &expected)?;
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;
    use proptest::prelude::*;
    use serde_json::json;
    use std::fmt::Write as _;

    fn codex() -> Entry {
        Entry::command_args(
            "/opt/allmend",
            &["mcp", "--vault", "/v", "--as", "agent:codex"],
        )
    }

    #[test]
    fn r_3_6_76_toml_a_table_of_ours_beside_the_rest_as_written() {
        let original = "# Codex\nmodel = \"o5\"   # mine\n\n[mcp_servers.github]\ncommand = \"npx\"\nargs = [ \"-y\" ]\n\n[profiles.fast]\nmodel = \"o5-mini\"\n";
        let text = set(
            Format::Toml,
            Some(original),
            "mcp_servers",
            "allmend-v",
            &codex(),
        )
        .unwrap();
        // Our table joins the others under `mcp_servers`; every other line stays, in order.
        assert_eq!(
            text,
            "# Codex\nmodel = \"o5\"   # mine\n\n[mcp_servers.github]\ncommand = \"npx\"\nargs = [ \"-y\" ]\n\n[mcp_servers.allmend-v]\ncommand = \"/opt/allmend\"\nargs = [\"mcp\", \"--vault\", \"/v\", \"--as\", \"agent:codex\"]\n\n[profiles.fast]\nmodel = \"o5-mini\"\n"
        );
        assert!(text.contains("[mcp_servers.allmend-v]\ncommand = \"/opt/allmend\"\nargs = [\"mcp\", \"--vault\", \"/v\", \"--as\", \"agent:codex\"]\n"), "{text}");
        assert_eq!(
            get(Format::Toml, &text, "mcp_servers", "allmend-v").unwrap(),
            Some(codex().value())
        );
        let back = remove(Format::Toml, &text, "mcp_servers", "allmend-v")
            .unwrap()
            .unwrap();
        assert_eq!(back, original);
        assert_eq!(
            remove(Format::Toml, &back, "mcp_servers", "allmend-v").unwrap(),
            None
        );
        assert_eq!(
            set(
                Format::Toml,
                Some(&text),
                "mcp_servers",
                "allmend-v",
                &codex()
            )
            .unwrap(),
            text,
            "idempotent"
        );
    }

    #[test]
    fn r_3_6_76_toml_new_files_inline_tables_and_refusals() {
        let text = set(Format::Toml, None, "mcp_servers", "allmend-v", &codex()).unwrap();
        assert_eq!(
            text,
            "[mcp_servers.allmend-v]\ncommand = \"/opt/allmend\"\nargs = [\"mcp\", \"--vault\", \"/v\", \"--as\", \"agent:codex\"]\n"
        );
        let inline = "mcp_servers = { a = { command = \"x\" } }\n";
        let text = set(
            Format::Toml,
            Some(inline),
            "mcp_servers",
            "k",
            &Entry::from(json!({"command": "c"})),
        )
        .unwrap();
        assert_eq!(
            get(Format::Toml, &text, "mcp_servers", "k").unwrap(),
            Some(json!({"command": "c"}))
        );
        assert_eq!(
            get(Format::Toml, &text, "mcp_servers", "a").unwrap(),
            Some(json!({"command": "x"}))
        );
        assert!(
            set(
                Format::Toml,
                Some("mcp_servers = 1\n"),
                "mcp_servers",
                "k",
                &codex()
            )
            .is_err()
        );
        assert!(set(Format::Toml, Some("a = \n"), "mcp_servers", "k", &codex()).is_err());
    }

    #[test]
    fn r_3_6_76_the_copy_setup_block_is_a_file_with_only_the_entry() {
        assert_eq!(
            block(
                Format::Json,
                "mcpServers",
                "k",
                &Entry::from(json!({"command": "c"}))
            ),
            "{\n  \"mcpServers\": {\n    \"k\": {\n      \"command\": \"c\"\n    }\n  }\n}\n"
        );
        assert_eq!(
            block(
                Format::Yaml,
                "mcp_servers",
                "k",
                &Entry::from(json!({"command": "c"}))
            ),
            "mcp_servers:\n  k:\n    command: \"c\"\n"
        );
        assert_eq!(
            block(
                Format::Toml,
                "mcp_servers",
                "k",
                &Entry::from(json!({"command": "c"}))
            ),
            "[mcp_servers.k]\ncommand = \"c\"\n"
        );
    }

    proptest! {
        #[test]
        fn r_3_6_76_property_toml_set_then_remove_gives_the_file_back(
            names in prop::collection::btree_set("[a-z]{1,8}", 0..4),
            command in "[ -~é]{0,12}",
            args in prop::collection::vec("[ -~]{0,8}", 0..4),
            spacing in prop::sample::select(vec!["", "\n", "\n\n"]),
        ) {
            let mut original = String::from("model = \"m\"\n");
            for n in &names {
                let _ = write!(original, "{spacing}[mcp_servers.{n}]\ncommand =   \"{n}\"\n");
            }
            let value = Entry::command_args(&command, &args);
            let text = set(Format::Toml, Some(&original), "mcp_servers", "allmend-test", &value).unwrap();
            prop_assert!(text.starts_with(&original), "{}", text);
            prop_assert_eq!(get(Format::Toml, &text, "mcp_servers", "allmend-test").unwrap(), Some(value.value()));
            prop_assert_eq!(remove(Format::Toml, &text, "mcp_servers", "allmend-test").unwrap(), Some(original));
        }
    }
}
