// SPDX-License-Identifier: AGPL-3.0-or-later
//! Portable vault paths: validation, NFC normalisation, `/` separators.
//!
//! A [`VaultPath`] is a path relative to the vault root that works on Linux, macOS, Windows and
//! mobile (`docs/SPEC.md` R-3.1.1 to R-3.1.3, narrative in `docs/spec/01-vault-format.md`
//! "Portable paths"). It can only be built through validation, so holding one is proof that the
//! path is portable. Case-insensitive collisions are a property of a *set* of paths and are
//! checked with [`find_case_collisions`].

mod portable;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use unicode_normalization::{IsNormalized, UnicodeNormalization};

pub use portable::{FALLBACK_NAME, numbered, numbered_path, plain_file_name, portable_file_name};

/// A vault's own folder at the vault's root (settings, templates, and `local/`), R-3.3.1.
pub const VAULT_DIR: &str = vault_dir!();

/// The characters no path segment may contain (R-3.1.1).
pub const FORBIDDEN_CHARS: [char; 8] = ['\\', ':', '*', '?', '"', '<', '>', '|'];

/// The longest a single segment may be, in UTF-8 bytes (R-3.1.1).
pub const MAX_SEGMENT_BYTES: usize = 255;

/// Windows device names that are reserved with or without an extension (R-3.1.1).
pub(crate) const RESERVED_NAMES: [&str; 28] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "com¹", "com²", "com³", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8",
    "lpt9", "lpt¹", "lpt²", "lpt³",
];

/// Why a path is not a valid portable vault path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// The path is empty.
    #[error("the path is empty")]
    Empty,
    /// The path starts with `/` (or a drive letter, which `:` already excludes).
    #[error("the path `{0}` is absolute; vault paths are relative to the vault root")]
    Absolute(String),
    /// A segment is empty (`a//b`, or a trailing `/`).
    #[error("the path `{0}` has an empty segment")]
    EmptySegment(String),
    /// A segment is `.` or `..`.
    #[error("the path `{0}` has a `.` or `..` segment")]
    DotSegment(String),
    /// A segment contains a character that is not allowed on every platform.
    #[error("the path `{path}` contains the character {ch:?}, which is not portable")]
    ForbiddenChar {
        /// The offending path.
        path: String,
        /// The offending character.
        ch: char,
    },
    /// A segment contains a control character (U+0000 to U+001F or U+007F).
    #[error("the path `{0}` contains a control character")]
    ControlChar(String),
    /// A segment ends with a dot or a space, which Windows strips.
    #[error("the segment `{0}` ends with a dot or a space")]
    TrailingDotOrSpace(String),
    /// A segment is a Windows reserved device name, with or without an extension.
    #[error("the segment `{0}` is a reserved name on Windows")]
    ReservedName(String),
    /// A segment is longer than [`MAX_SEGMENT_BYTES`].
    #[error("the segment `{0}` is longer than 255 bytes")]
    SegmentTooLong(String),
    /// Every numbered copy name for the path was taken, or could not be checked
    /// ([`crate::merge::tagged_copy_path`]).
    #[error("no free name for a copy of `{0}`")]
    NoFreeName(String),
}

/// A validated, NFC-normalised, `/`-separated path relative to the vault root.
///
/// Serialised as a plain JSON string (`"projects/Website relaunch.md"`); deserialising
/// validates it again. Ordering is byte order of the normalised string, which is the
/// "path order" used by duplicate-id repair (R-3.1.30).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VaultPath(String);

impl VaultPath {
    /// Normalises `path` to NFC and validates it (R-3.1.1, R-3.1.2).
    ///
    /// # Errors
    /// Returns the first rule the path breaks.
    pub fn new(path: &str) -> Result<Self, PathError> {
        // A path already in NFC, nearly every one, is taken as it is: the quick check answers
        // `Yes` only for NFC text, and recomposing every path cost tens of milliseconds where
        // thousands are read at once (a list of tasks across vaults, a refresh; R-3.6.154).
        let normalised: String =
            if unicode_normalization::is_nfc_quick(path.chars()) == IsNormalized::Yes {
                path.to_owned()
            } else {
                path.nfc().collect()
            };
        validate(&normalised)?;
        Ok(Self(normalised))
    }

    /// The path as a string, with `/` separators.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The segments, from the root.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    /// The last segment (`Website relaunch.md`).
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// The last segment without its final extension (`Website relaunch`). A leading dot
    /// (`.hidden`) is not an extension.
    #[must_use]
    pub fn file_stem(&self) -> &str {
        let name = self.file_name();
        match name.rfind('.') {
            Some(i) if i > 0 => &name[..i],
            _ => name,
        }
    }

    /// The final extension without the dot, if any (`md`).
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        let name = self.file_name();
        match name.rfind('.') {
            Some(i) if i > 0 => Some(&name[i + 1..]),
            _ => None,
        }
    }

    /// Whether this is a note: its extension is `md`, in any letter case.
    #[must_use]
    pub fn is_markdown(&self) -> bool {
        self.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"))
    }

    /// The containing folder, or `None` for a file in the vault root.
    #[must_use]
    pub fn parent(&self) -> Option<VaultPath> {
        self.0.rfind('/').map(|i| VaultPath(self.0[..i].to_owned()))
    }

    /// Appends a relative path (`a` joined with `b/c.md` is `a/b/c.md`).
    ///
    /// # Errors
    /// Returns an error if `rest` is not a valid vault path itself.
    pub fn join(&self, rest: &str) -> Result<VaultPath, PathError> {
        VaultPath::new(&format!("{}/{rest}", self.0))
    }

    /// The key two paths collide on when they differ only in letter case (R-3.1.3).
    #[must_use]
    pub fn case_key(&self) -> String {
        self.0.to_lowercase().nfc().collect()
    }
}

impl fmt::Display for VaultPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for VaultPath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

// Ordered, compared and hashed as its string, so a map keyed by paths can be searched by text
// (a range of names starting alike).
impl std::borrow::Borrow<str> for VaultPath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl std::str::FromStr for VaultPath {
    type Err = PathError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        VaultPath::new(s)
    }
}

impl Serialize for VaultPath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for VaultPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        VaultPath::new(&s).map_err(serde::de::Error::custom)
    }
}

fn validate(path: &str) -> Result<(), PathError> {
    if path.is_empty() {
        return Err(PathError::Empty);
    }
    if path.starts_with('/') {
        return Err(PathError::Absolute(path.to_owned()));
    }
    for segment in path.split('/') {
        validate_segment(path, segment)?;
    }
    Ok(())
}

fn validate_segment(path: &str, segment: &str) -> Result<(), PathError> {
    if segment.is_empty() {
        return Err(PathError::EmptySegment(path.to_owned()));
    }
    if segment == "." || segment == ".." {
        return Err(PathError::DotSegment(path.to_owned()));
    }
    if let Some(ch) = segment.chars().find(|c| FORBIDDEN_CHARS.contains(c)) {
        return Err(PathError::ForbiddenChar {
            path: path.to_owned(),
            ch,
        });
    }
    if segment
        .chars()
        .any(|c| matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'))
    {
        return Err(PathError::ControlChar(path.to_owned()));
    }
    if segment.ends_with('.') || segment.ends_with(' ') {
        return Err(PathError::TrailingDotOrSpace(segment.to_owned()));
    }
    if segment.len() > MAX_SEGMENT_BYTES {
        return Err(PathError::SegmentTooLong(segment.to_owned()));
    }
    // Windows ignores everything from the first dot, and trailing spaces before it.
    let base = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .trim_end_matches(' ');
    let base = base.to_lowercase();
    if RESERVED_NAMES.contains(&base.as_str()) {
        return Err(PathError::ReservedName(segment.to_owned()));
    }
    Ok(())
}

/// `s` without a final `.md` in any letter case (R-3.1.3), as a note's name is written without
/// it; `s` itself when it does not end so.
#[must_use]
pub fn without_md(s: &str) -> &str {
    s.len()
        .checked_sub(3)
        .filter(|&i| {
            s.get(i..)
                .is_some_and(|end| end.eq_ignore_ascii_case(".md"))
        })
        .map_or(s, |i| &s[..i])
}

/// Whether `path` is under `.allmend/` (the vault's own settings and local state, R-3.3.1), letter
/// case ignored as a case-insensitive filesystem does: never an attachment (R-3.1.59).
#[must_use]
pub fn is_vault_dir(path: &VaultPath) -> bool {
    path.segments()
        .next()
        .is_some_and(|first| first.to_lowercase() == VAULT_DIR)
        && path.as_str().contains('/')
}

/// Whether `path` is an attachment (R-3.1.59): a file that is not a note and not under
/// `.allmend/`. The one rule for what links resolve to as a file and what lint, rename and the
/// app treat as an attachment.
#[must_use]
pub fn is_attachment(path: &VaultPath) -> bool {
    !path.is_markdown() && !is_vault_dir(path)
}

/// Groups of paths that differ only in letter case (R-3.1.3).
///
/// Each group has at least two members, in path order; groups are ordered by their first
/// member. Paths that are equal are not a collision.
#[must_use]
pub fn find_case_collisions<'a, I>(paths: I) -> Vec<Vec<VaultPath>>
where
    I: IntoIterator<Item = &'a VaultPath>,
{
    let mut by_key: BTreeMap<String, Vec<VaultPath>> = BTreeMap::new();
    for path in paths {
        let group = by_key.entry(path.case_key()).or_default();
        if !group.contains(path) {
            group.push(path.clone());
        }
    }
    let mut groups: Vec<Vec<VaultPath>> = by_key
        .into_values()
        .filter(|g| g.len() > 1)
        .map(|mut g| {
            g.sort();
            g
        })
        .collect();
    groups.sort();
    groups
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn ok(p: &str) -> VaultPath {
        VaultPath::new(p).unwrap()
    }

    #[test]
    fn r_3_1_1_accepts_ordinary_paths() {
        // R-3.1.1
        for p in [
            "Inbox.md",
            "daily/2026-11-25.md",
            "projects/Website relaunch.md",
            ".allmend/config.toml",
            "Zürich/Notizen.md",
            "a/b/c/d.md",
            "conference.md",
            "nul-thing.md",
            "com10.md",
        ] {
            assert!(VaultPath::new(p).is_ok(), "{p}");
        }
    }

    #[test]
    fn r_3_1_1_rejects_unportable_paths() {
        // R-3.1.1
        type Check = fn(&PathError) -> bool;
        let cases: &[(&str, Check)] = &[
            ("", |e| matches!(e, PathError::Empty)),
            ("/abs.md", |e| matches!(e, PathError::Absolute(_))),
            ("a//b.md", |e| matches!(e, PathError::EmptySegment(_))),
            ("a/", |e| matches!(e, PathError::EmptySegment(_))),
            ("../x.md", |e| matches!(e, PathError::DotSegment(_))),
            ("a/./b.md", |e| matches!(e, PathError::DotSegment(_))),
            ("a\\b.md", |e| {
                matches!(e, PathError::ForbiddenChar { ch: '\\', .. })
            }),
            ("c:/x.md", |e| {
                matches!(e, PathError::ForbiddenChar { ch: ':', .. })
            }),
            ("what?.md", |e| matches!(e, PathError::ForbiddenChar { .. })),
            ("a*b", |e| matches!(e, PathError::ForbiddenChar { .. })),
            ("\"q\".md", |e| matches!(e, PathError::ForbiddenChar { .. })),
            ("<x>.md", |e| matches!(e, PathError::ForbiddenChar { .. })),
            ("a|b.md", |e| matches!(e, PathError::ForbiddenChar { .. })),
            ("tab\there.md", |e| matches!(e, PathError::ControlChar(_))),
            ("del\u{7f}.md", |e| matches!(e, PathError::ControlChar(_))),
            ("dot./x.md", |e| {
                matches!(e, PathError::TrailingDotOrSpace(_))
            }),
            ("space /x.md", |e| {
                matches!(e, PathError::TrailingDotOrSpace(_))
            }),
            ("x.md ", |e| matches!(e, PathError::TrailingDotOrSpace(_))),
            ("CON", |e| matches!(e, PathError::ReservedName(_))),
            ("con.md", |e| matches!(e, PathError::ReservedName(_))),
            ("dir/Nul.tar.gz", |e| {
                matches!(e, PathError::ReservedName(_))
            }),
            ("LPT9.txt", |e| matches!(e, PathError::ReservedName(_))),
            ("com¹.md", |e| matches!(e, PathError::ReservedName(_))),
            ("aux .md", |e| matches!(e, PathError::ReservedName(_))),
        ];
        for (p, check) in cases {
            let err = VaultPath::new(p).unwrap_err();
            assert!(check(&err), "{p}: {err:?}");
            assert_ne!(err.to_string(), "");
        }
        let long = "a".repeat(256);
        assert!(matches!(
            VaultPath::new(&long),
            Err(PathError::SegmentTooLong(_))
        ));
        assert!(VaultPath::new(&"a".repeat(255)).is_ok());
        // R-3.1.1 names U+0000–U+001F and U+007F only; C1 controls are allowed.
        assert!(VaultPath::new("next\u{85}line.md").is_ok());
    }

    #[test]
    fn r_3_1_2_normalises_to_nfc() {
        // R-3.1.2
        // "é" as e + combining acute (NFD) becomes the precomposed form.
        let nfd = "caf\u{0065}\u{0301}.md";
        let p = ok(nfd);
        assert_eq!(p.as_str(), "caf\u{00e9}.md");
        assert_eq!(p, ok("café.md"));
    }

    #[test]
    fn r_3_1_3_finds_case_collisions() {
        // R-3.1.3
        let paths = [
            ok("Notes/Plan.md"),
            ok("notes/plan.md"),
            ok("Other.md"),
            ok("NOTES/PLAN.md"),
            ok("Other.md"),
            ok("Ärger.md"),
            ok("ärger.md"),
        ];
        let groups = find_case_collisions(&paths);
        assert_eq!(
            groups,
            vec![
                vec![
                    ok("NOTES/PLAN.md"),
                    ok("Notes/Plan.md"),
                    ok("notes/plan.md")
                ],
                vec![ok("Ärger.md"), ok("ärger.md")],
            ]
        );
        assert_eq!(
            find_case_collisions(&[ok("a.md"), ok("b.md")]),
            Vec::<Vec<VaultPath>>::new()
        );
    }

    #[test]
    fn r_3_1_59_vault_dir_paths() {
        assert!(is_vault_dir(&ok(".allmend/config.toml")));
        assert!(is_vault_dir(&ok(".Allmend/x/y.png")));
        assert!(!is_vault_dir(&ok(".allmend")));
        assert!(!is_vault_dir(&ok("a/.allmend/x")));
        assert!(!is_vault_dir(&ok(".vaults/x")));
    }

    #[test]
    fn r_3_1_59_attachments_are_files_that_are_not_notes_or_vault_settings() {
        assert!(is_attachment(&ok("attachments/scan.png")));
        assert!(is_attachment(&ok("a/.allmend/x.png")));
        assert!(is_attachment(&ok(".allmend")));
        assert!(!is_attachment(&ok("notes/Plan.MD")));
        assert!(!is_attachment(&ok(".allmend/config.toml")));
        assert!(!is_attachment(&ok(".Allmend/x/y.png")));
    }

    #[test]
    fn accessors() {
        let p = ok("projects/web/Plan.v2.MD");
        assert_eq!(p.file_name(), "Plan.v2.MD");
        assert_eq!(p.file_stem(), "Plan.v2");
        assert_eq!(p.extension(), Some("MD"));
        assert!(p.is_markdown());
        assert_eq!(p.parent(), Some(ok("projects/web")));
        assert_eq!(
            p.segments().collect::<Vec<_>>(),
            ["projects", "web", "Plan.v2.MD"]
        );
        assert_eq!(ok("x.md").parent(), None);
        let hidden = ok(".hidden");
        assert_eq!(hidden.file_stem(), ".hidden");
        assert_eq!(hidden.extension(), None);
        assert!(!hidden.is_markdown());
        assert_eq!(ok("a").join("b/c.md").unwrap(), ok("a/b/c.md"));
        assert!(ok("a").join("../c.md").is_err());
        assert_eq!(p.to_string(), "projects/web/Plan.v2.MD");
        assert_eq!(p.as_ref(), "projects/web/Plan.v2.MD");
        assert_eq!("x.md".parse::<VaultPath>().unwrap(), ok("x.md"));
    }

    #[test]
    fn serde_is_a_validated_string() {
        let p = ok("a/b.md");
        assert_eq!(serde_json::to_string(&p).unwrap(), "\"a/b.md\"");
        let back: VaultPath = serde_json::from_str("\"a/b.md\"").unwrap();
        assert_eq!(back, p);
        assert!(serde_json::from_str::<VaultPath>("\"../x\"").is_err());
    }

    use proptest::strategy::Strategy as _;

    proptest::proptest! {
        #[test]
        fn r_3_1_2_a_path_is_its_nfc_whether_or_not_the_quick_check_settles_it(
            parts in proptest::collection::vec(
                proptest::prop_oneof![
                    "[a-zA-Z0-9 ._-]{1,4}",
                    // Combining marks, precomposed letters, Hangul jamo and characters whose
                    // quick check answers Maybe or No.
                    proptest::sample::select(vec![
                        "e\u{0301}", "\u{00e9}", "\u{1100}\u{1161}", "\u{ac00}", "\u{0344}",
                        "\u{212b}", "A\u{030a}", "\u{0958}", "\u{2126}", "\u{0300}", "ü",
                    ])
                    .prop_map(str::to_owned),
                ],
                1..8,
            ),
        ) {
            // R-3.1.2, with the quick check's fast path (2026-12-09): the same path as
            // normalising every character.
            let text = parts.concat();
            let full: String = text.nfc().collect();
            let fast = VaultPath::new(&text).map(|p| p.as_str().to_owned());
            let slow = validate(&full).map(|()| full.clone());
            proptest::prop_assert_eq!(fast, slow);
        }

        #[test]
        fn r_3_1_3_without_md_strips_md_in_any_case_and_nothing_else(
            stem in "\\PC{0,12}",
            ext in "[mM][dD]",
            other in "\\PC{0,3}",
        ) {
            // R-3.1.3: `.md`, `.MD`, `.Md` and `.mD` name a note alike; a name not ending so,
            // multi-byte characters included, comes back whole and never panics.
            let named = format!("{stem}.{ext}");
            proptest::prop_assert_eq!(without_md(&named), stem.as_str());
            let kept = without_md(&other);
            proptest::prop_assert!(other.starts_with(kept));
            proptest::prop_assert!(kept == other || other.len() - kept.len() == 3);
        }
    }
}
