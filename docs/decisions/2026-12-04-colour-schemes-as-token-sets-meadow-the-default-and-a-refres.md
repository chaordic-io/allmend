---
title: 'Colour schemes as token sets, Meadow the default, and a refreshed sidebar'
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.155, R-3.6.156, R-3.6.8]  # the docs/SPEC.md section(s)
tests: [app/src/theme/schemes.test.ts, app/src/shell/views/AppearanceSetting.test.tsx, app/src/shell/agents/colors.test.ts, app/src/shell/editor/linkChips.test.ts, app/src/test/css.test.ts, "app/src/test/e2e/shell.e2e.ts (R-3.6.155, R-3.6.156)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03: "The colour scheme of the app is a bit meh, especially in light
mode. Any thoughts on how to spruce up, especially the navbar, in a way that works in light and
system? Perhaps even giving the user a selection of colour schemes?" An agent proposed a five-point
plan (a refreshed default with a distinct sidebar; a Scheme setting with six schemes; schemes as
data; contrast tested for every scheme and mode; the owner picks from real screenshots first); the
owner answered "agree to all." Screenshots of all six schemes in light and dark were made; the owner
has not yet picked, and on the standing mandate the recommended answer is built: Meadow the
default, all six kept (assumed 2026-12-04, confirmed by the owner 2026-12-08).

## Decision

- **Six schemes**, each light and dark: Meadow (green; the default until the owner chose Lake, decision 2026-12-04-lake-is-the-default-colour-scheme), Lake (blue), Slate (graphite),
  Heather (purple), Clay (orange-brown) and High contrast (black and white; yellow accent in dark).
  Settings → Appearance shows them as swatches drawn in each scheme's own tokens, beside the mode
  (System / Light / Dark, unchanged). The pick is per device (local storage key `scheme`, as
  `theme`), applies at once and survives a change of mode.
- **Schemes are data**: in `app/src/styles.css` each is a `[data-scheme="…"]` block and a
  `[data-scheme="…"][data-theme="dark"]` block setting the same 13 custom properties (`--bg`,
  `--surface`, `--sidebar`, `--text`, `--muted`, `--border`, `--accent`, `--accent-text`,
  `--accent-soft`, `--focus`, `--sidebar-hover`, `--sidebar-current`, `--nav-icon`). The root
  sets none of them; `ThemeProvider` puts the device's scheme on `<html>` before the first paint.
  The default is the one line `DEFAULT_SCHEME` in `app/src/theme/theme.ts`.
- **Contrast is a gate test** for every scheme × mode (WCAG 2.2 SC 1.4.3, 1.4.11): see R-3.6.155.
  Priority, overdue, status and agent colours stay global (one meaning everywhere) and are tested
  against every scheme's grounds; overdue/missing-link red and the priority rings are at least
  ΔE 25 (CIE76) from each scheme's accent.
- **The sidebar** (R-3.6.156): its own surface, small muted labels, tinted icons, the current item
  marked by an accent bar plus a soft fill and bold text.
- To pass the new tests on the new sidebar surfaces, `--ok` (light) went from #2e7d4f to #276b44 and
  `--warn` (light) from #9a6700 to #835700 (both were under 4.5:1 on the tinted sidebars).

## Alternatives turned down

- **A runtime token table in TypeScript applied with `style.setProperty`**: two sources of the
  same colours (the CSS defaults and the table) or a flash before the script runs; the CSS blocks
  are read by the tests as they are, so the stylesheet stays the one source (E2).
- **Per-scheme priority or agent colours**: priority and agent colours carry meaning the user
  learns; changing them with the scheme would make "red ring" mean different things. They stay
  global and are tested against every scheme instead.
- **Clay with a terracotta-red accent (#9a3e1c light, #f2a684 dark)**, as first screenshotted: it
  sat ΔE 18 from the overdue / missing-link red (#b3261e) in light and ΔE 20 from its dark
  counterpart; moved to an orange-brown clay (#8f4b1a light, #ebab6f dark, ΔE 30 and 31).
- **The default scheme on `:root`** (as in the first screenshots): the default then lived in both
  the stylesheet and `theme.ts`; now only `theme.ts` names it.

## Conventions taken during the build

- The scheme names are written per market as nouns of the same images (e.g. de Wiese, See,
  Schiefer, Heide, Terrakotta; fr Prairie, Lac, Ardoise, Bruyère, Terre cuite), and "High contrast"
  as each market's system wording (Hoher Kontrast, Contraste élevé, Hög kontrast, …).
- The Settings heading "Theme" became "Appearance" in every locale; the light/dark group is "Mode"
  (the systems' own word: Modus, Läge, Tila, Tilstand, …). The palette's commands keep "theme".
