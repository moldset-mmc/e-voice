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
base=https://huggingface.co/Muhammadaziz3101/GigaAM-Multilingual-v2-ONNX/resolve/53046ad3df59d58e398570ab88890a5bf92c8a2d
model="$cache/model"
fetch "$base/LICENSE" "$model/GigaAM-LICENSE.txt" d02ed0afc408cb4ed5eb34b233096ad8c3db8b6751cd9385276a6725dbf92925
fetch "$base/int4/rnnt.yaml" "$model/rnnt.yaml" b4af03f662babee46ca331e9ff6a550b5bee77edbae5051c15c90297c7247e5c
fetch "$base/int4/rnnt_encoder.onnx" "$model/rnnt_encoder.onnx" c728fe438b11138d3efd1b710b630eefcae6efbc948d8ebc0f2716424ce8dd6a
fetch "$base/int4/rnnt_advance.onnx" "$model/rnnt_advance.onnx" b3395559eda12c3049efcc76bb994eac8e6acaca300b5d00c7a4b60418c41865
fetch "$base/int4/rnnt_e2e_tokenizer.model" "$model/rnnt_e2e_tokenizer.model" 3b049685e51a893350452f31613b47f4bd7640857f53facdf32266de82df3c0a
fetch "$base/int4/rnnt_raw_tokenizer.model" "$model/rnnt_raw_tokenizer.model" c51fe228b747218891e3facdaeda12957065f4238452c377f38f76d3c2d4c423
python3 engine/tokens.py "$model"
echo "f8f16cee20dd8eddad0d393104bb5d063e7fa849c594409281f1edf2062d71e7  $model/e2e.txt" | sha256sum --check --status
echo "$cache/$name"
