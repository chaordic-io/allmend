---
title: "Quick capture: a data-driven word-level parser"
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [ux]
spec: ["3.7"]
tests: []
superseded-by:
---

## Trigger

Building quick capture (docs/proposals/local-core.md step 7): English at launch, with other locales
later as grammar data (docs/decisions/2026-11-25-locale-variants-register-and-capture-parsing.md).

## Decision

- `vault-core::capture` is a hand-written, word-level parser driven by a per-locale `Grammar` value
  (words, numeric date order, defaults). `Grammar::en_us()` and `en_gb()` differ only in data, and
  the parser has no locale branches (CLAUDE.md).
- The API uses jiff civil (floating) types. The output is field values in the 01 formats. Writing
  the task line is left to the format and ops modules.
- Matching is conservative: `[[links]]`, `[text]`, code spans and literal `@key(...)` tokens are never
  parsed, and a phrase counts only if it matches whole (SPEC R-3.7.2).

## Alternatives turned down

- **A general NLP date library (chrono-english and similar):** English-only by design, no
  per-locale data, and no control over false positives or chip spans.
- **Regex tables per locale:** hard to keep chip spans and conservative whole-phrase matching correct.
