---
title: Starter templates in every new vault
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-03
area: [format, ux]
decisions: [2026-12-03-new-vaults-get-eight-starter-templates-written-per-market.md, 2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Also, at the moment, we have no note templates. Do you hav thoughts on a few good ones we could add
by default?" Then: "1:1 notes seem a good addition. What is a research note?" and "I think we add
research and 1:1 to the list as well." (product owner, 2026-12-03)

## Summary

- Eight starter templates: Meeting notes, Daily note, Project brief, Agent task brief, Decision
  record, Weekly review, 1:1 notes, Research note. Each one shows something Allmend does that a
  plain notes app doesn't: tasks with dates, the Outcome line, assigning to an agent, context
  links.
- **New vaults:** `allmend init` and the app write them into the templates folder, in the app's
  language (the CLI uses the system's), as ordinary notes. You can edit and delete them, and a
  deleted one is never written again. This replaces the assumption that init makes none (R-3.1.75,
  notes-round §Q1 (a)).
- **Existing vaults:** nothing appears unasked. "Add starter templates" in Settings → Vault, and in
  the templates folder's menu, adds the missing ones and never overwrites a note.
- **The daily-note button** uses the Daily note template when it exists.
- **Twelve languages:** each template is written for its market, as the UI's texts are. Tokens
  (`@due`, `@assign`, `Outcome:`) stay as the format defines them.
- **Effort:** about 0.5 day, most of it the 96 texts (8 × 12) and tests that each one expands
  cleanly and passes lint.

## Purpose fit

SPEC §0: a notebook and task list for people and agents. An empty templates folder hides a built
feature. The Agent task brief and the Research note teach the handoff the product is built around.

## 1. Current state

- Templates exist (R-3.1.75, R-3.1.76): the `templates` folder, `{{title}}`, `{{date}}`,
  `{{time}}`, `{{date±N[dwm]}}` and `{{cursor}}`. Their tasks are not vault tasks, and their
  `{{…}}` links aren't broken links.
- `allmend init` makes `.allmend/`, `AGENTS.md`, `Inbox.md` and `views/`, and no templates
  (crates/vault-core/src/vault/templates.rs, R-3.1.75 assumed 2026-11-30).
- The daily note's path comes from `daily_note` (R-3.1.74). Its text doesn't come from a template.

## 2. The templates (English; the other 11 are written per market, not translated)

Names are the file names in `templates/` *(convention: plain words, so "New note from template"
lists them clearly)*.

**Meeting notes.md**
```markdown
# {{title}}

Date: {{date}} {{time}}
Attendees:

## Agenda
- {{cursor}}

## Notes

## Decisions

## Action items
- [ ] … @due({{date+7d}})
```

**Daily note.md**
```markdown
# {{title}}

## Top 3 today
- [ ] {{cursor}} @due({{date}})
- [ ]  @due({{date}})
- [ ]  @due({{date}})

## Log

## Carried over
```

**Project brief.md**
```markdown
# {{title}}

Goal: what is true when this is done?
Why: why it matters now.

## In scope

## Out of scope

## Milestones
- [ ] {{cursor}} @due({{date+14d}})
- [ ]  @due({{date+30d}})

## Risks

## Links
```

**Agent task brief.md**
```markdown
# {{title}}

- [ ] {{cursor}} @assign(agent:)
  What to do, in a sentence or two.
  Context: [[]]
  Done when: what you will check.
  Constraints: what the agent must not change or do.
  Outcome: (the agent writes what it did and where)
```

**Decision record.md**
```markdown
# {{title}}

Date: {{date}}
Decided by:

## Context
What made a decision necessary. {{cursor}}

## Options considered
- 

## Decision

## Consequences
What changes now, and what we give up.
```

**Weekly review.md**
```markdown
# {{title}}

Week of {{date-6d}} to {{date}}

## Done

## Slipped, and why

## Next week's top 3
- [ ] {{cursor}} @due({{date+7d}})
- [ ]  @due({{date+7d}})
- [ ]  @due({{date+7d}})

## Notes
```

**1:1 notes.md**
```markdown
# {{title}}

Date: {{date}}
With:

## Their topics
- {{cursor}}

## My topics
- 

## Feedback

## Agreed
- [ ] … @due({{date+7d}})
```

**Research note.md**
```markdown
# {{title}}

Question: what are we trying to find out, in one sentence?
Started: {{date}}

## Sources
- 

## Findings
- 

## Open questions
- [ ] {{cursor}}

## Answer
The short version, and what it means for us.
```

The exact token forms (for example whether an empty `@assign(agent:)` is valid, and how the
Agent task brief's description lines and `Context:` list are written) are checked against the
format in step 1. The texts are adjusted so each template passes `allmend lint` once expanded
*(convention)*.

## 3. Design

- **Where the texts live:** the core, as data per locale (`crates/vault-core/src/vault/starter/`,
  one Markdown file per template and locale) *(convention: the core writes vault files; one
  implementation of the format)*.
- **Writing them:**
  - `Vault::init` takes the locale and writes the eight with the normal note writer (actor: the
    user or the CLI, in history).
  - "Add starter templates" (a session API used by the app, `allmend templates add-starter` in the
    CLI) writes only the ones whose name doesn't exist yet in the templates folder.
  - A deleted template is never recreated, because nothing runs this except init and the explicit
    command.
- **The daily-note button:** when the templates folder has a note named as that locale's Daily note,
  a new daily note is made from it. Otherwise it is empty, as now *(convention: by name, so a
  renamed or deleted template just stops being used)*.
- **Agents:** nothing new. The MCP tools that list and expand templates already see them.

## 4. Tests

- Each template in each locale, expanded with a fixed date: it parses, round-trips, and the
  expanded note passes `allmend lint` with no errors (property: any date).
- `init` writes eight. "Add starter templates" adds only the missing ones and never overwrites; a
  deleted one is not recreated by opening the vault.
- The daily-note button uses the Daily note template when present and makes an empty note when
  not.
- e2e: a new vault lists the templates; "New note from template" → Meeting notes gives a note
  with today's date and a task due in 7 days in Upcoming.
- Catalogue checks: every locale has all eight, written for its market (de-CH without ß).

## 5. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Spec (R-3.1.75 amended, a new rule for starter templates); check each template against the format | 0.5 h |
| 2 | The eight English texts, then the 11 other locales written per market | 2 h |
| 3 | Core: init writes them, add-starter API and CLI; the daily-note button | 1 h |
| 4 | App: Settings → Vault and the folder menu button; tests, e2e, review | 1 h |

## Q. Questions for the user

1. **When.** (a) *(recommended, assumed until answered)* before 0.1.0; (b) after it. The set is
   answered (Q-a). The texts can be changed after reading them in
the build's screenshots or in a vault.

## Q-a. Answers

- The set: the six suggested plus 1:1 notes and Research note (product owner, 2026-12-03).
- Timing: before 0.1.0, with the other refinements (the agent's recommendation; *(confirmed 2026-12-08)*).

## Built

<!-- Conventions taken during the build, so they can be revisited. -->
Built 2026-12-03 (SPEC R-3.1.88, R-3.3.3, R-3.3.98, R-3.3.121, R-3.6.146, R-3.10.50; decision
2026-12-03-new-vaults-get-eight-starter-templates-written-per-market). Checked against the format
(step 1); every template in every locale, expanded for any date, parses, round-trips and lints with
no diagnostic at all (a property test). Adjustments to §2 *(conventions)*:

- **First heading = the template's name**, not `# {{title}}`: the picker lists a template by its
  title, so `# {{title}}` would list eight "{{title}}"s. A note made from it still gets `# <name>`
  (R-3.1.76 replaces the first heading).
- **File names are localised** (the template's name in the locale's language), with `:` made `-`
  (`1-1 notes.md`; `:` is not a portable path, R-3.1.1); the heading keeps `1:1 notes`.
- **No empty `@assign(agent:)`.** The format reads it as an assignee named `agent:` (no lint error, but
  a handle no agent has, which claims and people lists would show). The Agent task brief has no
  assignee; its last line says to assign it to an agent when the brief is ready, and that the agent
  answers in an `Outcome:` line.
- **No placeholder Outcome.** `Outcome: (the agent writes …)` would be read as the task's answer
  before any work (R-3.1.71); the agent writes the line when it completes the task.
- **`Context:` as the format writes it** (R-3.1.72): `Context:` alone on its line with a bullet one
  level deeper (a text entry: "The notes and tasks the agent needs, as links"), not `Context: [[]]`
  (an empty link, and no list).
- **The brief's task is `{{title}}`**, the note's name, so "New note from template" → "Draft the
  venue shortlist" gives that task.
- **No task without a title.** An empty title (`- [ ]  @due(…)`, or `{{cursor}}` alone, which is
  removed) is a blank row in Today and an `info` diagnostic (non-canonical); placeholder tasks are
  titled `…`. `{{cursor}}` moved to the first plain bullet of each template.
- **The Daily note holds no task.** The daily-note button writes it every day with nobody typing
  into it, so three `…` tasks due today would pile up in Today; "Top 3 today" is a numbered list.
- **No trailing spaces**: an empty bullet is `-` alone (always right under a heading, so never a
  setext underline), which editors that strip trailing white space leave alone.
- **de-CH** says Sitzung, Traktanden, Pendenzen and «»; **en-GB** "One-to-one notes", "Actions",
  "Carried forward"; French typography with narrow no-break spaces before `:` and `?`.
- **The daily-note button** uses a template named as any locale's starter Daily note when
  `daily_template` is unset or names no note; an explicit `daily_template` wins.
- **The CLI's locale**: `--locale`, else `LC_ALL`, `LC_MESSAGES`, `LANG`; `C`/`POSIX` give en-US.
- **One history change per note** written by "Add starter templates"; Undo takes them all back.
- **jscpd** leaves out `crates/vault-core/src/vault/starter/*/*.md` as it leaves out the UI's locale
  catalogues: a language's variants share most of their words.
- **`Vault::init`** (tests, tools) still writes no starters; `Vault::init_choosing_starters` is what the CLI
  and the apps call (`None` when the user unticks "Add starter templates", R-3.6.149).

The final English texts are `crates/vault-core/src/vault/starter/en-US/*.md`.

## Addendum (2026-12-10): choosing whether a new vault gets them

The owner, 2026-12-09: "new vault: choose whether to add starter templates"; on the recommendation
that no templates means no templates folder, 2026-12-10: "agree with recommendations". Built:
"Make “<folder>” a vault?" has a checkbox "Add starter templates" (ticked at first, assumed
2026-12-10); unticked, the vault gets no starters and no templates folder, and Settings → Vaults
adds them later. `allmend init --no-templates` does the same. The browser's own storage and a
folder given on the desktop app's command line, asked nothing, still get them. Spec R-3.3.3,
R-3.3.56, R-3.6.146, R-3.6.149; decision
2026-12-10-new-vaults-ask-whether-to-add-the-starter-templates-without-.md.
