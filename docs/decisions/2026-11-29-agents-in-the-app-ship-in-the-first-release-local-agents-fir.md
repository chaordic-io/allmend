---
title: 'Agents in the app ship in the first release, local agents first'
date: 2026-11-29
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]
spec: []
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-29: "how could you make the connecting of an agent and Allmend more obvious
for non-techies?"; "I think 1-2 come before a sync server? I like it. Also, it'd be great to actually
surface who the agents are and what they've done visually."; "I'd even go so far as saying it goes
into the first release. It gets a bit more wow-factor if it does. We should of course allow CLI
copilot and Claude also connect easily similarly"; "I always run agents sandboxed"; on the agent
platforms: "I think the split is ok: local first, then cloud ones when we have sync. Agree with
everything."

## Decision

- docs/proposals/agents-in-the-app.md is accepted with its full scope (about 33.5 h, the activity
  visuals included) and every recommended answer to its questions (§Q). It ships in the first
  release, after the rename to Allmend and before the publishing pass.
- One-button connect targets: Claude Code, GitHub Copilot CLI, OpenAI Codex CLI, Gemini CLI (all
  four also "Run sandboxed", the recommended path), Claude Desktop, Cursor, VS Code, OpenClaw,
  Hermes Agent and Goose; "Copy setup" for any other MCP client; targets are a data table, each
  verified against its own documentation before it is listed in the app or on the site.
- Local agents first; cloud agents (Claude.ai and ChatGPT connectors, other hosted agents) connect
  by URL through remote MCP once app sync exists (docs/proposals/app-sync.md).

## Alternatives turned down

- After the first release (first recommendation): the product owner wants it in the release.
- The trimmed scope without the activity visuals (about 23 h): the visuals are part of the point.
- Cloud agents now: they cannot reach a local folder; they need the server and app sync.
