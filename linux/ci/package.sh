#!/usr/bin/env bash
# Build and verify Linux packages without installing or publishing them.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
export LC_ALL=C.UTF-8
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1797328800}"
export EV_CACHE="${EV_CACHE:-$PWD/.cache}"
ORT_ROOT=$(bash ci/deps.sh)
export ORT_ROOT
arch=$(dpkg --print-architecture)
case "$arch" in amd64|arm64) ;; *) exit 2;; esac
mkdir -p dist qa
t=$(mktemp -d "$PWD/target-package.XXXXXX")
trap 'rm -rf "$t"' EXIT
rustc --edition=2021 tests/headless/draw.rs -o "$t/draw"
"$t/draw" qa | tee qa/cairo.log
cargo test --offline --locked 2>&1 | tee qa/test.log
cargo build --offline --locked --release
bin="${CARGO_TARGET_DIR:-target}/release/evoice"
d="$t/deb"; app="$d/opt/evoice-ui21"
mkdir -p "$app/model" "$app/lib" "$d/usr/bin" "$d/DEBIAN" "$d/usr/share/applications" "$d/usr/share/icons/hicolor/256x256/apps" "$d/usr/share/doc/evoice-ui21"
install -m 755 "$bin" "$app/evoice"
install -m 644 "$ORT_ROOT/lib/libonnxruntime.so.1.23.2" "$app/lib/libonnxruntime.so.1"
install -m 644 "$ORT_ROOT/LICENSE" "$app/model/ONNXRuntime-LICENSE.txt"
install -m 644 "$ORT_ROOT/ThirdPartyNotices.txt" "$app/model/ONNXRuntime-ThirdPartyNotices.txt"
install -m 644 assets/NOTICE assets/LICENSE-APACHE-2.0 "$app/model/"
for f in GigaAM-LICENSE.txt e2e.txt rnnt.yaml rnnt_encoder.onnx rnnt_advance.onnx rnnt_e2e_tokenizer.model rnnt_raw_tokenizer.model; do
  install -m644 "$EV_CACHE/model/$f" "$app/model/$f"
done
install -m644 LICENSE README.md assets/evoice.png assets/EVECTUM.png "$app/"
install -m644 LICENSE "$d/usr/share/doc/evoice-ui21/copyright"
install -m644 assets/evoice-ui21.desktop "$d/usr/share/applications/"
install -m644 assets/evoice.png "$d/usr/share/icons/hicolor/256x256/apps/evoice-ui21.png"
ln -s ../../opt/evoice-ui21/evoice "$d/usr/bin/evoice-ui21"
(cd "$app" && sha256sum evoice EVECTUM.png evoice.png LICENSE README.md lib/* model/* > SHA256SUMS)
size=$(du -sk "$d/opt" "$d/usr"|awk '{s+=$1} END{print s}')
cat > "$d/DEBIAN/control" <<CONTROL
Package: evoice-ui21
Version: 2.0.0-1
Section: utils
Priority: optional
Architecture: $arch
Maintainer: E-Voice contributors <noreply@users.noreply.github.com>
Installed-Size: $size
Depends: libc6 (>= 2.39), libstdc++6 (>= 12), libgcc-s1, libcairo2, libgtk-3-0t64 | libgtk-3-0, libx11-6, libxtst6, libxcb1, libxcb-xinput0, pulseaudio-utils
Homepage: https://github.com/moldset-mmc/e-voice
Description: E-Voice offline multilingual dictation for Linux
 Embedded INT4 model and 21 interface languages. X11 supports global
 shortcuts. Use manual paste on Wayland.
CONTROL
id="E-Voice-2.0.0-UI21-linux-$arch"
dpkg-deb -Zgzip -z2 --root-owner-group --build "$d" "dist/$id.deb"
test "$(dpkg-deb -f "dist/$id.deb" Version)" = '2.0.0-1'
test "$(dpkg-deb -f "dist/$id.deb" Architecture)" = "$arch"
tar --numeric-owner --owner=0 --group=0 --sort=name --mtime="@$SOURCE_DATE_EPOCH" -C "$d/opt" -cf - evoice-ui21 | gzip -n -2 > "dist/$id.tar.gz"
(cd dist && sha256sum "$id.deb" "$id.tar.gz" > "$id.sha256" && sha256sum -c "$id.sha256")
mkdir -p "$t/portable package" "$t/deb package"
tar -xzf "dist/$id.tar.gz" -C "$t/portable package"
dpkg-deb -x "dist/$id.deb" "$t/deb package"
a="$t/portable package/evoice-ui21"
b="$t/deb package/opt/evoice-ui21"
test "$(realpath "$t/deb package/usr/bin/evoice-ui21")" = "$b/evoice"
diff -qr "$a" "$b"
for dir in "$a" "$b"; do
  (cd "$dir"; sha256sum -c SHA256SUMS; ./evoice --version; [ "$(./evoice --languages|wc -l)" -eq 21 ])
done
ldd "$a/evoice" > qa/libraries.txt
if grep -q 'not found' qa/libraries.txt; then exit 1; fi
python3 tests/headless/check_capture.py "$a/model" "$ORT_ROOT" > qa/capture-pipe.json
cat qa/capture-pipe.json
python3 tests/regression.py "$a/evoice" "$PWD/fixtures" "$PWD/qa/audio-$arch.json"
python3 tests/regression.py "$b/evoice" "$PWD/fixtures" "$PWD/qa/deb-audio-$arch.json"
cmp "qa/audio-$arch.json" "qa/deb-audio-$arch.json"
if [[ "${EV_GUI_TEST:-0}" == 1 ]]; then
  rm -f qa/GUI-unverified.txt
  xvfb-run -a env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 EVOICE_XVFB_TEST=1 timeout 25 cargo test --locked --offline desktop::native::tests::virtual_display -- --ignored --exact --nocapture 2>&1 | tee qa/x11.log
  grep -q "1 passed" qa/x11.log
  for package in portable deb; do
    exe="$a/evoice"; if [ "$package" = deb ]; then exe="$b/evoice"; fi
    XDG_CONFIG_HOME="$t/gui-$package" GDK_BACKEND=x11 EVOICE_SMOKE_LANG=ru EVOICE_SCREENSHOT="$PWD/qa/$package-$arch.png" xvfb-run -a -s '-screen 0 1440x900x24' timeout 60 "$exe" --ui-smoke >"qa/$package-GUI.log"
    test -s "qa/$package-$arch.png"
    test -s "qa/$package-$arch-mic.png"
  done
else
  echo 'GUI tests not run. Use EV_GUI_TEST=1 with Xvfb before publishing.' | tee qa/GUI-unverified.txt
fi
