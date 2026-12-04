// SPDX-License-Identifier: AGPL-3.0-or-later
//! git's index file, read for one question: which paths it lists under a folder (R-3.3.122).
//! Read from the file itself as gitformat-index(5) lays it out (versions 2, 3 and 4, SHA-1 and
//! SHA-256 object ids), so the answer needs no `git` program and nothing is run (decision
//! 2026-12-04-whether-git-tracks-allmend-local-is-read-from-git-s-index-fi).

/// Why the index can't answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexError {
    /// No index file this reader knows: another signature or version, or cut short.
    Malformed,
    /// A split index (`core.splitIndex`): most of its entries are in a shared index file, which
    /// this file only amends, so it alone can't say.
    Split,
}

/// The fixed part of an entry before its object id: ctime, mtime, dev, ino, mode, uid, gid and
/// size, four bytes each but the times, which are eight.
const STAT_LEN: usize = 40;
/// An entry's flags: the extended flag, which version 3 and later follow with two more bytes.
const EXTENDED: u16 = 0x4000;

fn u32_at(b: &[u8], at: usize) -> Result<u32, IndexError> {
    b.get(at..at + 4)
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map(u32::from_be_bytes)
        .ok_or(IndexError::Malformed)
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, IndexError> {
    b.get(at..at + 2)
        .and_then(|s| <[u8; 2]>::try_from(s).ok())
        .map(u16::from_be_bytes)
        .ok_or(IndexError::Malformed)
}

fn to_usize(n: u32) -> Result<usize, IndexError> {
    usize::try_from(n).map_err(|_| IndexError::Malformed)
}

/// The length of the NUL-ended name at `at`, without the NUL.
fn name_len(b: &[u8], at: usize) -> Result<usize, IndexError> {
    b.get(at..)
        .and_then(|rest| rest.iter().position(|&c| c == 0))
        .ok_or(IndexError::Malformed)
}

/// Version 4's prefix length, git's offset varint (`decode_varint` in git's `varint.c`): seven
/// bits a byte, most significant first, each continuation adding one. With the bytes it took.
fn varint(b: &[u8], at: usize) -> Result<(usize, usize), IndexError> {
    let mut used = 0;
    let mut next = || {
        let c = *b.get(at + used).ok_or(IndexError::Malformed)?;
        used += 1;
        Ok::<u8, IndexError>(c)
    };
    let mut c = next()?;
    let mut value = usize::from(c & 0x7f);
    while c & 0x80 != 0 {
        c = next()?;
        value = value
            .checked_add(1)
            .and_then(|v| v.checked_mul(128))
            .and_then(|v| v.checked_add(usize::from(c & 0x7f)))
            .ok_or(IndexError::Malformed)?;
    }
    Ok((value, used))
}

/// How many paths the index `bytes` lists under `prefix` (a folder of the work tree, `/` between
/// its names and at its end), each counted once whatever its merge stages. `id_len` is the
/// repository's object id length: 20 (SHA-1) or 32 (SHA-256).
///
/// # Errors
/// [`IndexError::Malformed`] for bytes that are no index of version 2 to 4 (also when cut
/// short); [`IndexError::Split`] for a split index.
pub fn count_under(bytes: &[u8], id_len: usize, prefix: &[u8]) -> Result<usize, IndexError> {
    if bytes.get(..4) != Some(b"DIRC".as_slice()) {
        return Err(IndexError::Malformed);
    }
    let version = u32_at(bytes, 4)?;
    if !(2..=4).contains(&version) {
        return Err(IndexError::Malformed);
    }
    let entries = to_usize(u32_at(bytes, 8)?)?;
    let mut at = 12;
    let mut path: Vec<u8> = Vec::new();
    let mut counted: Option<Vec<u8>> = None;
    let mut found = 0;
    for _ in 0..entries {
        let start = at;
        let flags_at = start + STAT_LEN + id_len;
        let flags = u16_at(bytes, flags_at)?;
        let mut name_at = flags_at + 2;
        if flags & EXTENDED != 0 {
            if version < 3 {
                return Err(IndexError::Malformed);
            }
            u16_at(bytes, name_at)?;
            name_at += 2;
        }
        if version == 4 {
            // The name is the previous one less its last `strip` bytes, then the bytes here.
            let (strip, used) = varint(bytes, name_at)?;
            name_at += used;
            let len = name_len(bytes, name_at)?;
            let keep = path.len().checked_sub(strip).ok_or(IndexError::Malformed)?;
            path.truncate(keep);
            path.extend_from_slice(&bytes[name_at..name_at + len]);
            at = name_at + len + 1;
        } else {
            let len = name_len(bytes, name_at)?;
            path.clear();
            path.extend_from_slice(&bytes[name_at..name_at + len]);
            // One to eight NULs pad the entry to a multiple of eight bytes.
            at = start + ((name_at - start + len + 8) & !7);
        }
        if at > bytes.len() {
            return Err(IndexError::Malformed);
        }
        // Entries come sorted by name, then stage: a name's stages are next to each other.
        if path.starts_with(prefix) && counted.as_deref() != Some(path.as_slice()) {
            found += 1;
            counted = Some(path.clone());
        }
    }
    // The extensions, each a signature and a length, up to the checksum at the end.
    let end = bytes.len().saturating_sub(id_len);
    while at + 8 <= end {
        if &bytes[at..at + 4] == b"link" {
            return Err(IndexError::Split);
        }
        let len = to_usize(u32_at(bytes, at + 4)?)?;
        at = at
            .checked_add(8)
            .and_then(|a| a.checked_add(len))
            .ok_or(IndexError::Malformed)?;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

    use proptest::prelude::*;

    use super::*;

    /// One entry as git writes it.
    struct Entry<'a> {
        name: &'a [u8],
        stage: u16,
        extended: bool,
    }

    fn entry(name: &str) -> Entry<'_> {
        Entry {
            name: name.as_bytes(),
            stage: 0,
            extended: false,
        }
    }

    /// An index of `version` with `entries` (sorted by the caller), then `extensions`, then a
    /// checksum of zeros, as git lays it out (gitformat-index(5)).
    fn index(
        version: u32,
        id_len: usize,
        entries: &[Entry<'_>],
        extensions: &[(&[u8; 4], &[u8])],
    ) -> Vec<u8> {
        let mut out = b"DIRC".to_vec();
        out.extend_from_slice(&version.to_be_bytes());
        out.extend_from_slice(&u32::try_from(entries.len()).unwrap().to_be_bytes());
        let mut previous: &[u8] = &[];
        for e in entries {
            let start = out.len();
            out.extend_from_slice(&[0x11; STAT_LEN]);
            out.extend(std::iter::repeat_n(0xab, id_len));
            let len = u16::try_from(e.name.len().min(0xfff)).unwrap();
            let mut flags = len | (e.stage << 12);
            if e.extended {
                flags |= EXTENDED;
            }
            out.extend_from_slice(&flags.to_be_bytes());
            if e.extended {
                out.extend_from_slice(&0x2000u16.to_be_bytes()); // intent-to-add
            }
            if version == 4 {
                let common = previous
                    .iter()
                    .zip(e.name)
                    .take_while(|(a, b)| a == b)
                    .count();
                out.extend(encode_varint(previous.len() - common));
                out.extend_from_slice(&e.name[common..]);
                out.push(0);
            } else {
                out.extend_from_slice(e.name);
                let len = out.len() - start;
                let padded = (len + 8) & !7;
                out.extend(std::iter::repeat_n(0, padded - len));
            }
            previous = e.name;
        }
        for (sig, data) in extensions {
            out.extend_from_slice(*sig);
            out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
            out.extend_from_slice(data);
        }
        out.extend(std::iter::repeat_n(0, id_len));
        out
    }

    /// git's `encode_varint`.
    fn encode_varint(mut value: usize) -> Vec<u8> {
        let mut bytes = vec![u8::try_from(value & 0x7f).unwrap()];
        while value >> 7 != 0 {
            value = (value >> 7) - 1;
            bytes.push(0x80 | u8::try_from(value & 0x7f).unwrap());
        }
        bytes.reverse();
        bytes
    }

    const PREFIX: &[u8] = b"notes/.allmend/local/";

    #[test]
    fn r_3_3_122_counts_the_paths_under_the_folder_in_every_version() {
        let entries = [
            entry("notes/.allmend/.gitignore"),
            entry("notes/.allmend/local/device.json"),
            entry("notes/.allmend/local/history/2026-12.log"),
            entry("notes/.allmend/localx.md"),
            entry("notes/Plan.md"),
        ];
        for version in [2, 3, 4] {
            for id_len in [20, 32] {
                let bytes = index(version, id_len, &entries, &[(b"TREE", b"\0\0")]);
                assert_eq!(
                    count_under(&bytes, id_len, PREFIX),
                    Ok(2),
                    "v{version}, {id_len}"
                );
                assert_eq!(count_under(&bytes, id_len, b".allmend/local/"), Ok(0));
            }
        }
    }

    #[test]
    fn r_3_3_122_a_path_in_conflict_counts_once_and_extended_flags_are_read() {
        let conflicted = |stage| Entry {
            name: b"notes/.allmend/local/lock",
            stage,
            extended: false,
        };
        let entries = [
            conflicted(1),
            conflicted(2),
            conflicted(3),
            Entry {
                name: b"notes/.allmend/local/new",
                stage: 0,
                extended: true,
            },
        ];
        for version in [3, 4] {
            let bytes = index(version, 20, &entries, &[]);
            assert_eq!(count_under(&bytes, 20, PREFIX), Ok(2), "v{version}");
        }
        // Version 2 has no extended flags.
        let bytes = index(2, 20, &entries, &[]);
        assert_eq!(count_under(&bytes, 20, PREFIX), Err(IndexError::Malformed));
    }

    #[test]
    fn r_3_3_122_a_name_longer_than_the_flags_hold_is_read_to_its_nul() {
        let long = format!("notes/.allmend/local/{}", "x".repeat(5000));
        for version in [2, 4] {
            let bytes = index(version, 20, &[entry(&long), entry("z.md")], &[]);
            assert_eq!(count_under(&bytes, 20, PREFIX), Ok(1), "v{version}");
        }
    }

    #[test]
    fn r_3_3_122_a_split_index_or_another_file_cannot_answer() {
        let entries = [entry("notes/.allmend/local/device.json")];
        let split = index(2, 20, &entries, &[(b"link", &[0; 20])]);
        assert_eq!(count_under(&split, 20, PREFIX), Err(IndexError::Split));
        let mut other = index(2, 20, &entries, &[]);
        other[3] = b'X';
        assert_eq!(count_under(&other, 20, PREFIX), Err(IndexError::Malformed));
        let mut v5 = index(2, 20, &entries, &[]);
        v5[7] = 5;
        assert_eq!(count_under(&v5, 20, PREFIX), Err(IndexError::Malformed));
        let whole = index(4, 20, &entries, &[]);
        for cut in 0..whole.len() - 20 {
            assert_eq!(
                count_under(&whole[..cut], 20, PREFIX),
                Err(IndexError::Malformed),
                "cut at {cut}"
            );
        }
        // An empty index, as `git init` leaves none and `git rm` of the last file writes.
        assert_eq!(count_under(&index(2, 20, &[], &[]), 20, PREFIX), Ok(0));
    }

    #[test]
    fn r_3_3_122_varints_read_as_git_writes_them() {
        for value in [
            0,
            1,
            127,
            128,
            255,
            16_383,
            16_384,
            1 << 20,
            usize::MAX >> 8,
        ] {
            let bytes = encode_varint(value);
            assert_eq!(varint(&bytes, 0), Ok((value, bytes.len())), "{value}");
        }
        assert_eq!(varint(&[0x80], 0), Err(IndexError::Malformed));
        assert_eq!(varint(&[0xff; 12], 0), Err(IndexError::Malformed));
    }

    fn name() -> impl Strategy<Value = String> {
        prop_oneof![
            "[a-z]{1,3}(/[a-z.]{1,4}){0,3}",
            "notes/\\.allmend/local(/[a-z]{1,4}){1,2}",
            "notes/\\.allmend/local[a-z]{0,2}",
        ]
    }

    proptest! {
        /// R-3.3.122: whatever the paths, every version counts what lies under the folder.
        #[test]
        fn r_3_3_122_the_count_is_the_paths_under_the_folder(
            names in proptest::collection::btree_set(name(), 0..40),
            version in 2u32..=4,
            sha256 in any::<bool>(),
        ) {
            let id_len = if sha256 { 32 } else { 20 };
            let entries: Vec<Entry<'_>> = names.iter().map(|n| entry(n)).collect();
            let bytes = index(version, id_len, &entries, &[(b"REUC", b"x")]);
            let want = names.iter().filter(|n| n.as_bytes().starts_with(PREFIX)).count();
            prop_assert_eq!(count_under(&bytes, id_len, PREFIX), Ok(want));
        }

        /// R-3.3.122: any bytes are answered without a panic.
        #[test]
        fn r_3_3_122_any_bytes_are_answered(
            mut bytes in proptest::collection::vec(any::<u8>(), 0..400),
            header in any::<bool>(),
            version in 2u8..=4,
        ) {
            if header && bytes.len() >= 12 {
                bytes[..4].copy_from_slice(b"DIRC");
                bytes[4..8].copy_from_slice(&[0, 0, 0, version]);
            }
            let _ = count_under(&bytes, 20, PREFIX);
        }
    }
}
