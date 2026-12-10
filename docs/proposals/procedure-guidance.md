---
title: Procedure guidance — an explaining empty state, a worked example, a cheat sheet, "/" items and a run preview
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-09
area: [ux, format]
decisions: [2026-12-09-procedures-explain-themselves-an-empty-state-brief-a-worked-, 2026-12-09-new-procedure-is-one-core-op-create-procedure-writing-the-ex, 2026-12-09-the-procedure-check-shares-lint-s-problem-function-the-cheat, 2026-12-10-the-slash-procedure-items-are-one-pure-core-call-edit-proced, 2026-12-10-the-run-preview-runs-start-procedure-without-applying-it]  # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"In the procedures view, before any exist, it would be nice to have a short brief of what a
procedure is and how to create one. Or at least have some blurb in the new procedure created on how
to create one. I have no idea, now it shows "No procedures yet. Any note becomes one with “Mark as
procedure” in its “…” menu.", and the generated note is just an empty note with no instructions on
how to proceed. Somehow, some guidance would be useful, perhaps in the right bar or something? Give
me some ideas here." (product owner, 2026-12-09)

Five ideas were offered (an explaining empty state; "New procedure" writes a worked example; a
cheat sheet in the side panel; "/" items for Decision, Section and Input; a run preview). The
owner's answer: "I think 1-5 tbh." (product owner, 2026-12-09). All five are designed here.

## Summary

- **1. Empty state that explains** (the project's Procedures tab and the "Start procedure" picker):
  what a procedure is, a "New procedure" button, and "or mark any note as one from its … menu".
- **2. "New procedure" writes a worked example** you can run at once: one input, a step with a
  relative date, a decision with an option pointing at a section, a step after the decision, and
  the section. Written per market in the twelve locales, as the starter templates are (R-3.1.88).
  "Mark as procedure" on an existing note never adds it. A new core op `create_procedure` writes
  the note, marked and filled, in one change (today it is two ops and an undo dance).
- **3. A cheat sheet in the side panel** of an open procedure, above the Outline: steps,
  decisions, sections, inputs and relative dates, each with a one-line example; it can be closed
  and reopened with "?"; the note's own procedure problems (`procedure-missing-section`,
  `procedure-unknown-input`, `procedure-invalid-inputs`) show in the same place, from a new pure
  core check of the editor's live text.
- **4. "/" items in a procedure note:** Decision, Section, Input. Each inserts the pattern, cursor
  placed, the note lint-clean after it; the edits come from a pure core function (as tables do,
  `editTable`), so the app never edits YAML or markdown structure itself.
- **5. Run preview** in the "Start procedure" dialog: the run's title, where it goes and its steps
  as they would be written (inputs filled in, relative dates made dates), updating as you type,
  each decision's branches listed under it; from a new read-only core call that runs the start op
  without writing.
- **No format change:** procedures, runs and lint stay as R-3.1.77 to R-3.1.81 say.
- **Effort:** about 15 h in 8 steps (§6), the 12 example texts and the cheat sheet's copy per
  market the largest single item.

## Assumptions

Each is also a question in §Q. The owner answered all eight on 2026-12-09: "Procedures: your
recommendations." The spec takes them as settled when they are built.

- The example is written in the app's language, not English (§Q1) (confirmed 2026-12-09: the owner took the recommendations).
- "New procedure" keeps asking for a name first, as "New note" does (§Q2) (confirmed 2026-12-09: the owner took the recommendations).
- "New procedure" keeps putting the note where it does now (§Q3) (confirmed 2026-12-09: the owner took the recommendations).
- The cheat sheet stays open until closed and remembers that per device; it does not collapse on
  its own once the note has steps (§Q4) (confirmed 2026-12-09: the owner took the recommendations).
- The run preview is part of the "Start procedure" dialog (§Q5) (confirmed 2026-12-09: the owner took the recommendations).
- Every "New procedure" writes the example, not only the vault's first (§Q6) (confirmed 2026-12-09: the owner took the recommendations).
- The example opens with one line of prose saying it is an example and how to run it (§Q7)
  (confirmed 2026-12-09: the owner took the recommendations).
- The Notes tab's Procedures section stays hidden while the vault has none (§Q8) (confirmed 2026-12-09: the owner took the recommendations).

Checked first: `discipline decisions search procedure`, `… empty state`, `… cheat sheet`, `… worked
example`, `… onboarding` find nothing that settles or turned down any of the five (the procedure
decisions are about the format, runs, versions and placement). docs/proposals/procedures.md has no
guidance, example or preview design.

## Purpose fit

SPEC §0 (docs/SPEC.md:11-48): "a familiar notes and tasks app, so people don't change how they
organise their work", where "people delegate to an agent as to a colleague (… answer its question
by ticking an option)". Procedures are how a repeated piece of work, with its decision points, is
handed between people and agents; a built feature that its first user could not work out how to
use moves none of that. The success measure "the product owner uses it daily as their only task
manager and notebook" needs features they can find and use unaided. The worked example is also
lint-clean by test, so it never seeds the vault with problems ("an agent session … leaves the vault
`allmend lint`-clean"). No non-goal is touched.

## 1. Current state

**The empty state.** `procedure.none` (app/src/i18n/locales/en-US.json:1197) is the only guidance,
shown in two places: a project's Procedures tab when it offers none
(app/src/shell/notes/procedures.tsx:557, `ProjectProcedures`, R-3.6.117 at docs/SPEC.md:5267) and
the one field's "Start procedure" picker (procedures.tsx:387, `ProcedurePicker`, R-3.6.118). The
Notes tab's Procedures section is not shown at all while the vault has none
(procedures.tsx:486, R-3.6.117 "it is not shown while the vault has none"; docs/spec/06-ux.md:29),
so with no projects the only ways in are the one field's "New procedure" command
(app/src/shell/Shell.tsx:330) and "Mark as procedure".

**"New procedure".** `useMakeProcedure` (procedures.tsx:247-290) asks for a name with the same
`NameDialog` as "New note" (procedures.tsx:302; `notes.newNote`, en-US.json:343), then sends two
ops: `create_note` into `procedures/` (procedures.tsx:260; `proceduresFolderIn`, :34) and
`mark_procedure` (:272), with an undo of the first when the second fails (:276-286). The note is
`# <name>` plus `type: procedure` and nothing else (`CreateNote`,
crates/vault-core/src/session/api.rs:1448-1458; `MarkProcedure`, :1483-1488). The toast,
`procedure.created` (en-US.json:1178), says "Write its steps as a checklist." Placement
(R-3.6.119, docs/SPEC.md:5291): the vault's top-level `procedures/` from the Notes tab's "+" and the
one field (`CommandNewProcedure`, procedures.tsx:414-427), the project's `procedures/` from its tab
(:551).

**The side panel.** `note__side` (app/src/shell/editor/NoteEditor.tsx:1713-1746) holds the
version history when open, the Outline (R-3.6.101, docs/SPEC.md:4956), "Linked from" and the local
graph. Nothing in it knows about procedures. The note's "…" gains the procedure items at
NoteEditor.tsx:1458 (`useProcedureItems`, procedures.tsx:322-366). The editor holds the core's
live parse of the unsaved text (R-3.6.49; `parseNote`, app/src/core/api.ts:183).

**Lint per note.** Not available to the app: `Session::lint` is vault-wide
(crates/vault-core/src/session/sync_conflicts.rs:508) and crosses to neither shell. The per-note
procedure checks are already pure: `lint_procedure(n, p, out)`
(crates/vault-core/src/lint/procedures.rs:43) over a `Procedure::read` of a parse
(crates/vault-core/src/format/procedure.rs:53).

**The "/" menu.** Fixed items, no per-note variation (`SLASH_ITEMS`,
app/src/shell/editor/slashMenu.ts:13-33; R-3.6.99, docs/SPEC.md:4938); run by `slashRef`
(NoteEditor.tsx:490-540), opened at NoteEditor.tsx:1021-1053; never in frontmatter
(slashMenu.ts:48-58). Structural inserts that need the format go through a pure core call that
returns the edit, as `editTable`/`newTable` do (api.ts:185-200).

**Starting a run.** `StartProcedureDialog` (procedures.tsx:78-201; R-3.6.118, docs/SPEC.md:5279):
one field per input and "Add to"; nothing shows what the run will hold until it is made.
`start_procedure` is a pure op producing edits (crates/vault-core/src/ops/procedure.rs:284), so a
preview can run it without applying it.

**Per-locale texts in the core.** The starter templates are data files per locale
(crates/vault-core/src/vault/starter/<locale>/*.md, chosen by `STARTER_SETS`,
crates/vault-core/src/vault/starter.rs:66, R-3.1.88 at docs/SPEC.md:855), with the locale tag
resolution the app's catalogues use. The procedure terms per locale are set already
(`procedure.none` in each catalogue: de "Ablauf", sv "rutin", nb "rutine", fi "prosessi", others
"procedure"/"procédure"/"procedura"/"procedimiento"/"procedure"/"procedure").

**Missing:** any explanation of what a procedure is; any example; any in-note help; any check of a
procedure note while it is edited (problems show only in `allmend lint`); any way to see a run
before it is made.

## 2. Requirements and sources

- The procedure format, runs and lint as built: R-3.1.77 to R-3.1.81 (docs/SPEC.md:880-966). The
  example, the cheat sheet's examples and the "/" inserts must be valid procedures under these
  rules and lint with no error or warning.
- Copy claims only what is built (CLAUDE.md "Claims match the code").
- Twelve locales, written per market (CLAUDE.md; docs/SPEC.md section 5); de-CH never uses ß;
  tokens (`@due`, `→`, `[[#…]]`, `{{…}}`, `inputs:`, `type: procedure`) and relative dates are
  never localised (R-3.1.88 "its body's tokens and markers are the format's").
- Locale is data, never a branch (E4): the examples are files per locale like the starters.
- Only vault-core writes vault markdown (CLAUDE.md "One implementation of the format").
- No external sources apply.

## 3. Design

### 3.1 Empty state that explains (idea 1)

Where: a project's Procedures tab with nothing offered, and the "Start procedure" picker with no
procedures (both read `procedure.none` today). A shared `ProceduresIntro` component replaces the
one line:

> **What's a procedure?** A checklist you run again and again, such as onboarding a client or
> shipping a release. Each run copies its steps into a task you tick off. A procedure can ask for
> details when it starts, such as the client's name, and go different ways after a decision.
>
> [New procedure]  
> Or turn any note into one with “Mark as procedure” in its “…” menu.

(en-US draft; every other locale written for its market.) "New procedure" opens the same name
dialog as today: on the project's tab into the project's `procedures/`, in the picker into the
vault's (the picker closes first). Each claim is built: runs (R-3.1.78), inputs (R-3.1.77),
branches (R-3.1.79), the menu item (R-3.6.117).

Spec: R-3.6.117 and R-3.6.118 amended: "with none it explains what a procedure is, with New
procedure and how a note becomes one" (to be numbered only if it is split out). 06-ux.md
"Procedures" gains one bullet.

### 3.2 "New procedure" writes a worked example (idea 2)

**The text** (en-US; `<name>` the name typed):

```markdown
---
type: procedure
inputs: [client]
---
# <name>

An example to start from: try it with “Start procedure…” in the “…” menu, then make the steps your own.

- [ ] Send {{client}} the welcome email @due(+1d)
- [ ] Is a contract needed?
  - [ ] Yes → [[#Contract]]
  - [ ] No
- [ ] Book the kick-off call with {{client}} @due(+1w)

## Contract
- [ ] Draft the contract for {{client}} @due(+3d)
```

It shows every part once: an input and `{{…}}`, relative dates, a decision with an option that
branches and one that only records the choice, a step after the decision (so the run shows the
join and `@blocked-by`, R-3.1.78), and a section. The prose line is no step, so a run never copies
it and it leaves the version alone (R-3.1.81). Run with `client = Acme` it gives
"<name>: Acme" with three steps; "Yes" adds the contract step.

**Per market:** the input's name, the section's name, the steps and the prose line are written in
each locale (de-DE e.g. `inputs: [Kunde]`, `## Vertrag`), using the catalogue's term for a
procedure; tokens, the arrow, `type: procedure` and the offsets stay as the format defines them. An
input name is never a template variable (`title`, `date`, `time`, `cursor`, R-3.1.76) in any
language (a test pins it).

**Where the texts live** *(convention)*: data files `crates/vault-core/src/vault/procedure_example/<locale>.md`,
chosen by the starters' locale resolution (starter.rs; the same tag → set rules, R-3.1.88), so a
locale is a row, never a branch (E4). The file holds the body after the `# <name>` line and the
frontmatter's `inputs:`; the core writes frontmatter and heading as `create_note` does.

**One op** *(convention)*: `create_procedure { folder, name, locale }` in vault-core writes the note,
marked and filled, as one change by the actor (one undo), `created` its path. The app's
`useMakeProcedure` sends it instead of `create_note` + `mark_procedure`, which removes the undo
dance (procedures.tsx:276-286). It crosses as the other ops do (`applyOps`); the shells need no new
command. `mark_procedure` is unchanged: marking an existing note never adds the example. The CLI's
`allmend procedure mark` is unchanged; no CLI or MCP "new procedure" is added here.

**Toast:** `procedure.created` becomes "Made “{name}”, an example you can run straight away. Make
the steps your own." (with Undo, as now).

Spec: R-3.6.119 amended (the example, the one change); a new rule in section 3.1 after R-3.1.88,
"The example procedure" *(to be numbered)*: the text's parts, per locale as data, never written by
`mark_procedure`, and the tests below; R-3.10.43 gains `create_procedure`.

### 3.3 A cheat sheet in the side panel (idea 3)

**When:** the open note is a procedure by its live parse (frontmatter `type: procedure`, the same
test as R-3.1.77, read by the core check below), so it appears the moment the line is there.

**Where:** the side panel's first block, above the Outline (NoteEditor.tsx:1725), a region named
"Writing a procedure"; where the side panel is under the note (below 1,100 px, a split pane;
R-3.6.101) it is there too, first.

**What** (en-US drafts; each example in code style, the explanation one line):

| Part | Example | Line |
|---|---|---|
| Step | `- [ ] Send the welcome email` | Each checklist item is a step. A run copies the steps in order. |
| Decision | `- [ ] Contract needed?` / `  - [ ] Yes → [[#Contract]]` | Options under a step. The arrow names the section that follows. |
| Section | `## Contract` | Steps under a `##` heading run only when an option points to it. |
| Input | `inputs: [client]` … `{{client}}` | Asked for when the run starts and filled into the steps. |
| Relative date | `@due(+3d)` | Counted from the day the steps are added: d, w or m. |

Closing with "Type / for Decision, Section and Input." (idea 4) and "Start procedure…" as a button
(the same action as the "…" menu's, R-3.6.118), so the sheet ends in the next thing to do.

**Open and closed** *(per §Q4, recommended (a))*: open on a procedure until the person closes it
("Hide", `aria-expanded`); then closed on every procedure on this device, remembered as the app's
other per-device choices are, until reopened with the "?" button that takes its place (named
"Show procedure help"). It does not close on its own: a new procedure has steps from the start
(§3.2), so "collapse once the note has steps" would hide it from the first view.

**Problems:** above the sheet and never hidden with it, the note's procedure problems from the
live text, each its message and line, a click or Enter putting the cursor on that line as the
Outline does (R-3.6.101); a status region so a new problem is announced politely. The codes are the
per-note ones: `procedure-missing-section` (error), `procedure-unknown-input`,
`procedure-invalid-inputs` (R-3.1.80, docs/SPEC.md:947). The run codes (`unknown-procedure`,
`procedure-branch-pending`, `procedure-loop`) are about runs, not the procedure note, and stay in
lint and the run panel (R-3.6.120). Messages come from the catalogues per code, with the section
or input named ("No section “Contract” for this option."), never the core's English text.

**The check** *(convention)*: a pure core call `procedureCheck(path, text)` → `null` for a note that
is no procedure, else `{ inputs, steps, sections, decisions, problems: [{ code, severity, line,
name }] }`, from `Procedure::read` and `lint_procedure` (lint/procedures.rs:43) over a parse of the
text. Pure and vault-free like `parseNote` and `editTable` (api.ts:183-200); crosses as a desktop
command and a WASM function. Run after each parse the editor already makes (R-3.6.49), one at a
time; the app reads no procedure text itself (R-3.6.117's "the app reads no procedure's text").

Spec: a new UX rule after R-3.6.121, "Writing a procedure" *(to be numbered)*; R-3.6.101 notes the
block above the Outline; a new session-shape rule after R-3.10.44 for `procedure_check`
*(to be numbered)*; 06-ux.md "Procedures" gains a bullet.

### 3.4 "/" items in a procedure note (idea 4)

In a note that is a procedure (by the same live check), the "/" menu gains three items after
Task: **Decision**, **Section**, **Input**, with names and per-locale keywords from the catalogues
(R-3.6.99's filtering). Elsewhere they are not offered. Each is one editor change (one undo), saved
as typing is, its text from a pure core call `editProcedure(text, line, op)` *(convention)*, as
`editTable` gives a table's edit:

- **Decision:** at the cursor's line (in its place when blank, else after it, as Diagram does,
  slashMenu.ts:66-70), at that line's list indentation:
  ```
  - [ ] Question?
    - [ ] Yes → [[#New section]]
    - [ ] No
  ```
  and, at the note's end, `## New section` with `- [ ] …`, so the note stays lint-clean. "Question?"
  is selected, so typing replaces it. When a section of that name exists, the next free one is
  taken ("New section 2") *(convention)*. Labels are the catalogue's (`Yes`, `No`, `New section`,
  `Question?` per market); the arrow and link are the format's.
- **Section:** `## ` with the cursor after it and `- [ ] ` on the next line, at the cursor's line
  when it is outside a list, else after the list the cursor is in.
- **Input:** a small name field at the "/" (as the table size picker opens there, R-3.6.66): on
  Enter, `{{name}}` goes at the cursor and the name is added to `inputs:` (the key made when
  missing, a single name turned into a list, the order kept, a name there already left alone), in
  one change; a name an input can't be (empty, `:`, `{`, `}`, a template variable; R-3.1.77) is
  marked on the field with why. The frontmatter edit is the core's; the app edits no YAML.

Spec: R-3.6.99 amended (three items in a procedure note); a session-shape rule for
`edit_procedure` *(to be numbered)*.

### 3.5 Run preview (idea 5)

**Where** *(per §Q5, recommended (a))*: the "Start procedure" dialog (R-3.6.118) gains a "Preview"
region below the fields: the run's title, "Goes to <Inbox | project>", and the steps as they would
be written: inputs filled in (an empty one shown as `{{name}}`, as the run keeps it, R-3.1.78),
relative dates as dates in the user's date format, a decision marked as one with its options, and
under each option that branches "Then: <section's steps>" collapsed (a disclosure), since branches
are added only when decided (R-3.1.79). It follows typing (after a 150 ms pause *(convention)*), and
an input the core refuses is marked as today (the same `invalidInput` refusal). Nothing is written;
"Start" makes the run as now.

**The read** *(convention)*: `preview_run { procedure, inputs, target?, title? }` in vault-core runs
`start_procedure` (ops/procedure.rs:284) against the index without applying it and returns `{ title,
target, steps: [{ depth, title, due?, start?, remind?, decision, options: [{ label, section }] }],
sections: [{ name, steps }] }`, the titles as the core renders task titles for lists (markup
removed), no ids. Read-only; MCP gains no tool for it in this proposal (an agent can read the
procedure). Crosses as `core_preview_run` and the WASM `previewRun`.

Spec: R-3.6.118 amended (the preview); a session-shape rule for `preview_run` *(to be numbered)*.

### 3.6 Localisation

New catalogue keys (about 40: the intro, the cheat sheet's rows, the problems per code, the "/"
items and keywords, the preview's labels, the toast) in all twelve catalogues, plus twelve example
files. Each written for its market in the established register and terms (`procedure.*` as now),
de-CH without ß; the example's words and the cheat sheet's examples agree within a locale (the
same section and input names in both).

## 4. Options considered

- **Empty state in the Notes tab too** (show the Procedures section while empty, with the intro):
  more discoverable, but R-3.6.117 hides it on purpose and it adds a sidebar block for people who
  never use procedures. Kept hidden (§Q8); the intro is on the project tab and in the picker, and
  the cheat sheet does the rest once a note is one.
- **Example as a starter template** (a "Procedure" template in the templates folder): reuses
  R-3.1.88, but a template is no procedure and "New procedure" would need a picker step. Turned down.
- **Example only in an empty vault** (or a "Start with an example" checkbox): see §Q6.
- **Cheat sheet as a help page or modal**: one more place to find; the owner asked for "the right
  bar or something". Turned down.
- **Cheat sheet collapsing once the note has steps** (the idea as first offered): with idea 2 every
  new procedure has steps, so it would never be seen open. Replaced by "open until closed" (§Q4).
- **Problems from vault lint** (`Session::lint`): vault-wide, of the saved files, and slower; the
  per-note check of the live text follows typing. Turned down.
- **"/" inserts written by the app** (string templates in TypeScript): would put format knowledge
  and YAML editing in the UI, against "one implementation of the format". Turned down for the core
  call.
- **Preview as a dry run in the run panel** (R-3.6.120): the panel exists only for a run that
  exists; a dry run there means making and undoing a run, which leaves history. See §Q5.
- **Two ops for New procedure (as now) plus a third to write the example**: three changes, a longer
  undo dance. Turned down for one `create_procedure`.

## 5. Tests and verification

- **Core, the example (step 1):** for every locale (a property over the twelve sets and any name
  and date): the note parses, writes back unchanged, is a procedure, has ≥1 input, ≥1 decision with
  an option naming an existing section and one with none, ≥1 section, ≥1 relative date; lints with
  no error or warning (R-3.1.54); no input name is a template variable; `start_procedure` with a
  value for the input succeeds, and completing the decision with each option adds exactly its
  section (R-3.1.79). `create_procedure` is one change by the actor, undone in one undo; an existing
  name is `conflict` as `create_note`'s; `mark_procedure` on a plain note still writes only the
  `type:` line (regression). Locale resolution shares the starters' tests (`de-AT` → de-DE, `C` →
  en-US).
- **Core, the check (step 3):** `procedure_check` gives `null` for no procedure; its problems equal
  `lint_procedure`'s for the same text (property over generated procedures); golden cases for each
  code.
- **Core, the edits (step 5):** properties: after each op on any procedure text the note parses,
  round-trips, stays a procedure, gains no lint error, changes only the lines the op names (minimal
  writes), and `inputs:` keeps its order and existing names; adding an input twice changes nothing
  the second time; fuzz the frontmatter shapes (none, scalar, flow list, block list, invalid).
- **Core, the preview (step 6):** the preview's steps equal the run `start_procedure` writes for the
  same inputs and day, ids aside (property); a refused value gives the same refusal; nothing is
  written (the vault's files and history unchanged).
- **App, unit (vitest):** `ProceduresIntro` on the empty project tab and the empty picker, its
  button opening the name dialog with the right folder; New procedure sends one `create_procedure`
  with the UI locale; the cheat sheet shows only for a procedure, hides and reopens with "?", the
  choice remembered; problems listed with lines, a click moving the cursor; the "/" items only in a
  procedure note, each dispatching the core's edit with the cursor placed; the Input field's
  refusal; the preview updating as values change and marking a refused field. The fakes
  (app/src/test/fakeCore.ts, fakeWasm.ts) gain the three calls.
- **i18n:** the catalogue completeness test (app/src/i18n/catalogues.test.ts) covers the new keys in
  all twelve locales; a test that no catalogue's de-CH text has ß (the existing rule); a test that
  the cheat sheet's input and section names in each locale match that locale's example.
- **End to end (Playwright, app/src/test/e2e/procedures.e2e.ts):** a fresh vault's project tab shows
  the intro; New procedure → the example opens with the cheat sheet; Start procedure shows the
  preview with the typed client and dates, Start makes the run; deciding "Yes" adds the contract
  step; "/" Decision in the note inserts the pattern and the problem list stays empty; deleting the
  section shows `procedure-missing-section` in the panel. Run by the main session after the agents
  finish, as the slow suites are.
- Every new function has its own tests in the same change; the gate (`make check`) passes per step.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Core: `create_procedure` op; the example as data per locale (12 texts written per market); tests of §5 step 1; R-3.10.43 and the new example rule in the spec; a technical decision (one op, data per locale) | 3 h |
| 2 | App: New procedure sends `create_procedure` with the UI locale; the new toast; `ProceduresIntro` on the project tab and in the picker; copy in 12 catalogues; unit tests; R-3.6.117 to R-3.6.119 amended, 06-ux.md | 2 h |
| 3 | Core: `procedure_check` (pure), crossing as a desktop command and WASM; tests | 1.5 h |
| 4 | App: the cheat sheet and problems in the side panel, "?" and the per-device choice; copy in 12 catalogues; unit tests; the UX rule | 2.5 h |
| 5 | Core: `edit_procedure` (decision, section, input) pure, crossing; properties and fuzz | 2 h |
| 6 | App: the three "/" items, the Input field at the "/"; keywords in 12 catalogues; unit tests; R-3.6.99 amended | 1.5 h |
| 7 | Core `preview_run` read and crossing; app preview in the Start dialog; copy; tests; R-3.6.118 amended | 2.5 h |
| 8 | E2E journey, the product decision recording the owner's answers, spec review, review loop for the touched units | 1 h |
|   | **Total** | **about 16 h** |

Steps 1–2 (ideas 1 and 2) stand alone and give most of the value; 3–4, 5–6 and 7 can follow in any
order, each gated on its own.

## Risks

- **Copy volume per market:** about 40 keys and 12 example notes; translations that read as
  translations are the likeliest review finding. The examples and the cheat sheet must use the same
  words per locale (tested).
- **Claims match the code:** the intro and the cheat sheet describe behaviour (runs, branches,
  relative dates); each sentence cites its rule in the review, and the e2e journey runs the example.
- **The "/" menu grows:** three items only in procedure notes; the existing order of R-3.6.99 is kept
  (they go after Task) and the slash tests pin both menus.
- **Live check cost:** one more pure call per parse; it reads only a procedure (null at once
  otherwise). The 2,000-line parse budget (R-3.6.49) is measured with it in the WASM timing test.
- **Preview drift:** the preview and the run must not disagree; the property test of §5 pins them to
  the same code path.
- **The example in an existing vault's language:** a vault shared across languages gets examples in
  whoever made them; they are ordinary notes and can be edited.

## Q. Questions for the user

1. **Is the example in the user's language or in English?** Options: (a) the app's language, as
   the starter templates are (R-3.1.88) *(recommended)*; (b) always English.
2. **Does "New procedure" ask for a name first, or open "Untitled procedure"?** "New note" asks for
   a name (`NameDialog`, procedures.tsx:302 and the notes tree), and New procedure does so today.
   Options: (a) ask for a name, as now and as New note does *(recommended)*; (b) make "Untitled
   procedure" and open it, renamed later.
3. **Where does New procedure put the note?** Today: the vault's top-level `procedures/` from the
   Notes tab and the one field, the project's `procedures/` from its tab (R-3.6.119,
   procedures.tsx:30-34). Options: (a) keep that *(recommended)*; (b) the vault root, or the
   project's folder itself; (c) always the vault's `procedures/`.
4. **Does the cheat sheet collapse on its own?** Options: (a) open on every procedure until you
   close it, then closed on this device until "?" reopens it; never on its own *(recommended)*;
   (b) collapsed once the note has steps (with the example, that is from the start); (c) always
   open, no Hide.
5. **What form does the run preview take?** Options: (a) a live "Preview" section in the Start
   dialog, under the input fields, branches folded under their options *(recommended)*; (b) a
   "Preview" button in the dialog opening a second view with the steps; (c) a dry run shown in the
   run panel.
6. **Does every New procedure write the example?** Options: (a) yes, every time; delete what you
   don't need *(recommended, as idea 2 was offered)*; (b) only while the vault has no procedure;
   (c) a "Start with an example" checkbox in the name dialog, on by default.
7. **Does the example carry a line of prose saying it is an example and how to run it?** Options:
   (a) one line above the steps *(recommended)*: it explains itself where the owner looked (the
   note), and runs ignore it; (b) steps only, the cheat sheet explains.
8. **Does the Notes tab show its Procedures section while the vault has none?** Options: (a) no,
   as now (R-3.6.117); the intro is on a project's tab and in the "Start procedure" picker
   *(recommended)*; (b) yes, with the intro, so it is found without a project.

## Q-a. Answers

"I think 1-5 tbh." (product owner, 2026-12-09): all five ideas are to be built. §Q1 to §Q8: "Procedures:
your recommendations." (product owner, 2026-12-09): each takes its recommended answer.
Decision 2026-12-09-procedures-explain-themselves-an-empty-state-brief-a-worked-.

## Built

<!-- Conventions taken during the build, so they can be revisited. -->

Steps 1 and 2 (2026-12-09): SPEC R-3.1.90 (new), R-3.6.117 to R-3.6.119 and R-3.10.43 amended,
06-ux.md "Procedures"; decision 2026-12-09-new-procedure-is-one-core-op-create-procedure-writing-the-ex.

- **The example files** hold the whole frontmatter (`type: procedure` and `inputs:`) and the body
  after the title; the core puts `# <name>` and a blank line between them
  (`vault_core::vault::procedure_example`). The locale resolution is the starters' own function
  (`starter::locale_row`), shared, so one tag always gets the same language for both.
- **Words per market:** the input is the market's word for client (`client`, `Kunde`, `cliente`,
  `klant`, `kund`, `kunde`, `asiakas`), the section its word for contract (`Contract`, `Vertrag`,
  `Contrat`, `Contratto`, `Contrato`, `Avtal`, `Kontrakt`, `Sopimus`). Step 4's cheat sheet must use
  the same words per locale (§3.6).
- **The prose line** names the catalogue's `procedure.start` of its locale verbatim, pinned by a
  test that reads the app's catalogues, so a renamed menu item fails the core's tests.
- **A taken name is numbered** (`Hand-over 2`), as `create_note` numbers it, not `conflict` as §5
  said: the op names notes exactly as `create_note` does, through one shared function.
- **The brief** is a region headed by `procedure.introTitle`; on the project tab it replaces the
  bar's "New procedure" while there are none, so the page has one such button; in the picker it
  stands below the (empty) listbox, since a listbox may hold only options. The key
  `procedure.none` is gone; `procedure.introTitle`, `procedure.introText` and
  `procedure.introMark` are new, `procedure.created` reworded.
- **The picker's New procedure** (one field's "Start procedure" with none) replaces the picker with
  the name dialog and makes the procedure in the vault's `procedures/`, as the one field's "New
  procedure" does.
- **The fakes** (`app/src/test/fakeCore.ts`, `fakeFolders.ts`) make the note and list it as a
  procedure with the input `client`; the fake writes no example text (the core's tests pin it).
- No e2e journey yet (step 8).

Steps 3 and 4 (2026-12-09): SPEC R-3.10.52 and R-3.6.165 (new), R-3.6.101 amended, 06-ux.md
"Procedures"; decision 2026-12-09-the-procedure-check-shares-lint-s-problem-function-the-cheat.

- **One function for the problems:** `lint::procedure_problems` gives lint's per-note diagnostics
  with the section or input each names; `lint` and `session::procedure_check` both use it (a
  property test compares them). The check tells a plain note from its frontmatter alone
  (`format::procedure::is_procedure_source`), so it parses only procedures; the WASM timing test
  measures it.
- **The shape:** `steps` counts the top-level tasks of the main path and the sections, `sections`
  are names, `decisions` a count; each problem `{ code, severity, line, name }`, `name` null for
  `inputs:`, in line order.
- **The examples are words, the syntax is the sheet's:** the catalogues hold
  `procedure.helpStepExample`, `helpDecisionExample`, `helpOptionExample`, `helpSectionExample`
  and `helpInputExample`, the last four the locale's worked example's own (a test reads the
  example files); the sheet writes `- [ ] `, `→ [[#…]]`, `## `, `inputs: [...]`, `{{…}}` and
  `@due(+3d)` around them as display text. ICU would read `{{…}}` in a catalogue as an argument.
- **Not shown yet:** the closing line "Type / for Decision, Section and Input." waits for the "/"
  items (step 6). "Start procedure…" shows only while the core lists the note as a procedure
  (R-3.6.165; confirmed by the owner 2026-12-10, decision
  2026-12-10-start-procedure-in-the-writing-guide-shows-only-once-the-not).
- **Per device:** `procedureHelpOpen` in browser storage ("false" once hidden), through
  `remembered`, now in `platform/deviceSettings.ts` and shared with the project filters.
- **E2E:** "R-3.6.165: a procedure note's side panel …" in app/src/test/e2e/procedures.e2e.ts
  (sheet, a renamed section as a problem, Hide and "?"), written for both drivers, not yet run.

Steps 5 and 6 (2026-12-10): SPEC R-3.10.53 (new), R-3.6.99 and R-3.6.165 amended, 06-ux.md
"Procedures"; decision 2026-12-10-the-slash-procedure-items-are-one-pure-core-call-edit-proced.

- **The answer:** `edit_procedure(text, line, op)` (no path: a procedure is one by its
  frontmatter) gives `{ changes: [{ span, insert }], selection }`, several replacements apart, one
  editor change (`isolateHistory`), not `editTable`'s one span, so the lines between the cursor
  and the note's end are never rewritten. Input's op carries `column`, the cursor in UTF-8 bytes.
- **Checked before it is given:** each edit is parsed again; it must read back as asked and add no
  per-note problem, else `invalid` and the app says "Couldn't add that here" in the note's live
  region (R-3.6.99; confirmed by the owner 2026-12-10).
- **Placement** (R-3.10.53; confirmed by the owner 2026-12-10): a blank line or a bare list marker is replaced; on a list
  item the block goes after the whole item (subtasks would otherwise become the decision's
  options); above a deeper list a Decision takes its indentation and a Section's step joins it; a
  setext heading is never split; a blank line follows when the next line would read on.
- **`inputs:`** keeps its shape (flow list, block list, one name, empty, missing); a mapping is
  refused with the reason `inputs` (confirmed by the owner 2026-12-10, decision
  2026-12-10-the-owner-confirms-the-assumptions-of-2026-12-09-and-2026-12); a name there already writes `{{…}}` as `inputs:`
  spells it. Refusals are `inputName { reason }` (`empty`, `character`, `variable`, `inputs`,
  `unwritable`), worded by the catalogue on the field.
- **The new section's step** is `- [ ] …`, the ellipsis as §3.4 writes it; the Decision's labels are
  `slash.decisionQuestion`, `slash.decisionYes`, `slash.decisionNo`, `slash.decisionSection`.
- **Names:** the menu items reuse `procedure.helpDecision`, `helpSection`, `helpInput`; the
  cheat sheet's new line `procedure.helpSlash` names them in each language (a test per locale).
- **Fuzz:** `crates/vault-core/fuzz/fuzz_targets/procedure_edit.rs` with seeds; 426,000 runs clean
  on 2026-12-10.
- **E2E:** "R-3.10.53, R-3.6.99: in a procedure note "/" adds a decision, a section and an input"
  in app/src/test/e2e/procedures.e2e.ts (screenshots of the menu and the refused name), not yet run.

Step 7 (2026-12-10): SPEC R-3.10.54 (new), R-3.6.118 amended, 06-ux.md "Procedures"; decision
2026-12-10-the-run-preview-runs-start-procedure-without-applying-it.

- **One code path:** `ops::preview_run` runs `start_procedure` and reads the run back from its
  unapplied outcome, ids from a generator of its own (the vault's untouched); a property test
  (`r_3_10_54_the_preview_is_what_start_procedure_writes`) compares it with the run then written.
- **The request** is `RunPreviewRequest { procedure, inputs, target?, title? }`, crossing whole:
  `core_preview_run { vault, request }`, WASM `previewRun(request)`, `CoreApi.previewRun`; a
  neutral read in `sharedReads.ts` (not shared or kept: it follows typing and the clock).
- **Titles** are the tasks' titles without tokens (links, tags, markdown as written), read as §3.5's
  "markup removed" (R-3.10.54) (assumed 2026-12-10, not confirmed). `remind` is the first `@remind`.
- **Branches** are every section filled in as `continue_run` would fill it today
  (R-3.6.118) (assumed 2026-12-10, not confirmed); a branch looping back to a section open above it is named, not opened
  again (assumed 2026-12-10, not confirmed); each option's section is spelt as the heading is.
- **The dialog:** a region headed "Preview" after "Add to", no live region; dates through the
  chips' own words (`chip.due`, `chip.start`, `chip.remind`) and `formatDateValue` in the user's
  date format; "Decision" is `procedure.helpDecision`. New keys `procedure.previewTitle`,
  `previewGoesTo`, `previewThen`, `previewNoSteps`, `previewRefused`, `previewFailed`. While a value
  is refused the region says the preview returns, not the last preview (assumed 2026-12-10, not confirmed). The form scrolls
  between title and buttons.
- **Fakes:** `fakeCore.runPreview` (default: the procedure's title, no steps) and `runPreviews`;
  `fakeWasm`'s `previewRun` records its request.
- **E2E:** "R-3.6.118, R-3.10.54: the Start dialog previews the run …" in
  app/src/test/e2e/procedures.e2e.ts, not yet run.

Step 8 (2026-12-10): the whole journey, the decision's "Where", the spec review.

- **E2E:** "R-3.6.119, R-3.1.90, R-3.6.165, R-3.6.118, R-3.10.54, R-3.6.121, R-3.10.53, R-3.10.52:
  the guidance end to end, …", the last journey of app/src/test/e2e/procedures.e2e.ts, as §5 "End
  to end" lists it: the brief on a fresh vault's project tab; New procedure writes the example and
  the sheet shows; Start from the sheet previews "Hand-over: Acme", "Goes to Website relaunch" and
  the example's `+1d` and `+1w` as dates; Start writes the run into the project; "Yes" adds the
  contract step; "/" Decision leaves no problem; deleting `## Contract` shows its problem in the
  panel. Written for both drivers, not yet run. The earlier journeys share its steps as helpers in
  the file (`openStartDialog`, `waitInPreview`, `decide`, `newProcedure`, `pickSlash`); every wait
  on the preview now reads the preview's own region, since the note behind the dialog holds the
  same steps.
- **The Start dialog's intro** stands 12 px above the first field, as the fields stand apart
  (`.procedure__body > .dialog__note`), measured in the journey.
- **i18n:** the per-locale test that the sheet's input, section, decision and option are the
  worked example's (§5) is in app/src/shell/editor/ProcedureHelp.test.tsx since step 4; nothing
  added.
- **Spec review:** R-3.6.118 names "Writing a procedure" among the places a run starts from and the
  picker's brief as below its empty list (as built); R-3.6.99 and R-3.10.53 name the `unwritable`
  refusal; 06-ux.md "Starting one" lists every place. The four step-7 assumptions stay open.
- **Decision:** 2026-12-09-procedures-explain-themselves-… gains "Where", pointing at the rules and
  the step decisions.
