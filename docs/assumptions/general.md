# Assumptions: questions no proposal owns

Questions about code no proposal's task changed (found by the review loop).

<!-- Questions the spec didn't settle while the code they concern was built. Each was built on the recommended option
(ticked), unless it is marked blocking. To answer, tick the question: with the ticked option unchanged it
confirms what was built; tick another option instead (and untick the built one), or "Other:" with a few
words, to have it changed. Agents process answered questions into decisions and move them to Settled.
Reference: /discipline:working, "Deciding, assuming, asking". -->

## Open

- [ ] **A1. E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow** — built (.github/workflows/release.yml:92)
  Review (security): Only the owner can finish the hardening in the repository settings. In GitHub, the environment `release` must be created and its deployments limited to `v*` tags, and TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD must be moved from the repository secrets into that environment. Until then the new `sign` job still reads the repository-level secrets. That job is now the only place the key appears and it runs only for tag pushes, but a branch-dispatched, modified workflow could still read the key.
  - [x] One signing job runs only for tags in the `release` environment, and the owner moves the secrets into that environment and limits it to v* tags (built) _(recommended, built)_
  - [ ] One signing job, with the secrets left at repository level
  - [ ] Other:
  <!-- review: {"file": ".github/workflows/release.yml", "lens": "security", "title": "E6: the update signing key is handed to the whole bundle build, where every npm package and crate build script runs, and to any branch that can dispatch the workflow", "unit": "dependencies"} -->

## Settled
