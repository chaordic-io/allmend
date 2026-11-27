# This project's engineering principles

The generic principles E1–E10 (how we build, whatever the stack) come from the discipline plugin:
/discipline:engineering in Claude Code, or `discipline doc engineering`. Cite them by number in
decisions, proposals and review findings. The short, binding form is in `CLAUDE.md`.

- **E11. The files are the product.** Anything a user or agent can see must be in the vault's markdown,
  or derivable from it. *Why:* agents work on the raw files; hidden state would make the two routes
  (files and MCP) disagree.
- **E12. The format has one implementation.** Only `vault-core` reads and writes vault markdown, and
  every platform links or embeds it (native or WASM). *Why:* two parsers drift, and a drift in a
  format agents depend on corrupts vaults.
- **E13. Never lose an edit.** Every merge, migration and rewrite keeps every piece of text it cannot
  place, visibly. *Why:* users and agents write to the same files concurrently and offline; silent
  loss destroys trust in the product's central promise.
