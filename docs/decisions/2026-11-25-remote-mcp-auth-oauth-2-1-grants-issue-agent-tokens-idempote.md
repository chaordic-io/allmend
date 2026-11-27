---
title: "Remote MCP auth: OAuth 2.1 grants issue agent tokens; idempotent pushes; cross-replica events"
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [server, sync]
spec: ["3.9", "3.11"]
tests: []
superseded-by:
---

## Trigger

docs/proposals/sync-server.md step 7 and the lost-response retry case, during "do phase 1 and
phase 2 in full now" (product owner, 2026-11-25).

## Decision

- **Idempotent pushes:** a `client_change_id` body field, optional on the wire `Change`
  (vault-core `sync::wire`). A retry with the same id, actor and ops gets the original revision
  (200, `replayed: true`) on any replica, within the last 1000 revisions. The same id with other ops
  gets 422.
- **Cross-replica events:** on Postgres, each commit is announced with `NOTIFY`, and one listener
  per process feeds its SSE streams. SQLite is a single process.
- **OAuth 2.1 for `/mcp`,** per the MCP authorization spec revision 2026-07-28:
  - RFC 8414 server metadata and RFC 9728 protected-resource metadata;
  - RFC 7591 dynamic registration, public clients only, with exact redirect matching (https, or http
    to loopback);
  - PKCE S256 required, and `resource` bound to `<public_url>/mcp`;
  - a consent page picks the vaults (only those the user may create agent tokens in) and the role.
  - **Access tokens are agent tokens,** so every agent-token rule applies, and they can be listed
    and revoked. They last 1 h. Refresh tokens last 30 days and rotate; reusing one revokes the
    grant. A replayed code revokes the token it issued.
  - Sign-in on the authorize page uses the account password: vaultd has no browser sessions.
  - Errors use OAuth's JSON shape, not problem+json. The pages have no scripts and can't be framed.
- Migration `0002_oauth.sql`.

## Alternatives turned down

- **An `Idempotency-Key` header:** the body field is part of the stored change, so every replica can
  recognise a retry from the log.
- **Separate OAuth access tokens:** a second credential type with its own scoping rules to keep
  consistent with agent tokens.
- **Client ID Metadata Documents now:** they need the server to fetch arbitrary URLs, which needs
  SSRF safeguards. Deferred (assumed in R-3.11.2).
