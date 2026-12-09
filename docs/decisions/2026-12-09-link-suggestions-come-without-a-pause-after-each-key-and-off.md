---
title: 'Link suggestions come 20 ms after a key and offer the best 50'
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.21, R-3.2.24, R-3.6.154]
tests: [app/src/shell/editor/NoteEditor.test.tsx, crates/vault-core/src/index/suggest.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The multi-vault performance pass (product owner, 2026-12-09, "We should make sure that it works on
large single vaults, and large multivaults") measured `[[` suggestions at 124–132 ms per key even
with one vault (budget R-3.6.154: 100 ms median). The core's part was 3–4 ms; CodeMirror waited
100 ms after every key (`activateOnTypingDelay`, its default) before asking.

## Decision

- The `[[` completion asks 20 ms after a key (`activateOnTypingDelay: 20`, CodeMirror's default
  100). CodeMirror runs one query at a time and asks again when it finishes, so fast typing does
  not queue calls.
- `suggest` takes an optional `limit`; the editor asks for the best 50 (the link field for its own
  count), and the core stops once it has them. On the web, the vaults' combined list is cut to it.
  Headings get their own word table instead of being split on every key. R-3.2.24's order holds.
- Measured: 125–132 → 29–43 ms per key with no pause (desktop and web, one vault and five); the
  20 ms pause adds at most that.

## Alternatives turned down

- **No pause at all (`activateOnTypingDelay: 0`):** built first; on the desktop (WebKitGTK) the "/"
  menu (R-3.6.99) then never opened, 8 of 8 runs of linking.e2e.ts; 20 ms passed 8 of 8, as did
  the default 100 ms. The delay is one setting for every completion source in the editor.

- **Keep the 100 ms pause and speed up the core:** the core was already a few ms; the pause was
  most of the time.
- **Return every match:** with large vaults the menu shows a few dozen at most; the rest cost time
  to rank and send.
