#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The pipe check's own test (`make pipe-check` runs it first): in a scratch tree, `grep -q`,
# `grep -Eq`, `grep --quiet`, `grep -m 1` and `head` at a pipe's end fail in a workflow and in a
# script that sets pipefail; `grep … >/dev/null`, `grep -q` on a file, and a script without
# pipefail pass. And the failure it guards against is real: under pipefail, a long writer into
# `grep -q` fails.
set -eu
check="$(cd "$(dirname "$0")" && pwd)/pipe-check.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir -p "$dir/.github/workflows" "$dir/scripts" "$dir/deploy"
expect() { # expect pass|fail <what>
  if sh "$check" "$dir" >/dev/null 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "pipe-check.test: expected $1, got $got: $2" >&2; exit 1; }
}
wf="$dir/.github/workflows/release.yml"
printf '      run: |\n        dpkg-deb -c x.deb | grep '"'"'/NOTICES$'"'"' >/dev/null\n        grep -q x file.txt\n' > "$wf"
expect pass "grep >/dev/null and grep -q on a file"
cp "$wf" "$dir/base.yml"
for line in 'dpkg-deb -c x.deb | grep -q NOTICES' 'ls | grep -Eq "a|b"' 'ls |grep --quiet a' 'ls | grep -m 1 a' 'ls | head -n 1' 'ls | grep -i -q a' 'ls | grep -m1 a' 'ls | grep --max-count=1 a' 'ls | grep -e a -q' 'ls | grep -e a --silent'; do
  # Rewritten whole each time (BSD sed's -i takes a suffix, GNU's does not).
  cp "$dir/base.yml" "$wf"
  printf '      run: %s\n' "$line" >> "$wf"
  expect fail "$line in a workflow"
done
cp "$dir/base.yml" "$wf"
for line in 'ls | grep -c a' 'ls | grep -n -e a >/dev/null' 'ls | grep -v a; grep -q a file.txt' 'test "$(ls | grep -c a)" -eq 1'; do
  cp "$dir/base.yml" "$wf"
  printf '      run: %s\n' "$line" >> "$wf"
  expect pass "$line in a workflow"
done
cp "$dir/base.yml" "$wf"
printf '#!/bin/sh\nset -eu\nls | grep -q a\n' > "$dir/scripts/plain.sh"
expect pass "a script without pipefail"
printf '#!/bin/bash\nset -euo pipefail\nls | grep -q a\n' > "$dir/deploy/smoke.sh"
expect fail "a script with pipefail"
rm "$dir/deploy/smoke.sh"
# The failure itself: a writer with more than a pipe holds after the match fails under pipefail.
if bash -c 'set -o pipefail; { echo match; head -c 1000000 /dev/zero | tr "\0" x; echo; } | grep -q match'; then
  echo "pipe-check.test: expected a long writer into grep -q to fail under pipefail" >&2; exit 1
fi
bash -c 'set -o pipefail; { echo match; head -c 1000000 /dev/zero | tr "\0" x; echo; } | grep match >/dev/null'
