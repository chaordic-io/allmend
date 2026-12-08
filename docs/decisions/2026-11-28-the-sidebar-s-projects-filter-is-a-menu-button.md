---
title: 'The sidebar''s Projects filter is a menu button'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.60]             # the docs/SPEC.md section(s)
tests: [app/src/shell/notes/ProjectStatus.test.tsx]
superseded-by: docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md
---

## Trigger

The product owner, on test build 1 (2026-11-28): "the Active, Done, Archived, All selector under
projects overflows and looks like crap."

The sidebar is 220px wide below 1100px of window (260px above), 196px inside its padding. The four
segments of R-3.6.60's control need about 240px in Finnish ("Aktiiviset · Valmiit · Arkistoidut ·
Kaikki") and more than 196px in every locale but English, so the control wrapped onto two or three
ragged rows (measured in Chromium in all 12 locales).

## Decision

- In the sidebar, the Projects filter is a compact menu button under "Projects", reading the
  current choice ("Active ▾"), named "Projects shown: Active" for screen readers. It opens the
  app's one popup menu (the status menu's) with the four choices as radio items (`menuitemradio`,
  the current one checked), moved through with the arrow keys and chosen with Enter; Escape closes
  it. (confirmed by the product owner, 2026-11-28)
- The Projects page keeps the segmented control "Active · Done · Archived · All": the main area has
  room for it. Both are one remembered choice, as before.
- The button never grows past the sidebar; a label too long for it ends in an ellipsis (none does
  today: the longest, Finnish "Arkistoidut", leaves room at 220px).

Confirmed by the product owner on 2026-12-08 ("agree to all assumptions"; decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08).

## Alternatives turned down

- A compact segmented control (smaller font and padding, four even segments): four segments never
  fit 196px in Finnish, Dutch or German without text below 11px.
- The four segments as an even two-by-two grid (built and screenshotted): it fit every locale, but
  needed a 13px font, took two rows of the sidebar and read as a block of buttons rather than a
  filter.
- A native `<select>`: it fits, but looks unlike every other control in the sidebar, and its popup
  is the platform's, not the app's.

## Superseded

The sidebar's filter menu button was removed on 2026-11-29 (product owner: "The toggle is quite
ugly"); the sidebar lists active and paused projects with no filter, and the Projects page keeps
its segmented control as its own choice
(docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md).
