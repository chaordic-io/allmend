---
title: 'The phone''s bottom bar opens the drawer from Notes and More; swipes commit at 72 px and a phone opens on Today in the shown tab'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.2, R-3.6.11, R-3.6.50, R-3.6.171, R-3.6.172]
tests: [app/src/shell/layout/PhoneBar.test.tsx, app/src/shell/tasks/swipe.test.ts, app/src/test/e2e/phone.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/09
---

## Trigger

App-sync step 17 (task app-sync/09) builds the phone layout of §3.19: the owner answered §Q23 (a),
"we should consider mobile specific UI, for instance a lower navbar, rather than just a simple
hamburger bar in mobile mode. on tablet, we should probably just retain mostly the desktop layout",
and §Q26 (a): Today, Upcoming, Inbox, Notes and "More" (the drawer: projects, views, the notes
tree, Agents, Changes, Settings); capture as a round button above the bar's right end; search in
the top bar. The answers leave open what Notes does in the bar, how a phone opens on Today when
the layout of earlier tabs is kept (R-3.6.108), and the swipe's mechanics.

## Decision

- **Notes and More open the drawer**, on its Notes tab and on its Tasks tab; the same item
  pressed again while the drawer shows its tab closes it. The Notes place itself is only "Open a
  note" (the tree lives in the sidebar), so the bar's Notes shows the tree, where notes are picked.
  Notes is marked current while a note or the Notes place is shown. The top bar's menu button is
  gone: the bar replaces it (R-3.6.11).
- **The bar is rendered only below 768 px** (the layout model's `narrow`, the CSS's
  `(max-width: 767px)`), as a third grid row under the page, not `position: fixed`, so the page
  above it scrolls on its own and nothing lies over the page's last line. It sits over the
  drawer's scrim and under the drawer, so More stays in reach to close the drawer.
- **A phone opens on Today when the address names no place**: `startLayout` takes Today as the
  address on a phone, so it is shown in the kept layout's shown tab and the other tabs stay for a
  wider window (R-3.6.2, R-3.6.108, R-3.6.111). An address that names a place (a link, a reload)
  is that place.
- **Swipes** (R-3.6.172): pointer events of type `touch` only, below 768 px; a touch decides its
  axis once past 10 px, sideways only when it moved more across than down; the action runs when
  the finger lifts 72 px or more from where it went down. The row's offset and the action it points
  at are set on the list item directly (`--swipe-x`, `data-swipe`, `data-swipe-label`), so a move
  renders nothing (R-3.6.154). `touch-action: pan-y pinch-zoom` on rows below 768 px lets the
  browser keep scrolling and zoom while a sideways move is the row's. The click that follows the
  lift is swallowed. A right swipe completes only an open task (`status` open), as the checkbox
  would; a left swipe offers Today, Tomorrow, Next week (the first day of the next week by the
  vault's `week_start`, as quick capture reads "next week") and "Choose date" (the `d` picker); a
  day picked is said with Undo as a drop on another day is (R-3.6.46).
- **The formatting toolbar on touch** (R-3.6.50): under the touch rule (`TOUCH_MEDIA`) its buttons
  are 44 px and name no shortcut, in tooltips or `aria-keyshortcuts`.

## Alternatives turned down

- **Notes as a place** (the Notes place showing the notes tree on a phone): the tree would be in
  the page and in the drawer at once, two trees with the same ids and focus handling; the drawer
  already holds the tree with its filter, Recent and bookmarks.
- **Keeping the top bar's menu button beside the bar**: two ways to the same drawer, and the
  owner asked for a bar "rather than just a simple hamburger".
- **A `position: fixed` bar**: the page would need a bottom padding kept in step with the bar's
  height and the safe area, and content could hide under it.
- **Opening Today in a new tab on a phone**: a tab more at every start, unseen on the phone (no
  tab strip) until a wider window shows them all.
- **A swipe distance as a share of the row's width**: the same finger movement would do
  different things on a phone and a narrow desktop window; a fixed 72 px is about a third of a
  phone's row.
- **A menu of days behind the swipe without "Choose date"**: 06 names "pick" among the choices.

## Conventions taken during the build

- The bar's accessible name is "Main places"; its items are an icon over the name, 56 px high.
- The e2e journeys run the phone (390 × 844) and tablet (820 × 1180) profiles in the existing
  `web-chromium` and `web-webkit` projects with `touch: true` (Playwright's `hasTouch` and
  `isMobile`), as `app/src/test/e2e/phone.e2e.ts`, so `make app-e2e-web` runs them without a
  Makefile change.
