# Allmend

**Starting a new session?** Read `.agents/README.md` first. It covers the shared status, your branch's
work file (`discipline work`: its continuation point), the team's preferences, how we work and
environment quirks. Keep the work file's continuation point current after every step, and
`.agents/STATUS.md` current when something shared changes. Before starting a step that edits files,
write it and the files it touches under "In progress" in the work file; set it back to "nothing" when
the step is done. (The discipline plugin shows a new session the continuation point and any
unfinished step, and asks for the work file to be updated when code changed after it.)

A task manager and linked notebook (Todoist-style tasks plus Obsidian-style notes) over plain markdown
files, on web, iOS, Android and desktop (Linux, macOS, Windows), offline-first, self-hosted or SaaS.
Agents use it by editing the files directly or through MCP. First user: the product owner; shared
vaults for teams follow. Phases 1 (local core) and 2 (sync server, web client) are built; the local desktop app is the MVP.
App sync (`docs/proposals/app-sync.md`) added on top: the desktop and web apps sign in to a server and
keep their vaults in sync (invites, server lookup by email or domain, conflict cards), the web app
installable and offline with a phone layout, live co-editing on the web, and agents' own tokens.
Why it exists (the problem, the users, what success looks like, the non-goals) is section 0 of
`docs/SPEC.md`; read it before any judgement call no rule settles. The specification is in `docs/SPEC.md`. Read the relevant section before you change behaviour, and
update the spec when behaviour changes. When a change comes from user feedback or a product decision,
or settles a technical question someone could revisit (a dependency, a store, a boundary, a pattern, an
approach abandoned), also add a decision (`discipline decisions new "<title>" --kind product|technical
--by agent|together|people`, a file in `docs/decisions/`): what triggered it, who decided, the decision,
the alternatives turned down and what was tried and abandoned, and where it is in the spec. Before
designing, check what was turned down already (`discipline decisions list --area <area>`,
`discipline decisions search <words>`). New features start as a proposal in `docs/proposals/` (template:
`docs/proposals/TEMPLATE.md`) with the user's open questions.

## Layout
- `docs/SPEC.md`: the spec; its section 3 links the detailed design in `docs/spec/` (01 format, 02
  queries, 03 MCP/CLI, 04 sync, 05 server, 06 UX). `docs/decisions/`: one file per decision.
- `Makefile`: the gate. `mise.toml`: every tool version. `.github/workflows/check.yml`: CI runs the gate.
- Built (each new directory is added to a review unit in the change that creates it): `crates/vault-core`
  (format, index, query, merge, sync client, MCP tools; pure logic plus IO adapters behind traits),
  `crates/vault-cli` (the `allmend` CLI), `crates/allmend-server` (the `allmend-server` server), `app/` (React + TypeScript UI) with
  `app/src-tauri/` (Tauri 2 shell), `app/src/i18n/locales/` (translation catalogues).
- `.claude/settings.json`: enables the discipline plugin (marketplace `chaordic`), which brings the
  reviewer agents, the review loop (`/discipline:review-loop`), the guides (`/discipline:working`,
  `/discipline:engineering`, `/discipline:stack`) and the `discipline` command.
- `.claude/review/`: the review loop's configuration (`units.json` splits the repo into review units; `project.json` holds this project's settings for the workflow) and its state. The bookkeeping and the gate checks are the `discipline` command (`discipline help`), from the discipline plugin; the gate runs it pinned.
- `.agents/`: the handover folder for new sessions; `.agents/profile.json` is the project profile that decides which lenses run.

## Commands
- `mise install` once, then `make check`: the full gate. It must pass before you declare any work done.
  It runs its checks side by side, then the ones that measure time alone (`check-parallel`, `check-timed`).
  It runs `cargo fmt --check`, `cargo clippy -D warnings`, `cargo llvm-cov` (line floor in the Makefile),
  `cargo deny check` (licences, RustSec advisories, sources), jscpd, `discipline check` (pinned), and `make name-check` (the earlier product name nowhere outside
  history; allow-list in `scripts/name-check.sh`) and `make licence-check` (the
  `SPDX-License-Identifier: AGPL-3.0-or-later` line in every source file, `--fix` adds it; LICENSE,
  licence metadata, holder and version consistent; `scripts/licence-check.sh`).
  The app's steps (tsc, eslint, vitest with coverage, npm audit, npm licences against deny.toml (`make app-licences`), i18n completeness) are added with `app/`.
- `make test`: the Rust tests without coverage. `cargo test -p <crate>` for one crate.
- `make lint`: the fixer's quick check. Slow suites (Playwright end-to-end against the production build
  on Linux, macOS and Windows; an `allmend-server` image smoke test) are run by the main session after agents
  finish; their make targets are added with the code.

## Non-negotiable rules
The short, binding form of how we build. The reasoning, and the engineering principles these come from
(E1–E10), are in /discipline:engineering (or `discipline doc engineering`), and this project's own in
`.agents/ENGINEERING.md`; cite the E-number when a decision or finding rests on one. How we work (the
request loop, verification, delegation, handover) is /discipline:working.
- **Check, then ask; never assume silently.** Before asking the user, look for an existing answer
  (`discipline decisions search <words>`, the spec, the proposals, STATUS.md) and apply it, citing it.
  Agents decide only technical, reversible choices invisible to users, and record them. The user decides
  anything user-visible, money, permissions, data, legal, cost, external commitments, and anything hard
  to undo. Work that can't wait proceeds on the most conservative assumption, marked
  `(assumed <YYYY-MM-DD>, not confirmed)` in the spec, listed in the branch's work file and reported;
  never written into the spec as settled. `discipline assumptions` lists them.
- **Tests for everything.** Every new function or endpoint gets tests in the same change.
  - Use property-based tests or fuzz tests for parsers, conversions, arithmetic and anything with an
    invariant: proptest and cargo-fuzz (Rust), fast-check (TypeScript). The vault format must
    round-trip (parse then write changes nothing) and the merge must never drop text.
  - Code that touches a database, mail server or other external system is tested against the real
    service (testcontainers or a container started by the test). Do not mock the database. (E5)
  - Every bug fix gets a regression test that fails without the fix.
  - Fix the code, not the tests: an existing test's expected value changes, or a test is loosened,
    skipped or deleted, only when the spec or a decision says the old expectation was wrong, cited in
    the test.
- **Every failure is ours.** A red gate, a flaky test, a stray error or warning is investigated to its
  root cause and fixed with a regression test, whether this change caused it or not. Re-running until
  green is not a fix; "unrelated" and "pre-existing" are not reasons.
- **Observable, with quiet logs.** Every server process and job emits traces and metrics, with the
  trace ID in every log line and error response. Log at error level only real failures (a broken
  invariant, a failed dependency, a bug), once, where they are handled; expected outcomes (validation
  failures, not found, access denied, a retry that succeeds) are never logged as errors. No secrets or
  personal data in logs, traces or metric labels. Tests fail on error logs they did not expect, and a
  test of a failure path asserts the one error log it expects. Client errors are reported through our
  own endpoint. (E9) `allmend-server` and the CLI use `tracing` with OpenTelemetry export; a test helper captures logs (added in phase 1).
- **Strict lint.** Don't add lint suppressions without a specific reason in a trailing comment. Never
  weaken the lint configs to make code pass.
- **Generated code** is never edited by hand; regenerate it (E2). Commands are added with the first generated code.
- **Claims match the code.** User-facing copy (marketing pages, docs, help texts) claims only what is
  built, and tests pin the claims to the code where they can.
- **Translations are written for the market, not translated.** Every non-English text reads as if a
  native copywriter for that market wrote it: idiomatic sentences, no calques of the English, no English
  list rhythm or headline structure. Keep the meaning, and every claim, exactly as in the English. Keep
  the established register and the product's terminology. Locales: en-US, en-GB, de-DE, de-CH, fr, it, es, nl, sv, da, nb, fi;
  catalogues in `app/src/i18n/locales/`; register and variants: docs/SPEC.md section 5. de-CH never uses ß.
- **National or customer-specific rules are never hard-coded.** Country- or customer-specific behaviour
  is configuration on a generic engine, or a module behind an interface, chosen by data, so one
  country's rules never reach another's users (E4). Here: quick-capture date grammars, date and number
  formats and week starts are per-locale data on one parser and `Intl`, never `if locale == ...` branches.
- **The markdown files are the source of truth.** Nothing a user can see lives only in an index,
  cache or database; everything derived can be rebuilt from the files. The one exception, and a hard
  rule: membership, roles and tokens live only on the server and never in vault files.
- **One implementation of the format.** Only `vault-core` parses or writes vault markdown. The UI, CLI,
  MCP and server call it; nothing else parses markdown.
- **Minimal writes.** A change rewrites only the lines it changes, preserves unknown tokens and
  formatting, and keeps `@id`s.
- **Never lose an edit.** A merge that cannot reconcile keeps both versions (a conflict callout).
- **Every write has an actor** (user, device, agent token or external), recorded in history.
- **Portable paths** on Linux, macOS, Windows and mobile (docs/spec/01-vault-format.md).
- **Tenant isolation in `allmend-server`:** every query is scoped by vault and checked against the caller's
  role; each data-access path has a cross-vault isolation test.

## Review loop
Run `/discipline:review-loop` at the end of each phase or sizeable feature, or as a periodic
sweep. It is incremental and cheap when little has changed:
- **Standing permission:** agents run the review loop on their own, without asking, at the end of each
  phase or sizeable feature, and run the full gate after it, for everyone, 8 units per run, no usage
  stop. Given by the product owner on 2026-11-25.
- **Who answers review questions:** the product owner (repository owner); they make all product decisions.
- **Branches:** review on the branch before its pull request; CI runs the gate on every pull request.
  The ledger, history and trees in `.claude/review/` are committed and merge by keeping both sides.
- **Units and lenses:** `.claude/review/units.json` splits the repo into units, each with the lenses
  that apply to it. Which lenses exist at all follows from `.agents/profile.json`
  (`discipline lenses show`); after changing the profile, run `discipline lenses apply` and add
  any new lens to the units where it applies. A unit's `context` lists files outside it that also make
  a lens stale (the API contract for the contracts lens).
- **Ledger:** `.claude/review/ledger.jsonl` records the content hashes each (unit, lens) pair was
  reviewed at, so only stale pairs are reviewed, never-reviewed ones first, up to `maxUnits` per run
  (default 8).
- **Diff reviews:** a changed unit is reviewed as a diff against the tree it was last marked at
  (pinned under `refs/review/trees/`, recovered from a matching commit if lost).
- **Questions, not guesses:** where the spec, `docs/decisions/` and the proposals don't settle a
  behaviour, reviewers raise a question for the user; it is never fixed by an agent. Open ones:
  `discipline review questions`. Once answered and recorded in the spec and DECISIONS,
  close it with `discipline review answer N --reason "..."`.
- **Each run:** one read-only reviewer per unit applies every pending lens; one skeptic per unit
  verifies its findings (a refuted critical or high security or supply-chain finding gets a second,
  independent verifier); a check confirms the read-only phases changed nothing; one fixer handles all
  confirmed findings and runs lint plus the affected tests; a reviewer then checks only the fixer's
  diff. Outcomes go to `.claude/review/history.jsonl`.
- **Run the full gate yourself after the loop.**
- **No repeats:** reviewers see every earlier finding in their unit (`discipline review show <unit>`); a
  finding is rejected only with a written reason.
- **Usage guard (opt-in):** `stopAt: <weekly %>` and/or `stopAt5h: <5-hour %>` stop gracefully at
  that usage.
- **Progress:** `discipline review status`. When you add a directory, add it to a unit;
  the gate fails on uncovered files, and on units that disagree with the profile.
