---
title: 'The Changes feed counts app and cli edits as people, filters external edits as other apps, and pages unreviewed changes in the core'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.10"]                     # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/session/tests.rs: history_actor_filters_count_app_and_cli_as_people_and_external_as_other_apps, history_unreviewed_filter_and_paging_by_limit", "app/src/shell/views/Views.test.tsx: filters by who made the change and by review state, pages the feed, and finds an unreviewed change however old (R-3.6.23)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 1 (vault-core-session): "Changes-feed actor filter: where do the app's own edits
(app/cli/system) and external edits go?" R-3.10.7 listed people, agents and devices; R-3.6.23 listed
"people, agents, devices and other apps". The core mapped `people` to `user:` actors only, so in the
local app, where every edit the owner makes is recorded as `app`, choosing "People" hid all of the
owner's own changes, and there was no filter for `external` edits.

Review question 36 (app-ui-editor): "The Changes feed loads only the latest 500 entries and filters
'unreviewed only' on the client, so older unreviewed changes never appear." The 500 limit was in no
rule, and a busy agent could push unreviewed changes out of the feed while the sidebar count still
counted them.

The product owner answered both "Take the recommendation" on 2026-11-27: count `app` and `cli` as
people, add the "other apps" filter for `external`, align the two rules; pass the unreviewed filter to
the core's history query and page the feed ("load more"), recorded in R-3.6.23.

## Decision

- The history query's actor kinds (`HistoryFilter.actorKind`): `people` = `user:` actors plus `app`
  and `cli` (a person drove them); `agents`; `devices`; `apps` = other apps (`external`). `system`
  (the core's own maintenance) matches no filter and is listed only unfiltered: the answer did not
  place it, so this is the conservative reading (assumed 2026-11-27, confirmed by the owner 2026-12-08, R-3.10.7).
- `HistoryFilter.unreviewed`: only changes in review mode not yet reviewed; the core applies it, and
  every other filter, before `limit`.
- The feed asks for 200 changes (one more, to know whether older ones exist) and "Show older
  changes" raises the limit by 200 each time; a filter change starts at 200 again. Paging by a
  larger limit needs no cursor and works unchanged over several vaults (`merge::history`).
- The app's filter menu: Everyone, People, Agents, Devices, Other apps. "Devices and other apps",
  which named both under the device filter, became "Devices".

## Alternatives turned down

- Keep `people` = `user:` only, with app/cli/system/external reachable only unfiltered: the owner's
  own edits stay unfindable by filter.
- Separate filters for tools (app/cli/system) and external besides people/agents/devices: a filter
  for "the app" means nothing to a user who made those edits themselves.
- Keep the hard limit of 500 with the unreviewed filter in the client: older unreviewed changes can
  never be reviewed from the feed.
- Keep a limit and say in the feed that older entries are not shown: still no way to reach them.

## Conventions taken during the build

- Page size 200, paging by raising `limit` (no `before` cursor), and the `apps` key for "other apps".
