# Using Allmend with Dropbox, Syncthing, iCloud Drive, OneDrive or git

Allmend keeps your notes and tasks as plain Markdown files in a folder, so you can put that folder
in a file sync tool and use it on several computers. This page says, for each tool, how to set it
up, what Allmend does for you, and what to avoid. Allmend's own sync, with the phone apps, comes
later.

- [Which tool to choose](#which-tool-to-choose)
- [What Allmend does with any tool](#what-allmend-does-with-any-tool)
- [git](#git)
- [Syncthing](#syncthing)
- [Dropbox](#dropbox)
- [iCloud Drive, OneDrive and Google Drive](#icloud-drive-onedrive-and-google-drive)

## Which tool to choose

Allmend works with each of these tools. Each vault has a folder `.allmend/local/` that belongs to
one computer only: its write lock, its change history and its search index. Some tools can be told
to leave that folder alone, which also keeps each computer's change history whole:

- **git** and **Syncthing** can leave the folder alone. Allmend tells git to by itself; for
  Syncthing you add one line, which Allmend shows you.
- **Dropbox** can leave the folder alone too. Allmend sets this up by itself for a new vault; for a
  vault that is already in Dropbox it asks you first (see [Dropbox](#dropbox)).
- **iCloud Drive, OneDrive and Google Drive** sync that folder too, as they can't leave one folder
  out. Allmend recognises another computer's files there and handles them, and your notes and
  tasks are never affected; with two computers, History may show only one computer's changes. If
  the full change history on every computer matters to you, Syncthing or git keeps it.

## What Allmend does with any tool

- **It notices.** When a vault opens and Allmend finds it is in one of these tools, or finds
  another computer's state in `.allmend/local/`, or finds git already tracking that folder, it
  tells you once, names the tool and shows the fix for it.
- **It never stalls on another computer's lock.** A write lock that a sync tool carried over from
  another computer is cleared at once: no computer elsewhere can be holding it.
- **It never moves or deletes another computer's files.** A sync tool would carry the move to the
  other computer and pull the files away from Allmend there.
- **Conflict copies become a conflict card.** When two computers change the same note before the
  tool syncs, the tool keeps both: Dropbox as `Plan (Sam's conflicted copy 2026-12-03).md`,
  Syncthing as `Plan.sync-conflict-20261203-101500-ABCDEF7.md`, iCloud Drive as `Plan 2.md`,
  OneDrive as `Plan-LAPTOP.md`. Allmend keeps such a copy out of your lists and search, so its
  tasks are not counted twice, and shows a card on the note with both versions side by side and
  three choices:
  - **Merge**: what both have is kept once, and what only one has is added; where both have
    different text in the same place, this note's text stays and the copy's follows in a conflict
    callout, so nothing is lost.
  - **Keep this**: the note stays as it is.
  - **Keep the copy**: the copy's text replaces the note's.

  Nothing is written until you choose. Then the copy is removed, and the version you didn't keep
  is in the note's history, so **Undo** brings it back.
- **Agents see the copies too.** `allmend lint`, and the `lint` tool over MCP, list each copy as
  `sync-conflict-copy` and each note with git's markers as `git-conflict-markers`, and tell agents
  to leave them for you.

Allmend recognises iCloud Drive's and OneDrive's copies only when the vault is in that tool's
folder, and only next to their original, because `Chapter 2.md` is also an ordinary name. A
OneDrive copy must also end in the name of a computer that uses the vault: a note like
`Plan-ideas.md` beside `Plan.md` stays a note, and `allmend lint` only mentions that it may be a
copy.

## git

1. In each clone, run once:

   ```
   allmend init --git
   ```

   or, in the app, use **Settings → Vault → Use Allmend's merge with git**. It shows what it
   writes before it writes it:
   - `*.md merge=allmend` in the vault's `.gitattributes` (a file you commit), and
   - a `[merge "allmend"]` section in the clone's `.git/config`, naming `allmend merge-driver %O
     %A %B %P` with the full path of the `allmend` program.

   git never copies that section between clones, so do it **in every clone**. `allmend init --git
   --dry-run` shows it without writing.
2. Commit as usual. Allmend writes `.allmend/.gitignore` with `/local/` for you, so the computer's
   own state stays out of git. If you committed `.allmend/local/` before, see
   [If git already tracks `.allmend/local`](#if-git-already-tracks-allmendlocal).

With the merge set up, `git pull` merges notes the way Allmend's own sync will: a task changed on
both sides is merged field by field, and where both changed the same lines, your side stays and
the other follows in a `> [!conflict]` callout. `git pull` never stops on a note. In a clone
without it, git writes its usual `<<<<<<<` markers; Allmend then shows that note with the same
conflict card (**Merge**, **Keep this**, **Keep the other side**).

**Avoid:** resolving a note's conflict in a text editor by deleting one side; use the card, which
keeps what you didn't choose in history.

### If git already tracks `.allmend/local`

A `.gitignore` only keeps out files git doesn't track yet. If `.allmend/local/` was committed
before Allmend wrote its `.gitignore` (or added with `git add -f`), every commit still sends this
computer's state to your other clones. Allmend notices: the app tells you once, and
`allmend lint` reports it as `git-tracks-local-state` until it is fixed. The fix is one command,
run once in the vault's folder, then committed:

```
git rm -r --cached .allmend/local
```

git stops tracking the files and leaves them on this computer; the `.gitignore` keeps them out
from then on. Allmend shows the command but never runs it for you.

## Syncthing

1. Open the vault in Allmend. It shows the line to add, with a **Copy** button, such as:

   ```
   /Notes/.allmend/local*
   ```

   The path is where the vault is inside the Syncthing folder.
2. Add the line to the `.stignore` file at the top of the Syncthing folder, **on each computer**:
   Syncthing doesn't sync `.stignore` itself. Once the file has the line, Allmend stops asking.

**Avoid:** editing a `.sync-conflict-` copy itself. If a copy is changed on two computers,
Syncthing keeps only the newer change, and it keeps at most 10 copies of a file. Resolve the card
soon instead.

## Dropbox

- **A new vault in Dropbox:** when Allmend creates `.allmend/local/` in a Dropbox folder, it sets
  Dropbox's "ignored" attribute on it at once, before anything in it is synced, and tells you so.
- **A vault already in Dropbox:** the notice has a button that tells Dropbox to skip the folder.
  Dropbox then removes the folder from its server and from your other computers; Allmend there
  starts a new one. The computer where you press it keeps its folder.

To do it by hand, quit Allmend on that computer first and run, in the vault's folder:

| System | Command |
|---|---|
| macOS | `xattr -w com.dropbox.ignored 1 .allmend/local` |
| macOS, Dropbox in `~/Library/CloudStorage` | `xattr -w 'com.apple.fileprovider.ignore#P' 1 .allmend/local` |
| Linux | `attr -s com.dropbox.ignored -V 1 .allmend/local` |
| Windows (PowerShell) | `Set-Content -Path .allmend\local -Stream com.dropbox.ignored -Value 1` |

**Avoid:** "online-only" files for the vault folder; Allmend needs the notes on disk.

## iCloud Drive, OneDrive and Google Drive

Allmend works with these tools. They sync the whole vault folder, `.allmend/local/` included, and
Allmend handles that:

- it notices another computer's state in `.allmend/local/` and tells you once;
- it clears a write lock that came from another computer: at once on Linux, and on macOS and
  Windows after ten seconds without change, as it can't tell that computer from another user
  account on this one;
- it never moves or deletes the folder, so the other computer is not disturbed;
- it checks its search index against your notes, as it always does.

Your notes and tasks are never affected. The one thing to know: each computer's change history is
written to the same files, so with two computers the tool makes its own conflict copies of them,
and History may then show only one computer's changes. If you want the full change history on
every computer, Syncthing or git keeps it.

**Avoid:** keeping the vault "online-only" (iCloud's Optimise Mac Storage, OneDrive's Files
On-Demand): mark the vault folder to stay on this computer ("Keep Downloaded", "Always keep on
this device").
