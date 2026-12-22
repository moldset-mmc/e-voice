#!/usr/bin/env python3
"""Run the packaged E-Voice --transcribe CLI on a human-speech corpus.

Python >=3.9, stdlib only. Arguments: executable manifest.jsonl results.json.
Optional --package original.zip|deb|tar.gz records the original file digest.
Manifest lines: {"lang":"ro","wav":"ro.wav","sha256":"<64 hex>",
"text":"<reference>","source":"<source and ID>","license":"<terms>","human":true}.
The corpus curator must verify human provenance, recording rights and references.
Manual and automatic decoding are evaluated separately. Passing these samples
does not establish overall accuracy, live microphone or desktop behavior.
"""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import unicodedata
import wave

LANGS = "ru en kk ky uz be fr es ba ka hy ro tk az tg de it nl pl pt tt".split()
MODES = ("manual", "auto")


def digest(file):
    sha = hashlib.sha256()
    with file.open("rb") as stream:
        for buf in iter(lambda: stream.read(1 << 20), b""):
            sha.update(buf)
    return sha.hexdigest()


def words(text):
    # Same normalization as macos/fixtures/check.py at c4df852.
    return re.findall(r"[^\W_]+", unicodedata.normalize("NFC", text).casefold().replace("ё", "е"))


def distance(ref, hyp):
    prev = list(range(len(hyp) + 1))
    for i, item in enumerate(ref, 1):
        row = [i]
        for j, other in enumerate(hyp, 1):
            row.append(min(row[-1]+1, prev[j]+1, prev[j-1]+(item != other)))
        prev = row
    return prev[-1]


def inspect_clip(row, folder, seen):
    required = ("lang", "wav", "text", "sha256", "source", "license")
    if not isinstance(row, dict) or not all(isinstance(row.get(k), str) and row[k].strip() for k in required):
        raise ValueError("missing clip metadata")
    if row.get("human") is not True or row["lang"] not in LANGS or not words(row["text"]):
        raise ValueError("missing human provenance, unsupported language or empty reference")
    path = (folder / row["wav"]).resolve()
    if Path(row["wav"]).is_absolute() or folder not in path.parents or not path.is_file():
        raise ValueError("invalid clip path")
    if path.stat().st_size > 20_000_000 or digest(path) != row["sha256"].lower():
        raise ValueError("invalid size or checksum")
    with wave.open(str(path), "rb") as wav:
        frames, channels = wav.getnframes(), wav.getnchannels()
        if (wav.getframerate() != 16000 or wav.getsampwidth() != 2 or channels not in (1, 2)
                or not 1 <= frames <= 300 * 16000 or wav.getcomptype() != "NONE"):
            raise ValueError("expected 16 kHz mono/stereo PCM16 within five minutes")
        pcm = wav.readframes(frames)
        if len(pcm) != frames * channels * 2 or not any(pcm):
            raise ValueError("truncated or empty audio")
    key = hashlib.sha256(pcm).digest()
    if key in seen:
        raise ValueError("duplicate recording")
    seen.add(key)
    return path


def check(exe, path, row, mode, work, env):
    lang = row["lang"] if mode == "manual" else "auto"
    ref = words(row["text"])
    result = {"lang":row["lang"], "mode":mode, "wav":row["wav"], "sha256":row["sha256"],
              "source":row["source"], "license":row["license"], "words":len(ref), "passed":False}
    try:
        cmd = [str(exe), "--transcribe", str(path), lang]
        if exe.suffix.lower()==".exe":
            cmd=[str(exe),"transcribe",str(path),str(exe.parent/"models"/"gigaam-multilingual-v2-int4"),lang]
        p = subprocess.run(cmd, cwd=work, env=env,
                           capture_output=True, stdin=subprocess.DEVNULL, timeout=180, encoding="utf-8")
        hyp = words(p.stdout)
        edits = distance(ref, hyp)
        result.update(exit_code=p.returncode, edits=edits, wer=edits/len(ref), reference=row["text"], transcript=p.stdout.strip(),
                      transcript_sha256=hashlib.sha256(" ".join(hyp).encode()).hexdigest(),
                      stderr_bytes=len(p.stderr.encode()),
                      passed=p.returncode == 0 and len(p.stdout.splitlines()) == 1 and
                      bool(hyp) and 5 * edits <= len(ref))
    except (subprocess.TimeoutExpired, OSError, UnicodeError) as error:
        result.update(error=type(error).__name__)
    return result


def verify(exe, manifest, package=None):
    report = {"system":platform.system(), "arch":platform.machine(), "binary_sha256":digest(exe),
              "manifest_sha256":digest(manifest), "max_wer_per_clip":0.20, "checks":[],
              "input_errors":[], "languages":{}, "passed":False}
    if package:
        report.update(package=package.name, package_sha256=digest(package))
    seen = set()
    env = os.environ.copy()
    for k in ("LD_LIBRARY_PATH","LD_PRELOAD","DISPLAY","WAYLAND_DISPLAY",
              "DYLD_LIBRARY_PATH","DYLD_INSERT_LIBRARIES","DYLD_FRAMEWORK_PATH"):
        env.pop(k, None)
    with tempfile.TemporaryDirectory(prefix="speech21-") as work:
        env.update(HOME=work, XDG_CONFIG_HOME=str(Path(work) / "cfg"))
        lines = manifest.read_text(encoding="utf-8").splitlines()
        if report["manifest_sha256"]!="0e9efc5ad352fee191e22488c94f936d36978865a6b7ee36c8819ba84f01b783":
            raise ValueError("Use the fixed UI21 test sample")
        lines.sort(key=lambda line: json.loads(line)["wav"].split("-")[-1])
        for i, line in enumerate(lines, 1):
            try:
                row = json.loads(line)
                path = inspect_clip(row, manifest.parent, seen)
            except (ValueError, TypeError, OSError, EOFError, wave.Error, RuntimeError) as error:
                report["input_errors"].append({"line":i, "reason":str(error)})
                continue
            for mode in MODES:
                out = check(exe, path, row, mode, work, env)
                report["checks"].append(out)
                print("PASS" if out["passed"] else "FAIL", row["wav"], mode,
                      out.get("edits", "-"), "/", out["words"], "word edits", flush=True)
            if digest(path) != row["sha256"].lower():
                report["input_errors"].append({"line":i, "reason":"clip changed during test"})
    for key, file in (("binary", exe), ("manifest", manifest), ("package", package)):
        if file and digest(file) != report[key+"_sha256"]:
            report["input_errors"].append({"reason":key+" changed during test"})
    counts = Counter(c["lang"] for c in report["checks"] if c["mode"] == "manual")
    for lang in LANGS:
        checks = [r for r in report["checks"] if r["lang"] == lang]
        report["languages"][lang] = {"recordings":counts[lang], **{
            mode: ("missing" if not counts[lang] else "pass" if all(
                item["passed"] for item in checks if item["mode"] == mode) else "fail")
            for mode in MODES}}
    report["passed"] = not report["input_errors"] and counts == Counter({k:3 for k in LANGS}) and all(
        c["passed"] for c in report["checks"])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("executable", "manifest", "results"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--package", type=Path)
    args = parser.parse_args()
    if args.results.exists() or args.results.is_symlink():
        parser.error("output already exists, supply a new path")
    report = verify(args.executable.resolve(), args.manifest.resolve(),
                    args.package.resolve() if args.package else None)
    with args.results.open("x", encoding="utf-8") as stream:
        json.dump(report, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    for mode in MODES:
        print(mode, dict(Counter(entry[mode] for entry in report["languages"].values())))
    print("invalid inputs:", len(report["input_errors"]))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
