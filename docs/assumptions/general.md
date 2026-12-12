# Assumptions: questions no proposal owns

Questions about code no proposal's task changed (found by the review loop).

<!-- Questions the spec didn't settle while the code they concern was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

## Settled

- A1. E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow → One signing job runs only for tags in the `release` environment, and the owner moves the secrets into that environment and limits it to v* tags (built) (product owner, 2026-12-12) → docs/decisions/2026-12-12-the-release-environment-holds-the-update-key-and-admits-only.md
