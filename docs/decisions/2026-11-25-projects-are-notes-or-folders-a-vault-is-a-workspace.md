---
title: Projects are notes or folders; a vault is a workspace
date: 2026-11-25
kind: product
decided-by: together
people: [product-owner]
area: [format, ux]
spec: ["1", "3.1", "3.6"]
tests: []
superseded-by:
---

## Trigger

The product owner: "And how do we seamlessly have tasks in notes, and tasks created independently, and how do we associate them with projects? Or is a vault a project perhaps?" The model below was proposed in answer, and the product owner replied "I think this is fine".

## Decision

- A vault is a workspace and the unit of sharing, not a project.
- A project is a note with `type: project` and a short `key`, or a folder whose `index.md` is such a note (then every note in the folder belongs to the project). Nested project folders are sub-projects.
- Every task is a line in some note (its location). Which project it belongs to is decided by the first rule that matches: an explicit `@project(key)` token; otherwise its location (in a project note or project folder); otherwise none, and it shows in the Inbox. Linking to a project does not make a task part of it.
- Tasks created without a note go to the inbox file (no project) or under `## Tasks` in the project note.
- Triage: a task in the inbox file is moved into the project; a task in any other note stays where it is and gets `@project(key)`.
- Details: docs/spec/01-vault-format.md "Projects" and docs/spec/06-ux.md "Projects".

## Alternatives turned down

- **A vault per project:** projects are many and small; links between projects would break and every view would merge across vaults; it stays possible for a project that needs its own members
- **Linking to a project means belonging to it:** mentioning a project is not the same as being part of it
- **Always moving a triaged task into the project note:** it would tear tasks out of the meeting or daily note that gives them context
