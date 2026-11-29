---
title: Sandboxed agents mean bring your own sandbox; no generated sandbox in the first release
date: 2026-11-29
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]
spec: []
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-29, on step 7 of docs/proposals/agents-in-the-app.md (the sandbox
generator): "What's the sandbox thing? I was more thinking bring your own sandbox, but not sure what
this entails." After the difference was explained: "yes, I agree. We don't need another agent
sandbox when lots exist."

## Decision

- Sandboxed agents in the first release are **bring your own sandbox**: Connect offers "Use in your
  sandbox" with three steps — the self-contained `allmend` binary (the static Linux build from
  step 1), mount only the vault read-write, paste the agent's MCP line (`allmend mcp --vault <path>
  --as agent:<name>`, or the agent's config block) — plus a "Check connection" test and a help page
  (container, devcontainer, bubblewrap/firejail, VM).
- The step-7 spike stays, smaller: file locks and change events across a mount on macOS and Windows
  hosts (Docker Desktop), since claims depend on them.
- Turned down for the first release: generating Dockerfile/compose/devcontainer files and the
  model-provider network proxy. Possible later as "Create a sandbox for me".
- Changes the accepted proposal's §3 sandbox design and step 7 (about 5 h → about 2 h); the
  recommended path stays "sandboxed", now with the user's own sandbox.

## Alternatives turned down

- The generated sandbox (proposal as accepted): another sandbox where many good ones exist; the
  least certain part of the plan.
