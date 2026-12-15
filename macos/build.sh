#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin ]]
arch=$(uname -m)
[[ "$arch" == arm64 || "$arch" == x86_64 ]]
[[ "$arch" == "${EXPECTED_ARCH:-$arch}" ]]
export MACOSX_DEPLOYMENT_TARGET=13.4
export LC_ALL=en_US.UTF-8
export CARGO_TARGET_DIR="$PWD/.mac-build/cargo"
out="$PWD/.mac-build"
work=$(mktemp -d "${TMPDIR:-/tmp}/evoice.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
app="$work/E-Voice.app"
c="$app/Contents"
res="$c/Resources"
exe="$c/MacOS/EVoice"
mkdir -p "$c/MacOS" "$c/Frameworks" "$res" "$out" dist evidence

plutil -lint macos/Info.plist macos/Resources/*.lproj/InfoPlist.strings
python3 -B macos/test_locales.py -v
cargo test --locked --offline --manifest-path macos/core/Cargo.toml
cargo build --release --locked --offline --manifest-path macos/core/Cargo.toml
swiftc -parse-as-library -whole-module-optimization -swift-version 5 -typecheck -import-objc-header macos/Bridge.h macos/ui/*.swift
bash macos/engine/build.sh "$out/engine"
cp macos/Info.plist "$c/"
cp -R macos/Resources/*.lproj "$res/"
cp macos/Resources/EVECTUM.png "$res/"
cp -R "$out/engine/model" "$res/model"
cp "$out/engine/lib/libonnxruntime.dylib" "$c/Frameworks/"
cp LICENSE "$res/EVoice-LICENSE.txt"
python3 macos/icon.py assets/evoice.ico "$res/EVoice.icns"
swiftc -parse-as-library -whole-module-optimization -target "$arch-apple-macosx13.4" -swift-version 5 -O \
  -import-objc-header macos/Bridge.h macos/ui/*.swift \
  -Xlinker "$CARGO_TARGET_DIR/release/libevoice_core.a" \
  -Xlinker "$out/engine/libengine.a" -L "$out/engine/lib" -lonnxruntime -lc++ \
  -Xlinker -rpath -Xlinker '@executable_path/../Frameworks' \
  -framework AppKit -framework SwiftUI -framework Carbon -framework AVFoundation \
  -framework ServiceManagement -framework CoreMedia -framework ApplicationServices -framework Security -framework SystemConfiguration -o "$exe"
otool -L "$exe" | tee evidence/dependencies.txt
grep -F '@rpath/libonnxruntime.dylib' evidence/dependencies.txt
for obj in "$exe" "$c/Frameworks/libonnxruntime.dylib"; do
  test "$(lipo -archs "$obj")" = "$arch"
  xcrun vtool -show-build "$obj"
  xcrun vtool -show-build "$obj" | grep -E 'minos +13\.4(\.0)?$'
done
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --deep --verbose=2 "$app"
zip="$PWD/dist/E-Voice-Rust-2.0.0-rc2-UI21-$arch.zip"
ditto -c -k --norsrc --keepParent "$app" "$zip"
unzip -tq "$zip"
mkdir "$work/unpacked"
ditto -x -k "$zip" "$work/unpacked"
tested="$work/unpacked/E-Voice.app"
codesign --verify --strict --deep --verbose=2 "$tested"
(cd "$tested/Contents/Resources/model" && shasum -a 256 -c SHA256SUMS)
bin="$tested/Contents/MacOS/EVoice"
"$bin" --smoke-test | tee evidence/launch.txt
grep -F 'SMOKE_OK locales=21' evidence/launch.txt
grep -F 'DESKTOP_OK hotkey=registered pasteboard=private textview=matched' evidence/launch.txt
grep -F 'CONTROLS_OK shortcut=2 lastText=matched floating=ok' evidence/launch.txt
grep -F 'FLOATING_MIC_OK' evidence/launch.txt
"$bin" --preview-screenshot "$PWD/evidence/settings.png" -AppleLanguages '(ru)'
test -s evidence/settings.png && test -s evidence/mic.png || exit 1
sips -g pixelHeight -g pixelWidth evidence/settings.png evidence/mic.png
bash macos/fixtures/check.sh "$bin" "$work/speech"
cp "$work/speech/speech-results.json" evidence/
python3 macos/verify.py "$zip" "$tested" "$arch" | tee "evidence/VERIFICATION-$arch.json"
