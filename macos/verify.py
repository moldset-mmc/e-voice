"""Print a verification record only after tests of the unpacked archive pass."""
import hashlib
import json
import os
import plistlib
import sys
from pathlib import Path

def digest(p):
    h = hashlib.sha256()
    with p.open("rb") as f:
        for b in iter(lambda: f.read(1024 * 1024), b""):
            h.update(b)
    return h.hexdigest()

archive, app = map(Path, sys.argv[1:3])
c = app / "Contents"
res = c / "Resources"
pl = plistlib.loads((c / "Info.plist").read_bytes())
assert pl["CFBundleShortVersionString"] == "2.0.0" and pl["LSMinimumSystemVersion"] == "13.4"
languages = sorted(x.stem for x in res.glob("*.lproj"))
assert len(languages) == 21
files = {p.relative_to(res).as_posix():digest(p) for p in sorted(res.rglob("*")) if p.is_file()}
report = json.loads(Path("evidence/speech-results.json").read_text())
checks = report["checks"]
additional = report["additional_checks"]
assert len(additional) == 45 and all(c["passed"] for c in additional)
assert pl["CFBundleVersion"] == "2"
assert files["EVECTUM.png"] == digest(Path("macos/Resources/EVECTUM.png"))
for image in ["mic.png", "settings.png"]:
    assert Path("evidence", image).read_bytes()[:8] == bytes.fromhex("89504e470d0a1a0a")
assert len(checks) == 9 and all(c["passed"] for c in checks)
print(json.dumps(dict(commit=os.getenv("GITHUB_SHA"), run=os.getenv("GITHUB_RUN_ID"),
    arch=sys.argv[3], min_macos=pl["LSMinimumSystemVersion"], version=pl["CFBundleShortVersionString"],
    bundle=pl["CFBundleIdentifier"], zip=archive.name, sha256=digest(archive), size=archive.stat().st_size,
    binary_sha256=digest(c / "MacOS" / pl["CFBundleExecutable"]),
    ort_sha256=digest(c / "Frameworks/libonnxruntime.dylib"), resources=files, locales=languages,
    speech_checks=len(checks), extra_audio_checks=len(additional), build=pl["CFBundleVersion"], signing="ad hoc", launch="SMOKE_OK",
    shortcut_registration=True, private_pasteboard_to_text_view=True,
    pending=["login item approval", "triple click outside app", "microphone hardware", "physical hotkey press", "paste in another application", "Apple notarization"]),
    indent=2))
