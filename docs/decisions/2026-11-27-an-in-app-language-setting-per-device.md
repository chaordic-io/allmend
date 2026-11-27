---
title: 'An in-app language setting, per device'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [i18n, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.5, R-3.6.25]    # the docs/SPEC.md section(s)
tests: [app/src/shell/views/LanguageSetting.test.tsx, app/src/i18n/locales.test.ts, app/src/platform/deviceSettings.test.ts, "app/src/test/e2e/shell.e2e.ts (R-3.6.5: pick German in Settings)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-27: "given we have multiple languages, we should support changing the
default preference in the same screen where we will (eventually) setup sync server, and dark/light
theme." An agent proposed the design below; the product owner did not object.

## Decision

- Settings has a **Language** setting: "System" (the default, and the behaviour before this
  decision: the first of the system's preferred languages with a catalogue, R-3.6.5) or one of the
  twelve launch locales. Each locale is named in its own language: English (US), English (UK),
  Deutsch, Deutsch (Schweiz), Français, Italiano, Español, Nederlands, Svenska, Dansk, Norsk bokmål,
  Suomi. "System" is a message, in the current UI language.
- The choice is remembered **per device** (local storage, as the theme is, R-3.6.8), never in a
  vault.
- A change applies **at once**, without a restart: the UI strings, `Intl` date and number
  formatting (R-3.6.7), the page's `lang`, and the quick-capture grammar chosen for the locale
  (R-3.7.12). While "System" is chosen, a change of the system's languages is followed while the app
  runs.
- Settings shows, in this order: Vaults, Language, Theme, then the sync-server note.

## Alternatives turned down

- Keeping the language in the vault's `.vault/config.toml` or a synced setting: the language is a
  property of the person at a device, not of a vault; two people sharing a vault may read different
  languages.
- Requiring a restart after a change: the catalogues already load at run time, so nothing needs it.
- Naming the locales in the current UI language ("German", "Allemand"): a user who landed in a
  language they cannot read must still find their own.

## Conventions taken during the build

- The locale names are data (`LOCALE_NAMES` in `app/src/i18n/locales.ts`), not catalogue messages:
  they are the same in every catalogue, and each option carries its own `lang` for screen readers.
- The setting is a native `<select>` (thirteen options are too many for the theme's segmented
  control). Storage key `language`; an unknown stored value reads as "System".
- Week start: the UI has no locale-driven week start; weeks follow the vault's `week_start`
  (R-3.3.4), so the language setting does not change it.
- The theme and the language share one small helper for device-remembered settings
  (`app/src/platform/deviceSettings.ts`).
