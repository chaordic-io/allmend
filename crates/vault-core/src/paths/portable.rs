//! Making a file name from outside the vault portable (R-3.1.1, R-3.1.59): the name an added
//! attachment gets, and its numbered variants when that name is taken.

use unicode_normalization::UnicodeNormalization;

use super::{FORBIDDEN_CHARS, MAX_SEGMENT_BYTES, RESERVED_NAMES, VaultPath};

/// The name used when nothing of the given name is left (assumed 2026-11-27, not confirmed).
pub const FALLBACK_NAME: &str = "attachment";

/// Bytes kept free in a made name for the ` 999…` a taken name gets.
const NUMBER_ROOM: usize = 12;

/// Characters replaced by `-`: those no platform allows (R-3.1.1), the separators, and those a
/// wiki link cannot hold in its target (`#` starts the heading part, `[` and `]` end the link,
/// `^` a block reference, a backtick a code span), so the link to the file always names it.
fn replaced(c: char) -> bool {
    FORBIDDEN_CHARS.contains(&c)
        || matches!(c, '/' | '#' | '[' | ']' | '^' | '`')
        || matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}')
}

/// The longest prefix of `s` of at most `max` bytes, on a character boundary.
fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Splits a name at its last `.` into stem and extension (with the dot); a leading dot is part
/// of the stem (`.env` has no extension).
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// `name` made into one portable path segment (R-3.1.1) that a wiki link can name: only the
/// part after the last `/` or `\` (a browser or OS may pass a path), NFC, the characters
/// [`replaced`] turned into `-`, white space trimmed at both ends and dots at the end (a wiki
/// target is trimmed, and Windows drops trailing dots and spaces), a Windows device name
/// given a `_` (`CON.txt` → `CON_.txt`), cut to leave room for a number below 255 bytes, and
/// [`FALLBACK_NAME`] when nothing is left. The extension is kept where it fits.
#[must_use]
pub fn portable_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let clean: String = last
        .nfc()
        .map(|c| if replaced(c) { '-' } else { c })
        .collect();
    let clean = clean
        .trim_start()
        .trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    let (stem, ext) = split_ext(clean);
    let stem = stem.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    let ext = if ext.len() > 32 { "" } else { ext };
    let budget = MAX_SEGMENT_BYTES - NUMBER_ROOM - ext.len();
    let stem = cut(stem, budget).trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    let stem = if stem.is_empty() { FALLBACK_NAME } else { stem };
    // Windows reads a device name from the part before the first dot (trailing spaces
    // dropped), so the `_` goes right after that part: `CON.tar.gz` → `CON_.tar.gz`.
    let base = stem.split('.').next().unwrap_or(stem).trim_end_matches(' ');
    if RESERVED_NAMES.contains(&base.to_lowercase().as_str()) {
        let rest = &stem[base.len()..];
        format!("{base}_{rest}{ext}")
    } else {
        format!("{stem}{ext}")
    }
}

/// [`portable_file_name`] with every ASCII punctuation character but `-` and `.` also turned
/// into `-`: for a name whose link the parse would read differently (emphasis markers such as
/// `_a_` inside a wiki link, R-3.1.59), so the link still names the file.
#[must_use]
pub fn plain_file_name(name: &str) -> String {
    portable_file_name(name)
        .chars()
        .map(|c| {
            if c.is_ascii_punctuation() && c != '-' && c != '.' {
                '-'
            } else {
                c
            }
        })
        .collect()
}

/// The `n`th name to try for `name` (R-3.1.59): `name` itself for 1, then `stem 2.ext`,
/// `stem 3.ext`, ….
#[must_use]
pub fn numbered(name: &str, n: u32) -> String {
    if n <= 1 {
        return name.to_owned();
    }
    let (stem, ext) = split_ext(name);
    format!("{stem} {n}{ext}")
}

/// The path in `folder` for `name`'s `n`th variant ([`numbered`]).
///
/// # Errors
/// When the result is not a portable path (it always is for a name from
/// [`portable_file_name`]).
pub fn numbered_path(
    folder: &VaultPath,
    name: &str,
    n: u32,
) -> Result<VaultPath, super::PathError> {
    folder.join(&numbered(name, n))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_1_59_names_are_made_portable() {
        // R-3.1.59 (proposal attachments §Q2(a)): the file's own name, made portable.
        for (given, want) in [
            ("receipt.pdf", "receipt.pdf"),
            ("C:\\Users\\me\\scan: 1?.png", "scan- 1-.png"),
            ("/tmp/photo.JPG", "photo.JPG"),
            ("notes #3 [draft].txt", "notes -3 -draft-.txt"),
            ("  spaced .png", "spaced.png"),
            ("trailing. ", "trailing"),
            ("CON.txt", "CON_.txt"),
            ("nul", "nul_"),
            ("CON.tar.gz", "CON_.tar.gz"),
            ("nul.backup.txt", "nul_.backup.txt"),
            ("aux .tar.gz", "aux_ .tar.gz"),
            ("", "attachment"),
            ("...", "attachment"),
            (".env", ".env"),
            ("cafe\u{301}.png", "café.png"),
            ("line\nbreak.png", "line-break.png"),
            ("\u{a0}x\u{2003}.png\u{a0}", "x.png"),
        ] {
            assert_eq!(portable_file_name(given), want, "{given:?}");
        }
        let long = format!("{}.png", "é".repeat(300));
        let made = portable_file_name(&long);
        assert!(made.len() <= MAX_SEGMENT_BYTES - NUMBER_ROOM);
        assert_eq!(made.rsplit_once('.').map(|(_, e)| e), Some("png"));
    }

    #[test]
    fn r_3_1_59_taken_names_get_a_number() {
        assert_eq!(numbered("receipt.pdf", 1), "receipt.pdf");
        assert_eq!(numbered("receipt.pdf", 2), "receipt 2.pdf");
        assert_eq!(numbered("archive.tar.gz", 3), "archive.tar 3.gz");
        assert_eq!(numbered("README", 2), "README 2");
        assert_eq!(numbered(".env", 2), ".env 2");
    }

    #[test]
    fn r_3_1_59_plain_names_keep_letters_digits_dots_and_dashes() {
        assert_eq!(
            plain_file_name("_my_ ~scan~ & co$.png"),
            "-my- -scan- - co-.png"
        );
        assert_eq!(plain_file_name("Ünïcode 1.pdf"), "Ünïcode 1.pdf");
    }

    /// Outside names built to hit the edges: device names with dotted suffixes, long multibyte
    /// stems, long extensions, separators, characters a wiki link cannot hold.
    fn outside_name() -> impl proptest::strategy::Strategy<Value = String> {
        use proptest::prelude::*;
        let part = prop_oneof![
            Just("CON".to_owned()),
            Just("nul".to_owned()),
            Just("Com1".to_owned()),
            Just("LPT9".to_owned()),
            Just("aux ".to_owned()),
            Just(".".to_owned()),
            Just(" ".to_owned()),
            Just("/".to_owned()),
            Just("\\".to_owned()),
            Just("#[]^`".to_owned()),
            Just("e\u{301}".to_owned()),
            Just("\u{a0}".to_owned()),
            "[a-z]{1,40}",
            "[é漢😀]{1,90}",
            "\\PC{0,8}",
            any::<String>(),
        ];
        proptest::collection::vec(part, 0..8).prop_map(|parts| parts.concat())
    }

    proptest::proptest! {
        /// R-3.1.1, R-3.1.59: every made name, and every numbered variant of it, is one
        /// portable path segment of at most 255 bytes.
        #[test]
        fn r_3_1_59_made_names_are_always_portable(name in outside_name(), n in 1u32..=10_000) {
            for made in [portable_file_name(&name), plain_file_name(&name)] {
                let variant = numbered(&made, n);
                proptest::prop_assert!(variant.len() <= MAX_SEGMENT_BYTES, "{variant:?}");
                proptest::prop_assert!(
                    VaultPath::new(&variant).is_ok(),
                    "{name:?} -> {variant:?}: {:?}",
                    VaultPath::new(&variant)
                );
                let folder = VaultPath::new("attachments").unwrap();
                proptest::prop_assert!(numbered_path(&folder, &made, n).is_ok());
            }
        }
    }
}
