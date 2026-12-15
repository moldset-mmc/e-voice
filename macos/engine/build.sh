#!/usr/bin/env bash
# Build the native recognizer. Downloading is confined to build time.
set -euo pipefail
umask 022
src=$(cd "$(dirname "$0")" && pwd)
out=${1:?usage: build.sh /absolute/output-directory}
[[ "$out" == /* && "$out" != "/" ]] || { echo "Expected an absolute build directory" >&2; exit 2; }
mkdir -p "$out"/{lib,model,cache}
work=$(mktemp -d "$out/compile.XXXXXXXX")
trap 'rm -rf "$work"' EXIT

digest() { shasum -a 256 < "$1" | awk '{print $1}'; }
fetch() {
    local url=$1 dst=$2 sha=$3
    if [[ -f "$dst" && $(digest "$dst") == "$sha" ]]; then return; fi
    curl -fsSL --proto '=https' --proto-redir '=https' --retry 4 --retry-all-errors \
        --connect-timeout 20 --max-time 600 -o "$work/download" "$url"
    if [[ $(digest "$work/download") != "$sha" ]]; then
        echo "Incorrect SHA-256 for $dst" >&2
        exit 1
    fi
    chmod 644 "$work/download"
    mv -f "$work/download" "$dst"
}

# ORT 1.23.2 has native macOS 13.4 builds for both architectures.
version=1.23.2
case "$(uname -s)-$(uname -m)" in
    Darwin-arm64)
        platform=osx-arm64
        sha=b4d513ab2b26f088c66891dbbc1408166708773d7cc4163de7bdca0e9bbb7856 ;;
    Darwin-x86_64)
        platform=osx-x86_64
        sha=d10359e16347b57d9959f7e80a225a5b4a66ed7d7e007274a15cae86836485a6 ;;
    Linux-x86_64)
        # Only for development and speech regression tests.
        platform=linux-x64
        sha=1fa4dcaef22f6f7d5cd81b28c2800414350c10116f5fdd46a2160082551c5f9b ;;
    *) echo "Unsupported build host" >&2; exit 2 ;;
esac
name=onnxruntime-$platform-$version
fetch "https://github.com/microsoft/onnxruntime/releases/download/v$version/$name.tgz" \
    "$out/cache/$name.tgz" "$sha"
tar -xzf "$out/cache/$name.tgz" -C "$work"
ort=$work/$name
model=$out/model
install -m 644 "$ort/LICENSE" "$model/ONNXRuntime-LICENSE.txt"
install -m 644 "$ort/ThirdPartyNotices.txt" "$model/ONNXRuntime-ThirdPartyNotices.txt"

if [[ "$platform" == osx-* ]]; then
    dylib=$out/lib/libonnxruntime.dylib
    install -m 755 "$ort/lib/libonnxruntime.$version.dylib" "$dylib"
    install_name_tool -id '@rpath/libonnxruntime.dylib' "$dylib"
    codesign --force --sign - --timestamp=none "$dylib"
    codesign --verify --strict "$dylib"
    export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-13.4}
else
    install -m 755 "$ort/lib/libonnxruntime.so.$version" "$out/lib/libonnxruntime.so.1"
    ln -sf libonnxruntime.so.1 "$out/lib/libonnxruntime.so"
fi

"${CXX:-c++}" -std=c++17 -Wall -Wextra -O3 -fPIC -isystem "$ort/include" \
    -c "$src/engine.cpp" -o "$work/engine.o"
ar rcs "$work/libengine.a" "$work/engine.o"
mv "$work/libengine.a" "$out/libengine.a"

# Quantized export of ai-sage/GigaAM-Multilingual-v2, MIT.
base=https://huggingface.co/Muhammadaziz3101/GigaAM-Multilingual-v2-ONNX/resolve/53046ad3df59d58e398570ab88890a5bf92c8a2d
fetch "$base/LICENSE" "$model/GigaAM-LICENSE.txt" d02ed0afc408cb4ed5eb34b233096ad8c3db8b6751cd9385276a6725dbf92925
fetch "$base/int4/rnnt.yaml" "$model/rnnt.yaml" b4af03f662babee46ca331e9ff6a550b5bee77edbae5051c15c90297c7247e5c
fetch "$base/int4/rnnt_encoder.onnx" "$model/rnnt_encoder.onnx" c728fe438b11138d3efd1b710b630eefcae6efbc948d8ebc0f2716424ce8dd6a
fetch "$base/int4/rnnt_advance.onnx" "$model/rnnt_advance.onnx" b3395559eda12c3049efcc76bb994eac8e6acaca300b5d00c7a4b60418c41865
fetch "$base/int4/rnnt_e2e_tokenizer.model" "$model/rnnt_e2e_tokenizer.model" 3b049685e51a893350452f31613b47f4bd7640857f53facdf32266de82df3c0a
fetch "$base/int4/rnnt_raw_tokenizer.model" "$model/rnnt_raw_tokenizer.model" c51fe228b747218891e3facdaeda12957065f4238452c377f38f76d3c2d4c423

python3 "$src/tokens.py" "$model"
[[ $(digest "$model/e2e.txt") == f8f16cee20dd8eddad0d393104bb5d063e7fa849c594409281f1edf2062d71e7 ]] || {
    echo "Token extraction failed validation" >&2; exit 1
}
# Paths and hashes are independent of the build host.
(cd "$model" && shasum -a 256 *.txt rnnt* > SHA256SUMS && shasum -a 256 -c SHA256SUMS)
