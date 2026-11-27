---
title: Twelve launch locales
date: 2026-11-25
kind: product
decided-by: people
people: [product-owner]
area: [i18n]
spec: ["5"]
tests: []
superseded-by:
---

## Trigger

The product owner chose to add languages at launch, and listed: "English (US and UK), German (Swiss and High), French, Italian, Spanish, Dutch, Swedish, Danish, Norwegian, Finnish"

## Decision

The user interface launches in en-US, en-GB, de-DE, de-CH, fr, it, es, nl, sv, da, nb and fi. Each locale formats dates, times and numbers in its own conventions. de-CH uses Swiss spelling (no ß) and Swiss formats.

Still open, as assumptions in docs/SPEC.md section 5: Norwegian as Bokmål (nb), which French, Italian, Spanish and Dutch variants, the register, and whether quick-capture date parsing works in every locale or in English first.

## Alternatives turned down

- **English only at launch:** turned down by the product owner
