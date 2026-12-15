#!/usr/bin/env python3
"""Offline Linux package checks. Python 3.9+, standard library only.

    python3 tests/regression.py /path/to/evoice /path/to/fixtures /path/to/results.json

Speech samples: Conneau et al., Google FLEURS test split, CC BY 4.0,
https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd
https://creativecommons.org/licenses/by/4.0/
PCM16 conversion and two concatenations with 1.2 s pauses. Reference digests
freeze the normalized results from the macOS UI21 model on these recordings.
This checks reproducibility on three voices, not overall recognition accuracy.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import struct
import subprocess
import tempfile
import unicodedata
import wave


CODES = "ru en kk ky uz be fr es ba ka hy ro tk az tg de it nl pl pt tt".split()
WAV = {
    "en": "5fda1c914915f9fcd856b11739eb88570deb747c0a492c841255f13383d00e82",
    "ro": "ec64d74144ee93358fd331bf142ff49e4d4dc8fad80772d01794df7b00cf88e3",
    "ru": "2b93f96a8bc3dcb756a614bb0ec0dc5dea66cbdc26383d65af966eaf668ae466",
    "ru-en-ro": "b4dde014a6342f6c1544c81bf7214e8fd062a45525642dda5fe1e63370f2bddb",
    "ro-en-ru": "bfa2035772f022968826cc017deedf3140d553aefaf76ca974dae786b41567b2",
    "silence": "643f8a8dc8bd9c19225afffad2becfec5426180b3749cb208abdf1a6c8354efc",
}
WORDS = {
    "en": "8c2fd1cead133c398bd57a0ebc4ab6c8af047cd4994abbdd4e0f0e0016efc87b",
    "ro": "54e37a8d844050c16e0154b1e20c1fc43331abdc83e94a95457490f4630dc39f",
    "ru": "5fe0a57ea4e0d743308bcf875dc3a607db3505847594fa1ed7968f3115bdbf1c",
    "ru-en-ro": "08f1841f8f0a9658849cf02f70c6aac64288e000cbb911a823566b710c04b5ea",
    "ro-en-ru": "320919b9a3a4be2c7278665c7bb1ec18111e4765245485bcd8fbdac3525b85cd",
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def normalized(text):
    s = unicodedata.normalize("NFC", text).casefold().replace("ё", "е")
    return " ".join(re.findall(r"[^\W_]+", s)).encode("utf-8")


def write_wav(path, data, channels=1, rate=16000, width=2):
    with wave.open(str(path), "wb") as out:
        out.setparams((channels, width, rate, 0, "NONE", "not compressed"))
        out.writeframes(data)
    return path


def regression(exe, fixtures, work, report):
    # Use a fresh cwd and remove developer loader overrides so a broken package
    # cannot accidentally use an SDK from an unrelated build directory.
    env = os.environ.copy()
    for key in ("LD_LIBRARY_PATH", "LD_PRELOAD", "DISPLAY", "WAYLAND_DISPLAY"):
        env.pop(key, None)
    env.update(HOME=str(work), XDG_CONFIG_HOME=str(work / "cfg"))
    groups = report["groups"]

    def record(group, case, ok, reason=""):
        g = groups.setdefault(group, {"passed": 0, "total": 0})
        g["total"] += 1
        g["passed"] += int(ok)
        if not ok:
            report["failures"].append({"group": group, "case": case, "reason": reason})

    def test(group, case, args, code, sample=None, exact=None):
        try:
            p = subprocess.run([exe, *args], capture_output=True, cwd=work, env=env,
                               encoding="utf-8", stdin=subprocess.DEVNULL, timeout=180)
        except (subprocess.TimeoutExpired, OSError, UnicodeError) as err:
            record(group, case, False, type(err).__name__)
            return
        ok = p.returncode == code
        if code in (1, 2):
            ok = ok and not p.stdout and bool(p.stderr.strip())
        elif code == 3:
            ok = ok and not p.stdout and not p.stderr
        elif exact is not None:
            ok = ok and p.stdout.splitlines() == exact and not p.stderr
        else:
            ok = (ok and not p.stderr and len(p.stdout.splitlines()) == 1
                  and digest(normalized(p.stdout)) == WORDS[sample])
        if ok:
            record(group, case, True)
        else:
            record(group, case, False, {
                "exit": p.returncode, "expected_exit": code,
                "words_sha256": digest(normalized(p.stdout)), "stderr_bytes": len(p.stderr.encode())
            })

    paths = {key: work / (key + ".wav") for key in WAV}
    for name, expected in WAV.items():
        data = (fixtures / paths[name].name).read_bytes()
        actual = digest(data)
        record("fixtures", name, actual == expected, actual)
        paths[name].write_bytes(data)
    if report["failures"]:
        return  # Never score a different recording against the official fixture.

    test("cli", "version", ["--version"], 0, exact=["E-Voice 2.0.0"])
    test("cli", "languages", ["--languages"], 0, exact=CODES)
    test("cli", "unknown-option", ["--invalid"], 2)
    test("cli", "missing-file-argument", ["--transcribe"], 2)
    test("cli", "invalid-language", ["--transcribe", paths["en"], "xx"], 2)
    test("cli", "extra-argument", ["--transcribe", paths["en"], "en", "ro"], 2)

    for name, path in paths.items():
        for code in ([name, "auto"] if name in CODES else ["auto"]):
            test("baseline", name + "/" + code, ["--transcribe", path, code],
                 3 if name == "silence" else 0, sample=name)
    for code in CODES:
        test("silence", code, ["--transcribe", paths["silence"], code], 3)
    for peak in (33, 64, 128, 256, 512, 2048, 8192):
        samples = bytearray(32000)
        struct.pack_into("<h", samples, 16000, peak)
        click = write_wav(work / "click.wav", samples)
        for code in ("es", "auto"):
            test("impulses", f"{peak}/{code}", ["--transcribe", click, code], 3)

    bad = work / "bad.wav"
    test("wav", "missing", ["--transcribe", bad], 1)
    bad.write_bytes(b"not a WAVE file" * 5)
    test("wav", "non-wav", ["--transcribe", bad], 1)
    bad.write_bytes(paths["en"].read_bytes()[:-2])
    test("wav", "truncated", ["--transcribe", bad], 1)
    for name, options in (("rate", {"rate": 8000}), ("pcm24", {"width": 3}),
                          ("channels", {"channels": 3})):
        test("wav", name, ["--transcribe", write_wav(bad, bytes(960), **options)], 1)
    write_wav(bad, bytes(2 * (16000 * 300 + 1)))
    test("wav", "over-five-minutes", ["--transcribe", bad], 1)

    # An empty left channel must preserve the right microphone's gain.
    # Test both the original, very quiet recording and a +6 dB copy.
    # Its peak is only 113/32768, so doubling never clips.
    with wave.open(str(paths["en"]), "rb") as stream:
        mono = stream.readframes(stream.getnframes())
    stereo = work / "стерео sample.wav"
    samples = bytearray(len(mono) * 2)
    for gain in (1, 2):
        for idx, (value,) in enumerate(struct.iter_unpack("<h", mono)):
            struct.pack_into("<hh", samples, idx * 4, 0, gain * value)
        write_wav(stereo, samples, channels=2)
        test("stereo", f"right-only-x{gain}", ["transcribe", stereo], 0, sample="en")
    # Counterphase signals must cancel when both channels carry audio.
    for idx, (value,) in enumerate(struct.iter_unpack("<h", mono)):
        x = max(-32767, value)
        struct.pack_into("<hh", samples, idx * 4, x, -x)
    write_wav(stereo, samples, channels=2)
    test("stereo", "phase-cancellation", ["--transcribe", stereo, "es"], 3)


def main():
    parser = argparse.ArgumentParser(description="Check a packaged E-Voice Linux executable.")
    parser.add_argument("evoice", type=Path)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    exe = args.evoice.resolve()
    out = args.results.resolve()
    if out == exe or out in [(args.fixtures / (k + ".wav")).resolve() for k in WAV]:
        parser.error("Results path must be separate from executable and fixtures")
    report = {"architecture": platform.machine(), "binary_sha256": None,
              "groups": {}, "failures": []}
    try:
        report["binary_sha256"] = digest(exe.read_bytes())
        with tempfile.TemporaryDirectory(prefix="evoice-check-") as temp:
            regression(exe, args.fixtures, Path(temp), report)
        if report["binary_sha256"] != digest(exe.read_bytes()):
            report["failures"].append({"reason": "executable changed while testing"})
    except (OSError, wave.Error, EOFError) as err:
        report["failures"].append({"reason": str(err)})
    report["total"] = sum(v["total"] for v in report["groups"].values())
    report["passed"] = sum(v["passed"] for v in report["groups"].values())
    report["ok"] = not report["failures"] and report["total"] == 66
    payload = json.dumps(report, ensure_ascii=False, separators=(",", ":"))
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(payload + "\n", encoding="utf-8")
    print(payload)
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
