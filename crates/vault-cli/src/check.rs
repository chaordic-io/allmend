// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend check --code <code>` (R-3.3.93): the sandbox's side of the Connect dialog's "Check
//! connection", with its result as four lines, each ✗ with its fix.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use serde_json::Value;
use vault_core::vault::NativeFs;
use vault_core::vault::presence::Mount;
use vault_core::vault::probe::{self, CheckResult, Line, SandboxOutcome, Timings};

use crate::commands::{Failure, fail, find_root, print};

/// The fix for each line that failed (R-3.3.93), as the app words them in its own language.
pub const FIX_SAME_VAULT: &str = "This folder has no check with that code. Mount the vault's \
     folder (the app shows it) at the folder you pass to --vault, and use the code the app \
     shows now: a code lasts 10 minutes.";
pub const FIX_WRITES: &str = "The app isn't told when the sandbox changes files. It still \
     picks the changes up when it checks for changes by other programs (Settings → Agents), \
     unless that is off.";
pub const FIX_LOCKS: &str = "The vault's write lock doesn't reach across this mount, so the \
     app and the agent could write at the same moment. Mount the vault's folder itself (a bind \
     mount), never a synchronized file share or a named volume.";
/// Not [`NOT_OWNER_HINT`]: that one explains a refused write; a sandbox running as root may
/// write the vault, and then it is the files it creates that belong to another user.
pub const FIX_OWNER: &str = "The sandbox runs as another user, so it can't write the vault, \
     or the files it creates wouldn't be yours. Run it as your own user: with Docker, --user \
     \"$(id -u):$(id -g)\"; with rootless Podman, --userns=keep-id.";

/// Runs the check and prints its lines; exit 0 when every line passed, else 1; 3 when the
/// vault's folder isn't there.
pub fn check(
    given: Option<&Path>,
    code: &str,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let Some(code) = probe::normalise(code) else {
        return Err(fail(
            2,
            format!("`{code}` is not a check code: six letters and digits, as the app shows"),
        ));
    };
    let root = find_root(given)?;
    if !root.join(vault_core::vault::VAULT_DIR).is_dir() {
        return Err(fail(
            3,
            format!(
                "{} is no vault: mount the vault's folder and pass it with --vault",
                root.display()
            ),
        ));
    }
    let fs = NativeFs::new(&root);
    let outcome =
        probe::sandbox(&fs, &code, Timings::default()).map_err(|e| fail(3, e.to_string()))?;
    let value = serde_json::to_value(&outcome).unwrap_or_default();
    print(out, json, &value, text)?;
    Ok(match outcome {
        SandboxOutcome::Checked { result } if result.all_pass() => 0,
        _ => 1,
    })
}

fn mark(line: Line) -> &'static str {
    match line {
        Line::Pass => "✓",
        Line::Fail => "✗",
        Line::NotChecked => "–",
    }
}

fn lines(result: &CheckResult) -> String {
    let rows = [
        (result.same_vault, "same vault", FIX_SAME_VAULT),
        (
            result.writes_reach_app,
            "the agent's writes reach the app",
            FIX_WRITES,
        ),
        (result.locks_shared, "locks shared", FIX_LOCKS),
        (result.owned_by_you, "files owned by you", FIX_OWNER),
    ];
    let mut out = String::new();
    for (line, name, fix) in rows {
        let _ = write!(out, "{} {name}", mark(line)); // writing to a String cannot fail
        match line {
            Line::Fail => {
                let _ = write!(out, "\n  {fix}");
            }
            Line::NotChecked => out.push_str(" (not checked)"),
            Line::Pass => {}
        }
        out.push('\n');
    }
    if let Some(mount) = result.mount {
        out.push_str(&file_system(mount, result.exchange));
    }
    out
}

/// The file system line (R-3.3.93): how the sandbox reaches the folder, and whether the atomic
/// exchange works there.
fn file_system(mount: Mount, exchange: Option<bool>) -> String {
    format!(
        "file system: {}; atomic exchange: {}\n",
        mount.as_str(),
        match exchange {
            Some(true) => "yes",
            Some(false) => "no",
            None => "not checked",
        }
    )
}

/// The outcome as text.
fn text(v: &Value) -> String {
    let result = |key: &str| serde_json::from_value::<CheckResult>(v[key].clone()).ok();
    match v["outcome"].as_str().unwrap_or_default() {
        "not_found" => format!("{} same vault\n  {FIX_SAME_VAULT}\n", mark(Line::Fail)),
        "expired" => {
            "The code expired: start the check again in the app and use its new code.\n".to_owned()
        }
        "not_writable" => format!(
            "{} same vault\n{} files owned by you\n  {FIX_OWNER}\n{}",
            mark(Line::Pass),
            mark(Line::Fail),
            serde_json::from_value::<Mount>(v["mount"].clone())
                .map_or_else(|_| String::new(), |m| file_system(m, None))
        ),
        "no_answer" => format!(
            "The app stopped answering: keep it open, with this vault and the check showing, \
             and run the command again.\n{}",
            result("result").map_or_else(String::new, |r| lines(&r))
        ),
        _ => result("result").map_or_else(String::new, |r| lines(&r)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn r_3_3_93_each_failed_line_carries_its_fix() {
        let result = CheckResult {
            same_vault: Line::Pass,
            writes_reach_app: Line::Fail,
            locks_shared: Line::Fail,
            owned_by_you: Line::NotChecked,
            mount: Some(vault_core::vault::presence::Mount::NineP),
            exchange: Some(false),
            kernel_locks_shared: Some(false),
        };
        let shown = text(&json!({ "outcome": "checked", "result": result }));
        assert_eq!(
            shown,
            format!(
                "✓ same vault\n✗ the agent's writes reach the app\n  {FIX_WRITES}\n✗ locks shared\n  \
                 {FIX_LOCKS}\n– files owned by you (not checked)\nfile system: 9p; atomic exchange: no\n"
            )
        );
        assert!(text(&json!({ "outcome": "not_found" })).contains(FIX_SAME_VAULT));
        assert_eq!(
            text(&json!({ "outcome": "not_writable", "mount": "fuse" })),
            format!(
                "✓ same vault\n✗ files owned by you\n  {FIX_OWNER}\nfile system: fuse; atomic \
                 exchange: not checked\n"
            )
        );
        assert!(text(&json!({ "outcome": "expired" })).contains("expired"));
    }

    #[test]
    fn r_3_3_93_no_answer_says_what_the_sandbox_could_tell_alone() {
        let alone = CheckResult {
            same_vault: Line::Pass,
            writes_reach_app: Line::NotChecked,
            locks_shared: Line::NotChecked,
            owned_by_you: Line::NotChecked,
            mount: Some(Mount::Local),
            exchange: Some(true),
            kernel_locks_shared: None,
        };
        assert_eq!(
            text(&json!({ "outcome": "no_answer", "result": alone })),
            "The app stopped answering: keep it open, with this vault and the check showing, and \
             run the command again.\n✓ same vault\n– the agent's writes reach the app (not \
             checked)\n– locks shared (not checked)\n– files owned by you (not checked)\nfile \
             system: local; atomic exchange: yes\n"
        );
    }

    #[test]
    fn r_3_3_93_the_owner_fix_names_the_sandbox_s_user_as_the_app_does() {
        // The app's connect.probe.owner.fix: a root container may write the vault, and then the
        // files it creates are another user's; the vault's own files are the person's.
        assert!(FIX_OWNER.starts_with("The sandbox runs as another user"));
        assert_ne!(FIX_OWNER, vault_core::vault::NOT_OWNER_HINT);
    }
}
