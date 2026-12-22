---
title: Core refusals the app words itself carry a refusal kind beside the error code
date: 2026-11-28
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [core, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.3, R-3.10.25, R-3.6.62]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/error.rs r_3_10_3_a_refusal_the_app_words_is_in_the_json_and_left_out_otherwise, crates/vault-core/src/session/tests/file_ops.rs r_3_10_25_a_path_another_files_link_would_switch_to_is_refused_with_that_link, app/src/core/errors.test.ts, app/src/shell/notes/NotesTree.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question vault-core-session#2: renaming or moving a file onto the name a dangling link
already uses was refused with the false reason that a link "can't be rewritten". The product owner
was away, so it was built on the conservative option (keep refusing, with a true message, assumed 2026-11-28, confirmed by the owner 2026-12-08). The app only had the error's code to word it with, so every `invalid`
showed "the input isn't valid"; a true message has to name the note and the link.

## Decision

`ApiError` gets an optional `refusal`, serialised only when set: a language-neutral `kind` and the
names the message needs (`{ kind: "danglingLink", note, link }` first). The app's `CoreError`
carries it (`toCoreError` keeps only kinds it knows, with string fields), and `errorReason` in
`app/src/shell/errors.ts` words a known refusal from the catalogues (`error.danglingLink`), any
other error by its code as before. The English `message` stays for logs and MCP.

## Alternatives turned down

- Reusing `field` for it: `field` names a request field; this refusal is about vault content, and
  needs two names.
- Showing the core's English `message` in the app: messages are for logs; the UI's words come from
  the catalogues in every locale (SPEC section 5).
- A new error code: the codes are a fixed, small set the app maps one to one; this is still an
  `invalid` refusal.

## Later

The first kind, `danglingLink`, is gone: review answer Q1 of 2026-12-21
(docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md) lets a file op repair a
dangling link instead of refusing it, and Q3 added `linkTakenOver { note, link }` for a link that
would switch from another file to the moved one (R-3.10.25). The refusal mechanism stands.
