#!/usr/bin/env bash
# Fails if a library in the Windows program is missing from licenses/THIRD-PARTY-LICENSES.txt.
# To make that file again (cargo install cargo-about --locked --features cli):
#   cargo about generate --offline --locked -c licenses/about.toml \
#     -m crates/ptmgenerator3/Cargo.toml licenses/about.hbs -o licenses/THIRD-PARTY-LICENSES.txt
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
used=$(cargo tree --locked -p ptmgenerator3 --target x86_64-pc-windows-msvc \
  -e normal,no-proc-macro --prefix none -f '{p}' |
  sed -E 's/ v([^ ]+).*/ \1/' | grep -v '^ptmgenerator3' | sort -u)
listed=$(sed -n 's/^- //p' licenses/THIRD-PARTY-LICENSES.txt | sort -u)
missing=$(comm -23 <(echo "$used") <(echo "$listed"))
if [ -n "$missing" ]; then
  echo "Not in licenses/THIRD-PARTY-LICENSES.txt:" >&2
  echo "$missing" >&2
  exit 1
fi
echo "$(echo "$used" | wc -l) libraries, all with their licence"
