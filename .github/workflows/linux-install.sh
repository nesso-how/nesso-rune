#!/usr/bin/env bash
# Installs Nesso with the script people use, updates it from its window, and removes it, all in a home
# made for this. Needs Xvfb, jq, python3, zstd, and Rune's `rune` and `rune-update-sign`.
set -euo pipefail

scratch=$(mktemp -d)
manifest=crates/app/Cargo.toml
cp -p "$manifest" Cargo.lock "$scratch"
screen=

clean_up() {
  code=$?
  if ((code)); then tail -n 40 "$scratch"/*.log >&2 || true; fi
  cp -p "$scratch/Cargo.toml" "$manifest"
  cp -p "$scratch/Cargo.lock" Cargo.lock
  # Only what runs from this folder: the window of v2 was opened by v1, and isn't a child of ours.
  pkill -f "$scratch/" || true
  if [[ $screen ]]; then kill "$screen"; fi
  rm -rf "$scratch"
}
trap clean_up EXIT

fail() {
  echo "error: $1" >&2
  exit 1
}
wait_for() {
  why=$1
  shift
  for _ in {1..150}; do
    if "$@" 2>/dev/null; then return; fi
    sleep 0.2
  done
  fail "timed out: $why"
}
inspect() { rune inspect --socket "$RUNE_INSPECT_SOCKET" "$@"; }
wait_text() { inspect wait --text "$1" --timeout 30 >/dev/null; }
click() {
  label=$1
  shift
  at=$(inspect tree | jq -ce --arg label "$label" 'first(.tree.elements[]
    | select((.inert | not) and .label == $label and (.role == "button" or .role == "listitem"))
    | { type: "click", x: (.rect[0] + .rect[2] / 2), y: (.rect[1] + .rect[3] / 2) })') ||
    fail "no button '$label' in the window"
  inspect input --stdin "$@" <<<"$at" >/dev/null
}
key() { rune-update-sign keygen --out "$scratch/$1.seed" | sed -n 's/^public_key_hex: //p'; }
sign() {
  rune-update-sign manifest --app nesso-next --artifact desktop --channel stable --version "$v2" --sequence 2 \
    --target "linux-x64-zst=$scratch/v2/nesso-linux-x86_64.tar.zst@$url/nesso-linux-x86_64.tar.zst" \
    --key-file "$scratch/$1.seed" --out "$scratch/v2/latest-linux.json"
}
run_note() { "$1" run --as smoke <<<"$2"; }
is_v2() { [[ -S $NESSO_DATA/nesso.sock ]] && cmp -s "$program" "$scratch/v2/bin/nesso-next"; }
is_v1_closed() { ! kill -0 "$window"; }
is_v2_closed() { ! pgrep -f "^$program"; }

v1=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$manifest")
v2=$((${v1%%.*} + 1)).0.0
cargo build --locked -p nesso-app
.github/workflows/linux-pack.sh target/debug/nesso "$scratch/v1"
sed -i "s/^version = \"$v1\"$/version = \"$v2\"/" "$manifest"
cargo build --offline -p nesso-app
.github/workflows/linux-pack.sh target/debug/nesso "$scratch/v2"
tar -xzf "$scratch/v2/nesso-linux-x86_64.tar.gz" -C "$scratch/v2"

url=http://127.0.0.1:18902
NESSO_TEST_UPDATE_KEYS=$(key primary),$(key spare)
key other >/dev/null
sign other
python3 -m http.server 18902 --bind 127.0.0.1 --directory "$scratch/v2" >"$scratch/feed.log" 2>&1 &
exec {number}<> <(:)
Xvfb -displayfd "$number" -screen 0 1280x900x24 >"$scratch/screen.log" 2>&1 &
screen=$!
read -r -t 20 display <&"$number"

# In place of GitHub. Any address but that of the releases fails, since only files are left.
mkdir "$scratch/bin"
cat >"$scratch/bin/curl" <<END
#!/bin/sh
for arg; do
  shift
  case \$arg in
  =https) arg==file ;;
  https://github.com/nesso-how/nesso-rune/releases/latest/download/*) arg=file://$scratch/v1/\${arg##*/} ;;
  esac
  set -- "\$@" "\$arg"
done
exec $(command -v curl) "\$@"
END
chmod +x "$scratch/bin/curl"

for name in ${!XDG_@} WAYLAND_DISPLAY; do unset "$name"; done
export DISPLAY=:$display HOME=$scratch/home NESSO_LANGUAGE=en NESSO_TEST_UPDATE_KEYS
export NESSO_DATA=$HOME/.local/share/nesso-rune RUNE_INSPECT_SOCKET=$scratch/inspect.sock
export PATH=$scratch/bin:$PATH
program=$HOME/.local/lib/nesso-next/bin/nesso-next
nesso=$HOME/.local/bin/nesso
mkdir -p "$NESSO_DATA"
echo 'keep me' >"$NESSO_DATA/unrelated.txt"
echo '{"agents":{"smoke":"edit"},"updates":false}' >"$NESSO_DATA/settings.json"

for size in 900 1600 $(($(wc -c <scripts/install.sh) - 2)); do
  head -c "$size" scripts/install.sh | sh >"$scratch/cut.log" 2>&1 || true
  [[ ! -e $HOME/.local/lib ]] || fail "a script cut after $size bytes did something"
done
sh <scripts/install.sh
[[ $("$nesso" --version) == "nesso-next $v1 (stable)" ]] || fail 'the nesso command is not v1'
grep -qxF "Exec=$program %U" "$HOME/.local/share/applications/dev.nesso.next.desktop"
cmp crates/app/icon.png "$HOME/.local/share/icons/hicolor/256x256/apps/nesso-next.png"
if NESSO_DATA=$HOME/.local/lib/nesso-next/notes sh <scripts/install.sh 2>/dev/null; then
  fail 'installed over the folder of the notes'
fi
echo 'The script installed the program, its entry in the menu, and the nesso command.'

"$nesso" >"$scratch/window.log" 2>&1 &
window=$!
wait_for 'the window' test -S "$NESSO_DATA/nesso.sock"
run_note "$nesso" 'import nesso from "nesso"; nesso.run("concept.create", {name:"Linux smoke",note:"Survives an update"});' >/dev/null
note='import nesso from "nesso"; nesso.list("concept")[0].fields.note;'
inspect wait --key settings --timeout 10 >/dev/null
click Settings
click Agents
wait_text 'Installed in'
click 'The nesso command in the terminal: Remove'
wait_text 'Agents need it to find Nesso'
[[ ! -L $nesso ]] || fail 'the settings left the nesso command'
click 'The nesso command in the terminal: Install'
wait_text 'Installed in'
"$nesso" help >/dev/null
echo 'The settings removed the nesso command and put it back.'

click About
click 'Check now'
wait_text Ed25519
[[ $("$nesso" --version) == *" $v1 "* ]] || fail 'the wrongly signed update replaced Nesso'
echo 'The update signed with another key was refused.'
sign primary
# The server says when a file changed only to the second.
touch -d '+2 seconds' "$scratch/v2/latest-linux.json"
click 'Check now'
wait_text "Nesso $v2 is ready"
click Restart --no-await-frame
wait_for 'v1 to close' is_v1_closed
wait_for 'v2 to open' is_v2
[[ $(run_note "$nesso" "$note") == '"Survives an update"' ]] || fail 'the note is not in v2'
jq -e '.last_sequence.last_sequence == 2' "$HOME/.cache/nesso-next/updates/updater-store.json" >/dev/null
echo "The signed update replaced $v1 with $v2, reopened the window, and kept the note."

pkill -f "^$program"
wait_for 'v2 to close' is_v2_closed
if "$nesso" --uninstall-linux --help 2>/dev/null; then fail 'asking for help removed Nesso'; fi
"$nesso" --uninstall-linux
# Rune never removes the empty file it locks during an update.
left=$(find "$HOME" -iname '*nesso*' ! -path "$NESSO_DATA*" ! -name .nesso-next.install.lock)
[[ -z $left ]] || fail "removing Nesso left $left"
[[ $(run_note "$scratch/v2/bin/nesso-next" "$note") == '"Survives an update"' &&
  $(<"$NESSO_DATA/unrelated.txt") == 'keep me' ]] || fail 'removing Nesso changed the notes'
echo 'Nesso was removed. The note and an unrelated file stayed.'
