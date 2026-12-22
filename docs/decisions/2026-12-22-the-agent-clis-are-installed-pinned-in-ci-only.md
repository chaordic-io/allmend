---
title: The agent CLIs are installed pinned in CI only
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [build, dependencies]  # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.75]             # the docs/SPEC.md section(s)
tests: [app/src-tauri/tests/connect_cli.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: review-answers-2026-12-21/08
---

## Trigger

Review question app-shell Q19: the real-CLI Connect tests (`app/src-tauri/tests/connect_cli.rs`)
always skipped in the gate, because nothing installed the agent CLIs, so CI never checked the command
rows' arguments (`targets.rs`) against the real programs (E5). The product owner answered on
2026-12-21: "Install only Claude Code and Copilot CLI, pinned, in CI only (the workflow, not
package.json), with a licence exception for them, and set CONNECT_CLIS=required in CI so those tests
fail instead of skipping" (decision 2026-12-21-the-owner-answers-the-21-open-review-questions;
docs/proposals/review-answers-2026-12-21.md Q19). This records the supply-chain side of building it.

## Decision

- **What and which versions:** `@anthropic-ai/claude-code@2.1.353` (released 2026-12-18) and
  `@github/copilot@1.0.129` (released 2026-12-18), from the npm registry. Not the newest releases
  of the day (2.1.355 was hours old): a release a few days old has had time to be pulled if bad.
- **Where:** one step of the `gate` job in `.github/workflows/check.yml`, after mise sets up node,
  installs both with `npm install --global --prefix "$RUNNER_TEMP/agent-clis"`, a folder of their
  own put on `PATH` for the rest of the job. Never in a `package.json` or a lockfile, never in
  `mise.toml`, never on a developer's machine by `make setup`, and never in a build or a bundle.
- **Pinned how:** exact versions for both. Their native binaries are optional packages pinned by the
  wrapper to the same exact version. Copilot CLI's one ranged dependency (`detect-libc ^2.1.2`) is
  resolved with `--before=2026-12-19T00:00:00Z`, so a later release can't be picked up. Only Claude
  Code's postinstall runs (`--allow-scripts=@anthropic-ai/claude-code`); it copies the native binary
  into place. `--strict-allow-scripts` makes the install fail if any other package in the tree has
  an install script: without it npm still runs an unlisted package's scripts, with only a notice. After the install the step runs each CLI's `--version` and fails unless the pinned
  version answers.
- **Licences:** both are proprietary ("SEE LICENSE IN README.md", Anthropic's Commercial Terms;
  "SEE LICENSE IN LICENSE.md", the GitHub Copilot CLI License, which allows installing and running
  them). Neither check sees them: cargo-deny reads the Rust tree and `make app-licences` reads the
  npm lockfiles. So the exception is written where those checks' policy lives, in `deny.toml`, as
  one `# ci-only: <package>@<version> <licence>` line each: a tool only, not an allowed licence.
  Nothing of theirs is linked, shipped or redistributed.
- **Required in CI:** `make check` runs with `CONNECT_CLIS=required`. A Connect test whose CLI is
  one CI installs (`claude`, `copilot`) then fails where that CLI is missing instead of skipping. Any
  other value of `CONNECT_CLIS` fails too, so a typo can't switch the requirement off. Gemini CLI,
  OpenClaw and Codex still skip where they aren't installed.
- **Kept true by a test:** `connect_cli.rs` checks that the workflow installs exactly these two
  packages in one install with `--before`, each at an exact version with a version check. It also
  checks that `deny.toml` has a matching `ci-only` line for each and no other, that no
  `package.json` or lockfile names them, and that the gate sets `CONNECT_CLIS: required`.
- **Moving a version:** change the install line, its version checks, `--before` (to just after
  the newer release) and the `deny.toml` line together. The test fails if they disagree.

## Alternatives turned down

- **A `package.json` and lockfile for the CLIs** (integrity hashes for every package): the owner
  said "the workflow, not package.json". A lockfile in the repo would also put proprietary packages
  in front of `make app-licences` and the notices generator, which read lockfiles as things that
  ship.
- **mise (`npm:` backend) for the CLIs:** `mise.toml` sets up every developer's machine as well, so
  the CLIs would be installed everywhere, not in CI only. The owner turned down "all five through
  mise".
- **Allowing their licences in `deny.toml`'s `allow` list or in `licences.ts`'s exceptions:** the
  allow list says what may be linked and shipped. A proprietary entry there would let a shipped
  package with that licence pass. `licences.ts`'s exceptions match lockfile entries, and the CLIs
  have none.
- **The newest releases of the day:** hours old. See above.
- **Installing without `--before`:** Copilot CLI's `detect-libc` range would resolve to whatever is
  newest on the day CI runs.

## Conventions taken during the build

- The install folder is `$RUNNER_TEMP/agent-clis`, outside the checkout, so nothing of theirs is
  committed or scanned as the repo's.
- The CLIs' own update checks are not disabled. The tests run `claude mcp add/get/remove` and
  `copilot mcp list` only, which don't update anything, and the version checks run before them.
