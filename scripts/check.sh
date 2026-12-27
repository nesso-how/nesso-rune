#!/usr/bin/env bash
# Runs every check; CI runs this same script. Needs cargo-deny (`brew install cargo-deny`).
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny --log-level error --locked check
# The core has a stricter deny.toml of its own.
cargo deny --log-level error --locked --manifest-path crates/core/Cargo.toml check bans

# Rune's limits: split a file past 800 lines when it holds more than one thing; 1,500 is the cap.
git ls-files --cached --others --exclude-standard -- '*.rs' | while IFS= read -r file; do
  if [ -f "$file" ]; then echo "$(wc -l <"$file") $file"; fi
done | awk '
  $1 > 1500 { print "error: " $2 " has " $1 " lines (limit 1500)"; failed = 1; next }
  $1 > 800 { print "warning: " $2 " has " $1 " lines (aim for 800)" }
  END { exit failed }
'

# The line-growth check needs the last simplification commit in local history.
last=$(git log -1 --format=%H --grep='^refactor: simplify the repo')
if [ -n "$last" ]; then
  git diff --numstat "$last" -- '*.rs' | awk '
    { grown += $1 - $2 }
    END { if (grown >= 4000) print "warning: " grown " more lines of Rust since the repo was last simplified; see Workflow in AGENTS.md" }
  '
fi

echo "All checks passed."
