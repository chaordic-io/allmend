// SPDX-License-Identifier: AGPL-3.0-or-later
//! Files beside notes (R-3.1.68): the notes tree's listing of them (R-3.10.14), renaming,
//! moving and deleting them (R-3.10.25), adding them to a folder (R-3.10.26), and where an
//! attachment goes (R-3.1.59, folder-scoped).

use proptest::prelude::*;

use super::*;
use crate::history::ChangeFilter;
use crate::index::{LinkRef, LinkTarget};
use crate::session::{ApiError, MAX_ATTACHMENT_BYTES, Refusal};

fn apply(s: &mut Session, op: Op) -> ApplyResult {
    s.apply_ops(&[op], &APP).unwrap()
}

fn refused(s: &mut Session, op: Op) -> ApiError {
    s.apply_ops(&[op], &APP).unwrap_err()
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

/// Puts files into the vault as another program would, and tells the session.
fn put(s: &mut Session, fs: &MemoryFs, files: &[(&str, &[u8])]) {
    for (p, bytes) in files {
        fs.write_atomic(&vp(p), bytes).unwrap();
    }
    let paths: Vec<VaultPath> = files.iter().map(|(p, _)| vp(p)).collect();
    s.file_changed(&paths).unwrap();
}

/// Undoes every change of `result`, newest first.
fn undo_all(s: &mut Session, result: &ApplyResult) {
    for c in result.changes.iter().rev() {
        s.undo(c.as_str(), &APP).unwrap();
    }
}

/// What every link of every note resolves to, as `(note, link text, target)`.
fn resolved(s: &Session) -> Vec<(String, String, Option<String>)> {
    let mut out = Vec::new();
    let notes: Vec<VaultPath> = s.notes.keys().cloned().collect();
    for path in notes {
        let doc = s.read_note(&path).unwrap();
        for l in &doc.parsed.links {
            let r = LinkRef {
                kind: l.kind,
                syntax: l.syntax,
                target: l.target.clone(),
            };
            let target = match s.resolve_link(&path, &r) {
                Some(LinkTarget::File(p) | LinkTarget::Note(p)) => Some(p.as_str().to_owned()),
                _ => None,
            };
            out.push((
                path.as_str().to_owned(),
                doc.text[l.span.range()].to_owned(),
                target,
            ));
        }
    }
    out
}

#[test]
fn r_3_10_14_folders_list_their_files_with_name_kind_and_size() {
    let (mut s, fs) = session(&[("Work/Plan.md", "# Plan\n"), ("views/Mine.md", "# Mine\n")]);
    put(
        &mut s,
        &fs,
        &[
            ("Work/b-scan.PNG", b"png"),
            ("Work/A report.pdf", b"pdf!"),
            ("Work/data.csv", b"a,b\n"),
            ("Work/.secret", b"x"),
            ("Docs/only.pdf", b"1"),
            ("attachments/x.png", b"x"),
            ("views/v.png", b"v"),
            (".hidden/y.pdf", b"y"),
        ],
    );
    let folders = s.list_folders(None).unwrap();
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    // A folder holding only a file is in the tree; the attachments, views and hidden ones not.
    assert_eq!(paths, ["", "Docs", "Work"]);
    let work = folders.iter().find(|f| f.path == "Work").unwrap();
    let shape: Vec<(&str, &str, FileKind, u64)> = work
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.name.as_str(), f.kind, f.size))
        .collect();
    assert_eq!(
        shape,
        [
            ("Work/A report.pdf", "A report.pdf", FileKind::Pdf, 4),
            ("Work/b-scan.PNG", "b-scan.PNG", FileKind::Image, 3),
            ("Work/data.csv", "data.csv", FileKind::Other, 4),
        ]
    );
    assert_eq!(work.notes.len(), 1);
    let json = serde_json::to_value(&work.files[0]).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "path": "Work/A report.pdf", "name": "A report.pdf", "kind": "pdf", "size": 4 })
    );
    // With a root, the attachments folder is listed with its files, as any folder is.
    let under = s.list_folders(Some("attachments")).unwrap();
    assert_eq!(under[0].files[0].path, vp("attachments/x.png"));
    // A file removed outside the app leaves the tree once reported.
    fs.remove(&vp("Docs/only.pdf")).unwrap();
    s.file_changed(&[vp("Docs/only.pdf")]).unwrap();
    assert!(
        !s.list_folders(None)
            .unwrap()
            .iter()
            .any(|f| f.path == "Docs")
    );
}

#[test]
fn r_3_10_14_file_kinds_follow_the_image_extensions_ignoring_case() {
    for (name, kind) in [
        ("a.pdf", FileKind::Pdf),
        ("a.PDF", FileKind::Pdf),
        ("a.jpeg", FileKind::Image),
        ("a.Svg", FileKind::Image),
        ("a.heif", FileKind::Image),
        ("a.ico", FileKind::Image),
        ("a.tiff", FileKind::Other),
        ("pdf", FileKind::Other),
        (".pdf", FileKind::Other),
        ("a.pdf.zip", FileKind::Other),
    ] {
        assert_eq!(super::super::files::file_kind(&vp(name)), kind, "{name}");
    }
}

#[test]
fn r_3_10_25_rename_file_rewrites_every_link_and_undo_restores_it() {
    let (mut s, fs) = session(&[
        (
            "Work/Plan.md",
            "# Plan\n\n![[Work/scan.png]] [[scan.png|the scan]] ![pic](scan.png)\n",
        ),
        ("Other.md", "[doc](Work/scan.png) [[nothing.png]]\n"),
    ]);
    put(&mut s, &fs, &[("Work/scan.png", b"png")]);
    let before = (text(&s, "Work/Plan.md"), text(&s, "Other.md"));
    let r = apply(
        &mut s,
        Op::RenameFile {
            path: vp("Work/scan.png"),
            name: "Receipt: May.png".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Work/Receipt- May.png")));
    assert_eq!(
        text(&s, "Work/Plan.md"),
        "# Plan\n\n![[Work/Receipt- May.png]] [[Receipt- May.png|the scan]] ![pic](Receipt-%20May.png)\n"
    );
    assert_eq!(
        text(&s, "Other.md"),
        "[doc](Work/Receipt-%20May.png) [[nothing.png]]\n"
    );
    assert_eq!(
        fs.read(&vp("Work/Receipt- May.png")).unwrap().unwrap(),
        b"png"
    );
    assert!(!fs.exists(&vp("Work/scan.png")).unwrap());
    // Every change is the caller's, and undoing them newest first puts everything back.
    for c in &r.changes {
        let rec = s
            .changes(&ChangeFilter::default())
            .unwrap()
            .into_iter()
            .find(|x| &x.id == c)
            .unwrap();
        assert_eq!(rec.actor, APP);
    }
    undo_all(&mut s, &r);
    assert_eq!((text(&s, "Work/Plan.md"), text(&s, "Other.md")), before);
    assert!(fs.exists(&vp("Work/scan.png")).unwrap());
    assert!(!fs.exists(&vp("Work/Receipt- May.png")).unwrap());
}

#[test]
fn r_3_10_25_move_file_keeps_its_name_and_rewrites_links() {
    let (mut s, fs) = session(&[("Plan.md", "![[report.pdf]] [r](Work/report.pdf)\n")]);
    put(&mut s, &fs, &[("Work/report.pdf", b"%PDF")]);
    let r = apply(
        &mut s,
        Op::MoveFile {
            path: vp("Work/report.pdf"),
            folder: "Archive/2026".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Archive/2026/report.pdf")));
    assert_eq!(
        text(&s, "Plan.md"),
        "![[report.pdf]] [r](Archive/2026/report.pdf)\n"
    );
    assert!(fs.exists(&vp("Archive/2026/report.pdf")).unwrap());
    // To the root, then back where it is: nothing to do.
    let r = apply(
        &mut s,
        Op::MoveFile {
            path: vp("Archive/2026/report.pdf"),
            folder: String::new(),
        },
    );
    assert_eq!(r.created, Some(vp("report.pdf")));
    assert_eq!(text(&s, "Plan.md"), "![[report.pdf]] [r](report.pdf)\n");
    let r = apply(
        &mut s,
        Op::MoveFile {
            path: vp("report.pdf"),
            folder: "/".into(),
        },
    );
    assert_eq!(r.changes.len(), 0);
}

#[test]
fn r_3_10_25_a_taken_name_is_refused_and_nothing_is_overwritten() {
    let (mut s, fs) = session(&[("Work/Plan.md", "# Plan\n![[a.png]]\n")]);
    put(
        &mut s,
        &fs,
        &[
            ("Work/a.png", b"a"),
            ("Work/B.png", b"b"),
            ("Docs/a.PNG", b"c"),
        ],
    );
    let plan = text(&s, "Work/Plan.md");
    for op in [
        // Another file in the folder, letter case ignored.
        Op::RenameFile {
            path: vp("Work/a.png"),
            name: "b.png".into(),
        },
        // A file in the target folder, letter case ignored.
        Op::MoveFile {
            path: vp("Work/a.png"),
            folder: "Docs".into(),
        },
    ] {
        let e = refused(&mut s, op.clone());
        assert_eq!(e.code, "conflict", "{op:?}");
    }
    // A file written by another program that the session doesn't know yet.
    fs.write_atomic(&vp("Work/late.txt"), b"late").unwrap();
    let e = refused(
        &mut s,
        Op::RenameFile {
            path: vp("Work/B.png"),
            name: "late.txt".into(),
        },
    );
    assert_eq!(e.code, "conflict");
    assert_eq!(fs.read(&vp("Work/late.txt")).unwrap().unwrap(), b"late");
    assert_eq!(fs.read(&vp("Work/B.png")).unwrap().unwrap(), b"b");
    assert_eq!(fs.read(&vp("Docs/a.PNG")).unwrap().unwrap(), b"c");
    assert_eq!(fs.read(&vp("Work/a.png")).unwrap().unwrap(), b"a");
    assert_eq!(text(&s, "Work/Plan.md"), plan);
}

#[test]
fn r_3_10_25_a_rename_only_in_letter_case_is_no_clash() {
    let (mut s, fs) = session(&[("N.md", "![[Work/scan.png]]\n")]);
    put(&mut s, &fs, &[("Work/scan.png", b"png")]);
    let r = apply(
        &mut s,
        Op::RenameFile {
            path: vp("Work/scan.png"),
            name: "Scan.png".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Work/Scan.png")));
    assert_eq!(text(&s, "N.md"), "![[Work/Scan.png]]\n");
}

#[test]
fn r_3_10_25_refusals_change_nothing() {
    let (mut s, fs) = session(&[("Work/Plan.md", "# Plan\n![[Work/a.png]]\n")]);
    put(&mut s, &fs, &[("Work/a.png", b"a"), ("Work/.env", b"e")]);
    let before = fs.list().unwrap().files;
    let plan = text(&s, "Work/Plan.md");
    let cases: Vec<(Op, &str, Option<&str>)> = vec![
        (
            Op::RenameFile {
                path: vp("Work/a.png"),
                name: "a.md".into(),
            },
            "invalid",
            Some("name"),
        ),
        (
            Op::RenameFile {
                path: vp("Work/a.png"),
                name: "x.MD".into(),
            },
            "invalid",
            Some("name"),
        ),
        (
            Op::RenameFile {
                path: vp("Work/a.png"),
                name: ".a.png".into(),
            },
            "invalid",
            Some("name"),
        ),
        (
            Op::RenameFile {
                path: vp("Work/a.png"),
                name: "  ".into(),
            },
            "invalid",
            Some("name"),
        ),
        (
            Op::RenameFile {
                path: vp("Work/a.png"),
                name: "two\nlines".into(),
            },
            "invalid",
            None,
        ),
        (
            Op::RenameFile {
                path: vp("Work/Plan.md"),
                name: "x.png".into(),
            },
            "invalid",
            None,
        ),
        (
            Op::RenameFile {
                path: vp(".allmend/config.toml"),
                name: "x.toml".into(),
            },
            "invalid",
            None,
        ),
        (
            Op::RenameFile {
                path: vp("Work/.env"),
                name: "env".into(),
            },
            "invalid",
            None,
        ),
        (
            Op::RenameFile {
                path: vp("Work/none.png"),
                name: "x.png".into(),
            },
            "notFound",
            None,
        ),
        (
            Op::MoveFile {
                path: vp("Work/a.png"),
                folder: "a/.hidden".into(),
            },
            "invalid",
            None,
        ),
        (
            Op::MoveFile {
                path: vp("Work/a.png"),
                folder: ".allmend".into(),
            },
            "invalid",
            None,
        ),
        (
            Op::DeleteFile {
                path: vp("Work/Plan.md"),
            },
            "invalid",
            None,
        ),
        (
            Op::DeleteFile {
                path: vp("Work/none.png"),
            },
            "notFound",
            None,
        ),
    ];
    for (op, code, field) in cases {
        let e = refused(&mut s, op.clone());
        assert_eq!((e.code, e.field), (code, field), "{op:?}: {}", e.message);
    }
    assert_eq!(fs.list().unwrap().files, before);
    assert_eq!(text(&s, "Work/Plan.md"), plan);
}

#[test]
fn r_3_10_25_delete_file_leaves_links_and_undo_brings_it_back() {
    let (mut s, fs) = session(&[("N.md", "![[Work/a.pdf]] [[a.pdf]]\n")]);
    put(&mut s, &fs, &[("Work/a.pdf", b"%PDF-1")]);
    let r = apply(
        &mut s,
        Op::DeleteFile {
            path: vp("Work/a.pdf"),
        },
    );
    assert_eq!(r.changes.len(), 1);
    assert!(!fs.exists(&vp("Work/a.pdf")).unwrap());
    // The links stay as written and resolve to nothing (R-3.1.68).
    assert_eq!(text(&s, "N.md"), "![[Work/a.pdf]] [[a.pdf]]\n");
    assert!(resolved(&s).iter().all(|(_, _, t)| t.is_none()));
    assert!(s.files().paths().next().is_none());
    undo_all(&mut s, &r);
    assert_eq!(fs.read(&vp("Work/a.pdf")).unwrap().unwrap(), b"%PDF-1");
    assert!(
        resolved(&s)
            .iter()
            .all(|(_, _, t)| t.as_deref() == Some("Work/a.pdf"))
    );
}

#[test]
fn r_3_10_26_add_file_writes_into_the_folder_as_the_caller() {
    let (mut s, fs) = session(&[("Work/Plan.md", "# Plan\n")]);
    let agent = Actor::Agent("claude".into());
    let added = s
        .add_file(
            "Work/Clients",
            "C:\\scans\\Acme: offer.pdf",
            b"%PDF",
            &agent,
        )
        .unwrap();
    assert_eq!(added.path, vp("Work/Clients/Acme- offer.pdf"));
    assert_eq!(added.link, "![[Work/Clients/Acme- offer.pdf]]");
    assert_eq!(fs.read(&added.path).unwrap().unwrap(), b"%PDF");
    let changes = s
        .changes(&ChangeFilter {
            path: Some(added.path.clone()),
            ..ChangeFilter::default()
        })
        .unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].actor, agent);
    // The tree shows it, in a folder made for it.
    let tree = s.list_folders(None).unwrap();
    let clients = tree.iter().find(|f| f.path == "Work/Clients").unwrap();
    assert_eq!(clients.files[0].path, added.path);
    // At the root.
    let root = s.add_file("", "notes.txt", b"n", &APP).unwrap();
    assert_eq!(root.path, vp("notes.txt"));
}

/// An `add_file` that is refused: folder, name, bytes, and the error's code and field.
type AddCase<'a> = (&'a str, &'a str, &'a [u8], &'a str, Option<&'a str>);

#[test]
fn r_3_10_26_add_file_refuses_a_taken_name_notes_hidden_and_large_files() {
    let (mut s, fs) = session(&[("Work/Plan.md", "# Plan\n")]);
    s.add_file("Work", "a.png", b"first", &APP).unwrap();
    let before = fs.list().unwrap().files;
    let big = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
    let cases: [AddCase<'_>; 8] = [
        ("Work", "A.PNG", b"second", "conflict", None),
        ("Work", "a.png", b"first", "conflict", None),
        ("Work", "Plan.md", b"# x\n", "invalid", Some("file_name")),
        ("Work", "x.Md", b"# x\n", "invalid", Some("file_name")),
        ("Work", ".env", b"S=1", "invalid", Some("file_name")),
        ("Work", "big.bin", &big, "invalid", Some("bytes")),
        (".allmend", "x.png", b"x", "invalid", None),
        ("a/.hidden", "x.png", b"x", "invalid", None),
    ];
    for (folder, name, bytes, code, field) in cases {
        let e = s.add_file(folder, name, bytes, &APP).unwrap_err();
        assert_eq!(
            (e.code, e.field),
            (code, field),
            "{folder} {name}: {}",
            e.message
        );
    }
    assert_eq!(fs.list().unwrap().files, before);
    assert_eq!(fs.read(&vp("Work/a.png")).unwrap().unwrap(), b"first");
    // At the limit is fine.
    let max = vec![1u8; MAX_ATTACHMENT_BYTES];
    assert!(s.add_file("Work", "max.bin", &max, &APP).is_ok());
    // A file another program wrote that the session doesn't know yet is never overwritten.
    fs.write_atomic(&vp("Work/late.txt"), b"theirs").unwrap();
    let e = s.add_file("Work", "late.txt", b"mine", &APP).unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(fs.read(&vp("Work/late.txt")).unwrap().unwrap(), b"theirs");
}

#[test]
fn r_3_1_59_an_attachment_goes_to_its_notes_folder_path() {
    let (mut s, fs) = session(&[
        ("Work/Clients/Acme.md", "# Acme\n"),
        ("Root.md", "# Root\n"),
        ("attachments/sub/Inside.md", "# Inside\n"),
    ]);
    let a = s
        .add_attachment(&vp("Work/Clients/Acme.md"), "offer.pdf", b"one", &APP)
        .unwrap();
    assert_eq!(a.path, vp("attachments/Work/Clients/offer.pdf"));
    assert_eq!(a.link, "![[attachments/Work/Clients/offer.pdf]]");
    let r = s
        .add_attachment(&vp("Root.md"), "offer.pdf", b"two", &APP)
        .unwrap();
    assert_eq!(r.path, vp("attachments/offer.pdf"));
    let i = s
        .add_attachment(&vp("attachments/sub/Inside.md"), "x.png", b"x", &APP)
        .unwrap();
    assert_eq!(i.path, vp("attachments/sub/x.png"));
    // The same bytes are reused only under the note's own folder: the root note's file is not
    // reused for Acme, Acme's is reused for Acme.
    let again = s
        .add_attachment(&vp("Work/Clients/Acme.md"), "copy.pdf", b"one", &APP)
        .unwrap();
    assert_eq!(again.path, a.path);
    let other = s
        .add_attachment(&vp("Work/Clients/Acme.md"), "copy.pdf", b"two", &APP)
        .unwrap();
    assert_eq!(other.path, vp("attachments/Work/Clients/copy.pdf"));
    assert!(fs.exists(&other.path).unwrap());
}

#[test]
fn r_3_1_59_a_moved_note_leaves_its_attachments_and_its_links_still_find_them() {
    // R-3.1.59 (assumed 2026-11-28, not confirmed): the attachments stay where they are.
    let (mut s, fs) = session(&[("Work/Acme.md", "# Acme\n")]);
    let a = s
        .add_attachment(&vp("Work/Acme.md"), "offer.pdf", b"one", &APP)
        .unwrap();
    write_text(&mut s, "Work/Acme.md", &format!("# Acme\n\n{}\n", a.link));
    apply(
        &mut s,
        Op::MoveNote {
            path: vp("Work/Acme.md"),
            folder: "Clients".into(),
        },
    );
    assert!(fs.exists(&vp("attachments/Work/offer.pdf")).unwrap());
    assert_eq!(
        resolved(&s),
        [(
            "Clients/Acme.md".to_owned(),
            "![[attachments/Work/offer.pdf]]".to_owned(),
            Some("attachments/Work/offer.pdf".to_owned())
        )]
    );
}

/// Writes a note's whole text as the app.
fn write_text(s: &mut Session, path: &str, text: &str) {
    write_text_as(s, path, text, &APP);
}

/// The link forms a note can point at `Work/scan.png` with, from the note `from`.
fn link_forms(from: &str) -> Vec<String> {
    let rel = if from.starts_with("Work/") {
        "scan.png".to_owned()
    } else if from.contains('/') {
        "../Work/scan.png".to_owned()
    } else {
        "Work/scan.png".to_owned()
    };
    vec![
        "![[Work/scan.png]]".into(),
        "[[scan.png]]".into(),
        "[[Work/scan.png|shown]]".into(),
        format!("![alt]({rel})"),
        "[abs](/Work/scan.png)".into(),
        "[[other.png]]".into(),
        "[[gone.png]]".into(),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A rename or move of a file never loses a link (R-3.10.25, R-3.1.59): every link that
    /// resolved to the file resolves to it at its new path, a link that pointed nowhere still
    /// does or now points at the file (review answer Q1, 2026-12-21), every other link
    /// resolves as before, and undoing the op restores every note's text.
    #[test]
    fn rename_and_move_never_lose_a_link(
        name in prop_oneof![4 => "[A-Za-z0-9 _-]{1,12}\\.(png|PNG|pdf)", 1 => Just("gone.png".to_owned())],
        folder in prop_oneof![Just(String::new()), Just("Work".to_owned()), Just("Docs/Sub".to_owned()), Just("work".to_owned())],
        rename in any::<bool>(),
        picks in proptest::collection::vec(0usize..7, 1..6),
    ) {
        let notes = ["Plan.md", "Work/Notes.md", "Docs/Sub/Deep.md"];
        let mut files: Vec<(&str, String)> = Vec::new();
        for (i, n) in notes.iter().enumerate() {
            let forms = link_forms(n);
            let body: Vec<&str> = picks.iter().skip(i).step_by(2).map(|k| forms[*k].as_str()).collect();
            files.push((n, format!("# N\n\n{}\n", body.join(" "))));
        }
        let (mut s, fs) = session(&files.iter().map(|(p, t)| (*p, t.as_str())).collect::<Vec<_>>());
        put(&mut s, &fs, &[("Work/scan.png", b"scan"), ("Work/other.png", b"other")]);
        let before = resolved(&s);
        let texts: Vec<String> = notes.iter().map(|n| text(&s, n)).collect();
        let op = if rename {
            Op::RenameFile { path: vp("Work/scan.png"), name: name.clone() }
        } else {
            Op::MoveFile { path: vp("Work/scan.png"), folder: folder.clone() }
        };
        let r = match s.apply_ops(&[op], &APP) {
            Ok(r) => r,
            Err(e) => {
                // A refused op (a taken name, a name that would break a link) changes nothing.
                // On this storage `work` is a folder of its own; another spelling of a folder
                // holding files is refused only where storage folds case (tested below).
                prop_assert!(["conflict", "invalid"].contains(&e.code), "{}", e.message);
                // A path another file's link would switch to is refused naming that link
                // (review answer Q3, 2026-12-21); a dangling link is never the reason (Q1).
                if let Some(Refusal::LinkTakenOver { link, .. }) = &e.refusal {
                    prop_assert_ne!(link.as_str(), "gone.png");
                }
                prop_assert_eq!(resolved(&s), before);
                let now: Vec<String> = notes.iter().map(|n| text(&s, n)).collect();
                prop_assert_eq!(now, texts);
                return Ok(());
            }
        };
        let new = r.created.clone().unwrap();
        prop_assert!(fs.exists(&new).unwrap());
        let after = resolved(&s);
        prop_assert_eq!(after.len(), before.len());
        for ((note, _, was), (note2, _, now)) in before.iter().zip(&after) {
            prop_assert_eq!(note, note2);
            let want = match was.as_deref() {
                Some("Work/scan.png") => Some(new.as_str().to_owned()),
                other => other.map(str::to_owned),
            };
            let repaired = was.is_none() && now.as_deref() == Some(new.as_str());
            prop_assert!(now == &want || repaired, "{:?}", after);
        }
        undo_all(&mut s, &r);
        let back: Vec<String> = notes.iter().map(|n| text(&s, n)).collect();
        prop_assert_eq!(back, texts);
    }

    /// Wherever a note is, the folder its attachments go into is inside the attachments folder
    /// and a portable path (R-3.1.59, docs/spec/01 "Portable paths"), and an attachment named
    /// there is one too.
    #[test]
    fn attachment_folders_are_inside_attachments_and_portable(
        segments in proptest::collection::vec("\\PC{1,30}", 0..5),
        file in "\\PC{0,40}",
        configured in prop_oneof![Just("attachments"), Just("files/in"), Just("Attachments")],
    ) {
        let note = segments.iter().map(String::as_str).chain(std::iter::once("n.md")).collect::<Vec<_>>().join("/");
        let Ok(note) = VaultPath::new(&note) else { return Ok(()); };
        let attachments = vp(configured);
        let folder = crate::session::attachment_folder(&attachments, &note);
        let key = folder.case_key();
        let root = attachments.case_key();
        prop_assert!(key == root || key.starts_with(&format!("{root}/")), "{folder}");
        prop_assert_eq!(VaultPath::new(folder.as_str()).unwrap(), folder.clone());
        let name = crate::session::attachment_name(&folder, &file);
        prop_assert!(folder.join(&name).is_ok(), "{folder} {name}");
    }
}

#[test]
fn r_3_10_25_a_name_that_would_break_a_link_is_refused_and_undone() {
    // Found by `rename_and_move_never_lose_a_link`: `_.png` reads back as a link on its own, but
    // two embeds of it on one line read as emphasis between the underscores, so both links
    // would be lost. The core checks every link after the rewrite and undoes it.
    let note = "# N\n\n![[Work/scan.png]] ![[Work/scan.png]]\n";
    let (mut s, fs) = session(&[("N.md", note)]);
    put(&mut s, &fs, &[("Work/scan.png", b"png")]);
    let history = s.changes(&ChangeFilter::default()).unwrap().len();
    let e = refused(
        &mut s,
        Op::RenameFile {
            path: vp("Work/scan.png"),
            name: "_.png".into(),
        },
    );
    assert_eq!(e.code, "invalid", "{}", e.message);
    assert!(
        e.message
            .starts_with("`N.md` links to `Work/scan.png` in a way that can't be rewritten"),
        "{}",
        e.message
    );
    assert_eq!(e.refusal, None);
    assert_eq!(text(&s, "N.md"), note);
    assert!(fs.exists(&vp("Work/scan.png")).unwrap());
    assert!(!fs.exists(&vp("Work/_.png")).unwrap());
    assert!(
        resolved(&s)
            .iter()
            .all(|(_, _, t)| t.as_deref() == Some("Work/scan.png"))
    );
    // What was written was undone through history, so history shows the attempt and its undo.
    assert!(s.changes(&ChangeFilter::default()).unwrap().len() >= history);
}

#[test]
fn r_3_10_25_a_rename_onto_a_dangling_links_name_repairs_that_link() {
    // Review answer Q1 (docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md),
    // replacing the refusal confirmed on 2026-12-08: `Work/logo.png` was deleted and
    // `![[logo.png]]` points nowhere (R-3.1.68). Renaming `Work/logo 2.png` to `logo.png`
    // makes that link point at the file, and that is the repair the user asked for, not a
    // broken link. The other link follows the file, and Undo restores both.
    let plan = "# Plan\n\n![[logo.png]] ![[Work/logo 2.png]]\n";
    let (mut s, fs) = session(&[("Plan.md", plan)]);
    put(&mut s, &fs, &[("Work/logo 2.png", b"png")]);
    let r = apply(
        &mut s,
        Op::RenameFile {
            path: vp("Work/logo 2.png"),
            name: "logo.png".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Work/logo.png")));
    assert!(fs.exists(&vp("Work/logo.png")).unwrap());
    assert!(
        resolved(&s)
            .iter()
            .all(|(_, _, t)| t.as_deref() == Some("Work/logo.png")),
        "{:?}",
        resolved(&s)
    );
    // The dangling link is left as written; only the link to the file is rewritten.
    assert!(text(&s, "Plan.md").contains("![[logo.png]]"));
    undo_all(&mut s, &r);
    assert_eq!(text(&s, "Plan.md"), plan);
    assert!(fs.exists(&vp("Work/logo 2.png")).unwrap());
}

#[test]
fn r_3_10_25_a_move_onto_a_dangling_links_path_repairs_that_link() {
    // Review answer Q1, 2026-12-21: a move counts the same as a rename.
    let plan = "[[Work/logo.png]] [old](Old/logo.png)\n";
    let (mut s, fs) = session(&[("Plan.md", plan)]);
    put(&mut s, &fs, &[("Old/logo.png", b"png")]);
    let r = apply(
        &mut s,
        Op::MoveFile {
            path: vp("Old/logo.png"),
            folder: "Work".into(),
        },
    );
    assert_eq!(r.created, Some(vp("Work/logo.png")));
    assert!(text(&s, "Plan.md").starts_with("[[Work/logo.png]] "));
    assert!(
        resolved(&s)
            .iter()
            .all(|(_, _, t)| t.as_deref() == Some("Work/logo.png")),
        "{:?}",
        resolved(&s)
    );
    assert!(!fs.exists(&vp("Old/logo.png")).unwrap());
}

#[test]
fn r_3_10_25_a_path_another_files_link_would_switch_to_is_refused_with_that_link() {
    // Review answer Q3 (docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md):
    // `[[logo.png]]` resolves to `C#/logo.png`, the first file of that name in path order
    // (R-3.1.68). A file renamed or moved to `A/logo.png` sorts first, so the link would point at
    // it instead. The rewrite gives such a link its file's path, but `[[C#/logo.png]]` reads as
    // a heading link, so the link stays as written. The op is refused with a true reason the
    // app words itself (not "can't be rewritten"), and nothing stays changed.
    let plan = "# Plan\n\n[[logo.png]] ![[A/x.png]]\n";
    let ops = [
        Op::MoveFile {
            path: vp("Z/logo.png"),
            folder: "A".into(),
        },
        Op::RenameFile {
            path: vp("A/x.png"),
            name: "logo.png".into(),
        },
    ];
    for op in ops {
        let (mut s, fs) = session(&[("Plan.md", plan)]);
        put(
            &mut s,
            &fs,
            &[
                ("C#/logo.png", b"c"),
                ("Z/logo.png", b"z"),
                ("A/x.png", b"x"),
            ],
        );
        let files = fs.list().unwrap().files;
        let e = refused(&mut s, op);
        assert_eq!(e.code, "invalid", "{}", e.message);
        assert_eq!(
            e.refusal,
            Some(Refusal::LinkTakenOver {
                note: "Plan.md".into(),
                link: "logo.png".into(),
            }),
            "{}",
            e.message
        );
        assert_eq!(
            e.message,
            "`Plan.md` links to `logo.png`, which points at another file; moving the file to `A/logo.png` would make that link point at it instead; change that link first, or choose another name"
        );
        assert_eq!(text(&s, "Plan.md"), plan);
        assert_eq!(fs.list().unwrap().files, files);
        assert!(!fs.exists(&vp("A/logo.png")).unwrap());
        assert_eq!(resolved(&s)[0].2.as_deref(), Some("C#/logo.png"));
    }
}

#[test]
fn r_3_10_25_a_link_another_file_could_lose_gets_that_files_path() {
    // The case Q3 contrasts with: where the link can name its file by path, the rewrite does
    // so (R-3.1.59) and the op goes through, every link where it was.
    let plan = "# Plan\n\n[[logo.png]]\n";
    let (mut s, fs) = session(&[("Plan.md", plan)]);
    put(
        &mut s,
        &fs,
        &[("Work/logo.png", b"w"), ("Z/logo.png", b"z")],
    );
    let r = apply(
        &mut s,
        Op::MoveFile {
            path: vp("Z/logo.png"),
            folder: "A".into(),
        },
    );
    assert_eq!(r.created, Some(vp("A/logo.png")));
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\n[[Work/logo.png]]\n");
    assert_eq!(resolved(&s)[0].2.as_deref(), Some("Work/logo.png"));
}

#[test]
fn r_3_10_25_a_lost_link_is_reported_before_a_taken_over_one() {
    // `A.md` holds `[[_.png]]`, which resolves to `X#/_.png` and can't be given that path (it
    // would read as a heading link); the new path `Work/_.png` sorts first and would take it
    // over. `N.md` holds two embeds of `_.png` on one line, which the rewrite can't carry over.
    // The lost link is what is said.
    let (mut s, fs) = session(&[
        ("A.md", "[[_.png]]\n"),
        ("N.md", "![[Work/scan.png]] ![[Work/scan.png]]\n"),
    ]);
    put(
        &mut s,
        &fs,
        &[("Work/scan.png", b"png"), ("X#/_.png", b"x")],
    );
    let e = refused(
        &mut s,
        Op::RenameFile {
            path: vp("Work/scan.png"),
            name: "_.png".into(),
        },
    );
    assert_eq!(e.code, "invalid", "{}", e.message);
    assert_eq!(e.refusal, None);
    assert!(
        e.message
            .starts_with("`N.md` links to `Work/scan.png` in a way that can't be rewritten"),
        "{}",
        e.message
    );
    assert_eq!(text(&s, "A.md"), "[[_.png]]\n");
    // With the lost link gone, the taken-over one is what is said.
    write_text(&mut s, "N.md", "![[Work/scan.png]]\n");
    let e = refused(
        &mut s,
        Op::RenameFile {
            path: vp("Work/scan.png"),
            name: "_.png".into(),
        },
    );
    assert_eq!(
        e.refusal,
        Some(Refusal::LinkTakenOver {
            note: "A.md".into(),
            link: "_.png".into(),
        }),
        "{}",
        e.message
    );
}

/// The files a storage lists, as spelt, under `Work/`, `work/`, `attachments/` or `Docs/`.
fn listed_here(fs: &dyn Fs) -> Vec<String> {
    let mut files: Vec<String> = fs
        .list()
        .unwrap()
        .files
        .iter()
        .map(|p| p.as_str().to_owned())
        .filter(|p| {
            ["Work/", "work/", "WORK/", "attachments/", "Docs/"]
                .iter()
                .any(|f| p.starts_with(f))
        })
        .collect();
    files.sort();
    files
}

/// A folding-storage session (macOS, Windows) with `Work/` holding a note and a file, and
/// `Docs/x.png`, every file known to the session.
fn work_files_on_folding_storage() -> (Session, Arc<crate::vault::FoldingFs>) {
    let (mut s, fs) = session_on(
        Arc::new(crate::vault::FoldingFs::default()),
        &[("Work/Plan.md", "# Plan\n")],
    );
    for (p, bytes) in [("Work/scan.png", b"scan"), ("Docs/x.png", b"xpng")] {
        fs.write_atomic(&vp(p), bytes).unwrap();
    }
    s.file_changed(&[vp("Work/scan.png"), vp("Docs/x.png")])
        .unwrap();
    (s, fs)
}

#[test]
fn r_3_10_25_r_3_10_26_another_spelling_of_a_folder_holding_files_is_refused_where_storage_folds_case()
 {
    // R-3.10.25, R-3.10.26: what is moved or added into `work` would land in `Work/` there, so
    // the session, the index and history would track a path the disk does not have.
    let (mut s, fs) = work_files_on_folding_storage();
    let before = listed_here(&*fs);
    let history = s.changes(&ChangeFilter::default()).unwrap().len();
    let e = refused(
        &mut s,
        Op::MoveFile {
            path: vp("Docs/x.png"),
            folder: "work".into(),
        },
    );
    assert_eq!(e.code, "invalid", "{}", e.message);
    let e = s.add_file("work", "n.txt", b"n", &APP).unwrap_err();
    assert_eq!(e.code, "invalid", "{}", e.message);
    let e = s.add_file("work/sub", "n.txt", b"n", &APP).unwrap_err();
    assert_eq!(e.code, "invalid", "{}", e.message);
    assert_eq!(listed_here(&*fs), before);
    assert_eq!(s.changes(&ChangeFilter::default()).unwrap().len(), history);
    // In the folder as it is spelt, both work.
    apply(
        &mut s,
        Op::MoveFile {
            path: vp("Docs/x.png"),
            folder: "Work".into(),
        },
    );
    s.add_file("Work", "n.txt", b"n", &APP).unwrap();
    assert_eq!(
        listed_here(&*fs),
        ["Work/Plan.md", "Work/n.txt", "Work/scan.png", "Work/x.png"]
    );
}

#[test]
fn r_3_1_59_an_attachment_after_a_case_only_folder_rename_goes_where_the_disk_puts_it() {
    // Regression: after `Work/` was renamed to `WORK/` on storage that folds case, the note's
    // attachments stay in `attachments/Work/` (R-3.1.59), and every later attach from a note
    // in `WORK/` was refused (`invalid`) for a folder the core derived itself. The file now
    // goes into that folder as it is spelt, and the session tracks that path (R-3.10.16).
    let (mut s, fs) = work_files_on_folding_storage();
    let first = s
        .add_attachment(&vp("Work/Plan.md"), "a.png", b"a", &APP)
        .unwrap();
    assert_eq!(first.path, vp("attachments/Work/a.png"));
    apply(
        &mut s,
        Op::RenameFolder {
            from: "Work".into(),
            to: "WORK".into(),
        },
    );
    let added = s
        .add_attachment(&vp("WORK/Plan.md"), "b.png", b"b", &APP)
        .unwrap();
    assert_eq!(added.path, vp("attachments/Work/b.png"));
    assert_eq!(added.link, "![[attachments/Work/b.png]]");
    assert!(
        listed_here(&*fs).contains(&"attachments/Work/b.png".to_owned()),
        "{:?}",
        listed_here(&*fs)
    );
    assert_eq!(fs.read(&added.path).unwrap().unwrap(), b"b");
    // The same bytes again are reused there, not written a second time.
    let again = s
        .add_attachment(&vp("WORK/Plan.md"), "c.png", b"b", &APP)
        .unwrap();
    assert_eq!(again.path, added.path);
    // The session knows the path as the disk spells it.
    let known = s.list_attachments(None).unwrap();
    assert!(
        known.iter().any(|a| a.path == added.path),
        "{:?}",
        known.iter().map(|a| a.path.as_str()).collect::<Vec<_>>()
    );
}

#[test]
fn r_3_6_63_file_info_gives_one_files_size_and_the_notes_linking_to_it_by_title() {
    let (mut s, fs) = session(&[
        ("Work/Plan.md", "# The plan\n\n![[scan.png]]\n"),
        (
            "Home.md",
            "# Home\n\n[see](Work/scan.png) [[Work/other.png]]\n",
        ),
        ("Else.md", "# Else\n\nnothing\n"),
    ]);
    put(
        &mut s,
        &fs,
        &[("Work/scan.png", b"scan"), ("Work/other.png", b"o")],
    );
    let info = s.file_info(&vp("Work/scan.png")).unwrap();
    assert_eq!(info.path, vp("Work/scan.png"));
    assert_eq!(info.size, 4);
    let linked: Vec<(&str, &str)> = info
        .linked_from
        .iter()
        .map(|n| (n.path.as_str(), n.title.as_str()))
        .collect();
    assert_eq!(linked, [("Home.md", "Home"), ("Work/Plan.md", "The plan")]);
    // The same as the whole listing gives for that file.
    let all = s.list_attachments(None).unwrap();
    let listed = all.iter().find(|a| a.path == info.path).unwrap();
    assert_eq!(listed.size, info.size);
    let paths: Vec<VaultPath> = info.linked_from.iter().map(|n| n.path.clone()).collect();
    assert_eq!(listed.linked_from, paths);
    // A note, a missing file and a hidden one are not files the page shows.
    for missing in ["Work/Plan.md", "Work/gone.png", ".allmend/config.toml"] {
        let e = s.file_info(&vp(missing)).unwrap_err();
        assert_eq!(e.code, "notFound", "{missing}: {}", e.message);
    }
    // Deleted by another program since it was listed.
    fs.write_atomic(&vp("Work/late.png"), b"l").unwrap();
    s.file_changed(&[vp("Work/late.png")]).unwrap();
    fs.remove(&vp("Work/late.png")).unwrap();
    assert_eq!(
        s.file_info(&vp("Work/late.png")).unwrap_err().code,
        "notFound"
    );
}
