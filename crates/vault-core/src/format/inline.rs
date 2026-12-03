// SPDX-License-Identifier: AGPL-3.0-or-later
//! Wiki links and tags inside text (R-3.1.21, R-3.1.23).

use crate::model::{Link, LinkKind, LinkSyntax, Span, Tag, TagOccurrence, tag};

/// Whether the character before byte `i` lets a `#` start a tag: none, or whitespace.
fn tag_may_start(source: &str, i: usize) -> bool {
    source[..i]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace)
}

/// Where the `]]` closing a wiki link whose text starts at `open` is (R-3.1.23): the first `[`,
/// `]` or line break after `open` must start that `]]`, else it is no link. Stops at the first
/// bracket, so scanning a run of `[[` costs linear time, not quadratic. Shared with the task-line
/// token scanner (R-3.1.14), so both agree on what a wiki link is.
pub(crate) fn wiki_link_close(source: &str, open: usize, end: usize) -> Option<usize> {
    let b = source.as_bytes();
    let k = b[open..end]
        .iter()
        .position(|c| matches!(c, b'[' | b']' | b'\n' | b'\r'))?
        + open;
    (b[k] == b']' && b.get(k + 1) == Some(&b']') && k + 1 < end).then_some(k)
}

/// A wiki link starting at `i` (`[[` or `![[`), with the byte after it.
fn wiki_link_at(source: &str, i: usize, region_end: usize) -> Option<(Link, usize)> {
    let embed = source[i..].starts_with("![[");
    let open = if embed { i + 3 } else { i + 2 };
    let close = wiki_link_close(source, open, region_end)?;
    let inner = &source[open..close];
    let end = close + 2;
    let span = Span::new(i, end);
    // The first `|` ends the target; the rest, trimmed, is the link's text (R-3.1.23): what a
    // link shows (`[[Note|see this]]`), an embed's alt text (`![[x.png|a map]]`).
    let (inner, text, text_span) = match inner.split_once('|') {
        Some((main, rest)) => {
            let trimmed = rest.trim();
            let start = open + main.len() + 1 + (rest.len() - rest.trim_start().len());
            if trimmed.is_empty() {
                (main, None, None)
            } else {
                (
                    main,
                    Some(trimmed.to_owned()),
                    Some(Span::new(start, start + trimmed.len())),
                )
            }
        }
        None => (inner, None, None),
    };
    let (kind, target, heading) = if let Some(id) = inner.strip_prefix('@').filter(|_| !embed) {
        (LinkKind::Task, id.trim().to_owned(), None)
    } else {
        let (note, heading) = match inner.split_once('#') {
            Some((n, h)) => (n, Some(h.trim().to_owned())),
            None => (inner, None),
        };
        let kind = match (embed, &heading) {
            (true, _) => LinkKind::Embed,
            (false, Some(_)) => LinkKind::Heading,
            (false, None) => LinkKind::Note,
        };
        (kind, note.trim().to_owned(), heading)
    };
    if target.is_empty() && heading.as_deref().is_none_or(str::is_empty) {
        return None;
    }
    let link = Link {
        kind,
        syntax: LinkSyntax::Wiki,
        target,
        heading,
        text,
        text_span,
        span,
        image: false,
    };
    Some((link, end))
}

/// A tag starting at `i` (a `#`), with the byte after it.
fn tag_at(source: &str, i: usize, region_end: usize) -> Option<(TagOccurrence, usize)> {
    let rest = &source[i + 1..region_end];
    let len: usize = rest
        .chars()
        .take_while(|&c| tag::is_tag_char(c) || c == '/')
        .map(char::len_utf8)
        .sum();
    let mut name = &rest[..len];
    if let Some(k) = name.find("//") {
        name = &name[..k];
    }
    let name = name.trim_end_matches('/');
    let tag = Tag::new(name).ok()?;
    let end = i + 1 + name.len();
    Some((
        TagOccurrence {
            tag,
            span: Span::new(i, end),
        },
        end,
    ))
}

/// Scans `region` of `source` for wiki links and tags, appending them in order. A backslash
/// escapes the next character; tags are not looked for inside wiki links.
pub(crate) fn scan(
    source: &str,
    region: Span,
    links: &mut Vec<Link>,
    tags: &mut Vec<TagOccurrence>,
) {
    let b = source.as_bytes();
    let mut i = region.start;
    while i < region.end {
        let escaped = i > 0 && b[i - 1] == b'\\';
        match b[i] {
            b'[' | b'!'
                if !escaped
                    && (source[i..region.end].starts_with("[[")
                        || source[i..region.end].starts_with("![[")) =>
            {
                if let Some((link, end)) = wiki_link_at(source, i, region.end) {
                    links.push(link);
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'#' if !escaped && tag_may_start(source, i) => {
                if let Some((tag, end)) = tag_at(source, i, region.end) {
                    tags.push(tag);
                    i = end;
                } else {
                    i += 1;
                }
            }
            _ => i += source[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn run(s: &str) -> (Vec<Link>, Vec<TagOccurrence>) {
        let mut links = Vec::new();
        let mut tags = Vec::new();
        scan(s, Span::new(0, s.len()), &mut links, &mut tags);
        (links, tags)
    }

    #[test]
    fn r_3_1_23_wiki_link_kinds() {
        // R-3.1.23
        let (links, _) = run(
            "[[Note title]] [[path/to/note]] [[Note#Heading]] [[@t-8f2k]] ![[image.png]] [[#Local]] ![[Doc#Part]] [[ spaced ]]",
        );
        let got: Vec<_> = links
            .iter()
            .map(|l| (l.kind, l.target.as_str(), l.heading.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                (LinkKind::Note, "Note title", None),
                (LinkKind::Note, "path/to/note", None),
                (LinkKind::Heading, "Note", Some("Heading")),
                (LinkKind::Task, "t-8f2k", None),
                (LinkKind::Embed, "image.png", None),
                (LinkKind::Heading, "", Some("Local")),
                (LinkKind::Embed, "Doc", Some("Part")),
                (LinkKind::Note, "spaced", None),
            ]
        );
        assert_eq!(links[0].span, Span::new(0, 14));
        assert!(links.iter().all(|l| l.syntax == LinkSyntax::Wiki));
    }

    #[test]
    fn r_3_1_23_a_link_text_follows_a_bar() {
        // R-3.1.23 (decision 2026-11-27, "All recommendations."): in every wiki link the first
        // `|` ends the target and the rest, trimmed, is the link's text; an embed's text is its
        // alt text, and `|300` is alt text, never a width.
        let src = "![[x.png|a map]] ![[Doc#Part| p ]] ![[y.png|]] ![[a|b|c]] [[Note|see this]] \
                   [[Note#Plan|the plan]] [[@t-8f2k|that task]] [[#Local|here]] ![[x.png|300]]";
        let (links, _) = run(src);
        let got: Vec<_> = links
            .iter()
            .map(|l| {
                (
                    l.kind,
                    l.target.as_str(),
                    l.heading.as_deref(),
                    l.text.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (LinkKind::Embed, "x.png", None, Some("a map")),
                (LinkKind::Embed, "Doc", Some("Part"), Some("p")),
                (LinkKind::Embed, "y.png", None, None),
                (LinkKind::Embed, "a", None, Some("b|c")),
                (LinkKind::Note, "Note", None, Some("see this")),
                (LinkKind::Heading, "Note", Some("Plan"), Some("the plan")),
                (LinkKind::Task, "t-8f2k", None, Some("that task")),
                (LinkKind::Heading, "", Some("Local"), Some("here")),
                (LinkKind::Embed, "x.png", None, Some("300")),
            ]
        );
        // The text's span is the trimmed text in the source; none without text.
        for l in &links {
            match (&l.text, l.text_span) {
                (Some(t), Some(span)) => assert_eq!(&src[span.range()], t),
                (None, None) => {}
                other => panic!("text and its span disagree: {other:?}"),
            }
        }
        // `[[|text]]` and `![[|alt]]` have no target: no link.
        assert_eq!(run("[[|text]] ![[|alt]]").0, []);
    }

    #[test]
    fn r_3_1_23_what_is_not_a_wiki_link() {
        // R-3.1.23
        for s in [
            "[[]]", "[[ ]]", "[[#]]", "[[a", "[[a]b]]", "\\[[a]]", "[[a\nb]]", "[a]]", "[[a[b]]",
        ] {
            assert!(run(s).0.is_empty(), "{s:?}");
        }
    }

    #[test]
    fn r_3_1_21_tags() {
        // R-3.1.21
        let (_, tags) = run(
            "#work and #work/client, (#no) x#no #2026 #v2 #a//b #c/ #für #-_ \\#esc [[N#h]] #end",
        );
        let got: Vec<_> = tags.iter().map(|t| t.tag.as_str()).collect();
        assert_eq!(got, ["work", "work/client", "v2", "a", "c", "für", "end"]);
        assert_eq!(tags[0].span, Span::new(0, 5));
    }
}
