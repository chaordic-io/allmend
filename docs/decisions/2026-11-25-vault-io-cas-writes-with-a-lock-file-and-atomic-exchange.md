---
title: 'Vault IO: CAS writes with a lock file and atomic exchange'
date: 2026-11-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, sync]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.1"]              # the docs/SPEC.md section(s)
tests: [crates/vault-core/tests/vaultio/]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building the vault IO layer of phase 1 ("do phase 1 and phase 2 in full now. Follow the discipline
workflow and approach.", product owner, 2026-11-25). docs/proposals/local-core.md §3.3 says file
writes "rely on CAS, not locks", but a hash check followed by a rename is not atomic: two writers (two
threads, the app and the CLI, or the app and an editor) that both check before either renames lose one
edit, which breaks E13.

## Decision

- **Storage behind a trait** (`vault::Fs`): read, read-from-offset, atomic write, append, rename
  (never replacing), remove, hash, recursive list, compare-and-swap (`swap`) and `with_lock`.
  `NativeFs` (a real folder) and `MemoryFs` (tests, and the base of the web adapter) pass one
  contract suite.
- **Writers of one vault serialise on a lock file**, `.vault/local/write.lock` (`std::fs::File::lock`,
  an advisory OS lock that works across threads and processes). The check, the swap and the history
  append happen under it, so history's order is the write order and vault writers never conflict
  with each other; `write_with_retry` only retries for outside changes.
- **The swap is atomic against other programs where the OS allows it**: the new content is written to
  a temporary file in the same folder and exchanged with the target in one step
  (`renameat2(RENAME_EXCHANGE)` on Linux and Android, `RENAME_SWAP` on Apple platforms, through
  `rustix`), so the content it displaced is exactly what is checked afterwards; if another program
  wrote in between, the exchange is reversed and the newest outside content put back. Creating uses
  `RENAME_NOREPLACE` (or a hard link); deleting moves the file aside in one step, checks it, and puts it
  back if it changed. On Windows and on file systems that refuse the exchange, the hash is checked
  immediately before a plain rename (a short window, recorded as an assumption in R-3.3.7).
- **Content that a race displaced is never dropped silently**: it is returned as `superseded` and
  recorded in history as a change by `external`; a conflict that reveals an unrecorded version records
  it too.
- **Dependencies** (E6): `rustix` (already in the tree through `tempfile`) for the exchange; `getrandom`
  for OS-seeded ids (with `wasm_js` on `wasm32`); `toml` (already in the tree through Tauri) to read
  the config keeping unknown keys; `notify` for the watcher (native only); `diffy` for the undo diff;
  `sha2` and `hex` for content hashes. Debouncing is a few lines in the watcher thread rather than
  `notify-debouncer-full`.

## Alternatives turned down

- **Check then rename, no lock:** loses one of two concurrent writes (the race above).
- **Lock only, plain rename:** safe between vault writers but an editor's save in the window between
  check and rename is overwritten; the exchange closes that window where the OS offers it.
- **Move the file aside, check, then hard-link the new content in:** the file is briefly missing,
  which other tools and folder-sync services (iCloud, Dropbox) would see as a deletion.
- **SQLite for history and locking (the proposal's §3.5):** replaced by the earlier decision to keep
  history as files (docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md).
- **A hand-written TOML subset parser:** fragile against valid TOML users write by hand.
- **`notify-debouncer-full`:** another dependency for what a quiet-period loop does.

## Conventions taken during the build

- Temporary files are named `.vault-tmp-<pid>-<n>` in the target's folder; listing and the watcher skip
  them.
- Change ids are `c-` + 12 hex digits of Unix milliseconds + 10 random hex digits.
- The vault's `ContentHash` is separate from `vault-store`'s `BlobHash` (same digest and spelling);
  the core cannot depend on the store crate.
