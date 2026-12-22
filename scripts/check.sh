#!/usr/bin/env bash
# Runs every check; CI runs this same script. Needs cargo-deny (`brew install cargo-deny`).
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --check
# CI doesn't build the spike, which was made for macOS and is the only crate so far.
if [ -z "${CI:-}" ]; then
  cargo clippy --all-targets --locked -- -D warnings
  cargo test --locked
fi
cargo deny --log-level error --locked check

# Rune's limits: split a file past 800 lines when it holds more than one thing; 1,500 is the cap.
git ls-files --cached --others --exclude-standard -- '*.rs' | while IFS= read -r file; do
  if [ -f "$file" ]; then echo "$(wc -l <"$file") $file"; fi
done | awk '
  $1 > 1500 { print "error: " $2 " has " $1 " lines (limit 1500)"; failed = 1; next }
  $1 > 800 { print "warning: " $2 " has " $1 " lines (aim for 800)" }
  END { exit failed }
'

echo "All checks passed."
