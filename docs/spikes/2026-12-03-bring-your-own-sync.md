# Spike: bring your own sync (Syncthing and git run for real, the others from their docs)

Date: 2026-12-03. Step 1 of docs/proposals/bring-your-own-sync.md. Run by an agent in the Debian 12
dev container, with rootless Podman 5.7.0 behind the Docker CLI.

- **Syncthing:** v2.1.7 "Hafnium Hornet", image `docker.io/syncthing/syncthing:2.1.7`.
  - Two instances, A and B, ran in one container (`byos-st`, removed afterwards). Each had its own
    `--home` and folder `/st/<n>/sync`. They were peered over `tcp://127.0.0.1:2200{1,2}`, with
    discovery, relays, NAT and usage reporting off.
  - Folder defaults were left alone: `fsWatcherDelayS` 10, `rescanIntervalS` 3600, `maxConflicts`
    10, no versioning.
  - "Disconnected" means each side paused the other with `POST /rest/system/pause?device=`.
- **git:** 2.39.5, with `GIT_CONFIG_GLOBAL=/dev/null`. It used a bare repository and two clones in
  `/tmp/claude-1000/byos-spike/git`.
- **Dropbox, iCloud Drive, OneDrive and Google Drive:** from vendor pages only, all read
  2026-12-03. Nothing was run.

The scripts are in `/tmp/claude-1000/byos-spike/`, which is scratch and is not kept.

## In short

- **Syncthing conflict copies:** `<base>.sync-conflict-<YYYYMMDD>-<HHMMSS>-<ID7>.<ext>`.
  - `<base>` is the name up to the **last** dot: `a.b.md` gives `a.b.sync-conflict-….md`. A name with
    no extension gets no extension: `NOEXT.sync-conflict-…`.
  - The time is the local clock when the copy is made, not when the edit was made.
  - `<ID7>` is the first 7 characters of the device ID that made the **winning** (newer) version,
    not of the copy's author.
  - The older edit becomes the copy, on both machines, in the same folder as the note.
- **Syncthing loses edits to conflict copies.**
  - A conflict on an existing copy makes no new copy: the older edit is deleted (observed, and in the
    source).
  - Beyond `maxConflicts` (10), the oldest copies of a file are deleted.
  - So Allmend must resolve copies quickly, and must never ask people to edit a copy.
- **Moving `.allmend/local` aside propagates as a rename. This contradicts §3.2.** B ran
  `mv .allmend/local .allmend/local.from-A-…`. Within 12 s, A's live `local/` files were renamed to
  `local.from-A-…` on A too, and B's new `device.json` arrived in A's `local/`. A would then see a
  foreign stamp and move its folder aside in turn.
- **A foreign lock folder does arrive, with a frozen record.** Its record shows up about 10 to 15 s
  after the lock folder is made, if the holder rewrites slower than every few seconds. At one
  rewrite per second (R-3.3.7's beat), it never arrived in 80 to 100 s, because Syncthing holds back
  paths that keep changing. When it arrives, its beat does not move, so by R-3.3.7 the other
  machine breaks it 10 s later. In one run, that break did not delete the holder's live record.
- **The history log gets conflict copies.** Appended on both sides at once, `log.jsonl` ends up
  with one side's lines. The other side's lines are in `log.sync-conflict-…jsonl`, on both machines.
- **`.stignore` works.** `/.allmend/local` and `/vault/.allmend/local` stopped all new traffic.
  - Files synced before the ignore stay where they are.
  - `.stignore` is not synced, so it must be added on every device.
- **Allmend's atomic write is one change.** Syncthing logs one "Synced file" and syncs neither a
  delete nor the temp file.
  - A temp file that lives longer than the watcher delay (16 s here) is synced, then renamed over.
  - Syncthing's own temp files are `.syncthing.<name>.tmp`, beside the target.
- **git:** the conflict markers, the custom driver's contract and the `.allmend/.gitignore` all
  behave as the proposal says. Two things to note:
  - The driver runs on merge, rebase and cherry-pick. On rebase, `%A` is the upstream and `%B` is the
    local commit.
  - A clone without the driver on PATH gets a conflict with **our side only** in the file and no
    markers.
- **Dropbox:** the docs confirm the ignore attribute (`com.dropbox.ignored`). Caveats:
  - macOS File Provider needs a different attribute.
  - Ignoring an item that was already synced **deletes it from dropbox.com and the other devices**.
  - Team accounts are excluded on macOS.
  - Online-only folders can't be ignored.
  - The exact conflicted-copy name is not documented.

## 1. Syncthing (run)

### 1.1 Conflict copies

The run went like this:

1. `Note.md`, `a.b.md`, `NOEXT` and `sub/Note.md` were synced.
2. The devices were paused.
3. A wrote "edit on A" at 11:47:04, and B wrote "edit on B" at 11:47:06.
4. The devices were resumed. The result was the same on both sides:

```
./NOEXT                                         [base|edit on B|]
./NOEXT.sync-conflict-20261203-114724-KEKKKAO   [base|edit on A|]
./Note.md                                       [base|edit on B|]
./Note.sync-conflict-20261203-114724-KEKKKAO.md [base|edit on A|]
./a.b.sync-conflict-20261203-114724-KEKKKAO.md  [base|edit on A|]
./sub/Note.sync-conflict-20261203-114724-KEKKKAO.md [base|edit on A|]
```

- A's ID begins `YLMMHKC`, and B's begins `KEKKKAO`.
- The copy holds A's (older) edit but carries B's short ID. In a second round with the order
  reversed, it was `Note.sync-conflict-20261203-114747-YLMMHKC.md` holding B's edit.
- `114724` is when the conflict was handled, 18 s after the edits.
- The copy keeps the loser's mtime.

This matches `conflictName` in the Syncthing source (lib/model/folder_sendrecv.go at v2.1.7):

```go
return name[:len(name)-len(ext)] + time.Now().Format(".sync-conflict-20060102-150405-") + lastModBy + ext
```

- `ext` is `filepath.Ext`, the part from the last dot.
- `lastModBy` is the incoming file's `ModifiedBy`, a 7-character short ID (lib/protocol/deviceid.go).
- The docs give the same pattern: `<filename>.sync-conflict-<date>-<time>-<modifiedBy>.<ext>`. They
  say the older mtime loses, and on equal mtimes the device with "the larger value of the first 63
  bits" of its ID loses (https://docs.syncthing.net/users/syncing.html, read 2026-12-03).

**A conflict on a conflict copy.** Both sides edited `Note.sync-conflict-…-KEKKKAO.md` while
disconnected. No second-level copy appeared. The newer edit ("A edits the copy") stayed, and
**B's edit was gone on both machines**. The source agrees: `isConflict(name)` is true for any name
containing `.sync-conflict-`, and the code logs "Conflict on existing conflict copy; not copying
again" and removes the local file. The same function deletes copies beyond `maxConflicts`, oldest
names first.

### 1.2 `.allmend/local/` synced

| Test | Observed |
|---|---|
| `write.lock`, `history/log.jsonl`, `search/seg1..3` created on A | On B within 1 s of a scan. On their own, about 10 s (the watcher delay). |
| `search/seg1` rewritten (temp then rename) every 1 s for 30 s | B kept the old version throughout. `seg1 v30` arrived 10 s after the last change. |
| Lock folder: `write.lock.d/owner-tokA.json` rewritten every **1 s** for 30, 80 and 100 s (rename and plain write), then the folder removed | **B never saw the folder or the record.** |
| The same, rewritten every **5 s** for 60 s | The record (seq 3) arrived on B at +14 s and **never updated after that**. The folder was deleted on B at +72 s, 12 s after A removed it. It did not come back. |
| B "breaks" the arrived lock (rm record, rmdir) while A still holds it with 5 s beats | A's record stayed on A. B's delete did not win over A's newer versions, and A's later beats did not reach B. In the logs, B's pulls failed repeatedly with `WRN Failed to sync … error="syncing: finishing: pull: no such file"` (the source file changed under it). Once A released, the folder was gone on both sides. |
| `history/log.jsonl` appended on both sides at once (40 lines each, every 0.5 s, connected) | `log.jsonl` has B's 41 lines on both machines, and `log.sync-conflict-20261203-115618-KEKKKAO.jsonl` has A's 41. **A's own log lost its own lines** (they are only in the copy). |
| B: `mv .allmend/local .allmend/local.from-A-2026-12-03; mkdir local; write local/device.json` | A at +12 s: every file under `local/` renamed to `local.from-A-2026-12-03/` (A's log: `INF Renamed file … .allmend/local.from-A-2026-12-03/write.lock`, `Deleted directory … .allmend/local/history`). A's `local/` was left holding **B's `device.json`**. |
| `.stfolder` | A folder (not a file) at the root, created by Syncthing. Never listed by Allmend, because it is hidden. |
| `.stversions` | Not created, because versioning is off by default. With versioning on it is a hidden folder at the root (docs). |

The watcher batches changes for 10 s before it scans, and it holds back paths that change again
during that time. The docs add that deletes are "further delayed for 1min"; we saw 12 s for a
folder deletion. So:

- **A record rewritten every second never travels.**
- **A short hold (Allmend's usual sub-second write) never travels.** Only a hold that stops beating
  for at least about 10 s, which is a stale lock, is likely to be copied.

### 1.3 `.stignore`

The file at the root of the synced folder, on **both** devices, held:

```
/.allmend/local
/vault/.allmend/local
```

- A then created `local/write.lock.d/owner-x.json`, `local/history/log.jsonl` and a note, at the
  root and in `vault/`.
- B received both `N.md` files and `vault/.allmend/.gitignore`, and nothing under either
  `.allmend/local`.
- B's own new lock folder did not reach A.
- `.allmend/local/write.lock`, synced before the ignore, stayed on B. The docs say the same:
  ignored files "remain in the global view" and are not deleted.
- The docs (https://docs.syncthing.net/users/ignoring.html, read 2026-12-03) add:
  - The file "must be placed in the root of the synced folder".
  - "The `.stignore` file itself will never be synced to other devices".
  - `#include <file>` exists.
  - A leading `/` anchors a pattern to the folder root.
  - `(?d)` lets Syncthing delete ignored files that block a folder deletion. This matters if a person
    deletes a vault folder on another machine.

### 1.4 Atomic writes

- Allmend's pattern is to write `.allmend-tmp-123`, `fsync`, rename it over `N.md`, then `fsync` the
  folder. B's log shows one line, `INF Synced file … file.name=N.md`, with no temp file and no delete.
  The watcher's 10 s batch absorbs the rename.
- A temp file left for 16 s **was** synced (`Synced file … .allmend-tmp-slow`). The rename then
  reached B as `Renamed file … N.md`.
- While pulling a 200 MB file, B had `.syncthing.big.bin.tmp` next to the target. Allmend's watcher
  already skips hidden names.

## 2. git (run)

Two clones of a bare repository. Both changed `line 2` of `Note.md`, and then one ran `git pull`.

- **Merge, default style:** `<<<<<<< HEAD` / ours / `=======` / theirs, then
  `>>>>>>> 7f5d4d4401d73f04887abbbe97150e941c446d5a`. After `git pull`, the label is the full SHA
  of the fetched commit. After `git merge origin/main`, it is `>>>>>>> origin/main`.
- **`merge.conflictStyle=diff3` and `zdiff3`:** the same, plus `||||||| cb3798c` and the base line
  before `=======`.
- **`pull.rebase=true`:** `<<<<<<< HEAD` holds the **upstream** side, and the local commit is
  `>>>>>>> c93c59b (two edits)` (short SHA and subject). The sides are swapped compared with a merge.
- The marker lines are always 7 characters, the default `%L`.

**Custom driver.** The setup was `.gitattributes` `*.md merge=allmend`, with
`merge.allmend.name "Allmend merge"` and `merge.allmend.driver "spike-merge %O %A %B %P %L"`.

- `%O`, `%A` and `%B` are temp files in the work tree's top folder, named like
  `.merge_file_9IC5VO`. `%P` is the repository path (`Note.md`, or `vault/notes/N.md`). `%L` is `7`.
  The driver runs with the top folder as its working directory.
- Exit 0 gives a clean merge commit containing what the driver wrote into `%A`.
- Exit 1 gives `CONFLICT (content)` and status `UU`. The work tree holds the driver's output, not
  git's markers.
- **Rebase** (`pull.rebase=true`) runs the driver too, with `%A` as upstream ("from ONE") and `%B` as
  the replayed local commit ("from TWO"). **Cherry-pick** runs it too.
- **The driver is not on PATH:**
  - git runs the command through `sh`, which prints `spike-merge: not found`. Exit 127 counts as a
    conflict (gitattributes(5): above 128 is a failure).
  - Result: `CONFLICT`, with the file holding **only our side and no markers**. The other side is
    only in the index (stage 3).
- **The attribute names a driver that isn't configured:**
  - With no `[merge "allmend"]` section at all, as on a fresh clone, git falls back to the built-in
    text merge with markers. The docs don't say so; this was observed.
  - With `merge.allmend.name` set but no `driver`, git stops with
    `fatal: custom merge driver allmend lacks command line.`
- **`.gitattributes` in a subfolder:** `vault/.gitattributes` with `*.md merge=allmend` applied to
  `vault/notes/N.md` but not to `top.md` (`git check-attr merge`).
  - gitattributes(5) says the closer file wins (https://git-scm.com/docs/gitattributes, read
    2026-12-03).
  - The driver contract quoted there: "leave the result of the merge in the file named with `%A`…
    exit with zero status if it managed to merge them cleanly, or non-zero if there were
    conflicts… higher than 128… the merge results in a failure". `%S`, `%X` and `%Y` pass the
    labels.
- **`.allmend/.gitignore` with `local/`:**
  - `git check-ignore -v` shows `.allmend/.gitignore:1:local/` for `.allmend/local/write.lock` and
    `write.lock.d/owner-t.json`.
  - The same works for `v/.allmend/local/x` when the vault is a subfolder.
  - The already tracked `.allmend/local/history/log.jsonl` stayed tracked (`M`), as gitignore(5)
    says (https://git-scm.com/docs/gitignore, read 2026-12-03).
  - `local/`, with no leading slash, would also match a `local/` folder deeper inside `.allmend/`.
    `/local/` is exact.

## 3. Dropbox, iCloud Drive, OneDrive, Google Drive (documentation, read 2026-12-03)

**Dropbox**

- **The ignore attribute** (https://help.dropbox.com/sync/ignored-files) is confirmed:
  - macOS: `xattr -w com.dropbox.ignored 1 <path>`.
  - Linux: `attr -s com.dropbox.ignored -V 1 <path>`.
  - Windows: `Set-Content -Path <path> -Stream com.dropbox.ignored -Value 1`.
  - macOS with File Provider (`~/Library/CloudStorage/Dropbox…`) uses a different attribute,
    `xattr -w 'com.apple.fileprovider.ignore#P' 1 <path>`, or Finder's "Do Not Sync". Undoing it
    removes both attributes.
  - The Linux name stored is not stated. Dropbox's extended-attributes page says Linux names carry a
    `user.` prefix, and `attr -s` writes to the `user.` namespace. So the stored name is
    `user.com.dropbox.ignored`, which is **inferred, not confirmed**.
- **Limits** on the same page:
  - Ignoring an already synced item means "it will be deleted from the Dropbox server and your other
    devices". The local copy stays.
  - "Online-only files, and folders containing online-only files can't be ignored."
  - On macOS, "not available on team accounts".
  - It doesn't work if the Dropbox folder was moved from its default place.
- `rules.dropboxignore` (https://help.dropbox.com/sync/how-to-prevent-files-from-syncing) sits in
  the Dropbox root and "doesn't sync between devices". It does not remove files already synced, and
  team accounts can't use it.
- **Conflicted copy** (https://help.dropbox.com/organize/conflicted-copy): "The editor's username,
  "conflicted copy", and the save date will be added to the filename."
  - "The last version saved will always appear as the conflicted copy."
  - The page gives no time, no device and no literal example. The form
    `Note (Jane Smith's conflicted copy 2026-12-03).md` is **not confirmed**.
- **Other suffixes:**
  - "(Case Conflict)": https://help.dropbox.com/organize/case-conflict
  - "selective sync conflict", on folders: https://help.dropbox.com/installs-integrations/sync-uploads/selective-sync-conflict
  - "(Whitespace Conflict)": https://help.dropbox.com/organize/whitespace-conflict, seen only in
    search results.
  - "(1)" duplicates and "(Ignored Item Conflict)": **not confirmed**.
- **`info.json`** (https://help.dropbox.com/installs/locate-dropbox-folder):
  - Location: `~/.dropbox/info.json` on macOS and Linux; `%APPDATA%\Dropbox\info.json` or
    `%LOCALAPPDATA%\Dropbox\info.json` on Windows.
  - Shape: `{"personal": {"path", "host", "is_team", "subscription_type"}, "business": {…}}`, where
    `business` is present only when linked.

**iCloud Drive**

- `.nosync`: only Apple's archived iCloud Design Guide documents it ("does not transfer them to the
  server"). Whether it holds for iCloud Drive today is **not confirmed**
  (https://developer.apple.com/library/archive/documentation/General/Conceptual/iCloudDesignGuide/Chapters/iCloudFundametals.html).
- **Duplicates:** after offline edits, a dialog asks which versions to keep. Each version kept after
  the first is numbered: "Seven Wonders" and "Seven Wonders 2". Versions not kept are deleted on all
  devices (https://support.apple.com/guide/mac-help/mh40780/mac). So `Note 2.md` is right for that
  flow. What happens without the dialog, with files written by other programs, is **not confirmed**.
- **"Optimize Mac Storage"** moves files to iCloud when space is needed
  (https://support.apple.com/guide/mac-help/store-files-in-icloud-drive-mchle5a61431/mac).
  - Evicted files become "dataless", and only uploaded files can be evicted (WWDC21,
    https://developer.apple.com/videos/play/wwdc2021/10182/).
  - `.Note.md.icloud` placeholder files, and a move to dataless files at Sonoma: **not confirmed**
    (forum posts only).
  - The path `~/Library/Mobile Documents/com~apple~CloudDocs/`: **not confirmed** officially (Apple
    developer forums only).
  - Desktop and Documents can be moved into iCloud Drive (https://support.apple.com/en-us/109344).
    So a vault in `~/Documents` may be in iCloud without the person knowing.

**OneDrive**

- **No ignore inside a synced folder for personal accounts:** no official page offers one. That is
  not proof there is none.
- For business accounts, admins have two policies (https://learn.microsoft.com/en-us/sharepoint/use-group-policy):
  - "Exclude specific kinds of files from being uploaded" (`EnableODIgnoreListFromGPO`). It blocks new
    files only.
  - `EnableODIgnoreFolderListFromGPO`, which is not retroactive.
- **Conflicts** (https://learn.microsoft.com/en-us/troubleshoot/sharepoint/sync/troubleshoot-sync-issues):
  "the copy on your computer has your device name appended to the file name such as
  Report-JOHNS-SURFACE.txt".
  - Up to 5 conflict versions are kept for non-Office files. Office files are resolved inside
    Office.
  - The page is written for work and school accounts. Personal accounts: **not confirmed**.
- **Files On-Demand** is on by default.
  - Windows: online-only files, "Always keep on this device" and "Free up space"
    (https://support.microsoft.com/en-us/onedrive/save-disk-space-with-onedrive-files-on-demand-for-windows).
  - macOS: always on since Monterey 12.1, using File Provider
    (https://support.microsoft.com/en-us/onedrive/save-disk-space-with-onedrive-files-on-demand-for-mac).
- **Detection** (env `OneDrive`, `OneDriveConsumer` and `OneDriveCommercial`; registry
  `HKCU\Software\Microsoft\OneDrive\Accounts\{Personal|Business1}\UserFolder`; macOS
  `~/Library/CloudStorage/OneDrive-*`): **not confirmed** officially (Microsoft Q&A only).

**Google Drive for desktop**

- **Conflicts:** "If the content in a file differs from what's in the cloud, Drive for desktop keeps
  both" (https://support.google.com/drive/answer/13401938). The copy's name is **not confirmed**.
  Files it can't upload go to "Lost and Found"
  (https://support.google.com/drive/answer/2565956).
- **No ignore inside a synced folder.** Only the choice of which local folders to mirror
  (https://support.google.com/drive/answer/16631477).
- **Streaming vs mirroring:** streaming (the default) downloads on open; mirroring keeps a full copy.
  Local folders can only be mirrored.
- **Paths:** on macOS, under `~/Library/CloudStorage/` (https://support.google.com/a/answer/7491144).
  The exact `GoogleDrive-<email>/My Drive` name is **not confirmed**. On Windows the default drive
  letter is `G:`. There is no Linux client (https://support.google.com/drive/answer/2375082).

## 4. Conflict-copy name patterns

| Tool | Pattern | Example | Original's name | Source |
|---|---|---|---|---|
| Syncthing | `<stem>.sync-conflict-<YYYYMMDD>-<HHMMSS>-<ID7>[.<ext>]`, where `<stem>` is the name up to the last dot and `<ID7>` is `[A-Z2-7]{7}` | `a.b.sync-conflict-20261203-114724-KEKKKAO.md`, `NOEXT.sync-conflict-20261203-114724-KEKKKAO` | Remove `.sync-conflict-\d{8}-\d{6}-[A-Z2-7]{7}` (same folder) | observed v2.1.7; source `conflictName`; docs.syncthing.net/users/syncing.html |
| Dropbox | `<stem> (<user>'s conflicted copy <YYYY-MM-DD>).<ext>` **(not confirmed)**; also `<name> (Case Conflict)`, `<folder> (Selective Sync Conflict)` | `Note (Jane Smith's conflicted copy 2026-12-03).md` (not confirmed) | Remove ` \(.+'s conflicted copy \d{4}-\d{2}-\d{2}( \d+)?\)` (the regex is a guess, to be checked by hand) | help.dropbox.com/organize/conflicted-copy (text only, no example) |
| iCloud Drive | `<stem> <N>.<ext>`, N ≥ 2 | `Note 2.md` | Remove ` \d+` before the extension, **only if** `<stem>.<ext>` exists; `Chapter 2.md` is a real name | support.apple.com/guide/mac-help/mh40780/mac (dialog flow) |
| OneDrive | `<stem>-<DEVICENAME>.<ext>` | `Report-JOHNS-SURFACE.txt` | Remove `-<this or another known device name>`, **only if** the original exists | learn.microsoft.com/…/troubleshoot-sync-issues (work/school) |
| Google Drive | not documented | not confirmed | not confirmed | support.google.com/drive/answer/13401938 ("keeps both") |
| git | markers in the file: `<<<<<<< <label>`, optional `\|\|\|\|\|\|\| <base>`, `=======`, `>>>>>>> <label>` | `>>>>>>> 7f5d4d44… `, `>>>>>>> origin/main`, `>>>>>>> c93c59b (two edits)` | The same file; on rebase the sides are swapped | observed git 2.39.5 |

## 5. What this means for the design

- **§3.1, git: confirmed.**
  - `.allmend/.gitignore` with `local/` works, also for a vault in a subfolder.
  - Already tracked files stay tracked, so `init --git` should also suggest
    `git rm -r --cached .allmend/local` when some are.
  - Prefer `/local/` to `local/`.
- **§3.1, Syncthing: confirmed.** One `.stignore` line per vault, anchored with `/`, on every device.
  The help page must say "on each computer", because `.stignore` isn't synced.
- **§3.1, Dropbox: confirmed with caveats.**
  - The attribute is `com.dropbox.ignored`, but under macOS File Provider it is
    `com.apple.fileprovider.ignore#P`.
  - Setting it on an already synced `.allmend/local` **deletes it from the server and the other
    devices**. That is fine for one machine's state, but the other machine's live `.allmend/local`
    would then be deleted under it. This has the same effect as the rename below.
  - It is not available for macOS team accounts or for online-only folders.
  - This weighs on §Q2 (a): the owner should know about the deletion.
- **§3.2, moving `.allmend/local` aside: contradicted for Syncthing, and most likely for every
  two-way sync tool.**
  - The move propagates as a rename. The other machine's **live** folder is renamed under it: its
    `write.lock` file moves away while it may be flock-held, its history log moves, and the new
    `device.json` arrives in its place.
  - The other machine then sees a foreign stamp and moves its own folder aside. The two machines
    ping-pong.
  - The design needs one of these instead:
    - (i) Never move the folder; rebuild in place. The history log has to be handled separately
      (see below).
    - (ii) Keep per-device state under a per-device name, such as `.allmend/local/<device-id>/` or
      `.allmend/local-<device-id>/`. Then two machines never touch the same paths and nothing needs
      moving. `.gitignore` and `.stignore` patterns would change to match.
    - (iii) §Q1 (b): move everything but the lock out of the vault.
  - Option (ii) also fixes the lock and the log. This is for the owner and the step-2 design; the
    spike doesn't settle it.
- **§3.2, the lock: confirmed that a foreign lock can arrive**, but only a lock that has been
  unchanged for about 10 s or more, which is a stale one. Live holds with 1 s beats never travelled.
  - The device-id test ("another device's record is stale at once") is right and cheap.
  - It is still needed: a record that arrives makes the local holder's "the folder holds nothing
    else" check fail (R-3.3.7). The holder would see a conflict on every write until the record is
    removed.
  - Breaking the foreign lock on B did not delete A's live record in our run. A per-device lock
    folder (option ii) avoids the question entirely.
- **History log: contradicted ("wasted traffic" understates it).** With both machines writing,
  Syncthing keeps one side's `log.jsonl` and moves the other's into `log.sync-conflict-…jsonl`.
  Allmend would read only the winner's history, so undo and "who changed what" lose the other
  machine's records. They are not deleted, but they are invisible, and after 10 conflicts the oldest
  are deleted.
  - Option (ii) fixes it.
  - Otherwise, `history/` must at least read sibling `*.sync-conflict-*` logs, or be treated as lost.
- **§3.3, conflict copies as data: confirmed for Syncthing**, which has an exact, unambiguous
  pattern (table §4).
  - The Dropbox pattern must be checked by hand.
  - iCloud's ` 2` and OneDrive's `-<DEVICE>` are ambiguous with real names. They need "the original
    exists" plus, for OneDrive, a known device-name list. The property test "ordinary note names
    never match" cannot hold for them without that context.
  - Syncthing deletes a copy that is edited on two machines and drops old copies. So the card should
    resolve quickly, and the help page should say not to edit copies.
- **§3.4, merge driver: confirmed.**
  - Exit 0 with our callout is what makes `git pull` not stop.
  - The driver must handle being called on rebase and cherry-pick, where `%A` and `%B` are upstream
    and local. Its callout labels should come from `%X` and `%Y` (or `%S`), not assume "ours =
    this machine".
  - A clone without `allmend` on PATH falls back to a conflict with **our side only and no markers**
    (other side in index stage 3).
  - A clone without the `[merge "allmend"]` config gets plain git markers, which §3.3's marker
    reading covers.
  - The help page should say to run `allmend init --git` on every clone.
- **Atomic writes:** confirmed to be one change for Syncthing (the 2026-11-25 decision holds). A
  stray `.allmend-tmp-*` left by a crash would be synced, so the startup clean-up of old temp files
  matters.

## 6. Unverified, for the owner to check by hand

**Dropbox** (macOS and Windows)

- [ ] Edit `Note.md` on two machines while one is offline, then reconnect. Note the exact copy name:
      the user part, the date format, any time, any ` (1)`.
- [ ] Run `xattr -w com.dropbox.ignored 1 <vault>/.allmend/local`, or
      `com.apple.fileprovider.ignore#P` if Dropbox is in `~/Library/CloudStorage`. Does the other
      machine's `.allmend/local` get deleted?
- [ ] On Windows, set the `com.dropbox.ignored` stream, then check `%LOCALAPPDATA%\Dropbox\info.json`
      or `%APPDATA%\…` and its keys.

**iCloud Drive** (macOS)

- [ ] Put a vault in `~/Library/Mobile Documents/com~apple~CloudDocs/` (Finder: iCloud Drive). Edit
      one note on two Macs, one offline. Is it `Note 2.md`, a dialog, or something else?
- [ ] With "Optimize Mac Storage" on, look for `.Note.md.icloud` files after eviction
      (`ls -la`, `brctl evict <file>`). Does opening the vault still read every note?

**OneDrive** (Windows and macOS)

- [ ] Personal account: make the same conflict and note the copy name (`Note-<PCNAME>.md`?). Look
      for any setting that excludes a folder.
- [ ] `echo %OneDrive% %OneDriveConsumer% %OneDriveCommercial%`, then
      `reg query HKCU\Software\Microsoft\OneDrive\Accounts\Personal /v UserFolder`. On macOS:
      `ls ~/Library/CloudStorage`.

**Google Drive for desktop** (macOS and Windows)

- [ ] Make the same conflict in both mirror and stream mode, and note the copy name. Note the exact
      folder name under `~/Library/CloudStorage/`.
