#!/usr/bin/env bash
# Writes the signed manifest where Nesso on Windows and Linux looks for a new version, in the current
# folder. Needs NESSO_UPDATE_SEED and Rune's `rune-update-sign`.
# Usage: sign-update.sh <version> <target> <archive> <manifest>
set -euo pipefail

version=$1 target=$2 archive=$3 manifest=$4
pin() { sed -n "s/^const $1: &str = \"\(.*\)\";.*/\1/p" "$(dirname "$0")/../../crates/app/src/updates/signed.rs"; }
primary=$(pin PRIMARY)
spare=$(pin SPARE)
# PKCS#8 prefix for a 32-byte Ed25519 seed; only the public key leaves OpenSSL.
public=$(
  { printf '\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'
    printf '%s' "$NESSO_UPDATE_SEED" | tr -d '[:space:]' | base64 -d; } |
    openssl pkey -inform DER -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d '[:space:]'
)
if [[ $public != "$primary" || ! $spare =~ ^[0-9a-f]{64}$ || $spare == "$primary" || $spare =~ ^0+$ ]]; then
  echo '::error::PRIMARY must match the signing seed, and SPARE must be a distinct Ed25519 public key.'
  exit 1
fi
[[ $version =~ ^([0-9]{1,6})\.([0-9]{1,6})\.([0-9]{1,6})$ ]]
sequence=$(( 10#${BASH_REMATCH[1]} * 1000000000000 + 10#${BASH_REMATCH[2]} * 1000000 + 10#${BASH_REMATCH[3]} ))
rune-update-sign manifest --app nesso-next --artifact desktop --channel stable \
  --version "$version" --sequence "$sequence" --key-env NESSO_UPDATE_SEED \
  --target "$target=$archive@https://github.com/$GITHUB_REPOSITORY/releases/download/v$version/$archive" \
  --out "$manifest"
