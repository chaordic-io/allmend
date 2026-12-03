// SPDX-License-Identifier: AGPL-3.0-or-later
//! YAML frontmatter: detection, reading and single-field edits (R-3.1.5, R-3.1.6, R-3.1.31).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use yaml_rust2::{Yaml, YamlLoader};

use super::lines::Lines;
use crate::model::{Frontmatter, FrontmatterKey, Span};

fn is_fence(content: &str, closing: bool) -> bool {
    let t = content.trim_end_matches([' ', '\t']);
    t == "---" || (closing && t == "...")
}

/// Finds and reads the frontmatter at the start of `source` (R-3.1.5).
pub(crate) fn parse(source: &str, lines: &Lines) -> Option<Frontmatter> {
    // The first line starts after a byte order mark (R-3.1.4).
    let first = lines.get(0)?;
    if !is_fence(&source[first.start..first.content_end], false) {
        return None;
    }
    let close = (1..lines.len()).find(|&n| {
        lines
            .get(n)
            .is_some_and(|l| is_fence(&source[l.start..l.content_end], true))
    })?;
    let close_line = lines.get(close)?;
    let yaml_span = Span::new(first.end, close_line.start);
    let span = Span::new(first.start, close_line.end);
    let yaml = &source[yaml_span.range()];
    let (fields, error) = match read_yaml(yaml) {
        Ok(f) => (f, None),
        Err(e) => (BTreeMap::new(), Some(e)),
    };
    let keys = top_level_keys(source, lines, 1, close);
    Some(Frontmatter {
        span,
        yaml_span,
        fields,
        keys,
        error,
    })
}

/// The most YAML nodes a frontmatter may expand to, counting every alias as a copy of what it
/// names. Real frontmatter has tens; the cap stops alias bombs ("billion laughs") from exhausting
/// memory, so parsing never fails (R-3.1.25) and such a note gets an invalid-frontmatter error
/// (R-3.1.5).
const MAX_YAML_NODES: usize = 10_000;

/// Counts the nodes `yaml` expands to, with each alias counted as the size of its anchor.
#[derive(Default)]
struct NodeBudget {
    /// Open collections: their anchor id and the nodes counted inside so far.
    open: Vec<(usize, usize)>,
    /// Expanded size of each anchor seen.
    anchors: std::collections::HashMap<usize, usize>,
    total: usize,
}

impl NodeBudget {
    fn add(&mut self, n: usize, anchor: usize) {
        if anchor > 0 {
            self.anchors.insert(anchor, n);
        }
        match self.open.last_mut() {
            Some((_, inner)) => *inner = inner.saturating_add(n),
            None => self.total = self.total.saturating_add(n),
        }
    }
}

impl yaml_rust2::parser::EventReceiver for NodeBudget {
    fn on_event(&mut self, ev: yaml_rust2::parser::Event) {
        use yaml_rust2::parser::Event;
        match ev {
            Event::Scalar(_, _, anchor, _) => self.add(1, anchor),
            Event::Alias(id) => self.add(self.anchors.get(&id).copied().unwrap_or(1), 0),
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                self.open.push((anchor, 1));
            }
            Event::SequenceEnd | Event::MappingEnd => {
                if let Some((anchor, n)) = self.open.pop() {
                    self.add(n, anchor);
                }
            }
            _ => {}
        }
    }
}

/// Whether `yaml` stays within [`MAX_YAML_NODES`] once its aliases are expanded. A scan error
/// counts as within: the loader reports it.
fn within_node_budget(yaml: &str) -> bool {
    let mut budget = NodeBudget::default();
    let mut parser = yaml_rust2::parser::Parser::new_from_str(yaml);
    // A scan error is reported by the loader; only the size matters here.
    let _ = parser.load(&mut budget, true);
    let open: usize = budget.open.iter().map(|(_, n)| *n).sum();
    budget.total.saturating_add(open) <= MAX_YAML_NODES
}

fn read_yaml(yaml: &str) -> Result<BTreeMap<String, serde_json::Value>, String> {
    if !within_node_budget(yaml) {
        return Err(format!(
            "the frontmatter expands to more than {MAX_YAML_NODES} values"
        ));
    }
    let docs = YamlLoader::load_from_str(yaml).map_err(|e| e.to_string())?;
    match docs.into_iter().next() {
        None | Some(Yaml::Null) => Ok(BTreeMap::new()),
        Some(Yaml::Hash(h)) => Ok(h
            .into_iter()
            .filter_map(|(k, v)| Some((key_string(&k)?, to_json(v))))
            .collect()),
        Some(_) => Err("the frontmatter is not a mapping of keys to values".to_owned()),
    }
}

fn key_string(k: &Yaml) -> Option<String> {
    match k {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

fn to_json(v: Yaml) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Yaml::String(s) => Value::String(s),
        Yaml::Integer(i) => Value::from(i),
        Yaml::Real(s) => s
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::String(s), Value::Number),
        Yaml::Boolean(b) => Value::Bool(b),
        Yaml::Array(a) => Value::Array(a.into_iter().map(to_json).collect()),
        Yaml::Hash(h) => Value::Object(
            h.into_iter()
                .filter_map(|(k, v)| Some((key_string(&k)?, to_json(v))))
                .collect(),
        ),
        Yaml::Null | Yaml::Alias(_) | Yaml::BadValue => Value::Null,
    }
}

/// Top-level keys of the YAML between lines `from` and `to` (exclusive), each with the lines up
/// to the next line that starts in column 0 with something other than `-`. Blank lines inside a
/// key's value (a block scalar or list with a gap) belong to it when an indented line follows;
/// trailing blank lines do not.
fn top_level_keys(source: &str, lines: &Lines, from: usize, to: usize) -> Vec<FrontmatterKey> {
    let mut keys: Vec<FrontmatterKey> = Vec::new();
    let mut open = false;
    for n in from..to {
        let Some(l) = lines.get(n) else { break };
        let content = &source[l.start..l.content_end];
        let continues = content.starts_with([' ', '\t', '-']);
        if open && content.trim().is_empty() {
            continue;
        }
        if open && continues {
            if let Some(last) = keys.last_mut() {
                last.span.end = l.end;
            }
            continue;
        }
        open = false;
        if content.trim().is_empty() || content.starts_with('#') || continues {
            continue;
        }
        if let Some(key) = content.split_once(':').map(|(k, _)| k.trim()) {
            let key = key.trim_matches(|c| c == '"' || c == '\'');
            keys.push(FrontmatterKey {
                key: key.to_owned(),
                span: Span::new(l.start, l.end),
            });
            open = true;
        }
    }
    keys
}

/// Whether YAML reads `key: <value>`, written plain on one line, back as `value` itself.
pub(crate) fn reads_back_plain(value: &str) -> bool {
    !value.contains(['\n', '\r'])
        && YamlLoader::load_from_str(&format!("k: {value}"))
            .ok()
            .and_then(|d| d.into_iter().next())
            .is_some_and(|d| d["k"].as_str() == Some(value))
}

/// Renders `value` as a YAML scalar: plain when YAML reads it back as the same string, else
/// double-quoted with escapes (R-3.1.31).
#[must_use]
pub fn yaml_scalar(value: &str) -> String {
    let plain_chars = value
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/'));
    let edges_ok = value
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
        && !value.ends_with(' ');
    if plain_chars && edges_ok && reads_back_plain(value) {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn fm(s: &str) -> Option<Frontmatter> {
        parse(s, &Lines::new(s))
    }

    #[test]
    fn r_3_1_5_detects_frontmatter() {
        // R-3.1.5
        let s = "---\nid: n-4k2p9x\ntags: [work]\n---\n# T\n";
        let f = fm(s).unwrap();
        assert_eq!(f.span, Span::new(0, 34));
        assert_eq!(&s[f.yaml_span.range()], "id: n-4k2p9x\ntags: [work]\n");
        assert_eq!(f.fields["id"], "n-4k2p9x");
        assert!(f.error.is_none());
        // `...` closes, trailing blanks allowed, CRLF, BOM.
        assert!(fm("--- \r\na: 1\r\n...\r\nx").is_some());
        let bom = "\u{FEFF}---\na: 1\n---\n";
        assert_eq!(fm(bom).unwrap().span.start, 3);
        // Not frontmatter: not on the first line, unclosed, `...` as opener.
        for s in [
            "\n---\na: 1\n---\n",
            "---\na: 1\n",
            "...\na: 1\n...\n",
            "----\na: 1\n----\n",
            "",
        ] {
            assert!(fm(s).is_none(), "{s:?}");
        }
        assert!(fm("---\n---\n").unwrap().fields.is_empty());
    }

    #[test]
    fn r_3_1_5_invalid_yaml_is_kept_with_an_error() {
        // R-3.1.5
        let f = fm("---\na: [1\n---\n").unwrap();
        assert!(f.error.is_some());
        assert!(f.fields.is_empty());
        let g = fm("---\n- a\n- b\n---\n").unwrap();
        assert!(g.error.unwrap().contains("mapping"));
    }

    #[test]
    fn r_3_1_25_alias_bombs_are_invalid_frontmatter() {
        // R-3.1.25, R-3.1.5: nested aliases would expand to 10^9 nodes.
        let mut yaml = String::from("---\na0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for i in 1..10 {
            let p = i - 1;
            let refs = vec![format!("*a{p}"); 10].join(", ");
            writeln!(yaml, "a{i}: &a{i} [{refs}]").unwrap();
        }
        yaml.push_str("---\n# T\n");
        let started = std::time::Instant::now();
        let f = fm(&yaml).unwrap();
        assert!(f.error.unwrap().contains("expands"));
        assert!(f.fields.is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        // A small alias is still read.
        let ok = fm("---\nbase: &b [a, b]\ncopy: *b\n---\n").unwrap();
        assert!(ok.error.is_none());
        assert_eq!(ok.fields["copy"], serde_json::json!(["a", "b"]));
    }

    #[test]
    fn r_3_1_6_values_become_json() {
        // R-3.1.6
        let f = fm("---\ns: x\ni: 3\nr: 1.5\nbad_real: .nan\nb: true\nn: ~\nl: [a, 1]\nm: {k: v}\n1: one\ntrue: yes\n? [a]\n: c\n---\n").unwrap();
        assert_eq!(f.fields["s"], "x");
        assert_eq!(f.fields["i"], 3);
        assert_eq!(f.fields["r"], 1.5);
        assert_eq!(f.fields["bad_real"], ".nan");
        assert_eq!(f.fields["b"], true);
        assert!(f.fields["n"].is_null());
        assert_eq!(f.fields["l"], serde_json::json!(["a", 1]));
        assert_eq!(f.fields["m"], serde_json::json!({"k": "v"}));
        assert_eq!(f.fields["1"], "one");
        assert_eq!(f.fields["true"], "yes");
        assert_eq!(f.fields.len(), 10);
    }

    #[test]
    fn r_3_1_31_key_spans() {
        // R-3.1.31
        let s = "---\nid: n-1234\n# comment\ntags:\n- a\n  - b\n\"q\": 1\n\nz: |\n  text\n---\n";
        let f = fm(s).unwrap();
        let got: Vec<_> = f
            .keys
            .iter()
            .map(|k| (k.key.as_str(), &s[k.span.range()]))
            .collect();
        assert_eq!(
            got,
            [
                ("id", "id: n-1234\n"),
                ("tags", "tags:\n- a\n  - b\n"),
                ("q", "\"q\": 1\n"),
                ("z", "z: |\n  text\n"),
            ]
        );
    }

    #[test]
    fn r_3_1_31_yaml_scalars() {
        // R-3.1.31
        for (v, want) in [
            ("n-4k2p9x", "n-4k2p9x"),
            ("website", "website"),
            ("Website relaunch", "Website relaunch"),
            ("true", "\"true\""),
            ("null", "\"null\""),
            ("123", "\"123\""),
            ("1.5", "\"1.5\""),
            ("", "\"\""),
            ("a: b", "\"a: b\""),
            ("say \"hi\"\\", "\"say \\\"hi\\\"\\\\\""),
            ("l1\nl2\r\t\u{1}", "\"l1\\nl2\\r\\t\\u0001\""),
            ("-x", "\"-x\""),
            ("trailing ", "\"trailing \""),
            ("Zürich", "Zürich"),
        ] {
            assert_eq!(yaml_scalar(v), want, "{v:?}");
            let doc = YamlLoader::load_from_str(&format!("k: {}", yaml_scalar(v))).unwrap();
            assert_eq!(doc[0]["k"].as_str(), Some(v), "{v:?} reads back");
        }
    }
}
