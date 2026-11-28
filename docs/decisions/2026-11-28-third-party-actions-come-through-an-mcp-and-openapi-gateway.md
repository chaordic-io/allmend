---
title: 'Third-party actions come through an MCP and OpenAPI gateway, a paid tier'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server, mcp]          # one or two of the spec's areas, e.g. invoicing
spec: []                     # written when built
tests: []
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner wanted third-party plugins built as standalone repositories against an API and
configured into the server by URL, with their actions exposed through our MCP so access and
human-in-the-loop rules apply, approved in our UI. Offered: use MCP itself (and OpenAPI) as the
plugin API, with Mimirbase as a gateway. Answer: "I'm ok with taking your recommendations. It makes
sense. And it gives us a second tier for subs: basic sync and permissions is one tier, full mcp proxy
is another commercial tier." (2026-11-28)

## Decision

- A third-party system is an upstream MCP server or an OpenAPI spec at a URL with configuration;
  nothing is built into our codebase (docs/proposals/approvals.md §3.5).
- `mimirbased` is the gateway: it offers upstream tools through its own MCP, namespaced, holds their
  credentials, applies policy per agent token and tool (allow, hold for approval, refuse), and
  records every call; tool definitions are pinned by hash.
- An optional annotation of ours lets providers give an approval summary template; MCP's own tool
  annotations give default policies.
- Commercial tiers: sync and permissions is one tier; the full MCP gateway is a higher paid tier
  (docs/proposals/business-model.md).

## Alternatives turned down

- Our own plugin API with manifests or WebAssembly plugins: needs a runtime and a sandbox, and
  providers would have to write something for us alone; MCP and OpenAPI already exist and are
  published by vendors.
- Plugins inside the codebase: the product owner wants third parties to publish their own.
- A raw HTTP proxy as the main path: kept only as a fallback for an API without a spec.
