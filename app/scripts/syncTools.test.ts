// SPDX-License-Identifier: AGPL-3.0-or-later
// Using Allmend with file sync tools (R-3.6.144; docs/proposals/bring-your-own-sync.md): what the
// help page claims is what vault-core and the CLI do. Each claim is pinned to the code that makes
// it true, so a change there fails here until the page is changed too.
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(import.meta.dirname, "..", "..");
const read = (path: string): string => readFileSync(join(root, path), "utf8");

const help = read("docs/help/using-allmend-with-sync-tools.md");
const templates = read("crates/vault-core/src/vault/templates.rs");
const detect = read("crates/vault-core/src/sync_tools/detect.rs");
const copies = read("crates/vault-core/src/sync_tools/copies.rs");
const tools = read("crates/vault-core/src/sync_tools/mod.rs");
const git = read("crates/vault-core/src/sync_tools/git.rs");
const cli = read("crates/vault-cli/src/cli.rs");
const lint = read("crates/vault-core/src/lint/mod.rs");
const mcp = read("crates/vault-mcp/src/service.rs");
const device = read("crates/vault-core/src/vault/device/mod.rs");
const notes = read("docs/release-notes/0.1.0.md");

describe("the sync-tools help page claims what is built", () => {
  it("R-3.3.117: git leaves `/local/` alone through the .gitignore Allmend writes", () => {
    expect(templates).toMatch(/pub const GITIGNORE: &str = "[^"]*\\n\/local\/\\n";/);
    expect(help).toContain("`.allmend/.gitignore` with `/local/`");
  });

  it("R-3.3.119, R-3.3.120: init --git writes the attributes line and the driver with its full path", () => {
    expect(git).toContain('pub const ATTRIBUTES_LINE: &str = "*.md merge=allmend";');
    expect(help).toContain("`*.md merge=allmend`");
    expect(git).toContain('format!("{quoted} merge-driver %O %A %B %P")');
    expect(help).toMatch(/`allmend merge-driver %O\s+%A %B %P`/);
    expect(cli).toContain("#[arg(long, requires = \"git\")]\n        dry_run: bool,");
    expect(help).toContain("allmend init --git\n");
    expect(help).toContain("--dry-run` shows it without writing");
  });

  it("R-3.3.118: the Syncthing line has the shape Allmend shows", () => {
    expect(detect).toContain('line.push_str(concat!("/", vault_dir!(), "/local*"));');
    expect(help).toMatch(/\n {3}\/Notes\/\.allmend\/local\*\n/);
  });

  it("R-3.3.118: the Dropbox attributes are the ones Allmend sets", () => {
    expect(detect).toContain('const DROPBOX_IGNORED: &str = "user.com.dropbox.ignored";');
    expect(detect).toContain('const DROPBOX_IGNORED: &str = "com.dropbox.ignored";');
    expect(detect).toContain('const FILE_PROVIDER_IGNORED: &str = "com.apple.fileprovider.ignore#P";');
    expect(help).toContain("`xattr -w com.dropbox.ignored 1 .allmend/local`");
    expect(help).toContain("`xattr -w 'com.apple.fileprovider.ignore#P' 1 .allmend/local`");
    // `attr -s` writes the `user.` namespace on Linux, which is the name Allmend sets there.
    expect(help).toContain("`attr -s com.dropbox.ignored -V 1 .allmend/local`");
    expect(help).toContain("-Stream com.dropbox.ignored -Value 1");
  });

  it("R-3.3.118: only git, Syncthing and Dropbox can leave the folder out", () => {
    const can = [...tools.matchAll(/tool: SyncTool::(\w+),[\s\S]*?can_exclude: (true|false),/g)].map(
      (m) => [m[1], m[2]],
    );
    expect(Object.fromEntries(can)).toEqual({
      Git: "true",
      Syncthing: "true",
      Dropbox: "true",
      IcloudDrive: "false",
      Onedrive: "false",
      GoogleDrive: "false",
    });
    // Worded not to dissuade anyone, the fact kept (decision
    // 2026-12-11-the-sync-notice-says-allmend-works-with-icloud-drive-onedriv).
    expect(help).toContain("**iCloud Drive, OneDrive and Google Drive** sync that folder too, as they can't leave one folder\n  out.");
  });

  it("R-3.1.86: the example copy names are the patterns Allmend recognises", () => {
    expect(copies).toContain('form: "{stem} ({any}conflicted copy{any}){ext}"');
    expect(copies).toContain('form: "{stem}.sync-conflict-{ymd}-{hms}-{id7}{ext}"');
    expect(copies).toContain('form: "{stem} {n}{ext}"');
    expect(copies).toContain('form: "{stem}-{host}{ext}"');
    for (const example of [
      "`Plan (Sam's conflicted copy 2026-12-03).md`",
      "`Plan.sync-conflict-20261203-101500-ABCDEF7.md`",
      "`Plan 2.md`",
      "`Plan-LAPTOP.md`",
    ]) {
      expect(help).toContain(example);
    }
    // Uncertain tools count only in their own folder.
    expect(copies).toContain(".filter(|p| p.sure || at.active.contains(&p.tool))");
  });

  it("R-3.1.86: a OneDrive name of no known computer stays a note, and lint only mentions it", () => {
    // `{host}` must be a known computer's name for the copy to be one for certain.
    expect(copies).toContain("host.is_none_or(|h| hosts.iter().any(|known| known.eq_ignore_ascii_case(h)))");
    expect(lint).toContain('Self::PossibleSyncConflictCopy => "possible-sync-conflict-copy"');
    expect(lint).toMatch(/\| Self::PossibleSyncConflictCopy => Severity::Info/);
    expect(help).toContain("A\nOneDrive copy must also end in the name of a computer that uses the vault");
    expect(help).toContain("`allmend lint` only mentions that it may be a\ncopy.");
  });

  it("R-3.1.86, R-3.1.87, R-3.3.40: lint and MCP's lint list copies and markers", () => {
    expect(lint).toContain('Self::SyncConflictCopy => "sync-conflict-copy"');
    expect(lint).toContain('Self::GitConflictMarkers => "git-conflict-markers"');
    expect(mcp).toContain('name: "lint"');
    expect(help).toContain("`sync-conflict-copy`");
    expect(help).toContain("`git-conflict-markers`");
  });

  it("R-3.3.122, R-3.6.153: git tracking .allmend/local is noticed, linted and its fix shown, never run", () => {
    expect(tools).toContain('pub const UNTRACK_LOCAL: &str = concat!("git rm -r --cached ", vault_dir!(), "/local");');
    expect(help).toContain("\n```\ngit rm -r --cached .allmend/local\n```\n");
    expect(help).toContain("run once in the vault's folder, then committed");
    expect(lint).toContain('Self::GitTracksLocalState => "git-tracks-local-state"');
    expect(help).toContain("`allmend lint` reports it as `git-tracks-local-state`");
    // Read from the index file: nothing in vault-core runs git, so nothing runs the fix.
    const index = read("crates/vault-core/src/sync_tools/git_index.rs");
    for (const source of [git, index, read("crates/vault-core/src/session/sync_conflicts.rs")]) expect(source).not.toMatch(/Command::new/);
    expect(help).toContain("Allmend shows the command but never runs it for you.");
    expect(help).toContain("or finds git already tracking that folder");
  });

  it("R-3.3.116: another computer's state is never moved or deleted", () => {
    expect(device).toContain("Nothing is moved");
    expect(device).not.toMatch(/fn set_aside|remove_dir_all/);
    expect(help).toContain("It never moves or deletes another computer's files.");
  });

  it("R-3.6.144: the release notes link the help page and claim only what it says", () => {
    expect(notes).toContain("(../help/using-allmend-with-sync-tools.md)");
    expect(notes).toContain("out of Dropbox for a new vault");
    expect(help).toContain("Allmend sets this up by itself for a new vault");
  });
});
