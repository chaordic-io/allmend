---
title: Paths and modules must differ in more than letter case
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [infra]                # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [scripts/case-check.test.sh]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The macOS desktop build failed on GitHub Actions on 2026-12-04 (the owner's paste): five pairs of
app modules in one folder differed only in letter case and extension (`shell/menu.ts` and
`shell/Menu.tsx`, `sidebar.ts`/`Sidebar.tsx`, `agents/activity.ts`/`Activity.tsx`,
`editor/outline.ts`/`Outline.tsx`, `tasks/statusMenu.ts`/`StatusMenu.tsx`). macOS and Windows
file systems ignore case, so `import … from "./Menu"` found `menu.ts`, and tsc failed. The Linux
gate never saw it. The same day the Linux gate failed because mise installs the Rust toolchain
without the components rust-toolchain.toml lists (rustfmt missing).

## Decision

- The lower-case modules were renamed to names of their own: `appMenu.ts`, `sidebarItems.ts`,
  `activityCounts.ts`, `outlineTree.ts`, `statusPicks.ts` (their tests with them), and
  `Claims.test.tsx` to `claimsInTheApp.test.tsx`.
- `make case-check` (scripts/case-check.sh, with its own test, part of `make check`) fails on two
  tracked or untracked paths that differ only in case, and on two script modules in one folder
  whose names differ only in case and extension.
- The gate's CI job installs the toolchain's components (`rustup component add rustfmt clippy
  llvm-tools-preview`) as it installs the WebAssembly target.

## Alternatives turned down

- Turning on `forceConsistentCasingInFileNames` alone: it catches an import whose case differs
  from the file it resolves to, but on Linux `./Menu` and `./menu` resolve to different files and
  both are consistent, so it would not have caught this.
- Renaming the components instead of the modules: the components' names are the ones the rest of
  the app and the tests use; the modules were the odd ones out.
