---
title: Agent scorecards — which agent is good at your work, from the vault's own history
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-29
area: [ux, agents]
decisions: [2026-12-01-agent-scorecards-are-built-on-the-proposal-s-recommended-opt, 2026-12-01-scorecards-keep-a-lifecycle-table-and-agent-day-counts-in-hi]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. Statements about laws, standards or third-party behaviour cite a source; those marked
> **(verify)** must be checked against the primary source before the step that implements them. The
> spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Given this is becoming a workspace for humans and agents to share, in a familiar format.. Are there
any adjacent products/ideas we could build to further emphasise/show AI expertise?" (product owner,
2026-11-29). The first idea offered was agent scorecards: which agent is good at *your* work, from
history (claims, Outcomes, reopen and undo rates, questions asked, the time from claim to done, the
cost later). This is possible only because Allmend is agent-neutral. The suggestion was to build it
after insights. Answer: "I think this makes all the sense in the world, write up the proposals."
(product owner, 2026-11-29)

## Summary

- **What:** each agent's track record in this vault, from the history Allmend already keeps:
  - tasks taken and finished, and how long they took (excluding time spent waiting on a person);
  - how often its work was undone, reopened, restored over or reworked by someone else;
  - questions asked, and how long people took to answer;
  - Outcomes given;
  - whether its changes left lint problems.

  It answers "which agent is good at *my* work", per project and tag, not on a public benchmark.
- **Why only Allmend can:** every agent works on the same tasks with the same operations and is
  attributed the same way (R-3.3.8, R-3.3.9). A provider's own tool sees only its own agent,
  while in Allmend you bring your own (docs/SPEC.md section 0).
- **Honest numbers:** every figure shows its count. Rates show a range (a 95% Wilson interval) and
  are hidden below 5 cases ("too few to say"). There is no single score and no ranking. Agents are
  compared only on the same kind of work (the same project or tag), with the difference in task mix
  stated.
- **Not measurable (yet):** money or tokens spent, unless an agent reports them (§Q3); the quality
  of the work itself (only its consequences are measured); edits made outside Allmend's attribution
  (shown as "Another app").
- **Reuse, no duplicates:**
  - the activity core's events (agents-in-the-app §3.5, step 6);
  - insights' daily buckets, `vault_stats`, `allmend stats` and the SVG bars (insights.md §3.1,
    §3.5, §3.6);
  - version history's "Undo all from this agent since…" (version-history.md).

  Scorecards add a per-task lifecycle table and the metric definitions.
- **Local only:** derived from history on the device, never sent anywhere, rebuildable. Agents only,
  not people (§Q1).
- **Surfaces:** a "Track record" section on each Agents card, an "Agents" tab on the Insights page
  with the comparison table, MCP through `vault_stats`, and `allmend stats agents`.
- **Effort:** about 12 h over 5 steps, after insights (§6).

## Assumptions

None are written into the spec. Everything this proposal doesn't settle is a question in §Q.
Checked first: `discipline decisions search` for "scorecard", "leaderboard", "compare agents" and
"agent stats" finds only the insights decision
(docs/decisions/2026-11-28-insights-are-built-for-100-000-note-vaults-local-graph-first.md). That
decision sets the 100,000-note scale target this proposal inherits. Insights §Q4 (a) (answered: every
member of a shared vault sees people-and-agent stats for the vault) applies here too.

## Purpose fit

Section 0: agents work "with the same accountability (every change has an author, shown in the
Changes feed and undoable)". Today the accountability is per change. Scorecards add it up, so a
person can choose which agent to give which kind of work, and see whether a new agent setup is doing
better or worse. That supports the success measure "the product owner uses it daily as their only
task manager": handing work to agents is only routine if you know which one to trust with what. The
lint metric measures the success measure "an agent session … leaves the vault `allmend
lint`-clean" directly.

Non-goals: none touched. In a shared vault the scorecards are visible to every member, as everything
in a vault is (permissions finer than a vault are a non-goal); §Q1 keeps people out of them.

## 1. Current state

- **History** (R-3.3.9; crates/vault-core/src/history/mod.rs) keeps every change with `actor`,
  `time`, `op`, before and after hashes, `undoes` (:161, the change an undo reverts) and the claim
  note (:172, `ClaimNote` :192: `task`, `action`, `by`, `instance`, `assigned`). Filtering by actor:
  `ChangeFilter` (:371), `list` (:510). Following a note across renames: `note_lineage` (:529).
- **Compaction** (R-3.3.12; crates/vault-core/src/history/compact.rs) merges changes older than 30
  days per file and UTC day. It keeps records with a claim note as they are (compact.rs:54, :103–106),
  so claims survive. Completions, undos and blocker changes inside a compacted day become one record,
  so the details after 30 days must come from buckets made before compaction (§3.4).
- **Overwrite detection** marks a write that replaced another actor's recent change, and Restore
  merges it back (R-3.3.81, R-3.6.72, R-3.10.32).
- **Claims, stale, blockers, Outcome:** R-3.3.79 (stale after `claim_stale_minutes`, default 120),
  R-3.1.70, R-3.1.71, R-3.3.80.
- **Lint** with stable codes (R-3.1.54).
- **Planned and accepted, which this builds on:**
  - **the activity core** (docs/proposals/agents-in-the-app.md §3.5, step 6): per-change events
    (created, completed, reopened, cancelled, status, assigned, blocker added or removed, claimed or
    released, Outcome written, note edited, "asked a person"), cached in `.allmend/local/activity/`,
    with property tests and benchmarks;
  - **the Agents page** (§3.3, steps 4 and 8), its cards, timeline and 7-day bars;
  - **insights** (docs/proposals/insights.md, accepted): history aggregates as rolling daily
    buckets in `.allmend/local/` (§3.1), the people-and-agents part (§3.5: completed, changes,
    "changes undone by someone else"), `vault_stats`, `allmend stats`, our own SVG charts (§Q5 (a));
  - **version history** (docs/proposals/version-history.md): "Undo all from Claude since 10:42".
- **Context packs** (docs/proposals/context-packs.md, proposal) would add what an agent was given and
  read.

What is missing: per-task lifecycles (claim to done, the time blocked), the outcome-side metrics
(reopened, reworked, lint introduced), the statistics for honest display (counts, intervals,
thresholds), comparison on the same work, and the surfaces.

## 2. Requirements and sources

- **Wilson score interval** for a proportion with small counts, better behaved than the normal
  approximation near 0 and 1 **(verify: Wilson, E. B. (1927), "Probable inference, the law of
  succession, and statistical inference", JASA 22(158):209–212; Brown, Cai and DasGupta (2001),
  "Interval Estimation for a Binomial Proportion", Statistical Science 16(2):101–133)**.
- **Medians and percentiles** for durations, which are skewed (a few tasks wait days). Means mislead
  here *(convention)*.
- **Simpson's paradox:** an agent can do better on every kind of task and still look worse overall
  if it gets harder tasks. This is why comparisons are within a project or tag **(verify: e.g.
  Wagner (1982), "Simpson's Paradox in Real Life", The American Statistician 36(1):46–48)**.
- **Accessibility:** a chart has a text equivalent and a table (WCAG 1.1.1), and colour is never the
  only cue (1.4.1), as agents-in-the-app §3.5 already requires.

## 3. Design

### 3.1 The metrics, defined from history

All metrics are per agent actor (`agent:<name>`, R-3.3.8). They cover a window (7, 30 or 90 days,
or all time from buckets) and can be filtered by project (R-3.2.31) and tag. A task belongs to the
window when its claim, or its first change by the agent if it was never claimed, is in the window
*(convention)*. Durations use the record times (`time`, UTC).

**Taking and finishing work**

| Metric | Definition |
|---|---|
| **Taken** | distinct tasks with a claim note `action: claim`, `by` the agent (R-3.3.9), plus tasks the agent completed without claiming ("completed unclaimed", shown apart) |
| **Finished** | taken tasks the agent completed (a completion event by the agent) while its claim stood or within the claim's lineage (R-3.3.79) |
| **Handed back** | taken tasks released (by the agent, or by a person, which is shown apart) without a completion by the agent |
| **Went stale** | taken tasks that were held and unchanged for the stale time at some point (gaps between the task's changes while held, R-3.3.79), worked out from history |
| **Still open** | taken, neither finished nor handed back |
| **Finish rate** | finished ÷ (finished + handed back); open tasks are left out of the rate, not counted as failures |

**Time**

| Metric | Definition |
|---|---|
| **Claim to done** | per finished task, completion time − claim time; median and 80th percentile |
| **Working time** | claim to done minus the time the task was blocked by an open task assigned to a person or nobody (from blocker events and the blockers' completion times) |
| **Waiting on people** | the blocked part of the same span; summed per agent ("waited 6 h for answers") |

**What people had to do afterwards** (the "cost later")

| Metric | Definition |
|---|---|
| **Undone** | the agent's changes for which a later record by another actor has `undoes` = that change, within 14 days; ÷ the agent's changes |
| **Restored over** | the agent's writes flagged as replacing someone's change (R-3.3.81) that were then restored; ÷ the agent's writes. This counts the agent's mistakes against others, not others' against it |
| **Reopened** | tasks the agent finished that another actor reopened (a reopen event), or that got a new open subtask from a person, within 14 days; ÷ finished |
| **Reworked** | of the lines the agent added to notes, the share another actor removed or changed within 7 days. Counted as overwrite detection counts lines (multisets, blank lines and trailing whitespace ignored, R-3.3.81), looking forward instead of back |
| **Lint introduced** | the agent's changes whose after-version has lint diagnostics (by code, warning or error) that its before-version didn't; ÷ the agent's changes to notes |

**Working with people**

| Metric | Definition |
|---|---|
| **Questions asked** | "asked a person" events (the activity core's definition); per taken task |
| **Answer time** | per question, from the asking change to the question task's completion; median. It is the person's response time, shown as context, not as the agent's score |
| **Outcomes given** | of the tasks the agent finished that another open task was blocked by at the time, the share completed with an Outcome (R-3.1.71) |

Each metric's definition is a short help text on its label. A test pins each one to the code
(CLAUDE.md "Claims match the code").

**Asking is not bad, and neither is a high count.** The card states questions as a fact ("asked you
4 times"). It never colours them as good or bad, and no metric is combined into a score (§Q2).

### 3.2 What isn't measurable, and what we do about it

- **Money, tokens, time on the model:** Allmend doesn't see them. Options in §Q3: (a) show "not
  reported" and leave it, or later let an agent report usage as a `Log:` entry in a fixed form (e.g.
  `usage: 12k tokens, $0.04`), parsed into the card; (b) an MCP `report_usage` tool whose numbers stay
  device-local. Until then the card says "Cost: not reported by this agent".
- **Quality of the work:** only its consequences are measured (undone, reopened, reworked, lint).
  Work nobody checks looks perfect. The card says so in its help text.
- **Unattributed edits:** an agent editing files directly without `watch --as` shows as `external`
  (R-3.3.13; agents-in-the-app §Q10). Its work is invisible to its card, and the card says when
  `external` changes overlap the agent's claimed tasks ("some changes may be this agent's, made
  outside Allmend").
- **Which model ran:** an agent name is a setup the user named (R-3.3.82). If the model behind
  `agent:claude` changes, the record mixes both. Presence records the client (R-3.3.83) but not the
  model. The UI suggests naming setups apart to compare them (`claude-opus`, `claude-sonnet`).
- **Reads:** what the agent looked at is unknown until context packs' read log exists
  (context-packs.md §3.5). Then "read beyond the context it was given" can be added.

### 3.3 Fairness and confidence

- **Counts everywhere:** "finished 19 of 22 (86%)", never "86%" alone.
- **Ranges:** a rate with fewer than 30 cases shows its 95% Wilson interval ("86%, likely 67–95%").
  Below 5 cases it shows only the counts and "too few to say" *(convention; thresholds are §Q4)*.
- **No ranking, no overall score:** the Insights table lists agents alphabetically and sorts only
  when the person asks.
- **Same work only:** "Compare on the same work" (default on) limits the comparison to projects and
  tags where each compared agent has at least 5 taken tasks, and says how much of each agent's work
  that covers. Without it, a banner says "These agents did different work; differences may come
  from the tasks".
- **Different conditions stated:** claim mode (`assigned`/`unassigned`) and access (read-only) are
  shown beside each agent, because they change what it can take.
- **People's actions are not judgements:** an undo can be a change of mind. The help text says so,
  and the Undone metric counts only undos by others within 14 days.

### 3.4 Computation and performance

- **One pass over events, never over files:** the metrics come from the activity core's events
  (cached per change) and the claim notes. Scorecards add one derived table,
  `.allmend/local/activity/lifecycles`: per task id, the claim spans, completion and reopen times,
  blocked spans and whether an Outcome was given. It is updated incrementally as events arrive and
  rebuildable from them *(convention)*.
- **The forward-looking metrics** (undone, reopened, reworked within N days) are settled once the
  window has passed. Until then they are "pending" and counted when settled, so a number never
  drops just because time passed *(convention)*.
- **Long ranges:** insights' daily buckets gain one bucket set per agent and day (taken, finished,
  handed back, the duration sketches, the outcome counts). Buckets are written **before compaction**
  merges the day's records (R-3.3.12), because the details are gone after that. Compaction asks the
  bucket writer to finish a day before it merges it. Medians over buckets use a small mergeable
  quantile sketch per bucket *(convention; the sketch is chosen in step 1, e.g. a fixed-bin
  histogram in log scale)*.
- **Lint introduced:** lints both versions of a changed note once, when its event is computed, and
  caches the result. It is linear in the note's size, never repeated.
- **Budgets** (insights' 100,000-note vault; a history of 1,000,000 records, 20 agents):
  - an Agents card's track record in under 50 ms warm;
  - the Insights comparison for 90 days in under 300 ms warm;
  - a cold rebuild of lifecycles and buckets from history in under 60 s in the background, with
    progress, the UI usable meanwhile.

  Benchmark tests fail over budget.

### 3.5 Surfaces

- **Agents page card, "Track record (30 days)"** (agents-in-the-app §3.3): one sentence and a few
  facts: "Took 22 tasks, finished 19 (86%, likely 67–95%). Median 42 min to done, 3 h waiting on
  you. 2 changes undone by you. Asked 4 questions, gave an Outcome every time." Each part is a link
  to the matching events on the timeline. "More in Insights". Written with ICU plurals and
  `Intl.ListFormat` per locale, never English list rhythm.
- **Insights → Agents** (insights §3.5): a table with agents as rows and the metrics as columns.
  Each cell shows count, rate and range. Filters: window, project, tag, "compare on the same work".
  A row opens the agent's per-project breakdown. Small SVG bars (insights §Q5 (a)) for finished per
  week, with the table as their text equivalent.
- **From a bad number to an action:** "Undone 5" links to those changes in the Changes feed;
  "Reworked" links to the notes; and version history's "Undo all from this agent since…" is offered
  where it applies.
- **MCP and CLI:** `vault_stats { kind: "agents", agent?, window?, project?, tag? }` (insights'
  tool, one more kind) and `allmend stats agents [--agent N] [--window 30d] [--project P] [--json]`.
  The same numbers, with `n` and the interval bounds in the JSON, so an agent can read its own
  record (and a person can script reports).
- **Accessibility and locales:** tables with headers, ranges read as text ("between 67 and 95
  percent"), no colour-only cues, 12 locales written for each market, numbers and percentages with
  `Intl.NumberFormat`.

### 3.6 Privacy

- Computed on the device from the device's history. Nothing is sent anywhere: no telemetry, no
  benchmark upload.
- Everything is derived and under `.allmend/local/`, never synced, listed or in history, and
  deleting it costs only time.
- Agents only by default; people get no scorecards (§Q1). In a shared vault (later), each member's
  device computes the agents' cards from the vault's history, as insights §Q4 (a) says.
- `--json` output and exports are the user's own act.
- No agent names or numbers go into logs or traces (E9).

## 4. Options considered

- **One overall score per agent:** simple to read, but it hides what matters (fast but often undone)
  and invites ranking on unequal work. Turned down.
- **A public, cross-user leaderboard:** marketing value, but it needs telemetry, breaks "local only",
  and other users' work says little about yours. Turned down. A user may publish their own numbers
  from `--json`.
- **Scorecards for people too:** symmetric with "people and agents as equals", but it measures
  colleagues, with obvious workplace concerns. Recommended against (§Q1). Insights' per-actor counts
  (§3.5 there) remain for everyone.
- **Computing on demand from history each time:** no new state, but it fails the 1,000,000-record
  budget and loses detail after compaction. Turned down for incremental lifecycles and buckets.
- **Asking the person to rate each finished task:** direct quality data, but it adds friction to
  every completion, and nobody rates consistently. Turned down; the consequence metrics are free.
  A one-click "this needed redoing" on a finished task could come later.
- **Its own stats store:** turned down. It reuses insights' buckets and the activity cache (one
  implementation, insights §3.1).

## 5. Tests and verification

- **Golden histories:** hand-built histories, one per metric and edge case:
  - claim then release by a person;
  - a claim moved with its note (R-3.3.79);
  - a completion by someone else;
  - an undo by the agent itself (not counted);
  - an undo after 15 days (not counted);
  - a reopen;
  - a blocked span on a person's task, and one on another agent's (not "waiting on people");
  - an Outcome given or missing;
  - lint introduced or fixed.

  Each has expected numbers.
- **Properties (proptest):**
  - lifecycles and buckets updated incrementally equal a full recomputation from history after any
    sequence of edits, claims, undos and compactions;
  - finished + handed back + still open = taken;
  - every rate lies within its interval;
  - the interval contains the rate's true value at the stated coverage over simulated draws
    (statistical test with a fixed seed);
  - a metric never changes for a window whose changes didn't change;
  - compaction never changes an already bucketed number.
- **Benchmarks:** the §3.4 budgets on a generated 1,000,000-record history and the 100,000-note
  vault, failing over budget.
- **MCP and CLI:** `vault_stats kind: agents` and `allmend stats agents --json` give the same
  numbers; a viewer token may read them; an unknown agent gives empty counts, not an error.
- **App:** vitest for the card sentence (plurals in 12 locales, "too few to say", ranges), the table
  and its filters; an e2e journey (an agent finishes tasks, a person undoes one, the card says so);
  screenshots at three widths.
- **Claims match the code:** each metric's help text is pinned by a test to its definition's
  constants (14 days, 7 days, thresholds).

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 0 | Decisions (the §Q answers); spec rules for the metrics (definitions, windows, thresholds) | 0.5 h |
| 1 | Core: the lifecycle table from activity events; the forward-looking metrics with settling; lint introduced; agent buckets in insights' daily buckets, written before compaction; quantile sketch; golden histories, properties, benchmarks | 4 h |
| 2 | API: the scorecard query in the session (window, project, tag, same-work filter, Wilson intervals); `vault_stats kind: agents`; `allmend stats agents`; tests | 2 h |
| 3 | App: "Track record" on the Agents card; Insights → Agents table, filters, per-project breakdown, bars; links to events, Changes and "Undo all since"; 12 locales | 3.5 h |
| 4 | e2e journey, screenshots, review loop over the changed units, full gate | 2 h |

Total: about 12 h.

**Where it sits in the queue:** after insights (.agents/work/main.md "Order" 4: procedures, then
insights), because it extends insights' buckets, `vault_stats` and Insights page, and it needs the
activity core and Agents page of agents-in-the-app (steps 6 and 8). If insights' step 1 is built
with the per-agent bucket set from the start, step 1 here is about 1 h shorter. The usage metric
(§Q3 (b) or (c)) is a later step of about 1.5 h.

## Q. Questions for the user

1. **Who gets a scorecard?** Options: (a) agents only; people keep only insights' plain counts
   *(recommended: the question is which agent to trust with what; scoring colleagues is another
   matter)*; (b) agents and people alike; (c) people only on their own device, for themselves.
2. **One overall score?** Options: (a) no: separate metrics with counts and ranges, no ranking by
   default *(recommended: a single number hides the trade-offs and invites unfair comparisons)*;
   (b) an optional summary score with its formula shown.
3. **Cost:** Options: (a) "not reported" for now; later a fixed `Log:` usage line that agents may
   write and the card reads *(recommended: in the files, visible, any agent can do it)*; (b) an MCP
   `report_usage` tool, numbers device-local; (c) never.
4. **Thresholds:** Options: (a) rates hidden under 5 cases, ranges shown under 30, undo and reopen
   counted within 14 days, rework within 7 *(recommended)*; (b) stricter: hidden under 10; (c)
   configurable per vault.
5. **Comparing agents:** Options: (a) only on the same work by default (projects and tags where each
   has 5 or more tasks), with a switch for all work *(recommended)*; (b) all work by default with
   the task-mix banner.
6. **Should an agent see its own scorecard** through MCP and the CLI? Options: (a) yes, read-only,
   the same numbers the person sees *(recommended: transparency, and an agent can adjust, e.g. ask
   earlier)*; (b) no, people only.

## Q-a. Answers

Not answered; built on the recommended options, assumed (2026-12-01, not confirmed): §Q1–6 (a)
each, under the owner's standing instruction "For ambiguities, highlight them to me, but take your
recommendation among suggestions" (decision
2026-12-01-agent-scorecards-are-built-on-the-proposal-s-recommended-opt).

The review loop raised further questions, answered the same way, each with the recommended option,
assumed (2026-12-01, not confirmed); no decision is recorded until the owner confirms them:

- **A task no longer in the vault keeps its groups** (review question vault-core-session#3; SPEC
  R-3.2.42, R-3.2.45): a task removed from the vault, or without an `@id` and renamed, is in the
  project of the note the lifecycle last saw it in (by that note's folder) and has the tags of its
  title as last seen, for the project and tag filters, the same-work comparison and the
  breakdown, so a filtered finish rate keeps its handed-back tasks. An `@project` token it had is
  not kept in the lifecycle, so only the folder counts.
- **The waiting on people is worded as a total** (review questions app-ui-core#1, app-ui#1; SPEC
  R-3.6.132, R-3.6.133): "Median 42 min from claim to done; 3 h waiting on people in all." in all
  12 locales, and the comparison's column "Waiting on people (total)"; the core still gives the
  sum.
- **"Sort by" puts "too few to say" after stated rates** (review question app-ui#3; SPEC
  R-3.6.133): a rate under 5 cases sorts like no rate, after every stated one.
- **An agent may read every agent's record** stays §Q6 (a), assumed; the detailed spec (03) now
  says so where it states it.

## Built

- **2026-12-01, steps 0 to 4 in one go:** R-3.2.42 to R-3.2.46, R-3.3.109, R-3.3.110, R-3.6.132,
  R-3.6.133, R-3.10.48. Core: `history/scorecard/` (the lifecycle table, the agent day counts,
  Wilson intervals, nearest-rank spreads, the walk of each taking), absorbed with history's buckets
  (`buckets.rs`, version 2); the session's `stats { kind: agents }` (`session/scorecards.rs`); MCP
  `vault_stats` kind `agents`; `allmend stats agents`; the Agents card's "Track record" and the
  People and agents tab's comparison (`app/src/shell/insights/Scorecards.tsx`); 12 locales; an
  e2e journey (`app/src/test/e2e/scorecards.e2e.ts`).
- **Conventions (technical, decision 2026-12-01-scorecards-keep-a-lifecycle-table-…):** the table
  and day counts live in `buckets.json`, not a separate `lifecycles` file (§3.4), so compaction's
  catch-up keeps them; medians are exact from the table, so no quantile sketch; the table keeps only
  tasks agents touched, tasks with blocker events and the blockers named; a task without `@id` is
  kept by note and title; lines hashed with FNV-1a; buckets absorbed 5,000 records at a time.
- **Conventions (user-visible, assumed 2026-12-01, not confirmed):**
  - the MCP and CLI arguments follow `vault_stats`' existing ones: `actor` (not §3.5's `agent`),
    `days` (not `window`), plus `tag` and `same_work` (`--all-work`);
  - windows: the card shows 30 days; the comparison uses the tab's Period (7, 28, 90, 365);
  - a taking's fates: a task closed with its parent (R-3.2.41) is its own fate, left out of the
    rate (so finished + handed back + closed with parent + still open = taken); a task another
    actor completes or cancels is handed back ("closed by someone else"), as is one the agent
    cancels or one removed and not seen again (a move is one taking);
  - "waiting on people" and "questions" read whom a blocker is for from the index now (assigned
    to nobody or to no agent, any status); a blocker no task has counts as none;
  - Outcomes given counts an Outcome written since the agent took the task, up to its completion;
  - the change metrics (undone, reworked, lint) cover all of an agent's work: project, tag and
    same-work filters narrow the task metrics only;
  - "lint introduced" counts the warning and error codes a note shows on its own (frontmatter,
    tokens, dates, recurrence, duplicate ids in the note, conflict callouts), called "format
    problems" in the app;
  - the card states counts "so far" (undone, reopened, reworked, settled or not; they never
    drop) while the rates in Insights wait for their window;
  - the card's sentences and "How this is counted"; the comparison on the People and agents tab
    (as insights' Built note said), "Sort by" instead of sortable headers, per-agent "Breakdown"
    disclosures below the table instead of expanding rows; the card's "See its changes" link
    leads to the Changes feed, where version history's "Undo all since" is.
- **Not built:**
  - *Restored over* (§3.1): Restore (R-3.10.32) writes a record that doesn't name the write it
    restored over, so counting it needs a history field (a format change) or a second overwrite
    scan per agent write; left for the owner (about 2 h with the field).
  - *Reopened by a new subtask* (§3.1): needs the task tree in history; reopen events only.
  - *Links from a number to its events* (§3.5: "Undone 5" to those changes, "Reworked" to the
    notes): the card links to the agent's changes and to Insights only.
  - *Claim mode and read-only access beside each agent* (§3.3): the claim mode is shown; read-only
    access is a token's property the core doesn't see per agent (presence's `read_only` is per
    device); left.
  - *"Some changes may be this agent's, made outside Allmend"* (§3.2): the core counts `external`
    changes on held tasks (`work.external`); the app doesn't word it yet.
  - *Screenshots at three widths* (§5): the journey takes one at the desktop size.
  - *Insights' lifecycle items* (insights.md "Left for the scorecards' lifecycle table"): open and
    overdue over time, per-project burn-down, stale projects with "Archive", capture-to-done time
    and the stats block's burn-down need the history of every task (creation, due changes,
    completion, project moves), while the scorecards' table keeps only agents' tasks to stay
    small at 500,000 tasks. Each needs a per-day, per-project counter set in the buckets (open,
    overdue, created, done) plus a project-move rule; about 1 to 1.5 days, well past this
    proposal's estimate, so left (R-3.6.129 says so).
