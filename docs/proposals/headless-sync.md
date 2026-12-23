---
title: Headless sync — the CLI sets up and keeps a folder in sync with a home or remote server, trusts a self-signed certificate after a warning, and syncs only the files the vault cares about
status: proposal             # proposal | accepted | building | built | dropped — proposed; designed and built together with app sync, not before it
date: 2026-12-09
area: [sync, format]
decisions: []                # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

**Companion of docs/proposals/app-sync.md.** The owner: "This obviously comes not before, but at
the same time/considered in the sync server work." (product owner, 2026-12-09). It is designed and
built together with app sync, once the owner lifts the stop point before app sync (decision
2026-12-03-release-plan-0-1-0-is-desktop-with-safe-bring-your-own-sync-). Nothing here is built
before that. §6 shows where each step slots into app-sync's numbered build steps (app-sync §6) and
which parts the CLI, the server and the app share.

**App sync was built without this proposal's steps** (2026-12-21 to 2026-12-23,
docs/proposals/app-sync.md "Built"); this stays a proposal, its §Q open. What it can now build on:
accounts in `vault_core::sync::account`, shared by the CLI and the desktop app (decision
2026-12-21-accounts-live-in-vault-core-s-sync-account-shared-by-the-cli); the first-sync link that
refuses differing files (decision 2026-12-21-every-first-sync-is-one-link-that-drops-stale-sync-state-and),
which `allmend remote add` can call; the certificate pin, so far the desktop app's only (the CLI
keeps the OS trust store, docs/assumptions/app-sync.md#a10); a device vouching for its agents
(R-3.9.14), which §3's agent-on-a-box case relied on; and per-agent tokens (app-sync task 17, to
come).

## Request (verbatim)

"We need to be able to use CLI only (headless Allmend) to sync to the same sync server as the
desktop app, or am I missing something? Also, we should be able to setup file-types that Allmend is
actually interested in viewing. We can default to all, but should optionally/by config exclude
things like .git, .java, .rs etc etc OR, only default image types, pdfs and markdown." (product
owner, 2026-12-09)

"Could https on home network: could we not give a warning, and accept a self-signed cert as an
exception?" (product owner, 2026-12-09)

"Can allmend watch/sync be run as a user? If it can, agent doesn't have to know about Allmend at
all, we can just tag what runs on a remote server as "agent:claude" and the agent can directly edit
files to its hearts content, without concerning itself with allmend." (product owner, 2026-12-09)

"I think this would be for very async workflows. So I think the main thing here is being able to
setup: cli to match a sync folder and setup a remote or local sync server for it. Being able to
accept self-hosted/signed certs (with a warning). Being able to filter files that are
synced/watched/visible to allmend." (product owner, 2026-12-09)

"This obviously comes not before, but at the same time/considered in the sync server work."
(product owner, 2026-12-09)

The setting: an Ubuntu server at home runs agents (Claude Code) and `allmend-server`; the owner
works from a laptop with the desktop app.

## Summary

- **"Am I missing something?" Mostly not.** The CLI already syncs headless: `allmend login`,
  `allmend remote add`, `allmend clone`, `allmend sync` and `allmend watch` (which keeps syncing)
  exist (R-3.3.61 to R-3.3.65). What is missing is the setup around them. You need `curl` to
  create the account and the server vault. A self-signed certificate is refused. There is no file
  filter. There is no service unit. And an agent's direct edits reach the server as the owner's.
- **Setup in one command** *(§Q1, §Q2; product owner, 2026-12-09: "allmend signup? Maybe allmend
  login, followed by a selection of pick an existing vault or create a new one?")*: in the
  folder, `allmend login <server>` signs in (or, when asked to, creates the account), then offers
  the server's vaults to pick one, or to create a new one from this folder and upload it (the
  CLI's twin of app-sync's "Upload to server", §3.2). On the laptop, `allmend
  clone` or the app's "Open from server" fetches it. `allmend remote add` gets app-sync §Q3's
  guard: it won't link a folder that has files to a server vault that has files.
- **Self-signed certificates, with a warning** *(§Q3; overlaps app-sync §Q4, where the owner now
  leans to (b))*: trust on first use. On the first connection the CLI shows the certificate's
  SHA-256 fingerprint and a warning, and asks once. The accepted key is pinned for that server only,
  in the user's config folder and never in a vault. A different certificate later is refused and
  both fingerprints are shown; `allmend trust <server>` accepts it again on purpose. There is no
  "ignore certificate errors" switch. A private CA can be trusted for one server
  (`--ca <file>`). Pinning lives in the one HTTP transport in `vault-core`, so the desktop app
  gets the same behaviour and the same store when app sync is built.
- **Native TLS in `allmend-server`, optional** *(§Q4)*: `[tls] cert`/`key` files, so a home server
  needs no reverse proxy. A documented `openssl` line makes a long-lived self-signed certificate,
  so the pin survives restarts.
- **A file filter per vault** *(§Q5–§Q8)*: `[files]` in `.allmend/config.toml` (synced with the
  vault), with presets `all` (the default) and `notes-and-media` (markdown, images, PDF), plus
  `include`/`exclude` globs. An excluded file is not listed, not indexed, not watched, not
  recorded, not synced, and never written, moved or deleted by Allmend. Hidden names (`.git`)
  stay hidden whatever the filter says (R-3.1.68).
- **No data loss when the filter changes** *(§3.3.4)*: a file that leaves the filter keeps its sync
  base frozen, so it is never pushed as a delete. A folder delete that would remove excluded files
  is refused. A folder move takes them along.
- **`allmend watch` as a user service** *(§Q9)*: `allmend service install [--as agent:claude]`
  writes a systemd user unit, and the guide covers `loginctl enable-linger`. The agent then just
  edits files.
- **The agent's name on the server** *(§Q10)*: the server box syncs with a vault-scoped agent
  token (`allmend login --agent-token`). The server records its pushes as `agent:claude` natively
  (R-3.9.8), holds them to the token's role and can revoke it. The owner's account-wide device
  token never sits on the box the agent can read. Without that, app-sync step 15 (§3.17, §Q22 (a),
  answered) makes a device token's pushes carry the local `--as` actor.
- **What direct editing gives up** is documented as a supported mode (§3.5): one actor for every
  outside edit in the folder, no client or model recorded, claims settled by merge and not
  confirmed by the server. Lint runs only when asked.
- **Effort:** about 31 h of agent time in 9 steps, slotted into app sync's steps (§6). The file
  filter (step 1, about 7 h) is the largest piece and the only one the app also needs in its UI.

## Assumptions

Each stands for a question in §Q. `discipline decisions search` for sync, remote, upload,
certificate, tls, self-signed, filter, exclude, hidden, systemd, signup and invite found nothing
that settles them. Related, and cited where used: the CLI's keychain
(2026-11-25-the-cli-keeps-device-tokens-in-the-os-keychain-through-the-k), the token never in a
vault folder (2026-12-02-the-cli-s-device-token-never-lives-in-a-vault-folder-an-old-), files are
first-class in the tree (2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t),
move_path/delete_path (2026-12-08-agents-reorganise-a-vault-with-two-tools-move-path-and-delet),
and the release plan (2026-12-03-release-plan-…).

1. Headless setup is CLI commands, not a server-side "create from folder" (§Q1).
2. The CLI's `remote add` gets the same refusal as app-sync §3.2 entry 3 (§Q2, tied to app-sync §Q3).
3. Self-signed certificates are trusted per server by pinning, after a warning (§Q3; this changes
   app-sync §Q4's recommendation from (a) to (b)).
4. The filter is per vault and syncs with it, rather than per device (§Q5).
5. Markdown notes are always in the filter's presets; globs can still exclude folders of them (§Q6).
6. Excluded files are left alone by sync in both directions (§Q7).
7. The server box syncs with an agent token (§Q10).

## Purpose fit

- **Positioning (SPEC 0):** "agents come to where people work … They work on the same files with
  the same operations as people (directly or through MCP, locally or against the server), with the
  same accountability". Direct file edits on a server, synced to the laptop's app with the agent's
  name on them, are exactly that, for agents that know nothing about Allmend.
- **"No edit is ever lost":** the filter is designed so that narrowing or widening it can never
  push a delete or overwrite an excluded file (§3.3.4).
- **"Daily as their only task manager":** the owner's agents run on a home server. A vault that
  holds a code checkout stays usable once `.rs`/`.java` files are out of the tree and the index.
- **"Plain files you own", self-hosted:** a home server without a public domain needs a
  certificate story that is safe and easy; today the only answers are a public certificate or
  installing a CA in every OS.
- **Non-goals:** none touched. The filter is not a permission (everything in a vault stays visible
  to its members: the server keeps whatever a client pushes, §3.3.3).

## 1. Current state

**What works headless today:**

- `allmend login <server>` gets a device token and keeps it in the OS keychain, or in an
  owner-only `~/.config/allmend/credentials` with a warning (R-3.3.61;
  crates/vault-cli/src/remote.rs:377 `store_credentials`, :94 `ALLMEND_KEYRING=off`). On a headless
  Ubuntu server there is usually no Secret Service on D-Bus, so the file is used **(verify)**.
- `allmend remote add <server>/<vault-id>` writes `.allmend/local/remote.json`
  (R-3.3.62; remote.rs:703). Nothing checks whether the folder and the server vault both have files.
- `allmend clone`: an empty folder only (R-3.3.63; remote.rs:845). `allmend sync`: one round
  (R-3.3.64; remote.rs:925).
- `allmend watch [--as actor]` records outside edits as the actor and runs the sync loop when a
  remote exists. It stops on SIGTERM, so it works under systemd as it is (R-3.3.65; remote.rs:957,
  :933 `on_interrupt`).
- `allmend token create` makes an agent token (R-3.3.66). The server records an agent token's
  push as `agent:<token name>` (R-3.9.8). The CLI can't sync *with* one, because `Credentials`
  needs a device id from login (remote.rs:45, :741 `client`).

**What is missing for the owner's setup:**

- **No account or vault creation from the CLI.** The server has `POST /auth/signup` and
  `POST /vaults` (crates/allmend-server/src/http/mod.rs:324, :330); only `deploy/smoke.sh:125,131`
  calls them, with `curl`. The first account may always sign up, and after it sign-up is closed
  unless `[signup] mode = "open"` (R-3.8.2; deploy/README.md). There is no `allmend signup` and
  no `allmend remote create`. To get an existing folder onto a new server vault you need curl, then
  `remote add`, then `sync`. That works: the first push puts every file with no base
  (crates/vault-core/src/sync/tests.rs `r_3_4_22_first_push_and_clone`).
- **Running the server:** `deploy/compose.yml` runs `allmend-server` (SQLite) and SeaweedFS (S3),
  built locally with `make image`; no image is published (decision
  2026-11-30-the-first-release-presents-the-local-app-the-sync-server-is-). The server speaks plain
  HTTP on loopback, and TLS is left to a reverse proxy (deploy/README.md:28; compose.yml
  `ALLMEND_SERVER_BIND`). `allmend-server` has `serve`, `migrate`, `verify` and `healthcheck`
  (crates/allmend-server/src/cli.rs). The `export` that docs/spec/05 "Backups" names is not built.
- **Certificates:** both HTTP clients use reqwest 0.13 with rustls (Cargo.toml:93). The sync
  transport is `HttpTransport::new` (crates/vault-core/src/sync/http.rs:103) and the account calls
  go through `http()` (remote.rs:495). Certificates are checked against the OS store through
  `rustls-platform-verifier` (Cargo.lock 0.7.1) **(verify that reqwest's `rustls` feature uses it)**.
  A self-signed certificate is refused with reqwest's error text; there is no way to accept it. The
  CLI accepts plain `http://` to any host (R-3.3.62), so the token travels in clear text on a LAN.
- **Which files Allmend sees:** one predicate, `is_watch_ignored` (crates/vault-core/src/vault/mod.rs:1666),
  decides what the watcher records (vault/watch.rs:257), what the folder scan reports
  (vault/scan.rs:85), what reconcile reads (vault/mod.rs:1625) and what syncs (`is_synced`,
  sync/client.rs:214). It leaves out `.allmend/local/`, temporary files, `~` backups and hidden
  names outside `.allmend/`. So `.git/` is already neither listed, recorded nor synced (R-3.3.13,
  R-3.1.68), but `.rs` and `.java` files are all three. The tree and file ops have their own
  hidden check (session/file_ops.rs:21; vault/fs/mod.rs:347 `shown_empty_folders`). There is no
  include/exclude setting. Unknown config keys are kept and written back (vault/config.rs:288,
  R-3.3.4), so older clients will carry a new `[files]` table unchanged and ignore it.
- **Service:** nothing writes a systemd unit; STATUS "Follow-ups" notes that `allmend watch`
  pushes only changes it records itself, so a CLI or MCP write by another process waits for the
  next round.
- **Tests:** `crates/vault-cli/tests/sync_e2e.rs` runs login, clone, sync, watch and tokens against
  a real `allmend-server` with SeaweedFS (test-support `Server::start`, server.rs:104). Nothing
  serves TLS in tests.

**Which parts need app sync and which don't:** the CLI setup commands (§3.1), certificate pinning
in the CLI (§3.2), the server's native TLS (§3.2.5), the file filter in `vault-core` (§3.3), the
service unit (§3.4) and agent-token sync (§3.5) are CLI, server or core work. None needs the app
to sync. Only the app's share of them does: the trust prompt in the app, the filter's settings
screen, and Upload/Open beside the CLI commands. Built with app sync as the owner asked, they still
don't depend on its desktop steps, so they could go first if the owner ever wants that.

## 2. Requirements and sources

- **TLS certificate checks:** RFC 9110 §4.3.4 (https identity) and RFC 6125 (service identity).
  rustls's `ServerCertVerifier` can replace the default verifier, and reqwest's
  `use_preconfigured_tls` accepts a rustls `ClientConfig` **(verify both against reqwest 0.13.5
  and rustls 0.23)**.
- **Key pinning:** pinning the SHA-256 of the SubjectPublicKeyInfo (as RFC 7469 did for HPKP,
  since deprecated for browsers but still the usual unit for an app's own pins) survives a
  certificate renewed with the same key. Pinning the certificate's own hash does not.
- **Caddy `tls internal`:** a local CA whose leaf certificates are short-lived (hours) and whose
  intermediate rotates. A leaf pin would break constantly, so a Caddy home setup trusts its root
  for that server instead (`--ca`) **(verify lifetimes against Caddy's docs)**.
- **systemd user services:** `systemctl --user enable --now`; `loginctl enable-linger <user>` keeps
  them running without a login session **(verify on Ubuntu 24.04)**.
- **Secret Service on a headless box:** the `keyring` crate's `async-secret-service` needs a D-Bus
  session and an unlocked collection; without one the CLI falls back to the owner-only file
  (R-3.3.61) **(verify the error path on a headless Ubuntu server)**.
- **Glob syntax:** a gitignore-like subset (`*`, `**`, `?`, a trailing `/` for folders, matched on
  the vault path, case-folded as R-3.1.3 compares names) *(convention)*. git's gitignore(5) is the
  reference people know; negation (`!`) is left out.

## 3. Design

### 3.1 Setup, headless

**The owner's home setup, end to end** (the guide written in step 8):

```sh
# On the Ubuntu server, once
docker compose -f deploy/compose.yml --env-file deploy/.env up -d   # allmend-server + SeaweedFS (today)
#   with [tls] set (§3.2.5), or behind Caddy/nginx; ALLMEND_SERVER_PUBLIC_URL=https://homebox.lan:8443

# Account and vault, from the folder the agents work in
cd ~/work/notes && allmend init                                    # if it is not a vault yet
allmend login https://homebox.lan:8443                             # asks to trust the certificate; sign in or
                                                                   # create the account; then: pick a vault or
                                                                   # "Create a new vault from this folder"
allmend token create --name claude --role editor                   # the agent's token for this vault, shown once
allmend login https://homebox.lan:8443 --agent-token               # the box syncs as agent:claude (§3.5); token from stdin
allmend service install --as agent:claude                          # systemd user unit running `allmend watch`
loginctl enable-linger "$USER"

# On the laptop
allmend login https://homebox.lan:8443                              # asks to trust the same certificate
allmend clone https://homebox.lan:8443/<vault-id> ~/Notes/Work     # or, with app sync, "Open from server"
```

Commands *(§Q1)*:

- **`allmend login <server>`, interactive** (a terminal on stdin): first "Sign in" or "Create an
  account" (the latter only when the server's sign-up is open, else its message). An account is
  never made by a typo: creating one is its own explicit choice, with the email typed twice, and
  a login with an unknown email says "no such account or wrong password" as today (no account
  enumeration). Then, inside a vault without a remote, the next step lists the server vaults the
  account can open (name, id, size) and offers: pick one (only an empty folder, or an empty server
  vault, can be linked: the §Q2 guard; a non-empty pair is offered "Clone into a new folder"
  instead), "Create a new vault from this folder", or "Not now". Outside a vault, or with a
  remote already set, login only signs in, as today.
- **Non-interactive, for scripts and agents** (no terminal, or the flags given): `--create-account`
  (with `--email`, password as R-3.3.61 reads it), `--vault <id>` (link, with the guard),
  `--new-vault [--name <name>]`, `--no-vault`. Without a terminal and without one of the vault
  flags, login only signs in, as today.
- **Creating the vault from the folder** (`--new-vault` or the menu entry): `POST /vaults
  {name}` (default the config's `name`), then it writes `remote.json` and runs one round, as
  app-sync §3.2 entry 1 does. The local config's vault id stays (app-sync's convention). Its output
  is `allmend sync`'s report plus the new `<server>/<vault-id>`. If the round fails, the server vault
  stays and the message says "the remote is set; run `allmend sync` to finish" (as R-3.3.63 does
  for clone). One core function does the create-and-upload for the CLI and the app's Upload *(convention)*.
- **`allmend remote add` guard** *(§Q2 = app-sync §Q3)*: refused (exit code 1) when the folder
  holds synced files and the server vault's manifest is not empty. The message offers `remote
  create` or `clone` into an empty folder. `--merge-both` lets it through, with the warning that
  text both sides have is kept twice (R-3.4.10). Default (a) has no override.
- **`allmend remote remove`**: deletes `remote.json` and the sync state and keeps every file
  (app-sync's Disconnect) *(convention)*.

Not proposed: a server-side "import a folder" command. The server holds no working folder, and the
upload path already exists (§4.1).

### 3.2 Self-signed certificates: trust on first use, per server

**Where:** one module, `vault-core::sync::tls` (behind the `http` feature). It builds the rustls
config for `HttpTransport` and for the CLI's account calls (`remote.rs` `http()` moves onto it), so
the CLI, `allmend mcp`, `allmend watch` and later the desktop shell trust exactly the same servers
*(convention)*.

**The check, in order:**

1. The OS trust store (today's behaviour). A certificate it accepts is used, and no pin is needed or
   consulted *(convention)*.
2. Otherwise, the server's entry in the trust store file: a pinned key (the SHA-256 of the leaf's
   SubjectPublicKeyInfo) that matches, or a CA file given for that server with `--ca` that the
   chain verifies against (with the host name checked). If either matches, the connection goes ahead.
3. Otherwise it is refused. Where the OS refused only for an unknown issuer, the server has no pin
   yet and stdin is a terminal, the CLI asks:

```
warning: https://homebox.lan:8443 has a certificate your computer doesn't trust
         (self-signed, or signed by a CA that isn't installed).
  Subject:     CN=homebox.lan
  Fingerprint: SHA256:3f:a1:…:9c   (the server's public key)
  Valid until: 2036-12-08
Only accept it if this is your own server and the fingerprint matches the one it shows
(`allmend-server fingerprint` on the server). Anyone between you and it could otherwise read
your notes and your password.
Trust this certificate for https://homebox.lan:8443 only? [y/N]
```

   - Without a terminal (a service, a script) it is never accepted. The error names
     `allmend trust <server>` and `--fingerprint SHA256:…` *(convention)*.
   - An expired certificate or a wrong host name from a server the OS would otherwise trust is
     refused as today, and never offered for pinning: those are errors, not a missing CA
     *(convention)*.

**A changed certificate:**

```
error: the certificate of https://homebox.lan:8443 has changed.
  Trusted:  SHA256:3f:a1:…:9c (accepted 2026-12-09)
  Now:      SHA256:77:0b:…:e2
If you renewed the server's certificate with a new key, check the new fingerprint on the server and
run `allmend trust https://homebox.lan:8443`. Otherwise someone may be intercepting the
connection; nothing was sent.
```

The sync runner treats this as an authentication-class error: it isn't retried until the next edit
or event (R-3.4.26). `allmend watch` prints it once per change of state, not every round
*(convention)*.

**Commands:** `allmend trust <server> [--fingerprint SHA256:…] [--ca <file>]` adds or replaces the
entry after the same prompt; a matching `--fingerprint` needs no prompt. `allmend trust --list`
lists the entries, and `allmend trust --remove <server>` removes one. `login` (with its account and vault steps) and `clone` run the prompt inline.

**The store:** `$XDG_CONFIG_HOME/allmend/trusted-servers.toml` (else `%APPDATA%\allmend\`, else
`~/.config/allmend/`), the same folder and the same owner-only write as the credentials file
(remote.rs:132 `write_file`, :178 `owner_only`). Each entry keys on the server URL and holds
`spki_sha256` or a `ca` PEM, the subject and `accepted` date. It is never in a vault folder:
agents in a sandbox see only the vault (CLAUDE.md, the same reason as the decision
2026-12-02-the-cli-s-device-token-…), so they can't plant a pin there. The desktop app reads and
writes the same file, so the laptop's app and CLI accept once *(convention, as app-sync §Q1 (a)
shares the keychain entry)*.

**Renewal:** a certificate renewed with the same key (`openssl req -key old.key …`, or any ACME
client that reuses the key) needs nothing. A new key needs `allmend trust` on each device once, as
shown in the error. `--ca` avoids even that for a private CA such as Caddy's `tls internal`.

**Plain `http://`** *(§Q11)*: the CLI accepts any `http(s)://` today (R-3.3.62). With pinning, a
LAN needs no plain HTTP, so `http://` to anything but loopback warns once per command ("your
password and token cross the network unencrypted"). Refusing it, as app-sync §3.11 does for the
app, is (b).

### 3.2.5 Native TLS in `allmend-server` (optional)

- `[tls] cert = "/path/fullchain.pem"`, `key = "/path/key.pem"`: `serve` speaks HTTPS on `listen`
  through rustls (`tokio-rustls` is already in Cargo.lock). Without `[tls]`, nothing changes: plain
  HTTP behind a proxy *(§Q4)*.
- **`allmend-server fingerprint`**: prints the configured certificate's SPKI SHA-256, to compare
  with the CLI's prompt.
- The guide gives one `openssl req -x509 -newkey ed25519 -days 3650 -subj /CN=<host>
  -addext subjectAltName=DNS:<host>,IP:<ip>` line. The server doesn't generate certificates
  itself, so no new runtime dependency is needed *(convention)*. `rcgen` comes in as a
  dev-dependency only, for test certificates (step 3; supply-chain lens).
- The compose file gets an optional TLS variant (the certificate mounted as a config), and the
  bind default stays loopback unless set.

### 3.3 The file filter

#### 3.3.1 Configuration

In `.allmend/config.toml`, synced with the vault *(§Q5)*:

```toml
[files]
preset = "all"                 # "all" (default) | "notes-and-media"
include = []                   # with preset "all": empty means everything; else only these globs (notes always, §Q6)
exclude = ["src/", "**/*.rs", "**/*.java", "target/", "node_modules/"]
```

- **`all`**: every file, except what `exclude` names.
- **`notes-and-media`**: `.md`, the image extensions of R-3.6.36 (PNG, JPEG, GIF, WebP, SVG, AVIF,
  BMP, ICO, HEIC/HEIF) and `.pdf`, plus `include` globs, minus `exclude` globs.
- The presets' extension lists are data in `vault-core`, one table, not branches *(convention)*.
- **Always outside the filter's reach:** `.allmend/` (the config, templates of the vault's own
  files) is always in, and hidden names stay hidden (R-3.1.68, R-3.3.13). The filter can only
  narrow what Allmend sees, never show `.git/` *(convention)*.
- **Notes** *(§Q6)*: `.md` files are in every preset, but an `exclude` glob can take out a folder
  of them (`src/`), for a code repository's READMEs.
- An invalid glob makes the `[files]` table invalid. Lint reports it, and the vault behaves as
  `all` until it is fixed: an error never hides files *(convention)*.

#### 3.3.2 One predicate, every reader

`is_watch_ignored(path)` becomes `FileFilter::excludes(path)` on the open vault's config, plus
the fixed rules. A pure function, property-tested. The same object decides for:

| Reader | Excluded file |
|---|---|
| Watcher and reconcile (watch.rs:257, mod.rs:1625) | not watched, no history record |
| Folder scan (scan.rs:85) | not reported |
| Notes tree and `list_folders` (R-3.10.14) | not listed; a folder holding only excluded files counts as empty and keeps its place |
| Index, search, PDF text, link graph | not indexed or read |
| File ops, `move_path`, `delete_path` (R-3.10.25, R-3.3.124/125) | not a target: `not_found` / `invalid` "excluded by this vault's file filter" |
| Sync (sync/client.rs:214 `is_synced`) | not pushed, not pulled (§3.3.3) |
| `allmend-server` (server index, remote MCP, web) | not listed or indexed; stored if a client pushes it |

A change to `[files]` (local or pulled) re-reads the tree and index once, as a config change does
today *(convention)*.

#### 3.3.3 Sync and devices that disagree *(§Q7)*

- **A device never pushes an excluded file, and never writes, renames or deletes one on pull.** A
  remote change to an excluded path updates nothing on disk. The base stays where it was (§3.3.4).
- **The server keeps whatever is pushed.** An older client (which keeps `[files]` but ignores it,
  vault/config.rs:288) or a device that excludes less still pushes those files. The server
  doesn't refuse them. That is not a permission (SPEC 0 non-goal), and refusing would strand an
  older client's edits. The server's own reads (web, remote MCP) apply the vault's filter.
- So the filter is a scope of what Allmend touches on a device, not a promise that the server never
  holds such files. The help text says so.

#### 3.3.4 Never losing a file to a filter change

- **Narrowing** (a synced file becomes excluded): its base in `state.json` (R-3.4.21) is *frozen*.
  The local-changes scan (R-3.4.22) compares only included paths on both sides, so a frozen base is
  neither a local delete nor a local change. The file stays on disk, untouched, and the server copy
  stays.
- **Widening** (an excluded file becomes included): with a frozen base, the next round treats it
  like any file. It is pushed if changed here and merged 3-way if changed on both sides (R-3.4.24).
  With no base (never synced on this device) and the server holding the same path, the round pulls
  first: equal content is nothing; different content is merged with no common base (text both
  have is kept twice, R-3.4.10; a binary keeps a conflict copy, R-3.4.29). No text is lost. The
  round's report names these files *(convention)*.
- **Folder delete** (`delete_folder`, `delete_path recursive`, the tree): refused with
  `invalid`/`invalid_input` when the folder holds excluded files on disk, naming how many and the
  first few ("`src/` holds 214 files this vault's filter excludes; Allmend never deletes them").
  Nothing is deleted *(§Q8)*.
- **Folder move/rename** (`rename_folder`, `move_path`): the excluded files move with the folder,
  since a folder is moved as a whole on disk. They get no history record and no link rewrite, and
  sync carries only the included ones; other devices' copies of the excluded ones stay where they
  were *(§Q8)*.
- **A remote folder delete or rename** pulled onto a device: only synced files are deleted or
  moved, so a folder holding excluded files stays, holding just them.

#### 3.3.5 Links and lint

- A link whose target path the filter excludes is not reported as broken by lint
  (`allmend lint`'s `broken-link`), nor counted among the broken links in the notes stats (R-3.2.36). It is decided by the pattern alone, so every device
  agrees. In the editor it shows as a plain link with the tooltip "Excluded by this vault's file
  filter" *(convention)*.
- Renaming an excluded file outside Allmend rewrites no links (Allmend doesn't see it).
- Lint reports an invalid `[files]` table and an `include` that leaves out the configured inbox,
  daily-note folder or templates *(convention)*.

### 3.4 `allmend watch` as a user service

- **`allmend service install [--as <actor>] [--vault <path>]`** (Linux) writes
  `~/.config/systemd/user/allmend-watch-<hash of path>.service`. It runs `ExecStart=<this
  binary> watch --as <actor>` with `WorkingDirectory=<vault>`, `Restart=on-failure` and
  `KillSignal=SIGTERM` (the watch stops cleanly, R-3.3.65). Then `systemctl --user daemon-reload &&
  enable --now`, and it prints the `loginctl enable-linger` hint when linger is off.
  `allmend service print` writes the unit to stdout instead, and `service remove` removes it
  *(§Q9)*. macOS (launchd) and Windows (a scheduled task) are not in this proposal.
- `ALLMEND_KEYRING=off` is set in the unit when the keychain isn't reachable at install time, so
  the service never hangs on a locked Secret Service *(convention, (verify) the hang)*.
- Logs go to stderr, so to the journal (R-3.3.67).
- **The STATUS follow-up is fixed here:** the watch loop calls `local_changed()` on every reported
  file, not only on those it records. A CLI or MCP write by another process (an agent that does
  use Allmend) is then pushed within the debounce.

### 3.5 Agents that just edit files: attribution

**Two ways to put the agent's name on the server:**

1. **Agent-token sync** *(recommended, §Q10)*: `allmend login <server> --agent-token` (token from
   stdin or `ALLMEND_TOKEN`) stores an agent token for the server. The sync client uses it with
   this computer's device id (R-3.3.115 `device.json`) for client change ids and local merge
   records. The server records every push as `agent:<token name>` (R-3.9.8), enforces its role
   (a viewer token can't push), scopes it to its vaults, and the owner revokes it from anywhere.
   `allmend watch` then defaults its `--as` to `agent:<token name>`, so local history and the
   server agree. Account calls (creating the account or a vault at login, `token create`) still need a device
   login and are refused with an agent token (R-3.8.6), which is also why setup happens before the
   switch.
2. **Device token plus `--as agent:claude`:** works today locally. The server records the push as
   the owner's user and device (R-3.4.27, R-3.9.8) until app-sync step 15 lets the device vouch
   for its agent (app-sync §3.17, §Q22 (a), answered 2026-12-01). It leaves the owner's
   account-wide device token readable by the agent running as the same Unix user.

**What direct editing loses against the CLI or MCP** (documented in the agent guide and the
headless guide, as a supported mode):

- **One actor for the whole folder.** Every outside edit is the watcher's actor: the agent, a
  person editing over SSH, a script, `git pull`. There is no per-process or per-folder
  attribution *(§Q12)*. Run a second vault, or use the CLI/MCP for the other writers.
- **No client or model** in the record (R-3.3.112), so scorecards and the Agents page know the
  agent's name only.
- **No claim compare-and-swap.** An agent that writes `@claimed`/a status into a task by hand
  claims nothing that the server confirms (R-3.4.30). Two writers settle it in the merge, and the
  task's winner rule (R-3.4.6) decides. Agents that need claims use `allmend claim` (no MCP
  needed, decision 2026-11-29-the-cli-gets-note-and-file-commands-with-as-for-agents-witho).
- **Minimal writes are the agent's job.** An editor that rewrites a whole file produces large
  diffs and more conflict callouts; `@id`s it drops are lost from that task. Nothing is lost on
  the other side, because the merge keeps both versions.
- **Lint only when asked.** The agent guide (AGENTS.md) tells file-editing agents to run `allmend
  lint` before they stop.
- **What still works:** history per change (watcher debounce, R-3.3.13), undo and bulk undo by
  agent (R-3.10.42), overwrite detection of a person's recent edit (R-3.3.81), the Changes feed on
  the laptop, conflict callouts.

### 3.6 Spec changes (made in the build steps)

R-3.3.61 to R-3.3.65 (login's account and vault steps, remote remove, the guard, agent-token login, trust), new
R-3.3 entries for `allmend trust` and `allmend service`, R-3.4.22 and R-3.4.28 (filter scope, frozen
bases, the TLS check), R-3.1.68 and R-3.10.14/17/25, R-3.3.124/125 (excluded files), R-3.3.13
(the watcher's predicate), docs/spec/01 (`[files]`), docs/spec/04 and 05 (`[tls]`, server reads
honour the filter), the agent guide (direct editing), deploy/README.md (home setup).

## 4. Options considered

### 4.1 Getting a folder onto a new server vault

- **Login's "Create a new vault from this folder" (create + upload)** *(recommended, §Q1)*: two server calls that
  exist, plus the upload the first push already does, sharing one core function with app-sync's
  Upload.
- **Document `curl` for signup and `POST /vaults`, then `remote add` + `sync`:** nothing to build,
  but it means hand-typed JSON and tokens in shell history.
- **A server-side import (`allmend-server import <folder>`):** needs the folder on the server
  host and bypasses the client's history; there is no use case the client path doesn't cover.

### 4.2 Certificates (app-sync §4.5 revisited)

- **Trust on first use, per server, SPKI pin, plus per-server CA** *(recommended, §Q3)*. app-sync
  §4.5 turned it down as "a second trust model, and a renewal looks like an attack". The owner's
  request outweighs the first point: a home server without a public name has no other easy
  path. The second is handled by pinning the key (a same-key renewal passes), by the explicit
  re-accept with both fingerprints, and by `--ca` for CAs that rotate leaves.
- **OS trust store only** (app-sync §Q4 (a)): safe and simple, but it means installing a CA into
  every OS and every container the agents use. That is the friction the owner is asking us to remove.
- **Pin the whole certificate hash:** every renewal breaks it. Turned down.
- **"Ignore certificate errors" switch:** turned down again (E7, secure by default; app-sync §4.5).
- **Tailscale/`tailscale cert` or a public DNS name with ACME:** real certificates, no pinning.
  Recommended in the guide as the better path where available **(verify Tailscale's cert
  feature)**, but not required.

### 4.3 Where the filter lives

- **Per vault, in `config.toml`, synced** *(recommended, §Q5)*: every device and the server show
  the same files; one place to set it.
- **Per device (`.allmend/local/files.toml`):** the server box could exclude code while the laptop
  sees it. But devices then disagree on what exists, and the server and web would have no rule.
- **Both, the device's narrowing the vault's:** most flexible, the most to explain. A later
  addition if needed.
- **Read `.gitignore`:** familiar for code repositories, but gitignore semantics (negation, nested
  files, per-directory rules) are a parser to build and keep right, and an ignored build folder is
  rarely what a notes vault wants to hide. Not now *(§Q5 note)*.
- **Glob crate (`globset`) vs our own matcher:** a small gitignore-like subset is a few dozen lines
  with property tests; one dependency less (E6) *(convention)*.

### 4.4 Excluded files in sync

- **Left alone in both directions, server keeps them** *(recommended, §Q7)*.
- **The server refuses excluded paths:** strands older clients' pushes (a round that never
  completes) and makes a view setting a write rule.
- **Pulled but hidden:** the device would still store and rewrite files it claims to ignore, which
  is the opposite of the request.

### 4.5 Folder ops over excluded files

- **Move takes them along; delete is refused** *(recommended, §Q8)*: no file is ever removed by
  Allmend that Allmend doesn't show.
- **Delete removes them too:** simplest, and it deletes code the person never saw in the tree.
  Turned down (never lose an edit).
- **Move leaves them behind:** the folder would be split on disk, which is surprising and breaks
  relative paths in a code checkout.

### 4.6 The server box's identity

- **Agent token** *(recommended, §Q10)*: server-enforced role, revocable, and no account-wide
  secret on the box.
- **Device token + `--as`** (plus app-sync step 15): attribution is fine once step 15 lands, but
  the agent can read a token for the whole account.
- **A separate Unix user for `allmend watch`** with group-writable vault: protects the token, but
  file permissions between two users are fiddly (umask, new files) and the agent can still write
  anything the watch pushes. Documented as an option for the cautious.

## 5. Tests and verification

- **Filter, pure:** property tests. Every path is either excluded or not, deterministically. A
  hidden or `.allmend/local/` path is excluded under every config, and `.allmend/config.toml` never
  is. Globs match the same case-folded as R-3.1.3. A preset's extension table round-trips.
  Golden cases for each preset.
- **Filter, vault:** the watcher records no excluded file, the tree and `list_folders` don't list
  one, search and the index don't hold one, and file ops, `move_path` and `delete_path` refuse
  one. A folder delete holding excluded files changes nothing. A folder move carries them along
  byte for byte. A lint run on a link to an excluded path reports nothing.
- **Filter, sync (real server, SeaweedFS):** narrowing pushes no delete (the server's manifest
  unchanged). Widening with a frozen base merges 3-way. Widening with no base on both sides keeps
  both texts. A device with the filter never writes a file another device pushed into an excluded
  path. A proptest over random filter changes between rounds asserts that no file's text is ever
  lost (the merge's invariant, R-3.4.14).
- **TLS (real server):** test-support gets a TLS mode, either `allmend-server` with `[tls]` and an
  rcgen self-signed certificate, or a rustls-terminating proxy in front of it (as proxy.rs fronts
  S3). Cases: refused without a pin; accepted after `trust --fingerprint`; a second certificate
  with a new key refused with both fingerprints and nothing sent (the server logs no request); a
  same-key renewal accepted; `--ca` with a leaf from that CA accepted and a leaf from another CA
  refused; a wrong host name under `--ca` refused; no prompt without a terminal; an OS-trusted
  server never reads the store. The store file is owner-only (the R-3.3.61 tests on Windows too).
- **Setup e2e (sync_e2e.rs):** `login --create-account --new-vault` on a fresh server, from a folder with
  notes, attachments and an excluded folder, then `clone` on a second "device" holds exactly the
  included files. `remote add` onto a non-empty server vault from a non-empty folder is refused.
  `login --create-account` with sign-up closed exits 1; the interactive steps driven through a pseudo-terminal.
- **Agent-token sync:** `login --agent-token`, `watch`, an outside edit, and the server's change
  log names `agent:<name>`. A viewer token's push is refused, and the watch reports it without
  retry. Account commands with an agent token exit 1.
- **Service:** `service print` output is a golden file. `service install` is tested with
  `XDG_CONFIG_HOME` in a temp folder and `systemctl` absent (prints the command it would run). The
  real systemd run is a manual smoke step on Ubuntu.
- **Watch pushes other processes' writes:** a CLI write in another process is on the server within
  the debounce (the STATUS follow-up's regression test).
- **App (with app-sync steps 4–7):** the trust prompt in sign-in, the file filter settings,
  e2e: the laptop app opens the vault the box created and sees the agent's edit named
  `agent:claude`.
- **Smoke:** `make smoke` gets a TLS run with a self-signed certificate and the CLI's
  `--fingerprint` path.

## 6. Build steps

Built with app sync, interleaved with app-sync §6's steps as the owner asked. Estimates include
about 1 h of verification each (lint, affected tests, e2e where named), as app-sync's do.

| # | Step | Slots into app-sync §6 | Shared with the app | Estimate |
|---|---|---|---|---|
| 1 | Core: `FileFilter` (`[files]` in config, presets as data, glob matcher), replacing `is_watch_ignored` for the watcher, scan, reconcile, tree, index, file ops, `move_path`/`delete_path`, lint; frozen sync bases and the pull rule; property tests; spec 01, R-3.1.68, R-3.3.13, R-3.4.22, R-3.10.x | Beside step 1 (core); before 5 and 6, which show skipped files | Yes: vault-core, used by sync, watcher, index and tree everywhere | 7 h |
| 2 | Core: `sync::tls` (OS store, then per-server SPKI pin or CA), the trust store file, `HttpTransport` and the CLI's `http()` on it; spec R-3.4.28 | Before step 4 (desktop TLS rules), which uses it | Yes: one transport, one store for CLI and app | 4 h |
| 3 | Server: optional `[tls]`, `allmend-server fingerprint`; test-support TLS mode (rcgen dev-only); compose TLS variant; spec 05 | With step 3 (server) | Server for both | 3 h |
| 4 | CLI: `allmend trust` and the inline prompt in login and clone; the plain-`http://` warning; TLS e2e cases (§5); spec R-3.3.61–3.3.65 | After 2; parallel to step 4 | The app's prompt is step 4's | 2.5 h |
| 5 | CLI: login's account and vault steps (interactive and flags; one core create-and-upload function), `remote add` guard, `remote remove`; setup e2e; spec | With step 5 (Upload, Open, refused link, Disconnect), same function and same refusal | Yes: core create-and-upload; §Q2 = app-sync §Q3 | 3.5 h |
| 6 | CLI: `login --agent-token`, the client with this computer's device id, `watch`'s default actor; agent-token e2e; spec R-3.3.61, R-3.3.65 | With step 15 (local agents' attribution) | Server records agent tokens already; step 15 covers device tokens | 3 h |
| 7 | CLI: `allmend service install/print/remove` (systemd user), linger hint; watch pushes on every reported file (STATUS follow-up) with its regression test | With step 5 or 7 | No (CLI only) | 2.5 h |
| 8 | Docs: the headless home-server guide (deploy/README, help page), agent guide's direct-editing section (§3.5), filter help text in twelve catalogues for the app's settings | With step 6 (desktop UI, settings screen +1.5 h there) and step 11 | Filter settings screen in the app | 2.5 h |
| 9 | Decisions for the answers, STATUS, review loop over the changed units, full gate; smoke run with TLS | With step 11 | — | 3 h |

Total: about 31 h, plus about 1.5 h in app-sync step 6 for the filter's settings screen. Steps 1, 2
and 3 can run in parallel. Step 4 needs 2 (and 3 for its e2e). Step 5 needs 4 for a TLS server in
its e2e, but runs on plain HTTP without it. None of the steps needs a desktop app-sync step, so
the order inside the app-sync batch is free.

## Q. Questions for the user

1. **Headless setup commands.** (§3.1)
   - (a) *(recommended; the owner's own suggestion, 2026-12-09)* `allmend login` does it all: sign
     in or create the account (an explicit choice), then pick a server vault or create a new one
     from this folder and upload it; flags for the same without a terminal; plus `remote remove`.
   - (b) Separate commands: `allmend signup` and `allmend remote create`.
   - (c) Nothing new: a guide with `curl` commands.
2. **`remote add` with files on both sides** (the same question as app-sync §Q3).
   - (a) *(recommended)* Refused; create a new vault from the folder at login, or `clone`.
   - (b) Refused unless `--merge-both`, with the warning that shared text is kept twice.
   - (c) Allowed as today.
3. **Self-signed certificates** (changes app-sync §Q4's recommendation from (a) to (b)).
   - (a) *(recommended)* Trust on first use: a warning with the fingerprint, accepted once per
     server and pinned to its key in your user config folder. A changed key is refused until you
     accept it again. A private CA can be trusted for one server. The same for the CLI and the app.
     No "ignore errors" switch.
   - (b) The OS trust store only (app-sync §Q4 (a)): install your CA in every OS and container.
   - (c) (a) without the per-server CA.
4. **TLS in `allmend-server` itself.** (§3.2.5)
   - (a) *(recommended)* Optional `[tls]` certificate and key files, plus a guide line to make a
     10-year self-signed certificate; a reverse proxy stays the default for public servers.
   - (b) Always a reverse proxy (Caddy in the compose file).
   - (c) The server also generates its own certificate on first start.
5. **Where the file filter is set.** (§3.3.1)
   - (a) *(recommended)* Per vault in `.allmend/config.toml`, synced, the same on every device and
     on the server. `.gitignore` is not read.
   - (b) Per device.
   - (c) Per vault, and each device may narrow it further.
   - (d) (a), and also honour the folder's `.gitignore`.
6. **Can the filter hide notes?** (§3.3.1)
   - (a) *(recommended)* Markdown is in every preset; an `exclude` glob can still hide a folder of
     them (a code repository's READMEs).
   - (b) Markdown is always in, no matter what.
7. **Files another device pushes into an excluded path.** (§3.3.3)
   - (a) *(recommended)* Left alone: this device never pulls, pushes, writes or deletes them; the
     server keeps them, and its web and MCP views apply the filter.
   - (b) The server refuses excluded paths (older clients would get stuck).
8. **Folders holding excluded files.** (§3.3.4)
   - (a) *(recommended)* A move or rename takes them along; a delete is refused, naming them.
   - (b) A delete removes them too.
   - (c) A move leaves them behind.
9. **Running `allmend watch` as a service.** (§3.4)
   - (a) *(recommended)* `allmend service install` writes a systemd user unit (Linux), with the
     linger hint; `service print` for people who manage units themselves.
   - (b) A guide with the unit file only.
   - (c) Also launchd and Windows now.
10. **How the server box signs in.** (§3.5)
    - (a) *(recommended)* With a vault-scoped agent token (`allmend login --agent-token`): the
      server records `agent:claude`, enforces its role, and you can revoke it; your account's device
      token never sits on the box.
    - (b) With your device token and `allmend watch --as agent:claude`; the server names the agent
      once app-sync step 15 is built.
    - (c) Both offered; (a) in the guide.
11. **Plain `http://` to another machine from the CLI.** (§3.2)
    - (a) *(recommended)* Allowed with a warning on every command (a LAN without TLS keeps working).
    - (b) Refused, as for the app (app-sync §3.11): use TLS with a pinned certificate.
12. **Several writers in one folder.** (§3.5)
    - (a) *(recommended)* One actor per watched folder, documented; other writers use the CLI or
      MCP, or a separate vault.
    - (b) Per-folder actors in config (`[watch] actors = { "agents/claude/" = "agent:claude" }`), about 3 h more.

## Q-a. Answers

<!-- Filled in when the user answers, with their words and the date. -->

## Built

<!-- Conventions taken during the build, so they can be revisited. -->
