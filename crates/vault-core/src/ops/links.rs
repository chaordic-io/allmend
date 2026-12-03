// SPDX-License-Identifier: AGPL-3.0-or-later
//! Relative markdown paths (R-3.1.49, R-3.1.50).

use crate::paths::VaultPath;

/// The vault path a relative markdown destination points at from `folder` (`None` for the
/// vault root): `.` and `..` are resolved, a leading `/` means the vault root. `None` if it
/// climbs above the root or is empty.
#[must_use]
pub fn resolve_relative(folder: Option<&VaultPath>, dest: &str) -> Option<String> {
    let (mut parts, rest): (Vec<&str>, &str) = match dest.strip_prefix('/') {
        Some(rest) => (Vec::new(), rest),
        None => (
            folder.map_or_else(Vec::new, |f| f.segments().collect()),
            dest,
        ),
    };
    for seg in rest.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The relative path from `folder` (`None` for the root) to `to`, with `/` separators
/// (`a/b` to `a/c/d.md` is `../c/d.md`).
#[must_use]
pub fn relative_path(folder: Option<&VaultPath>, to: &str) -> String {
    let from: Vec<&str> = folder.map_or_else(Vec::new, |f| f.segments().collect());
    let to: Vec<&str> = to.split('/').collect();
    let common = from
        .iter()
        .zip(&to)
        .take_while(|(a, b)| a == b)
        .count()
        .min(to.len().saturating_sub(1));
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend(&to[common..]);
    parts.join("/")
}

/// Percent-encodes the characters that would break a markdown destination.
pub(crate) fn encode_dest(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn p(s: &str) -> VaultPath {
        VaultPath::new(s).unwrap()
    }

    #[test]
    fn r_3_1_49_relative_destinations() {
        // R-3.1.49
        assert_eq!(
            resolve_relative(Some(&p("a/b")), "c.md").as_deref(),
            Some("a/b/c.md")
        );
        assert_eq!(
            resolve_relative(Some(&p("a/b")), "../c.md").as_deref(),
            Some("a/c.md")
        );
        assert_eq!(
            resolve_relative(Some(&p("a/b")), "./x/../c.md").as_deref(),
            Some("a/b/c.md")
        );
        assert_eq!(
            resolve_relative(Some(&p("a")), "/root.md").as_deref(),
            Some("root.md")
        );
        assert_eq!(resolve_relative(None, "c.md").as_deref(), Some("c.md"));
        assert_eq!(resolve_relative(None, "../c.md"), None);
        assert_eq!(resolve_relative(None, ""), None);
    }

    #[test]
    fn r_3_1_50_relative_paths_and_encoding() {
        // R-3.1.50
        assert_eq!(relative_path(Some(&p("a/b")), "a/c/d.md"), "../c/d.md");
        assert_eq!(relative_path(Some(&p("a")), "a/d.md"), "d.md");
        assert_eq!(relative_path(None, "a/d.md"), "a/d.md");
        assert_eq!(relative_path(Some(&p("a/b")), "x.md"), "../../x.md");
        assert_eq!(relative_path(Some(&p("a")), "a"), "../a");
        for (folder, to) in [("a/b", "a/c/d.md"), ("x", "x/y/z.md"), ("q/r/s", "t.md")] {
            let rel = relative_path(Some(&p(folder)), to);
            assert_eq!(
                resolve_relative(Some(&p(folder)), &rel).as_deref(),
                Some(to)
            );
        }
        assert_eq!(
            encode_dest("My Note (1)<>#%.md"),
            "My%20Note%20%281%29%3C%3E%23%25.md"
        );
    }
}
