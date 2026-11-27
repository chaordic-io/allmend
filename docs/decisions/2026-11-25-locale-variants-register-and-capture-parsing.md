---
title: Locale variants, register and capture parsing
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [i18n]
spec: ["5"]
tests: []
superseded-by:
---

## Trigger

Ten assumptions recorded during the discipline bootstrap were put to the product owner with a recommendation each. They answered "all fine" (2026-11-25).

## Decision

Completes docs/decisions/2026-11-25-twelve-launch-locales.md:
- Norwegian is Bokmål (`nb`). French, Italian, Spanish and Dutch launch as fr-FR, it-IT, es-ES and nl-NL.
- The register is informal: du, tu, tú, je (and the equivalents in the Nordic languages).
- The UI is fully translated in all twelve locales at launch.
- Quick-capture date parsing works in English at launch. Other locales are added later as per-locale grammar data on the same parser.

## Alternatives turned down

- **Capture parsing in all twelve locales at launch:** a large amount of grammar work per language, which would delay launch
- **Formal register:** unusual for personal productivity apps
