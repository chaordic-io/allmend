// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's first lines as a link's preview card shows them (R-3.10.38;
//! docs/proposals/friendlier-linking.md §3.1): plain text parts built from the core's parse, so
//! the app never parses markdown. Markup delimiters, list and heading markers, task checkboxes
//! and tokens are left out; links read as their chips name them; embeds are named, not drawn;
//! code blocks, thematic breaks and HTML comments are skipped.

use super::Session;
use super::api::PreviewPart;
use crate::format::{BlockKind, InlineKind, ParsedNote};
use crate::index::{LinkRef, LinkTarget};
use crate::model::{Link, LinkKind, Span};
use crate::query::TaskView as _;

/// How many lines of a note's body a preview card shows (R-3.10.38).
pub const PREVIEW_LINES: usize = 5;
/// The most characters of a note's body a preview card shows.
pub const PREVIEW_CHARS: usize = 300;

/// The most characters of a task's description line a task row shows (R-3.6.167).
pub const DESCRIPTION_CHARS: usize = 120;

/// What a line gives: text between the cuts, and for each cut nothing or a part.
enum Cut<'n> {
    /// Markup to leave out.
    Drop,
    /// A link or embed.
    Link(&'n Link),
}

impl Session {
    /// The first lines of `note`'s body after its title, as parts: frontmatter and the title
    /// heading left out, lines with nothing to show skipped, at most [`PREVIEW_LINES`] lines
    /// and [`PREVIEW_CHARS`] characters.
    pub(super) fn preview_lines(&self, note: &ParsedNote) -> Vec<Vec<PreviewPart>> {
        let body_start = note.frontmatter.as_ref().map_or(0, |f| f.span.end);
        let title_line = note
            .headings
            .iter()
            .find(|h| h.level == 1 && h.text == note.title)
            .map(|h| h.line);
        let mut out = Vec::new();
        let mut left = PREVIEW_CHARS;
        let mut in_comment = false;
        for (i, line) in note.lines().iter().enumerate() {
            if out.len() == PREVIEW_LINES || left == 0 {
                break;
            }
            let number = u32::try_from(i + 1).unwrap_or(u32::MAX);
            // Code blocks, frontmatter, the title and rules first: a `<!--` inside a fence
            // neither opens nor closes a comment.
            let skipped = line.start < body_start
                || Some(number) == title_line
                || note
                    .code_blocks
                    .iter()
                    .any(|c| (c.line..=c.last_line).contains(&number))
                || note
                    .blocks
                    .iter()
                    .any(|b| b.kind == BlockKind::Rule && (b.line..=b.last_line).contains(&number));
            if skipped {
                continue;
            }
            let hidden = hidden_spans(
                note,
                Span::new(line.start, line.content_end),
                &mut in_comment,
            );
            let parts = self.line_parts(
                note,
                Span::new(line.start, line.content_end),
                number,
                &hidden,
            );
            let (parts, _) = cut_to(parts, &mut left);
            if !parts.is_empty() {
                out.push(parts);
            }
        }
        out
    }

    /// The first line of task `index`'s prose (R-3.1.61) that shows anything, as parts, for its
    /// row (R-3.6.167): as a preview card's line, at most [`DESCRIPTION_CHARS`] characters, a
    /// cut line ending in "…"; empty without prose.
    pub(super) fn description_line(&self, note: &ParsedNote, index: usize) -> Vec<PreviewPart> {
        // Most tasks have no description: nothing to look for (every list's rows come here).
        if note
            .tasks
            .get(index)
            .is_none_or(|t| t.description.is_empty())
        {
            return Vec::new();
        }
        // One comment flag over the prose lines, as a card's lines keep it (R-3.10.38): the
        // lines a multi-line `<!--` hides stay hidden up to its `-->`.
        let mut in_comment = false;
        for d in note.description_prose(index) {
            let hidden = hidden_spans(note, d.span, &mut in_comment);
            let parts = self.line_parts(note, d.span, d.line, &hidden);
            if parts.is_empty() {
                continue;
            }
            let mut left = DESCRIPTION_CHARS;
            let (mut parts, cut) = cut_to(parts, &mut left);
            if cut {
                // At most DESCRIPTION_CHARS with the "…".
                let mut left = DESCRIPTION_CHARS - 1;
                parts = cut_to(parts, &mut left).0;
                if let Some(last) = parts.last_mut() {
                    let s = shown(last);
                    *s = format!("{}…", s.trim_end());
                }
            }
            return parts;
        }
        Vec::new()
    }

    /// The line `number` at `span` of `note` as text, as a preview card shows a line (R-3.10.38):
    /// links as their text, markers and tokens dropped; for a backlink's excerpt (R-3.6.166). A
    /// line with nothing to show gives its text as written, trimmed.
    pub(super) fn line_text(&self, note: &ParsedNote, span: Span, number: u32) -> String {
        let hidden = hidden_spans(note, span, &mut false);
        let text: String = self
            .line_parts(note, span, number, &hidden)
            .iter()
            .map(|p| match p {
                PreviewPart::Text { text } | PreviewPart::Link { text } => text.as_str(),
                PreviewPart::Embed { name } => name.as_str(),
            })
            .collect();
        if text.is_empty() {
            note.source()[span.start..span.end].trim().to_owned()
        } else {
            text
        }
    }

    /// The parts of the line `number` at `span` of `note`.
    fn line_parts(
        &self,
        note: &ParsedNote,
        span: Span,
        number: u32,
        hidden: &[Span],
    ) -> Vec<PreviewPart> {
        let src = note.source();
        let inside = |s: &Span| s.start >= span.start && s.end <= span.end && s.start < s.end;
        let mut cuts: Vec<(Span, Cut<'_>)> = Vec::new();
        let markers = note
            .headings
            .iter()
            .map(|h| h.marker_span)
            .chain(
                note.list_items
                    .iter()
                    .flat_map(|l| std::iter::once(l.marker_span).chain(l.checkbox_span)),
            )
            .chain(note.quote_markers.iter().copied())
            .chain(
                note.inline_styles
                    .iter()
                    .flat_map(|st| [st.open_span, st.close_span]),
            )
            .chain(
                note.tasks
                    .iter()
                    .filter(|t| t.location.line == number)
                    .flat_map(|t| t.tokens.iter().map(|k| k.span)),
            );
        cuts.extend(markers.filter(inside).map(|s| (s, Cut::Drop)));
        // HTML comments: whatever they hold, links included, is left out.
        cuts.extend(
            hidden
                .iter()
                .copied()
                .filter(inside)
                .map(|s| (s, Cut::Drop)),
        );
        cuts.extend(
            note.links
                .iter()
                .filter(|l| inside(&l.span))
                .map(|l| (l.span, Cut::Link(l))),
        );
        cuts.sort_by_key(|(s, _)| (s.start, std::cmp::Reverse(s.end)));
        let mut parts = Vec::new();
        let mut pos = span.start;
        for (s, cut) in cuts {
            // Inside a link already taken whole (a style in its text), or overlapping one.
            if s.start < pos {
                continue;
            }
            push_text(&mut parts, &src[pos..s.start]);
            if let Cut::Link(l) = cut {
                parts.push(self.link_part(&note.path, l));
            }
            pos = s.end;
        }
        push_text(&mut parts, &src[pos..span.end]);
        tidy(parts)
    }

    /// A link as its chip names it: its text, else the note's or task's title (with the
    /// heading), else its target; an embed by its file's name.
    fn link_part(&self, from: &crate::paths::VaultPath, l: &Link) -> PreviewPart {
        if l.kind == LinkKind::Embed || l.image {
            let name = l.target.rsplit('/').next().unwrap_or(&l.target);
            return PreviewPart::Embed {
                name: name.to_owned(),
            };
        }
        if let Some(text) = &l.text {
            return PreviewPart::Link { text: text.clone() };
        }
        let r = LinkRef {
            kind: l.kind,
            syntax: l.syntax,
            target: l.target.clone(),
        };
        let named = match (l.kind, self.resolve_link(from, &r)) {
            (LinkKind::External, _) => None,
            (_, Some(LinkTarget::Note(p))) => self.notes.get(&p).map(|n| n.title.clone()),
            (_, Some(LinkTarget::Task(p, i))) => {
                self.index.task(&p, i).map(|t| t.title().to_owned())
            }
            _ => None,
        };
        let base = named.unwrap_or_else(|| l.target.clone());
        let text = match &l.heading {
            Some(h) if base.is_empty() => h.clone(),
            Some(h) => format!("{base} › {h}"),
            None => base,
        };
        PreviewPart::Link { text }
    }
}

/// The byte ranges of `raw` (one line) inside HTML comments, wherever they open on the line:
/// a comment still open from an earlier line runs from the line's start, a `<!--` opens one that
/// ends at the next `-->` or, without one, at the line's end, leaving `in_comment` open for the
/// next line. A `<!--` inside a comment is text of the comment, and one inside a code span
/// (`code`, byte ranges of `raw`) is text of the code. A `-->` always closes an open comment:
/// inside a comment nothing is code.
fn comment_spans(raw: &str, code: &[(usize, usize)], in_comment: &mut bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        // Where this comment starts and where its body (after any `<!--`) does.
        let (start, body) = if *in_comment {
            (pos, pos)
        } else {
            let Some(i) = raw[pos..].find("<!--") else {
                return out;
            };
            if let Some(&(_, end)) = code.iter().find(|&&(a, b)| a <= pos + i && pos + i < b) {
                pos = end;
                continue;
            }
            *in_comment = true;
            (pos + i, pos + i + "<!--".len())
        };
        let Some(i) = raw[body..].find("-->") else {
            // To the line's end; an empty line inside a comment hides nothing.
            if start < raw.len() {
                out.push((start, raw.len()));
            }
            return out;
        };
        let end = body + i + "-->".len();
        out.push((start, end));
        *in_comment = false;
        pos = end;
    }
}

/// Adds `text` with its runs of whitespace made one space, joined to a text part before it.
fn push_text(parts: &mut Vec<PreviewPart>, text: &str) {
    if text.is_empty() {
        return;
    }
    let mut squeezed = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                squeezed.push(' ');
                space = false;
            }
            squeezed.push(c);
        }
    }
    if space {
        squeezed.push(' ');
    }
    if let Some(PreviewPart::Text { text: before }) = parts.last_mut() {
        if before.ends_with(' ') && squeezed.starts_with(' ') {
            squeezed.remove(0);
        }
        before.push_str(&squeezed);
    } else {
        parts.push(PreviewPart::Text { text: squeezed });
    }
}

/// The line's parts without space at its ends and without empty text parts.
fn tidy(mut parts: Vec<PreviewPart>) -> Vec<PreviewPart> {
    if let Some(PreviewPart::Text { text }) = parts.first_mut() {
        *text = text.trim_start().to_owned();
    }
    if let Some(PreviewPart::Text { text }) = parts.last_mut() {
        *text = text.trim_end().to_owned();
    }
    parts.retain(|p| !matches!(p, PreviewPart::Text { text } if text.is_empty()));
    parts
}

/// The characters a part shows.
fn shown(part: &mut PreviewPart) -> &mut String {
    match part {
        PreviewPart::Text { text } | PreviewPart::Link { text } => text,
        PreviewPart::Embed { name } => name,
    }
}

/// `parts` cut to the `left` characters still allowed, which it lowers, and whether any text
/// was left out.
fn cut_to(parts: Vec<PreviewPart>, left: &mut usize) -> (Vec<PreviewPart>, bool) {
    let mut out = Vec::new();
    let mut cut = false;
    for mut part in parts {
        let s = shown(&mut part);
        let n = s.chars().count();
        if *left == 0 {
            cut |= n > 0;
            continue;
        }
        if n > *left {
            *s = s.chars().take(*left).collect();
            *left = 0;
            cut = true;
        } else {
            *left -= n;
        }
        out.push(part);
    }
    (out, cut)
}

/// The HTML comments on the line at `span` of `note` (R-3.10.38), `in_comment` carried from the
/// line before: a `<!--` inside a code span is its text.
fn hidden_spans(note: &ParsedNote, span: Span, in_comment: &mut bool) -> Vec<Span> {
    let raw = &note.source()[span.start..span.end];
    let code: Vec<(usize, usize)> = note
        .inline_styles
        .iter()
        .filter(|st| {
            st.kind == InlineKind::Code && st.span.start >= span.start && st.span.end <= span.end
        })
        .map(|st| (st.span.start - span.start, st.span.end - span.start))
        .collect();
    comment_spans(raw, &code, in_comment)
        .into_iter()
        .map(|(a, b)| Span::new(span.start + a, span.start + b))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::comment_spans;
    use proptest::prelude::*;

    fn shown(raw: &str, inside: bool) -> (String, bool) {
        shown_with(raw, &[], inside)
    }

    fn shown_with(raw: &str, code: &[(usize, usize)], inside: bool) -> (String, bool) {
        let mut in_comment = inside;
        let hidden = comment_spans(raw, code, &mut in_comment);
        let mut out = String::new();
        let mut pos = 0;
        for (a, b) in hidden {
            out.push_str(&raw[pos..a]);
            pos = b;
        }
        out.push_str(&raw[pos..]);
        (out, in_comment)
    }

    #[test]
    fn r_3_10_38_comments_anywhere_on_a_line_are_left_out() {
        // Regression (review): a comment that didn't start its line showed on the card.
        assert_eq!(shown("x <!-- y --> z", false), ("x  z".to_owned(), false));
        assert_eq!(
            shown("Intro <!-- draft", false),
            ("Intro ".to_owned(), true)
        );
        assert_eq!(shown("secret wording", true), (String::new(), true));
        assert_eq!(
            shown("--> Real text", true),
            (" Real text".to_owned(), false)
        );
        assert_eq!(
            shown("a <!-- b --> c <!-- d --> e", false),
            ("a  c  e".to_owned(), false)
        );
        assert_eq!(
            shown("no comment here", false),
            ("no comment here".to_owned(), false)
        );
        // `<!-->` is an opener whose body starts after it; `-->` before any opener is text.
        assert_eq!(shown("--> stays", false), ("--> stays".to_owned(), false));
    }

    #[test]
    fn r_3_10_38_a_comment_opener_in_a_code_span_is_text() {
        // Regression (review): a `<!--` inside backticks opened a comment.
        let raw = "Write `<!--` here <!-- x --> end";
        assert_eq!(
            shown_with(raw, &[(6, 12)], false),
            ("Write `<!--` here  end".to_owned(), false)
        );
        // Inside a comment a closer always closes, backticks or not.
        assert_eq!(
            shown_with("a `-->` b", &[(2, 7)], true),
            ("` b".to_owned(), false)
        );
    }

    proptest! {
        /// Whatever the line: the hidden ranges are in order, on character boundaries, apart,
        /// and nothing shown holds a whole comment; a line with no `<!--` outside a comment
        /// shows whole.
        #[test]
        fn r_3_10_38_comment_ranges_are_sound(
            raw in "[a-z <!->]{0,40}",
            inside in any::<bool>(),
        ) {
            let mut in_comment = inside;
            let hidden = comment_spans(&raw, &[], &mut in_comment);
            let mut last = 0;
            for &(a, b) in &hidden {
                prop_assert!(a >= last && a < b && b <= raw.len());
                prop_assert!(raw.is_char_boundary(a) && raw.is_char_boundary(b));
                last = b;
            }
            let (out, _) = shown(&raw, inside);
            prop_assert!(!out.contains("<!--"), "{out:?} from {raw:?}");
            if !inside && !raw.contains("<!--") {
                prop_assert!(hidden.is_empty());
            }
        }
    }
}
