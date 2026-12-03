// SPDX-License-Identifier: AGPL-3.0-or-later
//! Templates (R-3.1.75, R-3.1.76; docs/proposals/notes-round.md §3.1): a template is an ordinary
//! note in the templates folder whose `{{…}}` variables are filled in when it is copied. This
//! module is pure: it takes the template's text and the values, and gives the text to write.
//!
//! A copy never keeps the template's ids: the frontmatter `id:` line and every task's `@id(…)`
//! token are dropped, so a copy is never renumbered later as a duplicate (R-3.1.30) and the
//! template is never churned by it.

use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};

use super::{Edit, ParsedNote, apply_edits};
use crate::model::{KnownKey, Span};
use crate::paths::VaultPath;

/// The values a template's variables take (R-3.1.76).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateVars {
    /// `{{title}}`: the new note's name, or the title of the note the text goes into.
    pub title: String,
    /// `{{date}}`, and the day `{{date+3d}}` counts from.
    pub date: Date,
    /// `{{time}}`, written `HH:MM`.
    pub time: Time,
}

/// A template's text with its variables filled in, and where `{{cursor}}` was (R-3.1.76).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expanded {
    /// The text.
    pub text: String,
    /// The byte offset in `text` where the first `{{cursor}}` was; `None` without one.
    pub cursor: Option<usize>,
}

/// The path templates are parsed under: only their structure matters, not where they are.
pub(crate) fn scratch_path() -> VaultPath {
    VaultPath::new("template.md").unwrap_or_else(|_| unreachable!())
}

/// What one variable's name (inside `{{…}}`, ASCII case and white space ignored) gives, or
/// `None` for a name that is no variable, which is then kept as written.
enum Value {
    Text(String),
    Cursor,
}

/// The name a `{{…}}` holds (R-3.1.76): its text with ASCII white space removed and in ASCII
/// lower case, so `{{ Plan Owner }}` and `{{planowner}}` name the same variable or input.
#[must_use]
pub fn variable_name(inner: &str) -> String {
    inner
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether `inner` (the text inside `{{…}}`) names one of the template variables (R-3.1.76),
/// whatever their values.
#[must_use]
pub fn is_variable(inner: &str) -> bool {
    let vars = TemplateVars {
        title: String::new(),
        date: Date::constant(2000, 1, 1),
        time: Time::midnight(),
    };
    value_of(inner, &vars).is_some()
}

/// The day `offset` (`+2d`, `-1w`, `+3m`: a sign, at most six digits and `d`, `w` or `m`, as in
/// `{{date+2d}}`) gives from `from`; `None` for any other text (R-3.1.77's relative dates).
#[must_use]
pub fn relative_date(offset: &str, from: Date) -> Option<Date> {
    if !offset.starts_with(['+', '-']) || offset.contains(|c: char| c.is_ascii_whitespace()) {
        return None;
    }
    let vars = TemplateVars {
        title: String::new(),
        date: from,
        time: Time::midnight(),
    };
    match value_of(&format!("date{offset}"), &vars)? {
        Value::Text(day) => day.parse().ok(),
        Value::Cursor => None,
    }
}

fn value_of(inner: &str, vars: &TemplateVars) -> Option<Value> {
    let name = variable_name(inner);
    match name.as_str() {
        "title" => return Some(Value::Text(vars.title.clone())),
        "date" => return Some(Value::Text(vars.date.to_string())),
        "time" => {
            return Some(Value::Text(format!(
                "{:02}:{:02}",
                vars.time.hour(),
                vars.time.minute()
            )));
        }
        "cursor" => return Some(Value::Cursor),
        _ => {}
    }
    // `date+3d`, `date-1w`, `date+2m`: whole days, weeks or months from `{{date}}`.
    let rest = name.strip_prefix("date")?;
    let (sign, rest) = match rest.as_bytes().first()? {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let unit = rest.chars().last()?;
    let digits = &rest[..rest.len() - unit.len_utf8()];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || digits.len() > 6 {
        return None;
    }
    let n: i64 = digits.parse().ok()?;
    let n = sign * n;
    let span = match unit {
        'd' => jiff::Span::new().try_days(n).ok()?,
        'w' => jiff::Span::new().try_weeks(n).ok()?,
        'm' => jiff::Span::new().try_months(n).ok()?,
        _ => return None,
    };
    let day = vars.date.checked_add(span).ok()?;
    Some(Value::Text(day.to_string()))
}

/// Fills in the variables of `text` (R-3.1.76): `{{title}}`, `{{date}}` (ISO), `{{time}}`
/// (`HH:MM`), `{{date±N d/w/m}}` and `{{cursor}}` (removed, its offset given). Names compare
/// ignoring ASCII case and white space inside the braces; a `{{…}}` that is no variable, or
/// one spanning a line break, is kept as written. Nothing else changes.
#[must_use]
pub fn expand_variables(text: &str, vars: &TemplateVars) -> Expanded {
    expand_variables_with(text, vars, &|_| None)
}

/// [`expand_variables`] with more variables: `extra` is asked first for each `{{…}}`'s name
/// ([`variable_name`]) and gives its value, or `None` to leave it to the template variables (a
/// procedure's inputs, R-3.1.77). Values are put in as given and never expanded again.
#[must_use]
pub fn expand_variables_with(
    text: &str,
    vars: &TemplateVars,
    extra: &dyn Fn(&str) -> Option<String>,
) -> Expanded {
    let mut out = String::with_capacity(text.len());
    let mut cursor = None;
    let mut pos = 0;
    while let Some(close) = text[pos..].find("}}").map(|c| pos + c) {
        // The innermost `{{` before this `}}`, on the same line.
        let open = text[pos..close].rfind("{{").map(|o| pos + o);
        let Some(open) = open else {
            out.push_str(&text[pos..close + 2]);
            pos = close + 2;
            continue;
        };
        let inner = &text[open + 2..close];
        out.push_str(&text[pos..open]);
        match (!inner.contains(['\n', '\r']))
            .then(|| {
                extra(&variable_name(inner))
                    .map(Value::Text)
                    .or_else(|| value_of(inner, vars))
            })
            .flatten()
        {
            Some(Value::Text(v)) => out.push_str(&v),
            Some(Value::Cursor) => {
                cursor.get_or_insert(out.len());
            }
            None => out.push_str(&text[open..close + 2]),
        }
        pos = close + 2;
    }
    out.push_str(&text[pos..]);
    Expanded { text: out, cursor }
}

/// `text` without its ids (R-3.1.76): the frontmatter's top-level `id:` line (with its
/// continuation lines; the whole frontmatter when nothing else is left in it) and every task's
/// `@id(…)` token with the space before it. Everything else is kept byte for byte.
#[must_use]
pub fn strip_ids(text: &str) -> String {
    let parsed = ParsedNote::parse(scratch_path(), text);
    let mut edits = Vec::new();
    if let Some(fm) = &parsed.frontmatter {
        let yaml = &text[fm.yaml_span.start..fm.yaml_span.end];
        let mut removed = Vec::new();
        let mut kept_any = false;
        let mut in_id = false;
        let mut at = fm.yaml_span.start;
        for line in yaml.split_inclusive('\n') {
            let start = at;
            at += line.len();
            let top_level = !line.starts_with([' ', '\t']);
            if top_level {
                let key = line.split(':').next().unwrap_or("").trim_end();
                in_id = key == "id" && line.contains(':');
            }
            if in_id {
                removed.push(start..at);
            } else if !line.trim().is_empty() {
                kept_any = true;
            }
        }
        if !removed.is_empty() {
            if kept_any {
                edits.extend(
                    removed
                        .into_iter()
                        .map(|r| Edit::delete(Span::new(r.start, r.end))),
                );
            } else {
                edits.push(Edit::delete(fm.span));
            }
        }
    }
    for task in &parsed.tasks {
        for token in task
            .tokens
            .iter()
            .filter(|t| t.key == KnownKey::Id.as_str())
        {
            let before = text[..token.span.start].trim_end_matches([' ', '\t']).len();
            let start = if before >= task.location.line_span.start {
                before
            } else {
                token.span.start
            };
            edits.push(Edit::delete(Span::new(start, token.span.end)));
        }
    }
    if edits.is_empty() {
        return text.to_owned();
    }
    apply_edits(text, &edits).unwrap_or_else(|_| text.to_owned())
}

/// The note a template makes (R-3.1.76, R-3.10.15): its ids dropped ([`strip_ids`]), its
/// variables filled in ([`expand_variables`]), and its first level-1 heading replaced by
/// `# <title>` (added after the frontmatter when it has none), so the new note is called what it
/// was named, not what the template is called. The title is written as given, never expanded.
#[must_use]
pub fn expand_template(text: &str, vars: &TemplateVars) -> Expanded {
    let stripped = strip_ids(text);
    let parsed = ParsedNote::parse(scratch_path(), stripped.as_str());
    let ending = super::dominant_ending(&stripped);
    let (before, heading, after) = if let Some(h) = parsed.headings.iter().find(|h| h.level == 1) {
        (
            &stripped[..h.span.start],
            format!("# {}{ending}", vars.title),
            &stripped[h.span.end..],
        )
    } else {
        let at = parsed.frontmatter.as_ref().map_or(0, |f| f.span.end);
        let rest = &stripped[at..];
        let gap = if rest.is_empty() || rest.starts_with(['\n', '\r']) {
            ""
        } else {
            ending
        };
        (
            &stripped[..at],
            format!("# {}{ending}{gap}", vars.title),
            rest,
        )
    };
    let head = match &parsed.frontmatter {
        Some(fm) => {
            let yaml = fm.yaml_span.start..fm.yaml_span.end;
            let pieces = [
                expand_variables(&before[..yaml.start], vars),
                expand_frontmatter(&before[yaml.clone()], vars),
                expand_variables(&before[yaml.end..], vars),
            ];
            join(pieces)
        }
        None => expand_variables(before, vars),
    };
    let tail = expand_variables(after, vars);
    let offset = head.text.len() + heading.len();
    Expanded {
        cursor: head.cursor.or(tail.cursor.map(|c| c + offset)),
        text: format!("{}{heading}{}", head.text, tail.text),
    }
}

/// The pieces' texts one after the other, the first `{{cursor}}` among them kept.
fn join<const N: usize>(pieces: [Expanded; N]) -> Expanded {
    let mut out = Expanded {
        text: String::new(),
        cursor: None,
    };
    for piece in pieces {
        if out.cursor.is_none() {
            out.cursor = piece.cursor.map(|c| c + out.text.len());
        }
        out.text.push_str(&piece.text);
    }
    out
}

/// A frontmatter's YAML with its variables filled in (R-3.1.76): a variable that is the whole
/// value of a top-level key (`title: {{title}}`) is written plain when YAML reads it back as the
/// same string, else quoted ([`super::yaml_scalar`]), so `Q3: plan` or `@home` cannot break the
/// YAML and lose the note's fields; every other line as [`expand_variables`].
fn expand_frontmatter(yaml: &str, vars: &TemplateVars) -> Expanded {
    let mut out = Expanded {
        text: String::with_capacity(yaml.len()),
        cursor: None,
    };
    for line in yaml.split_inclusive('\n') {
        if let Some(text) = whole_value(line, vars) {
            out.text.push_str(&text);
        } else {
            out = join([out, expand_variables(line, vars)]);
        }
    }
    out
}

/// `line` with its value written as a YAML scalar, when it is a top-level `key: {{variable}}`
/// whose variable gives a text; `None` otherwise.
fn whole_value(line: &str, vars: &TemplateVars) -> Option<String> {
    if line.starts_with([' ', '\t', '#']) {
        return None;
    }
    let colon = line.find(": ")?;
    let rest = &line[colon + 1..];
    let inner_start = rest.find(|c: char| c != ' ' && c != '\t')?;
    let value = &rest[inner_start..];
    let inner = value.strip_prefix("{{")?;
    let close = inner.find("}}")?;
    let after = &inner[close + 2..];
    if !after.trim().is_empty() || inner[..close].contains(['{', '}', '\n', '\r']) {
        return None;
    }
    let Value::Text(v) = value_of(&inner[..close], vars)? else {
        return None;
    };
    let head = &line[..colon + 1 + inner_start];
    let scalar = if super::reads_back_plain(&v) {
        v
    } else {
        super::yaml_scalar(&v)
    };
    Some(format!("{head}{scalar}{after}"))
}

/// What "Insert template" puts at the cursor (R-3.1.76): the template's body without its
/// frontmatter, its first level-1 heading and the blank lines that follow them, ids dropped and
/// variables filled in.
#[must_use]
pub fn template_body(text: &str, vars: &TemplateVars) -> Expanded {
    let stripped = strip_ids(text);
    let parsed = ParsedNote::parse(scratch_path(), stripped.as_str());
    let mut start = parsed.frontmatter.as_ref().map_or(0, |f| f.span.end);
    let mut out = String::new();
    if let Some(h) = parsed.headings.iter().find(|h| h.level == 1) {
        out.push_str(skip_blank_lines(&stripped[start..h.span.start]));
        start = h.span.end;
        if out.trim().is_empty() {
            out.clear();
            out.push_str(skip_blank_lines(&stripped[start..]));
        } else {
            out.push_str(&stripped[start..]);
        }
    } else {
        out.push_str(skip_blank_lines(&stripped[start..]));
    }
    expand_variables(&out, vars)
}

fn skip_blank_lines(text: &str) -> &str {
    let mut rest = text;
    while let Some(line_end) = rest.find('\n') {
        if rest[..line_end].trim().is_empty() {
            rest = &rest[line_end + 1..];
        } else {
            break;
        }
    }
    rest
}

/// The task blocks a template adds to a list (R-3.1.76): each top-level task with its subtasks
/// and description (R-3.1.19), ids dropped, variables filled in, dedented to the left margin,
/// in the template's order, each line ending in `\n`. Empty when the template has no task.
#[must_use]
pub fn template_tasks(text: &str, vars: &TemplateVars) -> String {
    let expanded = expand_variables(&strip_ids(text), vars).text;
    let parsed = ParsedNote::parse(scratch_path(), expanded.as_str());
    let mut out = String::new();
    for task in parsed.tasks.iter().filter(|t| t.parent.is_none()) {
        out.push_str(&dedented_block(&expanded, task));
    }
    out
}

/// The lines of `task`'s item in `src` (the task with its subtasks and description, R-3.1.19),
/// dedented by the task line's indentation, each ending in `\n`.
pub(crate) fn dedented_block(src: &str, task: &crate::model::Task) -> String {
    let block = &src[task.location.span.start..task.location.span.end];
    let line = &src[task.location.line_span.start..task.location.line_span.end];
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let mut out = String::with_capacity(block.len());
    for l in block.lines() {
        out.push_str(l.strip_prefix(indent).unwrap_or_else(|| l.trim_start()));
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn vars() -> TemplateVars {
        TemplateVars {
            title: "Kick-off".into(),
            date: jiff::civil::date(2026, 1, 31),
            time: jiff::civil::time(9, 5, 0, 0),
        }
    }

    #[test]
    fn r_3_1_76_each_variable_is_filled_in() {
        // R-3.1.76
        let e = expand_variables(
            "{{title}} on {{date}} at {{time}}; {{ Date + 1d }}, {{date-1d}}, {{date+1w}}, {{DATE+1M}}, {{date-2m}}",
            &vars(),
        );
        assert_eq!(
            e.text,
            "Kick-off on 2026-01-31 at 09:05; 2026-02-01, 2026-01-30, 2026-02-07, 2026-02-28, 2025-11-30"
        );
        assert_eq!(e.cursor, None);
    }

    #[test]
    fn r_3_1_76_unknown_placeholders_are_kept_as_written() {
        // R-3.1.76: a procedure's inputs pass through untouched.
        for text in [
            "Call {{client}} about {{ Topic }}",
            "{{date+3x}} {{date+}} {{date+-1d}} {{date+1234567d}} {{}} {{date:YYYY}}",
            "{{da\nte}}",
            "}} {{ {{",
            "{{{date}}}",
        ] {
            let e = expand_variables(text, &vars());
            let want = text.replace("{{date}}", "2026-01-31");
            assert_eq!(e.text, want, "{text}");
        }
    }

    #[test]
    fn r_3_1_76_cursor_is_removed_and_its_offset_given() {
        // R-3.1.76: the first `{{cursor}}` is where the cursor lands; every one is removed.
        let e = expand_variables("ab{{date}} x{{ cursor }}y{{cursor}}", &vars());
        assert_eq!(e.text, "ab2026-01-31 xy");
        assert_eq!(e.cursor, Some("ab2026-01-31 x".len()));
    }

    #[test]
    fn r_3_1_76_ids_are_dropped_from_a_copy() {
        // R-3.1.76: the note's `id:` and every `@id(…)`, nothing else.
        let text = "---\nid: n-1a2b\ntags: [meeting]\n---\n# Meeting\n\n- [ ] Send notes @id(t-1a2b) @due({{date+1d}})\n  - [ ] Sub @id(t-3c4d)\n- [ ] Plain\n";
        assert_eq!(
            strip_ids(text),
            "---\ntags: [meeting]\n---\n# Meeting\n\n- [ ] Send notes @due({{date+1d}})\n  - [ ] Sub\n- [ ] Plain\n"
        );
        // A frontmatter holding only the id goes as a whole.
        assert_eq!(strip_ids("---\nid: n-1a2b\n---\n# T\n"), "# T\n");
        // `@id` in a code block or in prose is no token: kept.
        let kept = "Text @id(t-1a2b)\n```\n- [ ] x @id(t-9z9z)\n```\n";
        assert_eq!(strip_ids(kept), kept);
    }

    #[test]
    fn r_3_1_76_the_title_heading_is_replaced_or_added() {
        // R-3.1.76, R-3.10.15
        let e = expand_template(
            "---\ntags: [meeting]\n---\n# Meeting template\n\nDate: {{date}}\n{{cursor}}\n",
            &vars(),
        );
        assert_eq!(
            e.text,
            "---\ntags: [meeting]\n---\n# Kick-off\n\nDate: 2026-01-31\n\n"
        );
        assert_eq!(e.cursor, Some(e.text.len() - 1));
        // Without a level-1 heading one is added, after the frontmatter.
        let e = expand_template("## Agenda\n- [ ] {{title}}\n", &vars());
        assert_eq!(e.text, "# Kick-off\n\n## Agenda\n- [ ] Kick-off\n");
        assert_eq!(expand_template("", &vars()).text, "# Kick-off\n");
        // The title is written as given, never expanded.
        let named = TemplateVars {
            title: "{{date}}".into(),
            ..vars()
        };
        assert_eq!(expand_template("# T\n", &named).text, "# {{date}}\n");
        // CRLF templates keep their ending.
        assert_eq!(
            expand_template("# T\r\nx {{date}}\r\n", &vars()).text,
            "# Kick-off\r\nx 2026-01-31\r\n"
        );
    }

    #[test]
    fn r_3_1_76_the_body_leaves_out_frontmatter_and_title() {
        // R-3.1.76: "Insert template".
        let e = template_body(
            "---\ntags: [x]\n---\n# Meeting\n\n## Agenda\n{{cursor}}\n- [ ] Plan @id(t-1a2b)\n",
            &vars(),
        );
        assert_eq!(e.text, "## Agenda\n\n- [ ] Plan\n");
        assert_eq!(e.cursor, Some("## Agenda\n".len()));
        assert_eq!(
            template_body("Just {{title}}", &vars()).text,
            "Just Kick-off"
        );
        // Text above the title is kept.
        assert_eq!(
            template_body("Intro\n# T\nBody\n", &vars()).text,
            "Intro\nBody\n"
        );
    }

    #[test]
    fn r_3_1_76_tasks_come_with_their_subtasks_dedented() {
        // R-3.1.76, R-3.1.19
        let t = template_tasks(
            "# T\n\nIntro\n\n- [ ] Book room @due({{date+1d}}) @id(t-1a2b)\n  - [ ] Sub\n    Details\n- Not a task\n\n    - [x] Indented\n",
            &vars(),
        );
        assert_eq!(
            t,
            "- [ ] Book room @due(2026-02-01)\n  - [ ] Sub\n    Details\n- [x] Indented\n"
        );
        assert_eq!(template_tasks("# T\nNo tasks.\n", &vars()), "");
    }

    /// The frontmatter fields of `text` as the core reads them, and whether the YAML was read.
    fn fields_of(text: &str) -> (std::collections::BTreeMap<String, serde_json::Value>, bool) {
        let parsed = ParsedNote::parse(scratch_path(), text);
        let fm = parsed.frontmatter.unwrap();
        (fm.fields, fm.error.is_none())
    }

    #[test]
    fn r_3_1_76_a_variable_that_is_a_whole_frontmatter_value_is_quoted_when_needed() {
        // R-3.1.76: `key: {{title}}` takes the title as YAML reads it back; a title YAML would
        // read as something else (a map, a quote, a tag, a comment, a number) is quoted, so the
        // note keeps its other fields.
        let template = "---\ntitle: {{title}}\ntags: [meeting]\n---\n# T\n";
        for (title, line) in [
            ("Q3: plan", "title: \"Q3: plan\""),
            ("'Til Friday", "title: \"'Til Friday\""),
            ("@home", "title: \"@home\""),
            ("#1 # no comment", "title: \"#1 # no comment\""),
            ("42", "title: \"42\""),
            ("true", "title: \"true\""),
            ("say \"hi\"", "title: say \"hi\""),
            ("\"hi\" she said", "title: \"\\\"hi\\\" she said\""),
            ("", "title: \"\""),
            ("Kick-off", "title: Kick-off"),
            ("Plan for 2026", "title: Plan for 2026"),
        ] {
            let named = TemplateVars {
                title: title.into(),
                ..vars()
            };
            let e = expand_template(template, &named);
            assert!(
                e.text.contains(&format!("\n{line}\n")),
                "{title}: {}",
                e.text
            );
            let (fields, read) = fields_of(&e.text);
            assert!(read, "{title}");
            assert_eq!(
                fields.get("title").and_then(serde_json::Value::as_str),
                Some(title)
            );
            assert!(fields.contains_key("tags"), "{title}");
        }
        // A date or a time that reads back as written stays plain; CRLF and a trailing space
        // after the variable are kept.
        let e = expand_template(
            "---\r\nday: {{date}} \r\nat: {{time}}\r\ndue: {{date+1d}}\r\n---\r\n# T\r\n",
            &vars(),
        );
        assert_eq!(
            e.text,
            "---\r\nday: 2026-01-31 \r\nat: 09:05\r\ndue: 2026-02-01\r\n---\r\n# Kick-off\r\n"
        );
        // Elsewhere the value goes in as it is: in the body, inside a longer value, in a nested
        // key, and in an already quoted one.
        let named = TemplateVars {
            title: "Q3: plan".into(),
            ..vars()
        };
        let e = expand_template(
            "---\nsummary: About {{title}}\nquoted: '{{title}}'\nnested:\n  name: {{title}}\n---\n# T\n\nOn {{title}}: notes\n",
            &named,
        );
        assert_eq!(
            e.text,
            "---\nsummary: About Q3: plan\nquoted: 'Q3: plan'\nnested:\n  name: Q3: plan\n---\n# Q3: plan\n\nOn Q3: plan: notes\n"
        );
        // Without a heading the frontmatter is quoted the same, and the cursor still lands.
        let e = expand_template("---\ntitle: {{title}}\n---\nx{{cursor}}y\n", &named);
        assert_eq!(e.text, "---\ntitle: \"Q3: plan\"\n---\n# Q3: plan\n\nxy\n");
        assert_eq!(e.cursor, Some(e.text.len() - 2));
        // A `{{cursor}}` in the frontmatter is removed there, its offset given.
        let e = expand_template("---\na: {{cursor}}x\n---\n# T\n", &named);
        assert_eq!(e.text, "---\na: x\n---\n# Q3: plan\n");
        assert_eq!(e.cursor, Some("---\na: ".len()));
    }

    fn line() -> impl Strategy<Value = String> {
        prop_oneof![
            "[a-zA-Z ]{0,12}".prop_map(|s| s),
            "[a-z]{1,8}".prop_map(|s| format!("- [ ] {s} @id(t-{s})")),
            "[a-z]{1,8}".prop_map(|s| format!("  - [x] {s} @id(t-1a2b) @due(2026-01-01)")),
            "[a-z]{1,8}".prop_map(|s| format!("## {s}")),
            "[a-z ]{0,8}".prop_map(|s| format!("{{{{{s}}}}}")),
            Just("{{client}}".to_owned()),
        ]
    }

    proptest! {
        /// R-3.1.76: no `@id` token survives a copy, unknown placeholders survive, and expanding
        /// a copy again changes nothing (no variable is left in it).
        #[test]
        fn r_3_1_76_copies_have_no_ids_and_are_stable(lines in prop::collection::vec(line(), 0..12), fm in any::<bool>()) {
            // R-3.1.76
            let mut text = if fm { "---\nid: n-1a2b\nx: 1\n---\n".to_owned() } else { String::new() };
            text.push_str("# Template\n");
            for l in &lines {
                text.push_str(l);
                text.push('\n');
            }
            let once = expand_template(&text, &vars());
            let parsed = ParsedNote::parse(scratch_path(), once.text.as_str());
            prop_assert!(parsed.tasks.iter().all(|t| t.id().is_none()));
            prop_assert!(parsed.frontmatter.as_ref().is_none_or(|f| f.id().is_none() && !f.fields.contains_key("id")));
            prop_assert_eq!(
                once.text.matches("{{client}}").count(),
                text.matches("{{client}}").count()
            );
            let twice = expand_template(&once.text, &vars());
            prop_assert_eq!(&twice.text, &once.text);
            let tasks = template_tasks(&text, &vars());
            prop_assert!(!tasks.contains("@id("));
        }

        /// R-3.1.76: whatever the title, a copy's frontmatter is read, its `title: {{title}}`
        /// reads back as exactly the title, and its other fields are kept.
        #[test]
        fn r_3_1_76_a_title_in_the_frontmatter_reads_back_as_written(title in "\\PC{0,24}") {
            // R-3.1.76
            let named = TemplateVars { title: title.clone(), ..vars() };
            let e = expand_template("---\nid: n-1a2b\ntitle: {{title}}\ntags: [x]\n---\n# T\n", &named);
            let (fields, read) = fields_of(&e.text);
            prop_assert!(read, "{}", e.text);
            prop_assert_eq!(fields.get("title").and_then(serde_json::Value::as_str), Some(title.as_str()));
            prop_assert!(fields.contains_key("tags"));
        }

        /// R-3.1.76: a template without variables, ids or a title is copied unchanged but for
        /// the title line it gains; with a title, but for that line.
        #[test]
        fn r_3_1_76_plain_text_is_copied_unchanged(body in "[a-zA-Z0-9 .,\n-]{0,80}") {
            // R-3.1.76
            let text = format!("# Template\n{body}");
            prop_assume!(ParsedNote::parse(scratch_path(), text.as_str()).headings.iter().filter(|h| h.level == 1).count() == 1);
            let e = expand_template(&text, &vars());
            prop_assert_eq!(e.text, format!("# Kick-off\n{body}"));
            prop_assert_eq!(expand_variables(&body, &vars()).text, body);
        }
    }
}
