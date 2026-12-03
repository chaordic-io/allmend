// SPDX-License-Identifier: AGPL-3.0-or-later
//! Notes and their frontmatter (R-3.1.5 to R-3.1.7).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Span, Tag};
use crate::ids::NoteId;
use crate::paths::VaultPath;

/// A top-level key in the frontmatter, with the lines it occupies (for span edits).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontmatterKey {
    /// The key as written.
    pub key: String,
    /// From the start of the key's line to the end of its last line (continuation lines
    /// included), including the last line's terminator.
    pub span: Span,
}

/// A note's YAML frontmatter (R-3.1.5, R-3.1.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frontmatter {
    /// From the opening `---` to the end of the closing line, terminator included.
    pub span: Span,
    /// The YAML text between the fences.
    pub yaml_span: Span,
    /// Every top-level field, converted to JSON values. Empty when the YAML is invalid.
    pub fields: BTreeMap<String, serde_json::Value>,
    /// Top-level keys in written order, with their lines.
    pub keys: Vec<FrontmatterKey>,
    /// Why the YAML could not be read as a mapping, if it could not.
    pub error: Option<String>,
}

impl Frontmatter {
    fn string(&self, key: &str) -> Option<&str> {
        self.fields.get(key)?.as_str()
    }

    /// `id`, if present and valid.
    #[must_use]
    pub fn id(&self) -> Option<NoteId> {
        self.string("id").and_then(|s| NoteId::parse(s).ok())
    }

    /// `type`, if it is a string.
    #[must_use]
    pub fn note_type(&self) -> Option<&str> {
        self.string("type")
    }

    /// `key`, if it is a string.
    #[must_use]
    pub fn key(&self) -> Option<&str> {
        self.string("key")
    }

    /// `status`, if it is a string.
    #[must_use]
    pub fn status(&self) -> Option<&str> {
        self.string("status")
    }

    /// `title`, if it is a non-blank string: a project's title (R-3.1.36).
    #[must_use]
    pub fn title_field(&self) -> Option<&str> {
        self.string("title")
            .map(str::trim)
            .filter(|t| !t.is_empty())
    }

    /// `tasks_heading`, if it is a string.
    #[must_use]
    pub fn tasks_heading(&self) -> Option<&str> {
        self.string("tasks_heading")
    }

    /// `tags`: a list of names, or one string of names separated by commas or spaces. A
    /// leading `#` is dropped; invalid names are skipped (R-3.1.6).
    #[must_use]
    pub fn tags(&self) -> Vec<Tag> {
        let names: Vec<String> = match self.fields.get("tags") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|v| match v {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .collect(),
            Some(serde_json::Value::String(s)) => s
                .split(|c: char| c == ',' || c.is_whitespace())
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        names
            .iter()
            .filter_map(|n| Tag::new(n.trim()).ok())
            .collect()
    }

    /// The written key entry for `key`, if present.
    #[must_use]
    pub fn key_entry(&self, key: &str) -> Option<&FrontmatterKey> {
        self.keys.iter().find(|k| k.key == key)
    }
}

/// A note: any `.md` file (R-3.1.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The note's path.
    pub path: VaultPath,
    /// The first level-1 heading's text, or the file stem when there is none.
    pub title: String,
    /// `id` from the frontmatter, if valid.
    pub id: Option<NoteId>,
    /// `type` from the frontmatter.
    #[serde(rename = "type")]
    pub note_type: Option<String>,
    /// `key` from the frontmatter.
    pub key: Option<String>,
    /// `status` from the frontmatter.
    pub status: Option<String>,
    /// Tags from the frontmatter.
    pub tags: Vec<Tag>,
    /// `tasks_heading` from the frontmatter.
    pub tasks_heading: Option<String>,
    /// `title` from the frontmatter (a project's title, R-3.1.36).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_field: Option<String>,
}

impl Note {
    /// Whether this note is a project (`type: project`).
    #[must_use]
    pub fn is_project(&self) -> bool {
        self.note_type.as_deref() == Some("project")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use serde_json::json;

    fn fm(fields: &serde_json::Value) -> Frontmatter {
        let fields = fields
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Frontmatter {
            span: Span::default(),
            yaml_span: Span::default(),
            fields,
            keys: vec![FrontmatterKey {
                key: "id".into(),
                span: Span::new(4, 15),
            }],
            error: None,
        }
    }

    #[test]
    fn r_3_1_6_reserved_keys() {
        // R-3.1.6
        let f = fm(
            &json!({"id": "n-4k2p9x", "type": "project", "key": "website", "status": "active",
            "tags": ["work", "#a/b", "2026", 7, true], "tasks_heading": "Todo"}),
        );
        assert_eq!(f.id().unwrap().as_str(), "n-4k2p9x");
        assert_eq!(f.note_type(), Some("project"));
        assert_eq!(f.key(), Some("website"));
        assert_eq!(f.status(), Some("active"));
        assert_eq!(f.tasks_heading(), Some("Todo"));
        let tags: Vec<_> = f.tags().into_iter().map(|t| t.to_string()).collect();
        assert_eq!(tags, ["work", "a/b"]);
        assert_eq!(f.key_entry("id").unwrap().span, Span::new(4, 15));
        assert!(f.key_entry("nope").is_none());
    }

    #[test]
    fn r_3_1_6_tags_as_one_string_and_bad_types() {
        // R-3.1.6
        let f = fm(&json!({"tags": "work, home #x", "id": 5, "type": ["x"]}));
        let tags: Vec<_> = f.tags().into_iter().map(|t| t.to_string()).collect();
        assert_eq!(tags, ["work", "home", "x"]);
        assert_eq!(f.id(), None);
        assert_eq!(f.note_type(), None);
        assert_eq!(fm(&json!({"tags": 3})).tags(), []);
        assert_eq!(fm(&json!({})).tags(), []);
    }

    #[test]
    fn note_json_and_project() {
        let n = Note {
            path: VaultPath::new("p.md").unwrap(),
            title: "P".into(),
            id: None,
            note_type: Some("project".into()),
            key: Some("p".into()),
            status: None,
            title_field: None,
            tags: vec![],
            tasks_heading: None,
        };
        assert!(n.is_project());
        let v = serde_json::to_value(&n).unwrap();
        assert_eq!(v["type"], "project");
        let back: Note = serde_json::from_value(v).unwrap();
        assert_eq!(back, n);
    }
}
