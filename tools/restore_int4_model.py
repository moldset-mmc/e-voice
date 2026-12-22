#!/usr/bin/env python3
"""Recover the exact pinned INT4 model bytes from a previously verified Mac CI artifact.

No application executable is extracted or run. Each member is SHA-256 verified,
independently of the ZIP digest, before it becomes a build input.
"""
import hashlib
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tempfile
import zipfile

URL = "https://api.github.com/repos/moldset-mmc/e-voice/actions/artifacts/16867455026/zip"
ZIP_SHA = "84c8d968f93c95749bd2020cb3f42d63ffc5103303b8cd90778dd55d5c22803b"
FILES = {
    "GigaAM-LICENSE.txt": "d02ed0afc408cb4ed5eb34b233096ad8c3db8b6751cd9385276a6725dbf92925",
    "rnnt.yaml": "b4af03f662babee46ca331e9ff6a550b5bee77edbae5051c15c90297c7247e5c",
    "rnnt_encoder.onnx": "c728fe438b11138d3efd1b710b630eefcae6efbc948d8ebc0f2716424ce8dd6a",
    "rnnt_advance.onnx": "b3395559eda12c3049efcc76bb994eac8e6acaca300b5d00c7a4b60418c41865",
    "rnnt_e2e_tokenizer.model": "3b049685e51a893350452f31613b47f4bd7640857f53facdf32266de82df3c0a",
    "rnnt_raw_tokenizer.model": "c51fe228b747218891e3facdaeda12957065f4238452c377f38f76d3c2d4c423",
}


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def valid(path, expected):
    return path.is_file() and digest(path) == expected


def restore(archive, dest, pending, work):
    with zipfile.ZipFile(archive) as z:
        for name, expected in pending.items():
            for entry in z.infolist():
                basename = PurePosixPath(entry.filename.replace("\\", "/")).name
                # The license may have a different filename in Windows.
                license_candidate = (
                    name == "GigaAM-LICENSE.txt"
                    and 0 < entry.file_size < 100_000
                    and "license" in basename.lower()
                )
                if entry.is_dir() or not (basename == name or license_candidate):
                    continue
                candidate = work / "member"
                with z.open(entry) as source, candidate.open("wb") as output:
                    shutil.copyfileobj(source, output)
                if digest(candidate) == expected:
                    candidate.chmod(0o644)
                    os.replace(candidate, dest / name)
                    break
            else:
                raise RuntimeError(f"No verified member for {name}")
            print(f"Verified {name}: {expected}", file=sys.stderr)


def main():
    dest = Path(sys.argv[1]).resolve()
    dest.mkdir(parents=True, exist_ok=True)
    pending = {n: h for n, h in FILES.items() if not valid(dest / n, h)}
    if not pending:
        return
    if os.getenv("EV_OFFLINE") == "1":
        raise SystemExit("Offline: missing or invalid pinned model files")
    with tempfile.TemporaryDirectory(prefix="int4-", dir=dest) as directory:
        work = Path(directory)
        artifact = work / "artifact.zip"
        archive = work / "ui21.zip"
        token = os.environ["EVOICE_MODEL_ARTIFACT_TOKEN"]
        subprocess.run(
            ["curl", "-fsSL", "--proto", "=https", "--proto-redir", "=https",
             "--retry", "3", "--connect-timeout", "25", "--max-time", "900",
             "--header", "@-", "-o", str(artifact), URL],
            input=f"Authorization: Bearer {token}\nAccept: application/vnd.github+json\n",
            text=True, check=True,
        )
        if digest(artifact) != ZIP_SHA:
            raise SystemExit("Previously tested CI artifact SHA-256 mismatch")
        with zipfile.ZipFile(artifact) as outer:
            # Actions can preserve a relative ZIP path or store the app members
            # directly. The outer archive is pinned; individual model hashes
            # remain authoritative regardless of its packaging layout.
            nested = [e for e in outer.infolist()
                      if not e.is_dir() and e.filename.lower().endswith(".zip")]
            if len(nested) > 1:
                raise RuntimeError("Ambiguous nested archives in pinned artifact")
            if nested:
                with outer.open(nested[0]) as source, archive.open("wb") as output:
                    shutil.copyfileobj(source, output)
            else:
                archive = artifact
        restore(archive, dest, pending, work)
    for name, expected in FILES.items():
        if not valid(dest / name, expected):
            raise SystemExit(f"Model SHA-256 mismatch: {name}")


if __name__ == "__main__":
    main()
