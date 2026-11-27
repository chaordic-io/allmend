---
title: 'vaultd uses base64, form_urlencoded and percent-encoding for OAuth encodings'
date: 2026-11-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.11"]               # the docs/SPEC.md section(s)
tests: ["crates/vaultd/src/oauth.rs: base64url_matches_known_vectors, form_escapes_take_two_hex_digits_only, form_encoding_round_trips"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding vaultd#18 (E1): `crates/vaultd/src/oauth.rs` hand-wrote base64url, percent-encoding
and `application/x-www-form-urlencoded` decoding (about 80 lines), and the decoder had a quirk:
`u8::from_str_radix` accepts a sign, so `%+1` decoded to the byte 0x01.

## Decision

The PKCE digest is encoded with `base64` (0.22, `URL_SAFE_NO_PAD`), query values with
`percent-encoding` (RFC 3986 unreserved characters kept), and form bodies are parsed with
`form_urlencoded::parse` (repeated `vault=` keys kept, in order). All three were already in
`Cargo.lock` through other crates, so no new code enters the build; they are now direct
dependencies of `vaultd` in `[workspace.dependencies]`. The public helpers keep their names
(`base64url`, `percent_encode`, `parse_form`) as thin wrappers.

## Alternatives turned down

- Keep the hand-written code and fix the sign quirk: three encodings maintained by us for what
  vetted crates in the lockfile already do (E1, E6).
- `form_urlencoded::byte_serialize` for query values too: it writes a space as `+` and keeps `*`,
  which changes the redirect URIs the server writes; `percent-encoding` keeps the exact output.
