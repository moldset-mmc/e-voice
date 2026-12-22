#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cache="${EV_CACHE:-$PWD/.cache}"
mkdir -p "$cache/model"
cache=$(realpath "$cache")
case "$(uname -m)" in
 x86_64) machine=x64; sha=1fa4dcaef22f6f7d5cd81b28c2800414350c10116f5fdd46a2160082551c5f9b ;;
 aarch64) machine=aarch64; sha=7c63c73560ed76b1fac6cff8204ffe34fe180e70d6582b5332ec094810241e5c ;;
 *) echo 'Expected Linux x86_64 or aarch64' >&2; exit 1 ;;
esac
test "$(uname -s)" = Linux
work=$(mktemp -d "$cache/download.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
fetch() {
 local src=$1 dest=$2 hash=$3
 if test -f "$dest" && test "$(sha256sum <"$dest" | cut -d' ' -f1)" = "$hash"; then return; fi
 test "${EV_OFFLINE:-0}" != 1 || { echo "Offline dependency missing or invalid $dest" >&2; return 1; }
 curl --retry 3 --max-time 900 --connect-timeout 25 -fsSL --proto '=https' --proto-redir '=https' "$src" -o "$work/file"
 echo "$hash  $work/file" | sha256sum --check --status
 mv "$work/file" "$dest"
}
name=onnxruntime-linux-$machine-1.23.2
fetch "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2/$name.tgz" "$cache/$name.tgz" "$sha"
tar -xzf "$cache/$name.tgz" -C "$work"
mkdir -p "$cache/$name"
cp -a "$work/$name/." "$cache/$name/"
model="$cache/model"
# Restore the same manifest-pinned bytes from the previously published UI21 ZIP.
python3 ../tools/restore_int4_model.py "$model"
python3 engine/tokens.py "$model"
echo "f8f16cee20dd8eddad0d393104bb5d063e7fa849c594409281f1edf2062d71e7  $model/e2e.txt" | sha256sum --check --status
echo "$cache/$name"
