---
title: AGENTS.md keeps a managed block and the full guide is generated
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, format]       # one or two of the spec's areas, e.g. invoicing
spec: ["3.3.1", "3.3.4", "3.1"]  # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/vault/guide.rs: refresh_keeps_user_text_and_is_idempotent", "crates/vault-core/src/vault/tests.rs: r_3_3_72_open_refreshes_an_older_guide_block_as_system", "crates/vault-core/src/vault/tests.rs: r_3_3_72_a_failed_guide_refresh_never_stops_the_vault_opening", "crates/vault-core/src/lint/tests.rs: r_3_3_72_an_agents_md_without_the_managed_block_is_information", "crates/vault-mcp/tests/mcp.rs: r_3_3_74_instructions_and_the_guide_resource", "crates/vault-cli/tests/cli.rs: r_3_3_73_help_agents_prints_the_full_guide_without_a_vault", "crates/vault-cli/src/cli.rs: r_3_3_73_the_guide_lists_every_command_and_no_other", "crates/vault-cli/tests/cli.rs: r_3_3_3_init_writes_the_managed_guide_and_no_claude_md"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner asked whether each vault should have a hidden `.agents/` folder for agent
instructions. The alternative proposed instead was accepted on 2026-11-27 ("yes on all"): keep
`AGENTS.md` as the single, short entry; let the app keep its own part of it current between
markers; generate a full guide (`mimirbase help agents`, MCP) from the same source; and write a
tiny `CLAUDE.md` that imports `AGENTS.md` only if Claude Code does not read `AGENTS.md` natively.

## Decision

- `AGENTS.md` stays the single entry, short: what the vault is, the file conventions (notes,
  links with `[[Note|text]]`, tasks and tokens, projects as folders, attachments) and how to work
  safely (CLI or MCP, or editing files until `mimirbase lint` is clean). It documents only what is
  built.
- The app's part is the block from `<!-- mimirbase:start -->` to `<!-- mimirbase:end -->`, with a
  version line `<!-- mimirbase:guide-version N -->` after the start marker. Only `vault init`
  writes the block. On vault open, a block of an older version (or with no version line) is
  replaced by this version's, as the actor `system`, only if the text differs; everything outside
  the markers is kept byte for byte. An existing `AGENTS.md` without markers is left alone, and
  lint gives the information `agents-md-unmanaged` (SPEC R-3.3.71, R-3.3.72, R-3.1.54).
- `mimirbase help agents` prints the full guide: the block's text, then the token reference,
  dates and times, recurrence, links, projects, the query syntax, the CLI commands, the MCP tools
  (from the server's own tool list) and dos and don'ts. The MCP server sends a short version in its
  `instructions` and the full guide as the resource `mimirbase://guide` (SPEC R-3.3.73, R-3.3.74).
- No `CLAUDE.md` is written. Checked on 2026-11-27 (Claude Code's memory documentation,
  code.claude.com/docs/en/memory): Claude Code v2.1.277 and later reads `AGENTS.md` itself when
  there is no `CLAUDE.md` or `CLAUDE.local.md` in the working folder or above it; a `CLAUDE.md` in
  the vault would make it read only that file (SPEC R-3.3.75).

## Alternatives turned down

- A hidden `.agents/` folder in each vault: a second place to look, which agents do not read on
  their own (Claude Code, for one, reads nothing under `.agents/`), and more files in every vault.
- Refreshing the whole `AGENTS.md`: it would overwrite what users write for their agents.
- Adding the block at the top of an existing `AGENTS.md` without markers: it changes a file the
  user wrote; only `init` writes the block, and lint points at the full guide.
- Refreshing whenever the block's text differs, whatever its version: an older app on another
  device would put its older text back, and two devices would write the file back and forth
  through sync. The version line makes only a newer version refresh.
- A tiny `CLAUDE.md` with `@AGENTS.md`: not needed now that Claude Code reads `AGENTS.md`, and
  harmful, since its presence stops Claude Code reading `AGENTS.md` directly.

## Conventions taken during the build

- The version line (`<!-- mimirbase:guide-version N -->`) inside the block, so the markers stay
  exactly as agreed; a test pins the block's hash to its version, so a change of the text without
  a new version fails.
- An edit inside a block of the current version is kept until a newer version replaces it.
- The block's lines end in CRLF when the start marker's line does (the note's own endings,
  R-3.1.4).
- A refresh that fails (read-only storage) never stops the open; it is reported as an open
  warning, like a failed compaction, and the next open tries again.
- The CLI's own `help` command replaces clap's, so `mimirbase help agents` works; `mimirbase help
  <command>` still prints a command's options.
- The guide's CLI table is pinned by a test to the commands `mimirbase` has, and its MCP tool
  table is generated from the server's tool list, so neither can claim a command or tool that
  does not exist.

## Amendments

- 2026-11-27: guide version 2 adds "Working with people" (product owner: "can you add to the AGENTS.md template so we document the people and agents together?"); only built behaviour, the rest is added with docs/proposals/agent-collaboration.md's steps.
