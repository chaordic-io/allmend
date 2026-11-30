---
title: 'The owner confirms the recommendations of 2026-11-30: step 6''s assumptions, Agenten in German, the read log on by default'
date: 2026-11-30
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.96, R-3.10.35, R-3.6.89, R-3.3.97]
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Asked for status, the product owner was shown the open items of 2026-11-30, each with a
recommendation (agents step 6's three assumptions; German "Agents" against "Agenten"; context
packs Q5, the read log). Their answer: "Otherwise, take your recommendations."

## Decision

Confirmed as recommended:

1. **Activity's cold budget is 400 ms** for a week of 5,000 changes (R-3.3.96), not the proposal's
   200 ms: parsing each version once costs about 210 ms (decision
   2026-11-30-activity-is-computed-per-change-from-its-two-versions-cached).
2. **"Asks a person" is read from the vault now** (R-3.10.35), by the rule "Waiting on you" uses,
   rather than "in the same group".
3. **The Changes feed shows at most 5 task lines per change**, then "and N more changes" (R-3.6.89).
4. **German says "Agenten"** (plural; "des Agenten", "dem Agenten"), not the English plural
   "Agents", in de-DE and de-CH: the usual German noun (as in "KI-Agenten"), written for the market
   (CLAUDE.md "Translations").
5. **The read log is on by default** (context-packs.md §Q5 (a)): device-local, 30 days, with
   "Forget what agents read" and an off switch per device (R-3.3.97, R-3.6.90).

Not covered: the older open assumptions (`discipline assumptions`) and review questions
(`discipline review questions`), which were not in the list shown.

## Alternatives turned down

- 200 ms cold: below the parser's own cost; would need a parser rework or write-time computing.
- "In the same group": ambiguous, and it disagrees with what "Waiting on you" shows.
- No limit on task lines: one large rewrite would push the rest of the feed out of view.
- The English plural "Agents" in German: reads as an English carry-over.
- The read log off by default: suggestions and the audit would be empty for almost everyone.
