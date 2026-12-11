---
title: A version tag drafts a GitHub Release with every download
date: 2026-12-11
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [release]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.138]            # the docs/SPEC.md section(s)
tests: [app/scripts/startsEverywhere.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/starts-everywhere.md
---

## Trigger

Product owner, 2026-12-11: "can we somehow automate the pipeline such, that when we tag a version,
we automatically also publish a release, with the downloads attached per platform?" release.yml
built and checked every bundle on a `v*` tag but only kept them as workflow artifacts (zipped, 30
days, for signed-in GitHub users). Asked about the open points, the owner: "Please proceed as you
see fit. I think we self-sign for now. Apple Developer ID will come soon, but want to release
0.1.0 without it."

## Decision

- A `publish` job in release.yml runs only for a pushed `v*` tag and only after the `desktop` and
  `cli-static` jobs passed (so a bundle that failed to build, install or start is never released).
- It checks that the tag is the app's version (`tauri.conf.json`; `make licence-check` keeps the
  rest equal) and that `docs/release-notes/<version>.md` exists, downloads the desktop bundles and
  static CLIs, writes one `SHA256SUMS` over them all, and creates the release with the runner's own
  `gh` (no third-party action), titled "Allmend <version>", the release notes as its text with
  their relative links made absolute at the tag.
- Chosen by the agent where the owner said "as you see fit", each easy to change:
  - the release is a **draft**: the owner looks over the files and publishes it (`gh release
    edit vX.Y.Z --draft=false`, or one click);
  - it is not marked pre-release;
  - the allmend-server image is not attached until a registry is decided.
- Only this job may write to the repository (`contents: write`); the workflow stays read-only.
- Signing stays as it is for 0.1.0: macOS ad hoc, Windows unsigned (a self-made Windows certificate
  doesn't satisfy SmartScreen, so it isn't added). Developer ID and notarisation follow when the
  owner's Apple account is ready (proposals/starts-everywhere.md step 6).

## Alternatives turned down

- Publishing at once instead of a draft: the first releases get a look before they are public.
- A third-party release action: the runner's `gh` does it, one dependency fewer (E6).
- Attaching the workflow's artifacts as they are (zips): people would download a zip holding the
  installer; the files are attached as built.
