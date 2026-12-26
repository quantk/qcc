#!/usr/bin/env bash
# The checks every stage must pass. Run inside `nix develop`.
set -euo pipefail
cd "$(dirname "$0")/.."

# macOS and Windows checkouts are case-insensitive: two tracked paths that differ only
# in case collapse into one file there and break the build. Directories count too.
case_collisions=$(git ls-files | awk -F/ '{ p = $1; print p; for (i = 2; i <= NF; i++) { p = p "/" $i; print p } }' |
  sort -u | sort -f | uniq -Di)
if [ -n "$case_collisions" ]; then
  echo "error: tracked paths that differ only in case (one file on macOS/Windows):" >&2
  echo "$case_collisions" >&2
  exit 1
fi

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
