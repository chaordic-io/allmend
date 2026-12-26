// SPDX-License-Identifier: AGPL-3.0-or-later
//! The credentials file only its owner can read (R-3.3.61): mode 0600 on Unix; on Windows an
//! access list with only the current user, set with `icacls` and read back before the token is
//! written. Moved here from the CLI so the desktop app writes the same file the same way.

use std::io::Write as _;
use std::path::Path;

use super::AccountError;

/// Writes `text` to `path` readable and writable by its owner only (R-3.3.61): mode 0600 on
/// Unix, an access list with only the current user on Windows. The file is restricted before
/// the text is written into it; if that fails, nothing is written.
///
/// # Errors
/// The folder or file cannot be made or written, or (Windows) restricted to the user.
pub fn write_owner_only(path: &Path, text: &[u8]) -> Result<(), AccountError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(windows)]
    owner_only(path)?;
    f.set_len(0)?;
    f.write_all(text)?;
    Ok(())
}

/// The groups a new file can carry as explicit entries of its own (from the process's default
/// access list, not inherited from the folder, so `/inheritance:r` leaves them): SYSTEM,
/// Administrators, Users, Authenticated Users and Everyone, named by their well-known SIDs so the
/// removal works in every Windows language. On GitHub's windows-2025 image a new file in the temp
/// folder got SYSTEM and Administrators that way (2026-12-04).
#[cfg(windows)]
const OTHERS: [&str; 5] = [
    "*S-1-5-18",
    "*S-1-5-32-544",
    "*S-1-5-32-545",
    "*S-1-5-11",
    "*S-1-1-0",
];

/// Gives the current user, and no one else, access to `path` on Windows (R-3.3.61): `icacls`
/// removes the inherited entries and grants the user full control, then removes the entries of
/// the well-known groups a new file is given explicitly ([`OTHERS`]), then saves the access list
/// and [`read_back`] checks it. The user is named by their SID (from `whoami /user`) throughout:
/// a name printed by `icacls` or `whoami` is in the console's OEM code page, which garbles
/// non-ASCII names, and a bare name matches a same-named account of another domain.
#[cfg(windows)]
fn owner_only(path: &Path) -> Result<(), AccountError> {
    let run = |program: &str, args: &[std::ffi::OsString]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|e| {
                AccountError::Restrict(format!(
                    "cannot restrict the credentials file: {program}: {e}"
                ))
            })
    };
    let refused = |stderr: &[u8]| {
        AccountError::Restrict(format!(
            "cannot restrict {} to the current user: {}",
            path.display(),
            String::from_utf8_lossy(stderr).trim()
        ))
    };
    let who = run(
        "whoami",
        &["/user".into(), "/fo".into(), "csv".into(), "/nh".into()],
    )?;
    let sid = sid_from_whoami(&who.stdout)
        .filter(|_| who.status.success())
        .ok_or_else(|| refused(&who.stderr))?;
    let computer = std::env::var("COMPUTERNAME").unwrap_or_default();
    let names = sddl_names(&sid, &who.stdout, &computer);
    let grant = [
        path.into(),
        "/inheritance:r".into(),
        "/grant:r".into(),
        format!("*{sid}:F").into(),
    ];
    let remove = std::iter::once(path.into())
        .chain(std::iter::once("/remove:g".into()))
        .chain(OTHERS.iter().map(Into::into))
        .collect::<Vec<std::ffi::OsString>>();
    for args in [Vec::from(grant), remove] {
        let out = run("icacls", &args)?;
        if !out.status.success() {
            return Err(refused(&out.stderr));
        }
    }
    // Read back: any entry left that is not the user's (a group outside OTHERS, a logon-session
    // SID, a folder's own explicit entry), or a list that cannot be read, is an error before
    // anything is written, never a token others can read (security review, 2026-12-04).
    let saved = std::env::temp_dir().join(acl_save_name());
    let _ = std::fs::remove_file(&saved); // A stale file from an earlier process with this id.
    let out = run(
        "icacls",
        &[path.into(), "/save".into(), saved.clone().into()],
    );
    let bytes = std::fs::read(&saved).unwrap_or_default();
    let _ = std::fs::remove_file(&saved); // Best effort: the saved list holds no secret.
    let out = out?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    read_back(out.status.success(), &out.stderr, &bytes, &names).map_err(|reason| {
        AccountError::Restrict(format!(
            "cannot restrict {} to the current user: {reason}",
            path.display()
        ))
    })
}

/// The name of the file `icacls /save` writes one restriction's access list to: this process's
/// id and a number no other call in it has, so two restrictions at once (the tests' threads, two
/// sign-ins) never read or remove each other's list. Regression (CI 2026-12-26, Windows): the
/// name was the process id alone, and one thread read back the list another had just removed.
#[cfg(any(windows, test))]
fn acl_save_name() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("allmend-acl-{}-{n}", std::process::id())
}

/// The current user's SID from `whoami /user /fo csv /nh` (`"host\name","S-1-5-21-…"`): the
/// last field of the last line, which is ASCII whatever code page the name is printed in. `None`
/// when the output holds no SID.
#[cfg(any(windows, test))]
fn sid_from_whoami(stdout: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stdout);
    let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
    let sid = line.rsplit(',').next()?.trim().trim_matches('"');
    let valid = sid.strip_prefix("S-1-").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .split('-')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    });
    valid.then(|| sid.to_owned())
}

/// The names the user's own entry can carry in the SDDL `icacls /save` writes (R-3.3.61): their
/// SID, and for this computer's own Administrator (RID 500) or Guest (RID 501) the alias SDDL
/// writes instead (`LA`, `LG`; GitHub's Windows runners run as that Administrator, 2026-12-08).
/// The alias stands for this computer's account only, so it is taken only when `whoami` names
/// this computer (`computer`, from `COMPUTERNAME`) as the account's domain: the Administrator of
/// a domain has the same RID but is another account. A name `whoami` garbled in the console's
/// code page never matches, which refuses rather than passes.
#[cfg(any(windows, test))]
fn sddl_names(sid: &str, whoami: &[u8], computer: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(whoami);
    let domain = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| l.trim().strip_prefix('"'))
        .and_then(|l| l.split_once('\\'))
        .map(|(domain, _)| domain);
    let local = !computer.is_empty() && domain.is_some_and(|d| d.eq_ignore_ascii_case(computer));
    let alias = match sid.rsplit_once('-') {
        Some((head, "500")) if local && head.starts_with("S-1-5-21-") => Some("LA"),
        Some((head, "501")) if local && head.starts_with("S-1-5-21-") => Some("LG"),
        _ => None,
    };
    std::iter::once(sid.to_owned())
        .chain(alias.map(str::to_owned))
        .collect()
}

/// Checks the access list `icacls <path> /save` wrote (R-3.3.61): the call succeeded, the saved
/// file (UTF-16LE, a line with the file name, then its SDDL) has a DACL, and that DACL holds the
/// user's own full control (`A`, no flags, `FA`, one of `names` from [`sddl_names`]) and no other
/// entry, whether an allow or a deny, inherited or not. The error names the reason: the call's stderr, an unreadable list,
/// no entry for the user, or the other entries.
#[cfg(any(windows, test))]
fn read_back(success: bool, stderr: &[u8], saved: &[u8], names: &[&str]) -> Result<(), String> {
    if !success {
        return Err(String::from_utf8_lossy(stderr).trim().to_owned());
    }
    let unreadable = || "cannot read back the access list".to_owned();
    let units: Vec<u16> = saved
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let text = String::from_utf16(&units).map_err(|_| unreadable())?;
    // The SDDL follows the file name, which may hold a `D:` of its own (a drive).
    let aces = text
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .rfind(|l| !l.is_empty())
        .and_then(dacl_entries)
        .ok_or_else(unreadable)?;
    let own = |ace: &str| {
        let fields: Vec<&str> = ace.split(';').collect();
        matches!(
            fields.as_slice(),
            ["A", "", rights, "", "", who]
                if (rights.eq_ignore_ascii_case("FA") || rights.eq_ignore_ascii_case("0x1f01ff"))
                    && names.iter().any(|n| who.eq_ignore_ascii_case(n))
        )
    };
    let others: Vec<String> = aces
        .iter()
        .filter(|a| !own(a))
        .map(|a| format!("({a})"))
        .collect();
    if !others.is_empty() {
        Err(format!("others still have access ({})", others.join(", ")))
    } else if aces.iter().any(|a| own(a)) {
        Ok(())
    } else {
        Err("the access list has no entry for the current user".to_owned())
    }
}

/// The entries of the DACL in an SDDL string (`O:…G:…D:PAI(A;;FA;;;S-1-…)(…)S:…`), without
/// their parentheses; `None` when the string has no DACL or its entries are not closed.
#[cfg(any(windows, test))]
fn dacl_entries(sddl: &str) -> Option<Vec<&str>> {
    let start = sddl.find("D:")? + 2;
    let mut rest = &sddl[start..];
    rest = &rest[rest.find(['(', 'S']).unwrap_or(rest.len())..];
    let mut aces = Vec::new();
    while let Some(inner) = rest.strip_prefix('(') {
        let end = inner.find(')')?;
        aces.push(&inner[..end]);
        rest = &inner[end + 1..];
    }
    Some(aces)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    /// Regression (CI 2026-12-26, Windows): each restriction saves its access list to a file of
    /// its own, also when threads of one process restrict at once.
    #[test]
    fn every_restriction_saves_its_access_list_to_a_file_of_its_own() {
        let names: Vec<String> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| (0..50).map(|_| acl_save_name()).collect::<Vec<_>>()))
                .collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect()
        });
        let distinct: std::collections::HashSet<&String> = names.iter().collect();
        assert_eq!(distinct.len(), names.len());
        let prefix = format!("allmend-acl-{}-", std::process::id());
        assert!(names.iter().all(|n| n.starts_with(&prefix)), "{names:?}");
    }

    /// The bytes `icacls <path> /save` writes for `sddl`: UTF-16LE, the file name, then the SDDL.
    fn saved_acl(sddl: &str) -> Vec<u8> {
        format!("D:\\Jürgen\\allmend\\credentials\r\n{sddl}\r\n")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    const ME: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";

    /// R-3.3.61: the read-back finds anyone but the user, as the windows-2025 runner's file
    /// carried SYSTEM and Administrators before they were removed (2026-12-04).
    #[test]
    fn r_3_3_61_the_read_back_names_everyone_but_the_user() {
        let runner = saved_acl(&format!("D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(true, b"", &runner, &[ME]),
            Err("others still have access ((A;;FA;;;SY), (A;;FA;;;BA))".to_owned())
        );
        let fixed = saved_acl(&format!("D:PAI(A;;FA;;;{ME})"));
        assert_eq!(read_back(true, b"", &fixed, &[ME]), Ok(()));
        assert_eq!(
            read_back(true, b"", &fixed, &[ME.to_lowercase().as_str()]),
            Ok(())
        );
        let hex = saved_acl(&format!("O:{ME}D:P(A;;0x1F01FF;;;{ME})S:AI"));
        assert_eq!(read_back(true, b"", &hex, &[ME]), Ok(()));
        // Inherited, or less than full control, or a deny is not the user's own entry.
        for ace in [
            format!("(A;ID;FA;;;{ME})"),
            format!("(A;;FR;;;{ME})"),
            format!("(D;;FA;;;{ME})"),
        ] {
            let saved = saved_acl(&format!("D:PAI{ace}(A;;FA;;;{ME})"));
            assert!(read_back(true, b"", &saved, &[ME]).is_err(), "{ace}");
        }
        // A same-named account of another domain has another SID: before the fix names were
        // compared without their domain, so `CORP\\runneradmin` passed as the user, though
        // R-3.3.61 says any other entry left is an error.
        let corp = saved_acl(&format!("D:PAI(A;;FA;;;S-1-5-21-9-9-9-1001)(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(true, b"", &corp, &[ME]),
            Err("others still have access ((A;;FA;;;S-1-5-21-9-9-9-1001))".to_owned())
        );
    }

    /// R-3.3.61: on GitHub's Windows runner, which runs as the computer's own Administrator,
    /// `icacls /save` wrote the user's own entry as `LA`, SDDL's alias for that account, and
    /// before the fix the read-back refused it as someone else's (2026-12-08). The alias counts
    /// only for this computer's Administrator (RID 500) or Guest (RID 501), never for a domain's.
    #[test]
    fn r_3_3_61_the_computer_s_own_administrator_is_known_by_sddl_s_alias() {
        const ADMIN: &str = "S-1-5-21-1004336348-1177238915-682003330-500";
        let runner =
            b"\"runnervm1\\runneradmin\",\"S-1-5-21-1004336348-1177238915-682003330-500\"\r\n";
        let names = sddl_names(ADMIN, runner, "RUNNERVM1");
        assert_eq!(names, [ADMIN, "LA"]);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let saved = saved_acl("D:PAI(A;;FA;;;LA)");
        assert_eq!(read_back(true, b"", &saved, &names), Ok(()));
        // Before the fix: the SID alone did not match the alias.
        assert_eq!(
            read_back(true, b"", &saved, &[ADMIN]),
            Err("others still have access ((A;;FA;;;LA))".to_owned())
        );
        let guest = "S-1-5-21-1-2-3-501";
        let whoami = format!("\"PC\\Guest\",\"{guest}\"\r\n");
        assert_eq!(sddl_names(guest, whoami.as_bytes(), "pc"), [guest, "LG"]);
        // A domain's Administrator, an ordinary user, an unknown computer, a garbled name or a
        // well-known SID ending in 500 get no alias, so a computer's LA entry stays someone else's.
        let domain = format!("\"CORP\\Administrator\",\"{ADMIN}\"\r\n");
        let user = format!("\"RUNNERVM1\\me\",\"{ME}\"\r\n");
        for (sid, whoami, computer) in [
            (ADMIN, domain.as_bytes(), "RUNNERVM1"),
            (ME, user.as_bytes(), "RUNNERVM1"),
            (ADMIN, &runner[..], ""),
            (ADMIN, b"\"R\x81\\a\",\"S-1-5-21-1-2-3-500\"", "R\u{fc}"),
            ("S-1-5-32-500", b"\"PC\\x\",\"S-1-5-32-500\"", "PC"),
            (ADMIN, b"garbage", "RUNNERVM1"),
        ] {
            assert_eq!(sddl_names(sid, whoami, computer), [sid], "{computer}");
            let names = sddl_names(sid, whoami, computer);
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            assert!(read_back(true, b"", &saved, &names).is_err(), "{sid}");
        }
    }

    /// R-3.3.61: a read-back that cannot read the list fails, never passes as owner-only. Before
    /// the fix a failed `icacls <path>` printed no entry, and no entry counted as no one else.
    #[test]
    fn r_3_3_61_a_read_back_that_cannot_read_the_list_fails() {
        let fixed = saved_acl(&format!("D:PAI(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(false, b"Access is denied.\r\n", &fixed, &[ME]),
            Err("Access is denied.".to_owned())
        );
        let unreadable = Err("cannot read back the access list".to_owned());
        assert_eq!(read_back(true, b"", b"", &[ME]), unreadable);
        assert_eq!(
            read_back(true, b"", &[0x00, 0xd8, 0x41, 0x00], &[ME]),
            unreadable
        );
        assert_eq!(
            read_back(true, b"", &saved_acl("O:BAG:SY"), &[ME]),
            unreadable
        );
        assert_eq!(
            read_back(true, b"", &saved_acl("D:PAI(A;;FA;;;SY"), &[ME]),
            unreadable
        );
        let nobody = Err("the access list has no entry for the current user".to_owned());
        assert_eq!(read_back(true, b"", &saved_acl("D:PAI"), &[ME]), nobody);
        assert_eq!(
            read_back(true, b"", &saved_acl("D:NO_ACCESS_CONTROL"), &[ME]),
            nobody
        );
    }

    /// R-3.3.61: the user's SID comes from `whoami /user /fo csv /nh` whatever the code page of
    /// the name: `Jürgen` in CP850 (0x81) is not UTF-8, and before the fix the user's own entry,
    /// matched by that name, was reported as someone else's.
    #[test]
    fn r_3_3_61_the_user_is_known_by_their_sid_whatever_their_name() {
        let mut out = b"\"DESKTOP-1\\J".to_vec();
        out.extend([0x81]);
        out.extend(format!("rgen\",\"{ME}\"\r\n").as_bytes());
        assert_eq!(sid_from_whoami(&out).as_deref(), Some(ME));
        let saved = saved_acl(&format!("D:PAI(A;;FA;;;{ME})"));
        assert_eq!(
            read_back(
                true,
                b"",
                &saved,
                &[sid_from_whoami(&out).unwrap().as_str()]
            ),
            Ok(())
        );
        for bad in [
            "",
            "\"a\",\"b\"",
            "\"a\",\"S-1-\"",
            "\"a\",\"S-1-5--1\"",
            "\"a\",\"S-1-5-x\"",
        ] {
            assert_eq!(sid_from_whoami(bad.as_bytes()), None, "{bad}");
        }
    }

    proptest::proptest! {
        /// R-3.3.61: whatever entries the DACL holds, the read-back passes only when the user's
        /// own full control is among them and nothing else is; and never when `icacls` failed.
        #[test]
        fn r_3_3_61_the_read_back_passes_only_the_user(
            picks in proptest::collection::vec(0..6usize, 0..6),
        ) {
            let entries = [
                format!("(A;;FA;;;{ME})"),
                format!("(A;ID;FA;;;{ME})"),
                format!("(A;;FR;;;{ME})"),
                "(A;;FA;;;SY)".to_owned(),
                "(D;;FA;;;WD)".to_owned(),
                format!("(A;;FA;;;{ME}-5)"),
            ];
            let dacl: String = picks.iter().map(|&i| entries[i].as_str()).collect();
            let saved = saved_acl(&format!("D:PAI{dacl}"));
            let only_mine = !picks.is_empty() && picks.iter().all(|&i| i == 0);
            proptest::prop_assert_eq!(read_back(true, b"", &saved, &[ME]).is_ok(), only_mine);
            proptest::prop_assert!(read_back(false, b"", &saved, &[ME]).is_err());
        }
    }
}
