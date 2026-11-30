---
title: 'The pitch: a shared workspace that works the way you already do'
date: 2026-11-30
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [product, docs]                     # one or two of the spec's areas, e.g. invoicing
spec: ["0"]                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---
## Trigger

Product owner, 2026-11-30: "In terms of angle and sales pitch: the way I see this evolving is, it's a
shared workspace for humans and agents, with an interface and approach that is familiar to humans.
Humans don't have to change much about how they work. Is this a fair characterisation? Does it
change/adjust the pitch in any way?" After the proposed adjustment: "yes, make the adjustments."

## Decision

- Lead message: agents come to where people work; people don't learn a new tool for them. Most agent
  tools make people adopt the agent's interface (chat, terminal, dashboards); Allmend doesn't.
- One-liner: **"A shared workspace for you and your agents, one that works the way you already do."**
  Second line: "In plain files you own."
- Proof points, in order: familiar notes and tasks; delegate as to a colleague (assign, tick an
  answer); see and undo what every agent did; your files.
- "Files you own" becomes the trust point, not the headline; "agents as colleagues" the consequence.
- Careful claims: "people don't change much" is said of organising work; delegating is new behaviour,
  pitched as delegating to a colleague. "Familiar" never means Obsidian- or Todoist-compatible
  (Obsidian compatibility is a non-goal, section 0).
- UI rule that follows: no agent jargon where people work (MCP, tokens, prompts stay in Settings
  and help pages).
- It supports the notes round (decision 2026-11-30-first-release-adds-templates-…): familiar features
  make the claim true.

## Alternatives turned down

- The previous one-liner, "Where you and your agents get work done together, in files you own.":
  leads with ownership rather than the reason to switch.
- "Humans don't have to change how they work" as an unqualified claim: delegating to agents is new.

## Where

docs/SPEC.md section 0 (Positioning); README.md (tagline, "What it is"). The publishing pass's final
pitch follows it.
