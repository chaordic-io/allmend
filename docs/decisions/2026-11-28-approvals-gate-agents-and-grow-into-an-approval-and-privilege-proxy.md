---
title: 'Approvals gate agents, and grow into an approval and privilege proxy'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: ["0"]                  # section 0 Positioning; the rest when built
tests: []
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner asked whether human-in-the-loop approvals could work "across a heterogenous set of
systems, such that an agent couldn't go rogue and by-pass humans by using their identity/tokens",
asked for a proposal queued last, then: "take your recommendations. I think the key thing here is, we
want to build something that can act as an approval proxy to do real actions on real systems that
are not built by us. It becomes almost like an identity/privilege proxy then eventually." And on
the positioning wording: "the wording can be improved slightly, but it is correct." (2026-11-28)

## Decision

- docs/proposals/approvals.md is accepted with its recommendations: new agent tokens need no
  approval until an owner sets a policy; owners and editors approve; "four eyes" offered per vault,
  off by default; requests expire after 7 days; self-contained signed proofs plus an online single-use
  call; queued last, after app sync and the sync server work.
- Approvals live only on the server, agent tokens can never approve, and approving needs a fresh
  passkey ceremony with user verification.
- The direction: Mimirbase grows into an approval and privilege proxy (proposal §3.5): it holds
  external credentials, agents act through a generic HTTP and MCP proxy, policies allow, hold for
  approval or refuse each call.
- Third-party systems are added to the generic proxy through a plugin API (product owner: "generic
  proxy. Third party systems get added through a plugin/api system we add to the proxy."); the
  plugin API's form is decided when the proxy is built (proposal §Q9).
- Section 0's Positioning says Mimirbase is "two things in one": a notes and tasks app for people's
  own work, and the place where people and agents coordinate shared work; in time also the approval
  and privilege proxy.

## Alternatives turned down

- Approvals as ticked tasks in the vault; any human session approving without user verification;
  MCP elicitation as approval; a workflow engine with a connector per system (the proxy is generic).
- Gates on by default for new agent tokens; owners-only approval; no expiry.
