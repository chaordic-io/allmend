---
title: Email in (send notes and tasks to your vault) and email references
status: proposal             # proposal | accepted | building | built | dropped
date: 2026-12-02
area: [server, ux]
decisions: []                # the docs/decisions/ files this proposal led to
---

> A backlog proposal: nothing is queued. Email in needs a server that receives mail, so it comes
> after app sync. Email references are small and could come earlier. Points marked *(convention)*
> are settled here without asking. The questions in §Q are the owner's call. Statements about
> standards and third-party behaviour marked **(verify)** are checked against the primary source
> before the step that implements them.

## Request (verbatim)

"Also, I don't want to make Allmend into an email client, BUT, I am thinking, it would be nice to
email notes and tasks to yourself. It would also be nice to be able to search emails conditionally
for relevant context." (product owner, 2026-12-02)

After the first answer: "Write it up. And agree, agents can already be connected to email."
(product owner, 2026-12-02)

## Summary

- **Not an email client.** Allmend never shows a mailbox, sends mail on your behalf or syncs
  folders. Mail comes in at one address and becomes files; that is all.
- **Email in:** each vault can have a private address. Mail sent there from an allowed sender
  becomes a task in the Inbox (the default) or a note. The subject uses the quick-capture grammar
  ("Renew passport due 15 Jan #admin"), the body becomes the description or the note, and
  attachments go to the attachments folder. It is recorded in history as its own actor.
- **Email references:** a task or note can carry a link to one email, written into the file. Mail
  sent in gets one automatically. People open it in their mail app; agents fetch it with the mail
  tools they already have.
- **Searching email is not built in.** Agents already connect to Gmail, Outlook and others (owner,
  2026-12-02: "agents can already be connected to email"). The MCP guide tells an agent to look up a
  task's referenced email, or to search mail for context, with its own tools. Allmend searching mail
  itself belongs to the MCP gateway idea (docs/proposals/approvals.md), done once for every tool,
  not as a mail feature.
- **Effort:** email references about 0.5 day; email in about 1.5–2 days on top of the sync server,
  most of it mail handling and abuse protection.

## Assumptions

1. Email in is a server feature (allmend-server, self-hosted or the hosted service), not something
   the desktop app does alone. The question it stands for is §Q2.
2. The receiving address is a secret, like a token: it lives on the server only, never in vault
   files (CLAUDE.md, the hard rule on membership, roles and tokens).

## Purpose fit

SPEC §0: a task manager and linked notebook for people and agents, over plain files. Most tasks a
person gets arrive by email; forwarding one into the vault in a second is capture where the work
already is, the same purpose as quick capture and the web clipper (web-clipper.md). Email
references give agents the context behind a task without Allmend holding anyone's mailbox. No
non-goal is touched. The line not to cross is the owner's own: Allmend is not an email client.

## 1. Current state

- Quick capture parses a line into a task with dates, projects, tags and priority (R-3.6.3,
  `crates/vault-core/src/capture/`); one parser, per-locale grammar data.
- Attachments live in one configurable folder and are linked from notes (R-3.3.68,
  docs/decisions/2026-11-27-attachments-in-the-core-one-configurable-folder-the-file-s-o.md).
- History records every write with an actor; `external` exists for writes no one in the app made
  (`crates/vault-core/src/history/actor.rs:29`).
- Links: `mailto:` and other non-web schemes are kept as marked text (R-3.6.13).
  There is no email link type.
- allmend-server has accounts, vaults, tokens and remote MCP; it sends and receives no email yet
  (R-3.8.8: "the server sends no email yet").

## 2. Requirements and sources

- **Message identity:** every email has a `Message-ID` (RFC 5322 §3.6.4) **(verify)**; the `mid:`
  URI scheme names one message (RFC 2392) **(verify)**. Mail apps open them differently: macOS
  Mail through `message://<id>` **(verify)**, Gmail through a search for `rfc822msgid:<id>`
  **(verify)**, Outlook on the web through its own item ids **(verify)**.
- **Sender checks:** SPF (RFC 7208), DKIM (RFC 6376) and DMARC (RFC 7489) **(verify)**, so a
  forged "From:" an allowed address is refused.
- **Receiving:** either an inbound-mail provider posting each message to a webhook (Postmark,
  Amazon SES, Mailgun and others offer this **(verify)**), or the server listening for SMTP
  itself (self-hosting).
- **Size and content:** a limit per message and per attachment; HTML bodies converted to markdown
  safely (no scripts, no remote images fetched).

## 3. Design

### 3.1 Email references (small; can come before sync)

- A token on a task or a link in a note: `@email(<message-id>)` on a task, or a `mid:` link in
  text *(the exact form is §Q4)*. Written by the core only, round-trips like every token.
- The app shows it as a chip "Email" with the subject when known; clicking opens it in the mail
  app the person chose in Settings (Apple Mail, Gmail, Outlook, or "copy the id").
- The MCP guide: "A task with `@email(...)` refers to an email: if you have a mail tool, read it
  for context before working on the task. You may search mail for context the task names; never
  send mail unless the task asks." Read-only by default.
- Paste support: pasting a Gmail or Outlook message link into a task turns it into a reference
  *(where the link carries an id; verify per provider)*.

### 3.2 Email in (after app sync)

- **The address:** per vault and member, `<random>@in.<server domain>`, shown in Settings → Vault.
  It can be renewed, which retires the old one at once, and turned off. Kept on the server only.
- **Who may send:** only the member's own verified addresses, plus any they add, each checked
  with SPF, DKIM and DMARC. Anything else is dropped without a reply (no backscatter) and counted
  in a metric.
- **What becomes what:**
  - A subject starting `note:` (localised alias per locale) makes a note in the Inbox folder,
    titled by the rest of the subject, the body as its text.
  - Otherwise a task in `Inbox.md`: the subject through the quick-capture grammar of the member's
    locale, the body (trimmed, quoted replies and signatures cut where recognisable) as its
    description.
  - Attachments into the attachments folder, linked from the task or note.
  - Every item gets an email reference (§3.1) to the message it came from.
  - Forwarded mail: the forwarded message's subject and body are used, not "Fwd:".
- **Actor:** recorded as `email:<member>` or as `external` with the member noted *(§Q5)*, so
  Changes shows "Sent by email" and undo works as for any write.
- **Limits:** 10 MB per message, 50 messages per hour per address *(starting values, §Q6)*;
  over the limit the message is refused with a clear bounce to the verified sender only.
- **Receiving:** an inbound webhook endpoint on allmend-server (provider-neutral: the request is
  normalised by a small adapter per provider) and, for self-hosting, an optional built-in SMTP
  listener *(§Q2)*.
- **Observability (E9):** traces per message, metrics for accepted, dropped and refused; no
  addresses, subjects or bodies in logs.

### 3.3 Searching email (not built)

Agents do this with their own mail connectors. If the MCP gateway (approvals.md) is built, an
Allmend-side "search mail for this task" action can use a connected mail MCP through it, with the
gateway's approval rules. Nothing mail-specific is built in Allmend for it.

## 4. Options considered

- **Allmend reads the mailbox itself (IMAP, Gmail API, Graph):** turned down. It would hold mailbox
  credentials, index mail outside the vault files (against "the files are the truth"), and drift
  towards an email client, which the owner rules out. Agents already have mail tools.
- **Email in from the desktop app (it watches a mail folder or label over IMAP):** possible before
  sync, but fragile (credentials on every device, two devices importing the same mail), so not
  first. Kept as §Q2 (c).
- **A shared address with the vault in the plus part (`in+<vault>@…`):** easier to guess and to
  forward wrongly; a random address per member is safer *(convention)*.
- **Mail in via a third-party automation (Zapier and similar) only:** no build, but a dependency on
  an outside service and its pricing; it remains possible for anyone through MCP or the CLI.

## 5. Tests and verification

- Core: email references round-trip (property tests), the subject through quick capture per
  locale, the body clean-up (golden mails: plain, HTML, forwarded, replies, signatures in several
  languages), attachments named safely (portable paths).
- Fuzz: the MIME and HTML-to-markdown conversion.
- Server: the webhook adapters against recorded provider payloads; SPF/DKIM/DMARC decisions on
  golden headers; limits; isolation (an address only ever writes its own vault; a cross-vault
  test per path); a renewed address refuses the old one.
- e2e: send a fixture mail to the test server, see the task in the app's Inbox with its
  attachment and email chip; undo it from Changes.
- Smoke: one mail through the server image.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Email references: token or link (§Q4), chip, Settings mail app, paste, MCP guide line, 12 locales, tests | 0.5 day |
| 2 | Server: address per member (create, renew, turn off), allowed senders, the inbound webhook with one provider adapter, sender checks, limits | 0.75 day |
| 3 | Mail to file: MIME parsing, body clean-up, quick capture, note mode, attachments, actor, history | 0.5 day |
| 4 | App: Settings → Vault "Email in" (address, copy, renew, senders), Changes wording; optional SMTP listener for self-hosting (§Q2) | 0.5 day |
| 5 | e2e, smoke, docs, review loop | 0.25 day |

## Q. Questions for the user

1. **When.** (a) *(recommended)* Email references early (small, pre-release or right after); email
   in after app sync, with the hosted service. (b) Both after app sync. (c) Email in first, as a
   headline feature of the hosted service.
2. **How mail is received.** (a) *(recommended)* An inbound-mail provider's webhook for the hosted
   service, with an optional built-in SMTP listener for self-hosters. (b) Webhook only
   (self-hosters bring a provider). (c) Also a desktop-only IMAP import before sync.
3. **What a mail becomes by default.** (a) *(recommended)* A task in the Inbox, a note when the
   subject starts with "note:". (b) Always a note, tasks extracted from it later. (c) Chosen per
   address (two addresses: one for tasks, one for notes).
4. **How a reference is written.** (a) *(recommended)* A task token `@email(<message-id>)` and, in
   notes, a `mid:` link the app shows as a chip. (b) Only links, also on tasks. (c) A provider's
   web link as is (simple, but tied to one provider and not always stable).
5. **Whose write it is.** (a) *(recommended)* A new actor `email:<member>`, shown as "<member> by
   email". (b) The member themself (as if typed). (c) `external`.
6. **Limits.** (a) *(recommended)* 10 MB per message, 50 per hour per address, fixed. (b)
   Adjustable per vault by owners. (c) Other values.
7. **Agents and mail.** (a) *(recommended)* The MCP guide tells agents to read a task's referenced
   email with their own tools, read-only unless the task asks to send. (b) Say nothing; leave it to
   each agent's setup. (c) Also offer an Allmend tool that returns a sent-in mail's stored text
   (only for mail that came in through email in).

## Q-a. Answers

- Searching email is left to agents' own mail tools, not built into Allmend: "agents can already be
  connected to email." (product owner, 2026-12-02)

## Built

<!-- Conventions taken during the build, so they can be revisited. -->
