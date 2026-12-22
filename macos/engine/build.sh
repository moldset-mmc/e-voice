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
# Restore the same manifest-pinned bytes from the previously published UI21 ZIP.
python3 "$src/../../tools/restore_int4_model.py" "$model"

python3 "$src/tokens.py" "$model"
[[ $(digest "$model/e2e.txt") == f8f16cee20dd8eddad0d393104bb5d063e7fa849c594409281f1edf2062d71e7 ]] || {
    echo "Token extraction failed validation" >&2; exit 1
}
# Paths and hashes are independent of the build host.
(cd "$model" && shasum -a 256 *.txt rnnt* > SHA256SUMS && shasum -a 256 -c SHA256SUMS)
