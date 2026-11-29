# The team

- **People and roles:** the product owner (the repository owner) owns the product, makes every product
  decision and answers review questions. They are also the first user. No other people yet.
- **Expertise:** technical; designs the product together with the agent and wants recommendations
  with the reasoning, not surveys of options.
- **Market:** first the product owner's own work; then individuals and small teams in English-speaking
  countries and Europe (en-US, en-GB, de-DE, de-CH, fr, it, es, nl, sv, da, nb, fi), self-hosted or SaaS.

## Standing preferences (in the team's own words)

- Commits (changed 2026-11-29): agents commit at verified points (after a test build's checks pass) as
  the product owner, `Wille Faler <wfaler@chaordic.io>`, on main, with no attribution line; agents
  don't push or branch. Product owner: "make the builds, make commits at the opportune points, but use
  my name and email … Just keep going, I will check in once in a while. If decisions are needed that
  are blocking progress, take your recommendation, but keep going. If I am at the keyboard, let me
  know so I can know." (Until 2026-11-29: agents didn't commit; the product owner did.)
- Suggested commit messages carry no `Co-Authored-By:` or other attribution line (product owner, 2026-11-28: "I do the committing here. No Co-Authored-By commits!").
- Runs coding agents sandboxed, always ("I don't want accidental actions outside the scope of what I am working on", 2026-11-29): design agent features so a sandboxed agent with only the vault and the binary is a first-class, recommended setup.
- "I prefer correctness over swiftness" (2026-11-28): verify each build step on its own (review
  loop, gate, e2e, AppImage); don't propose speed-ups that weaken the checks on format, merge or
  concurrency work.
- Review loop: standing permission for agents to run it at the end of each phase or sizeable feature
  (chosen 2026-11-25).
