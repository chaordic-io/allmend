#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# The licence check's own test (`make licence-check` runs it first): in a scratch repository with
# the minimal files the check reads, a clean tree passes; a source file without the SPDX line, a
# changed LICENSE, a crate, package or bundle with another licence, a holder or a version that disagrees
# each fail; `--fix` adds the line (after a shebang) and the tree passes again.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
check="$here/licence-check.sh"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cd "$dir"
git init -q .
mkdir -p crates/a/src app/src app/src-tauri crates/vault-wasm/js crates/vault-core/fuzz
cp "$here/../LICENSE" LICENSE
printf 'Allmend\nCopyright (C) 2026 Sam Holder\n' > NOTICE
cat > Cargo.toml <<'EOF'
[workspace.package]
license = "AGPL-3.0-or-later"
authors = ["Sam Holder"]
EOF
printf '[package]\nname = "a"\nversion = "1.2.3"\nlicense.workspace = true\n' > crates/a/Cargo.toml
printf '[package]\nname = "f"\nversion = "0.0.0"\nlicense = "AGPL-3.0-or-later"\n' > crates/vault-core/fuzz/Cargo.toml
printf '{ "version": "1.2.3", "license": "AGPL-3.0-or-later", "author": "Sam Holder" }\n' > app/package.json
printf '{ "packages": { "": { "version": "1.2.3", "license": "AGPL-3.0-or-later" } } }\n' > app/package-lock.json
printf '{ "version": "1.2.3", "bundle": { "copyright": "Copyright (C) 2026 Sam Holder", "license": "AGPL-3.0-or-later", "licenseFile": "../../LICENSE" } }\n' > app/src-tauri/tauri.conf.json
printf '{ "license": "AGPL-3.0-or-later" }\n' > crates/vault-wasm/js/package.json
printf '// SPDX-License-Identifier: AGPL-3.0-or-later\n//! A crate.\n' > crates/a/src/lib.rs
printf '/* SPDX-License-Identifier: AGPL-3.0-or-later */\nbody {}\n' > app/src/app.css
printf '#!/bin/sh\n# SPDX-License-Identifier: AGPL-3.0-or-later\necho hi\n' > run.sh
git add -A
expect() { # expect pass|fail <what>
  if sh "$check" . >/dev/null 2>&1; then got=pass; else got=fail; fi
  [ "$got" = "$1" ] || { echo "licence-check.test: expected $1, got $got: $2" >&2; sh "$check" . >&2 || true; exit 1; }
}
swap() { # swap <file> <from> <to>
  sed "s|$2|$3|" "$1" > "$1.tmp" && mv "$1.tmp" "$1"
}
expect pass "a clean tree"

printf 'export const x = 1;\n' > "app/src/new file.ts"
expect fail "an untracked source file (with a space in its name) without the SPDX line"
rm "app/src/new file.ts"
# A name with glob characters is checked as itself, not swapped for a sibling it matches.
printf '// SPDX-License-Identifier: AGPL-3.0-or-later\n' > app/src/a.ts
printf 'export const x = 1;\n' > "app/src/[a].ts"
expect fail "an untracked [a].ts without the SPDX line next to an a.ts with it"
rm app/src/a.ts "app/src/[a].ts"
printf 'export const x = 1;\n' > "app/src/new file.ts"
printf '#!/bin/sh\necho hi\n' > tool.sh
sh "$check" --fix . >/dev/null
expect pass "--fix added the lines"
[ "$(head -n 1 "app/src/new file.ts")" = "// SPDX-License-Identifier: AGPL-3.0-or-later" ] \
  || { echo "licence-check.test: --fix did not put the line first in a .ts file" >&2; exit 1; }
[ "$(sed -n 2p tool.sh)" = "# SPDX-License-Identifier: AGPL-3.0-or-later" ] && [ "$(head -n 1 tool.sh)" = "#!/bin/sh" ] \
  || { echo "licence-check.test: --fix did not keep the shebang first" >&2; exit 1; }
printf '//! Docs.\n// SPDX-License-Identifier: MIT\n' > crates/a/src/other.rs
expect fail "another licence's SPDX line"
rm crates/a/src/other.rs
printf 'x\n' > migrations.sql
expect pass "SQL is not checked"

echo " " >> LICENSE
expect fail "a LICENSE that is not the GNU text"
cp "$here/../LICENSE" LICENSE
expect pass "LICENSE restored"

swap crates/a/Cargo.toml 'license.workspace = true' 'license = "MIT"'
expect fail "a crate with another licence"
swap crates/a/Cargo.toml 'license = "MIT"' 'license.workspace = true'
swap app/package.json '"license": "AGPL-3.0-or-later"' '"license": "UNLICENSED"'
expect fail "app/package.json with another licence"
swap app/package.json '"license": "UNLICENSED"' '"license": "AGPL-3.0-or-later"'
swap app/package-lock.json '"license": "AGPL-3.0-or-later"' '"license": "UNLICENSED"'
expect fail "the lockfile's root package with another licence"
swap app/package-lock.json '"license": "UNLICENSED"' '"license": "AGPL-3.0-or-later"'
swap app/src-tauri/tauri.conf.json '"license": "AGPL-3.0-or-later"' '"license": "MIT"'
expect fail "tauri.conf.json's bundle.license with another licence"
swap app/src-tauri/tauri.conf.json '"license": "MIT"' '"license": "AGPL-3.0-or-later"'
swap app/src-tauri/tauri.conf.json '"licenseFile": "../../LICENSE"' '"licenseFile": "OTHER"'
expect fail "tauri.conf.json's bundle.licenseFile not the LICENSE"
swap app/src-tauri/tauri.conf.json '"licenseFile": "OTHER"' '"licenseFile": "../../LICENSE"'
expect pass "licences restored"

swap NOTICE 'Sam Holder' 'Example Ltd'
expect fail "NOTICE names another holder than Cargo.toml"
swap Cargo.toml 'Sam Holder' 'Example Ltd'
swap app/package.json 'Sam Holder' 'Example Ltd'
swap app/src-tauri/tauri.conf.json 'Sam Holder' 'Example Ltd'
expect pass "the holder changed in all four places"

swap crates/a/Cargo.toml '1.2.3' '1.2.4'
expect fail "a crate with another version"
swap crates/a/Cargo.toml '1.2.4' '1.2.3'
swap app/package-lock.json '1.2.3' '1.2.4'
expect fail "the lockfile with another version"
swap app/package-lock.json '1.2.4' '1.2.3'
expect pass "versions restored"
echo "licence-check.test: ok"
