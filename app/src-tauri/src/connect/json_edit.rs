// SPDX-License-Identifier: AGPL-3.0-or-later
//! The minimal JSON edit Connect makes in another app's config file (R-3.6.76): one member under
//! one object (`mcpServers`) is inserted, replaced or removed, and every other byte of the file
//! stays as it was. A file with comments, or one that isn't a JSON object, is refused.
//!
//! The scanner here only finds spans; `serde_json` parses the result again, and an edit whose
//! result isn't the original data with that one change is refused (a guard against a bug here).

use serde::Serialize;
use serde_json::{Map, Value};

/// Why an edit was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JsonEditError {
    /// The text isn't one JSON object (or has comments, which JSON doesn't).
    #[error("not a JSON object Connect can edit: {0}")]
    NotJson(String),
    /// The table is there but isn't an object, or names a key twice.
    #[error("`{0}` isn't an object Connect can edit")]
    Table(String),
}

/// One object member: where its key starts and its value's span.
#[derive(Debug, Clone)]
struct Member {
    key: String,
    key_start: usize,
    value_start: usize,
    value_end: usize,
}

/// An object's span (`{` to after `}`) and its members.
#[derive(Debug, Clone)]
struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    fn fail<T>(&self, what: &str) -> Result<T, JsonEditError> {
        Err(JsonEditError::NotJson(format!(
            "{what} at byte {}",
            self.at
        )))
    }

    fn skip_space(&mut self) -> Result<(), JsonEditError> {
        while let Some(&b) = self.bytes.get(self.at) {
            match b {
                b' ' | b'\t' | b'\n' | b'\r' => self.at += 1,
                b'/' => return self.fail("a comment"),
                _ => break,
            }
        }
        Ok(())
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// A string starting at `"`; returns its decoded text.
    fn string(&mut self) -> Result<String, JsonEditError> {
        let start = self.at;
        if self.peek() != Some(b'"') {
            return self.fail("a string expected");
        }
        self.at += 1;
        while let Some(&b) = self.bytes.get(self.at) {
            match b {
                b'\\' => self.at += 2,
                b'"' => {
                    self.at += 1;
                    let raw = &self.text[start..self.at];
                    return serde_json::from_str(raw)
                        .map_err(|e| JsonEditError::NotJson(e.to_string()));
                }
                _ => self.at += 1,
            }
        }
        self.fail("an unterminated string")
    }

    /// Any value; returns `Some(object)` when it is an object, whose members are scanned too.
    fn value(&mut self) -> Result<Option<Object>, JsonEditError> {
        match self.peek() {
            Some(b'{') => self.object().map(Some),
            Some(b'[') => {
                self.at += 1;
                self.skip_space()?;
                if self.peek() == Some(b']') {
                    self.at += 1;
                    return Ok(None);
                }
                loop {
                    self.skip_space()?;
                    self.value()?;
                    self.skip_space()?;
                    match self.peek() {
                        Some(b',') => self.at += 1,
                        Some(b']') => {
                            self.at += 1;
                            return Ok(None);
                        }
                        _ => return self.fail("`,` or `]` expected"),
                    }
                }
            }
            Some(b'"') => self.string().map(|_| None),
            Some(_) => {
                // A number or a literal: up to the next delimiter; serde_json checks it later.
                let start = self.at;
                while let Some(&b) = self.bytes.get(self.at) {
                    if matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r' | b'/') {
                        break;
                    }
                    self.at += 1;
                }
                if self.at == start {
                    return self.fail("a value expected");
                }
                Ok(None)
            }
            None => self.fail("a value expected"),
        }
    }

    fn object(&mut self) -> Result<Object, JsonEditError> {
        let open = self.at;
        self.at += 1;
        let mut members = Vec::new();
        self.skip_space()?;
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Object {
                open,
                close: self.at,
                members,
            });
        }
        loop {
            self.skip_space()?;
            let key_start = self.at;
            let key = self.string()?;
            self.skip_space()?;
            if self.peek() != Some(b':') {
                return self.fail("`:` expected");
            }
            self.at += 1;
            self.skip_space()?;
            let value_start = self.at;
            self.value()?;
            members.push(Member {
                key,
                key_start,
                value_start,
                value_end: self.at,
            });
            self.skip_space()?;
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Object {
                        open,
                        close: self.at,
                        members,
                    });
                }
                _ => return self.fail("`,` or `}` expected"),
            }
        }
    }
}

/// The top-level object of `text`, scanned; the text must be exactly one object.
fn top(text: &str) -> Result<Object, JsonEditError> {
    let mut s = Scanner::new(text);
    s.skip_space()?;
    if s.peek() != Some(b'{') {
        return s.fail("an object expected");
    }
    let object = s.object()?;
    s.skip_space()?;
    if s.at != text.len() {
        return s.fail("text after the object");
    }
    // The scanner is lenient about numbers and literals: the real parser decides.
    serde_json::from_str::<Value>(text).map_err(|e| JsonEditError::NotJson(e.to_string()))?;
    Ok(object)
}

/// The object `member`'s value is, scanned again from its start.
fn object_at(text: &str, member: &Member) -> Result<Option<Object>, JsonEditError> {
    let mut s = Scanner::new(text);
    s.at = member.value_start;
    if s.peek() != Some(b'{') {
        return Ok(None);
    }
    s.object().map(Some)
}

/// The one member named `key`; two of that name are refused, since which one an app reads is
/// not ours to guess.
fn find<'m>(object: &'m Object, key: &str) -> Result<Option<&'m Member>, JsonEditError> {
    let mut found = object.members.iter().filter(|m| m.key == key);
    let first = found.next();
    if found.next().is_some() {
        return Err(JsonEditError::Table(key.to_owned()));
    }
    Ok(first)
}

/// The whitespace from the start of the line holding `at` up to the first other character.
fn line_indent(text: &str, at: usize) -> &str {
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let rest = &text[line_start..];
    let end = rest
        .find(|c: char| c != ' ' && c != '\t')
        .unwrap_or(rest.len());
    &rest[..end]
}

/// The file's indentation unit: the first indented line's, else two spaces.
fn indent_unit(text: &str) -> String {
    text.lines()
        .skip(1)
        .map(|l| {
            let end = l.find(|c: char| c != ' ' && c != '\t').unwrap_or(l.len());
            &l[..end]
        })
        .find(|i| !i.is_empty() && i.len() < 9)
        .unwrap_or("  ")
        .to_owned()
}

fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// A mapping of one key to a value, written in that order.
struct One<'a, T: ?Sized>(&'a str, &'a T);

impl<T: Serialize + ?Sized> Serialize for One<'_, T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut map = s.serialize_map(Some(1))?;
        map.serialize_entry(self.0, self.1)?;
        map.end()
    }
}

/// `value` written as the file writes JSON: pretty, with `unit` indentation, each line after the
/// first starting with `indent`.
fn render<T: Serialize + ?Sized>(value: &T, indent: &str, unit: &str, nl: &str) -> String {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(unit.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
    // Serialising plain data into memory cannot fail.
    value.serialize(&mut ser).unwrap_or_default();
    let text = String::from_utf8(out).unwrap_or_default();
    text.split('\n')
        .enumerate()
        .map(|(i, line)| {
            if i == 0 {
                line.to_owned()
            } else {
                format!("{indent}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join(nl)
}

/// The text with a member `key: value` added to `object` (which has no such key), at its end.
fn insert<T: Serialize + ?Sized>(text: &str, object: &Object, key: &str, value: &T) -> String {
    let unit = indent_unit(text);
    let nl = newline(text);
    let quoted = Value::String(key.to_owned()).to_string();
    if let Some(last) = object.members.last() {
        let indent = line_indent(text, last.key_start).to_owned();
        // On one line with the object's `{` (`{"a": 1}`), the new member follows on that line.
        let same_line = !text[object.open..last.key_start].contains('\n');
        let (sep, indent) = if same_line {
            (" ".to_owned(), line_indent(text, object.open).to_owned())
        } else {
            (format!("{nl}{indent}"), indent)
        };
        let rendered = render(value, &indent, &unit, nl);
        format!(
            "{},{sep}{quoted}: {rendered}{}",
            &text[..last.value_end],
            &text[last.value_end..]
        )
    } else {
        let outer = line_indent(text, object.open).to_owned();
        let inner = format!("{outer}{unit}");
        let rendered = render(value, &inner, &unit, nl);
        format!(
            "{}{nl}{inner}{quoted}: {rendered}{nl}{outer}{}",
            &text[..=object.open],
            &text[object.close - 1..]
        )
    }
}

/// The text with `table.key` set to `value` (the table created when missing), and every other
/// byte kept. An empty or missing file (`None`, or only whitespace) becomes a new object.
///
/// # Errors
/// When the text isn't a JSON object, has comments, or `table` isn't an object.
pub fn set<T: Serialize + ?Sized>(
    text: Option<&str>,
    table: &str,
    key: &str,
    value: &T,
) -> Result<String, JsonEditError> {
    let text = text.unwrap_or("");
    if text.trim().is_empty() {
        return Ok(render(&One(table, &One(key, value)), "", "  ", "\n") + "\n");
    }
    let top = top(text)?;
    let result = match find(&top, table)? {
        None => insert(text, &top, table, &One(key, value)),
        Some(member) => {
            let object =
                object_at(text, member)?.ok_or_else(|| JsonEditError::Table(table.to_owned()))?;
            match find(&object, key)? {
                Some(ours) => {
                    let indent = line_indent(text, ours.key_start).to_owned();
                    let rendered = render(value, &indent, &indent_unit(text), newline(text));
                    format!(
                        "{}{rendered}{}",
                        &text[..ours.value_start],
                        &text[ours.value_end..]
                    )
                }
                None => insert(text, &object, key, value),
            }
        }
    };
    let value = serde_json::to_value(value).map_err(|e| JsonEditError::NotJson(e.to_string()))?;
    check(text, &result, table, key, Some(&value))?;
    Ok(result)
}

/// The text with `table.key` removed (`None` when there is no such member), every other byte
/// kept: the member, and the comma and space that separated it from its neighbour.
///
/// # Errors
/// As [`set`].
pub fn remove(text: &str, table: &str, key: &str) -> Result<Option<String>, JsonEditError> {
    let Some(object) = table_object(text, table)? else {
        return Ok(None);
    };
    let Some(index) = object.members.iter().position(|m| m.key == key) else {
        return Ok(None);
    };
    find(&object, key)?;
    let members = &object.members;
    let (from, to) = if index + 1 < members.len() {
        (members[index].key_start, members[index + 1].key_start)
    } else if index > 0 {
        (members[index - 1].value_end, members[index].value_end)
    } else {
        // The only member: the object becomes `{}`.
        (object.open + 1, object.close - 1)
    };
    let result = format!("{}{}", &text[..from], &text[to..]);
    check(text, &result, table, key, None)?;
    Ok(Some(result))
}

/// The object `table` holds, scanned; `None` when the text has no such table.
fn table_object(text: &str, table: &str) -> Result<Option<Object>, JsonEditError> {
    let top = top(text)?;
    let Some(member) = find(&top, table)? else {
        return Ok(None);
    };
    object_at(text, member)?
        .map(Some)
        .ok_or_else(|| JsonEditError::Table(table.to_owned()))
}

/// The value of `table.key`, if the text has one.
///
/// # Errors
/// As [`set`].
pub fn get(text: &str, table: &str, key: &str) -> Result<Option<Value>, JsonEditError> {
    let Some(object) = table_object(text, table)? else {
        return Ok(None);
    };
    Ok(find(&object, key)?
        .and_then(|m| serde_json::from_str(&text[m.value_start..m.value_end]).ok()))
}

/// Refuses a result that isn't the original data with only `table.key` changed.
fn check(
    before: &str,
    after: &str,
    table: &str,
    key: &str,
    value: Option<&Value>,
) -> Result<(), JsonEditError> {
    let parse = |t: &str| {
        serde_json::from_str::<Value>(t).map_err(|e| JsonEditError::NotJson(e.to_string()))
    };
    let mut expected = parse(before)?;
    let got = parse(after)?;
    let Some(root) = expected.as_object_mut() else {
        return Err(JsonEditError::NotJson("not an object".into()));
    };
    let entry = root
        .entry(table.to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(inner) = entry.as_object_mut() else {
        return Err(JsonEditError::Table(table.to_owned()));
    };
    match value {
        Some(v) => {
            inner.insert(key.to_owned(), v.clone());
        }
        None => {
            inner.remove(key);
        }
    }
    if expected == got {
        Ok(())
    } else {
        Err(JsonEditError::NotJson(
            "the edit would change more than one entry".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;
    use crate::connect::format::Entry;
    use proptest::prelude::*;
    use serde_json::json;

    fn entry() -> Entry {
        Entry(vec![
            ("command".into(), json!("/opt/allmend")),
            (
                "args".into(),
                json!(["mcp", "--vault", "/v", "--as", "agent:claude"]),
            ),
        ])
    }

    #[test]
    fn r_3_6_76_a_new_file_holds_only_the_entry() {
        let text = set(None, "mcpServers", "allmend-v", &entry()).unwrap();
        assert_eq!(
            text,
            "{\n  \"mcpServers\": {\n    \"allmend-v\": {\n      \"command\": \"/opt/allmend\",\n      \"args\": [\n        \"mcp\",\n        \"--vault\",\n        \"/v\",\n        \"--as\",\n        \"agent:claude\"\n      ]\n    }\n  }\n}\n"
        );
        assert_eq!(
            get(&text, "mcpServers", "allmend-v").unwrap(),
            Some(entry().value())
        );
    }

    #[test]
    fn r_3_6_76_inserting_keeps_every_other_byte_and_removing_restores_the_file() {
        let original = "{\n    \"theme\": \"dark\", // no\n}";
        assert!(
            matches!(
                set(Some(original), "mcpServers", "k", &entry()),
                Err(JsonEditError::NotJson(_))
            ),
            "comments are refused"
        );
        let original = "{\n    \"theme\":   \"dark\",\n    \"mcpServers\": {\n        \"other\": {\"command\": \"x\"}\n    }\n}\n";
        let text = set(Some(original), "mcpServers", "allmend-v", &entry()).unwrap();
        assert!(text.starts_with("{\n    \"theme\":   \"dark\",\n    \"mcpServers\": {\n        \"other\": {\"command\": \"x\"},\n        \"allmend-v\": {\n            \"command\""), "{text}");
        assert_eq!(
            remove(&text, "mcpServers", "allmend-v").unwrap().unwrap(),
            original
        );
        // Idempotent: setting the same entry again changes nothing.
        assert_eq!(
            set(Some(&text), "mcpServers", "allmend-v", &entry()).unwrap(),
            text
        );
        // Replacing a changed entry rewrites only its value.
        let changed = set(
            Some(&text),
            "mcpServers",
            "allmend-v",
            &json!({"command": "y"}),
        )
        .unwrap();
        assert!(
            changed.contains("\"allmend-v\": {\n            \"command\": \"y\"\n        }\n    }"),
            "{changed}"
        );
    }

    #[test]
    fn r_3_6_76_the_table_is_added_when_missing_and_an_empty_one_filled() {
        let text = set(Some("{\"a\": 1}\n"), "mcpServers", "k", &json!(1)).unwrap();
        assert_eq!(text, "{\"a\": 1, \"mcpServers\": {\n  \"k\": 1\n}}\n");
        let text = set(
            Some("{\n  \"mcpServers\": {}\n}"),
            "mcpServers",
            "k",
            &json!(1),
        )
        .unwrap();
        assert_eq!(text, "{\n  \"mcpServers\": {\n    \"k\": 1\n  }\n}");
        assert_eq!(
            remove(&text, "mcpServers", "k").unwrap().unwrap(),
            "{\n  \"mcpServers\": {}\n}"
        );
        assert_eq!(
            set(Some("{}"), "mcpServers", "k", &json!(1)).unwrap(),
            "{\n  \"mcpServers\": {\n    \"k\": 1\n  }\n}"
        );
    }

    #[test]
    fn r_3_6_76_removing_a_member_in_the_middle_or_first() {
        let text = "{\"mcpServers\": {\"a\": 1, \"k\": 2, \"b\": 3}}";
        assert_eq!(
            remove(text, "mcpServers", "k").unwrap().unwrap(),
            "{\"mcpServers\": {\"a\": 1, \"b\": 3}}"
        );
        let text = "{\"mcpServers\": {\"k\": 2,\n \"b\": 3}}";
        assert_eq!(
            remove(text, "mcpServers", "k").unwrap().unwrap(),
            "{\"mcpServers\": {\"b\": 3}}"
        );
        assert_eq!(remove(text, "mcpServers", "zzz").unwrap(), None);
        assert_eq!(remove("{}", "mcpServers", "k").unwrap(), None);
    }

    #[test]
    fn r_3_6_76_what_cannot_be_edited_is_refused() {
        for bad in [
            "[1]",
            "{",
            "{\"a\": 1} x",
            "nope",
            "{\"a\": tru}",
            "/* c */ {}",
        ] {
            assert!(
                set(Some(bad), "mcpServers", "k", &json!(1)).is_err(),
                "{bad}"
            );
        }
        assert!(matches!(
            set(Some("{\"mcpServers\": []}"), "mcpServers", "k", &json!(1)),
            Err(JsonEditError::Table(_))
        ));
        assert!(matches!(
            set(
                Some("{\"mcpServers\": {\"k\": 1, \"k\": 2}}"),
                "mcpServers",
                "k",
                &json!(1)
            ),
            Err(JsonEditError::Table(_))
        ));
        // Strings holding braces, quotes and slashes are only strings.
        let text = "{\"x\": \"} // \\\" {\", \"mcpServers\": {}}";
        let out = set(Some(text), "mcpServers", "k", &json!("a")).unwrap();
        assert!(
            out.starts_with("{\"x\": \"} // \\\" {\", \"mcpServers\": {"),
            "{out}"
        );
    }

    #[test]
    fn r_3_6_76_crlf_files_keep_crlf() {
        let text = "{\r\n  \"mcpServers\": {\r\n    \"a\": 1\r\n  }\r\n}\r\n";
        let out = set(Some(text), "mcpServers", "k", &json!({"c": 1})).unwrap();
        assert_eq!(
            out,
            "{\r\n  \"mcpServers\": {\r\n    \"a\": 1,\r\n    \"k\": {\r\n      \"c\": 1\r\n    }\r\n  }\r\n}\r\n"
        );
    }

    fn leaf() -> impl Strategy<Value = Value> {
        prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i32>().prop_map(|n| json!(n)),
            "[ -~é{}\\[\\]\"\\\\/]{0,8}".prop_map(Value::String),
        ]
    }

    fn json_value() -> impl Strategy<Value = Value> {
        leaf().prop_recursive(3, 24, 4, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
                prop::collection::btree_map("[a-zA-Z_{}\"]{1,6}", inner, 0..4)
                    .prop_map(|m| Value::Object(m.into_iter().collect())),
            ]
        })
    }

    fn servers() -> impl Strategy<Value = Map<String, Value>> {
        prop::collection::btree_map("[a-z]{1,6}", json_value(), 1..4)
            .prop_map(|m| m.into_iter().collect())
    }

    proptest! {
        #[test]
        fn r_3_6_76_property_set_inserts_only_the_entry_and_remove_undoes_it(
            other in prop::collection::btree_map("[a-zA-Z]{1,6}", json_value(), 0..4),
            servers in servers(),
            pretty in any::<bool>(),
            value in json_value(),
        ) {
            let mut root: Map<String, Value> = other.into_iter().filter(|(k, _)| k != "mcpServers").collect();
            root.insert("mcpServers".into(), Value::Object(servers.clone()));
            let original = if pretty { serde_json::to_string_pretty(&root).unwrap() } else { serde_json::to_string(&root).unwrap() };
            let key = "allmend-test";
            let text = set(Some(&original), "mcpServers", key, &value).unwrap();
            // Every byte of the original is kept, in order, around one inserted run.
            let prefix = original.bytes().zip(text.bytes()).take_while(|(a, b)| a == b).count();
            let suffix = original.len() - prefix;
            prop_assert_eq!(&text[text.len() - suffix..], &original[prefix..]);
            prop_assert_eq!(get(&text, "mcpServers", key).unwrap(), Some(value.clone()));
            prop_assert_eq!(set(Some(&text), "mcpServers", key, &value).unwrap(), text.clone());
            prop_assert_eq!(remove(&text, "mcpServers", key).unwrap(), Some(original));
        }
    }
}
