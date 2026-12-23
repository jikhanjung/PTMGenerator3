#!/usr/bin/env bash
# Prints the CHANGELOG.md section of VERSION; fails if it is missing or empty.
set -euo pipefail
notes=$(awk -v heading="## [$1]" '
  index($0, heading) == 1 { found = 1; next }
  found && /^## \[/ { exit }
  found { print }
' "$(dirname "$0")/../CHANGELOG.md")
[ -n "${notes//[[:space:]]/}" ] || { echo "no release notes for $1 in CHANGELOG.md" >&2; exit 1; }
echo "$notes"
