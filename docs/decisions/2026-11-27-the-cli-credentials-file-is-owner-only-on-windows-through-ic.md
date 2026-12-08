---
title: 'The CLI credentials file is owner-only on Windows through icacls, with a Windows CI job'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [cli]                  # one or two of the spec's areas, e.g. invoicing
spec: ["3.3"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-cli/src/remote.rs: r_3_3_61_the_credentials_file_is_owner_only (Unix and Windows branches)", ".github/workflows/check.yml: cli-windows"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 23 (vault-cli): "The credentials file is restricted to its owner only on Unix."
On Windows the file kept the folder's inherited access list. The product owner answered "Take the
recommendation" on 2026-11-27: "Restrict it with icacls on Windows and add a Windows CI job for the
CLI."

## Decision

On Windows the CLI runs `icacls <file> /inheritance:r /grant:r <USERDOMAIN>\<USERNAME>:F` after
creating the credentials file and before writing the token into it; if that fails, nothing is
written and the command fails with the reason. On Unix the file stays mode 0600. A `cli-windows`
CI job (windows-2025, like the desktop job's pinned image) builds every `vault-cli` target and runs
its unit, `cli` and `mcp_stdio` tests; `sync_e2e` needs Linux containers, which Windows runners do
not have, and runs in the gate. R-3.3.61.

## Alternatives turned down

- Keep the inherited access list on Windows (current): other accounts on the machine, and
  administrators' groups, may read the device token.
- Add a Windows ACL crate: a new dependency for one call that `icacls`, part of Windows, makes.
- State the limitation and warn: leaves the token readable.

## Conventions taken during the build

- The file is now opened without truncating, restricted, then emptied and written, so a failed
  restriction never leaves a token in a file others can read, nor loses the tokens already in it.
- The CI job uses `windows-2025` (pinned like the other jobs) rather than `windows-latest`.

## Amended 2026-12-04

On GitHub's windows-2025 image a new file got explicit (not inherited) entries for SYSTEM and
Administrators from the process's default access list, which `/inheritance:r` leaves, and the CI
test failed. The CLI now also runs `icacls <file> /remove:g *S-1-5-18 *S-1-5-32-544 *S-1-5-32-545
*S-1-5-11 *S-1-1-0` (SIDs, so it works in every Windows language) and reads the access list back:
any entry but the user's full control is an error before the token is written (security review
2026-12-04; `others_with_access`, tested on Linux with the runner's listing). Follow-up, not built:
the file is restricted after it is created, so on a shared, writable `XDG_CONFIG_HOME` another
user could open it in between; writing a new file with no sharing and renaming it over the old
one would close that gap.

## Amended 2026-12-04 (review of the read-back)

The review found three gaps in the read-back of `icacls <file>`'s printed listing: a failed
listing printed no entry and passed as owner-only; names were compared without their domain, so
a same-named account of another domain passed as the user; and the listing is printed in the
console's OEM code page, so a non-ASCII user name (`Jürgen`, `Åsa`) never matched and login with
the credentials file always failed. Decided by an agent (technical, reversible, invisible to
users): the CLI takes the user's SID from `whoami /user /fo csv /nh`, grants `*<SID>:F`, and reads
the list back with `icacls <file> /save` (UTF-16LE SDDL, no names, no code page); the check
(`read_back`, tested on Linux) passes only when the call succeeded and the DACL holds the user's
own full control and no other entry. Turned down: the Win32 security API (`unsafe_code` is
forbidden in the workspace, and a Windows ACL crate was turned down above); decoding the printed
listing with the OEM code page (still matches by name and domain).


## Amended 2026-12-08 (SDDL's aliases for the computer's own accounts)

CI's cli-windows job failed: "others still have access ((A;;FA;;;LA))". GitHub's Windows runner
runs as the computer's own Administrator, and `icacls /save` writes that account's SID as SDDL's
alias `LA` (and the Guest's as `LG`), so the read-back took the user's own entry for someone
else's: a false refusal, never a leak. The read-back now accepts the alias as the user only when
the SID is an account SID (`S-1-5-21-…`) ending in 500 (`LA`) or 501 (`LG`) and `whoami` names
this computer (`COMPUTERNAME`) as the account's domain (`sddl_names`): a domain's Administrator has
the same RID but is another account, and a name garbled in the console's code page never matches,
which refuses. Turned down: resolving the alias through the machine's SID (another program or the
Win32 API, forbidden as above); accepting `LA` for any SID ending in 500 (would pass a file the
computer's Administrator can read when the user is a domain's Administrator). R-3.3.61; test
`r_3_3_61_the_computer_s_own_administrator_is_known_by_sddl_s_alias`.
