---
title: The owner confirms 164 assumptions as built and closes the superseded ones (2026-12-25)
date: 2026-12-25
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner asked, on 2026-12-25, for the open assumptions in `docs/assumptions/` "as multiple
choice questions here". They were put in chat, four at a time: the ones users see or that bind us
one by one, the technical ones in one question ("Confirm all as built"), the superseded ones in
another ("Close as superseded"). Ticks recorded in `docs/assumptions/app-sync.md`, `general.md` and
`review-answers-2026-12-21.md` on 2026-12-25.

## Decision

Every ticked item whose built option was chosen stands as built, and its spec text is no longer
marked assumed:

- app-sync: A1–A9, A11–A14, A16–A37, A39–A42, A44–A63, A65–A69, A71, A72, A74–A79, A82–A103,
  A105–A109, A114, A116–A126, A128, A129, A131–A133, A135–A160 (except A134, A145), and A127 as
  built by task app-sync/24 (hold only the refused agent; decision
  2026-12-23-task-app-sync-22-also-owns-the-vault-and-session-history-wri.md).
- general: A2–A9.
- review-answers-2026-12-21: A1–A17.

Asked one by one and confirmed: A6, A7, A35/A40 (desktop sign-out doesn't ask), A36/A41 (Disconnect
asks), A28, A29, A33, A34/A39, A55, A62, A106, A107, A65–A68, A71, A76, A78, A82, A85, A24, A46–A48,
A117, A121, A147, A151, A128, A129, A132, A63/A103, A22, A53, A58, A74, A83, A97, A100, A101, A114,
A126, A133/A152/A155 (Cancel in Connect gives the agent's earlier access back), A138/A140, A153/A154
(a co-author who left is dropped after a member-list check), general A5, A6–A8, A9,
review-answers A1 (the later answer wins: links are repaired), A4 (the refusal stays), A9, A14.

Superseded, closed with what replaced them: A77 and A79 (desktop invites, A99), A98 (the hint,
A144), A116 (co-authors, task app-sync/22), A123–A125 (bookkeeping, done), A127 (task app-sync/24).

A111–A113 stay open until they are checked on real devices.

## Alternatives turned down

- Each item's other options, as listed under it in the checklist.
- Asking all 182 one by one: the owner chose to confirm the technical ones together.
