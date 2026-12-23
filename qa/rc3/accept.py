#!/usr/bin/env python3
"""Strict speech QA on fresh local archives. No application download, install or release."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "qa/speech21"))
import package as rc2
import verify_speech21 as qa

PARENT = "da79f621ecc5546e84092bebcd11c685a24cdaf3"
LOCKS = {
    "linux/src/core.rs": "43639861e71994cecfc9985e3a76ec668fff5f99bea9a7df652988f8f6896c00",
    "linux/src/uzbek.rs": "6d68515e9efbae32572788c2e24d14a796a85d1ff86a15c27766e3fd3c19770f",
    "macos/core/src/lib.rs": "e020743e595a9efa43a2039d4f1a9a5c5c3c965bb33d32c1eb0503621fc94c54",
    "qa/speech21/reproduce.py": "d8c21f3e18e982d09658a1e891090c471f17b3d6bf94cf88ae3fc1e9a0750525",
    "qa/speech21/verify_speech21.py": "02a9013dec1762c4a2d54f57b7032d7d8c2d27a7727f775b791498c6f39556b8",
}
CHANGED = {'.github/workflows/qa-rc3-ui21.yml', 'qa/rc3/accept.py', 'linux/src/ui/draw.rs', 'linux/src/ui/palette.rs', 'linux/tests/headless/draw.rs', 'macos/ui/FloatingMic.swift', 'src/float.rs'}
PLAN = {
    "mac-arm64": ("mac-arm64",),
    "mac-x86_64": ("mac-x86_64",),
    "linux-amd64": ("linux-amd64-deb", "linux-amd64-tar"),
    "linux-arm64": ("linux-arm64-deb", "linux-arm64-tar"),
}
ROW_FIELDS = ("lang", "mode", "wav", "sha256", "words", "passed", "exit_code",
              "edits", "wer", "transcript_sha256", "stderr_bytes")


def preflight():
    rc2.require(subprocess.check_output(["git", "rev-parse", "HEAD^"], cwd=ROOT, text=True).strip() == PARENT, "Unexpected parent")
    changed = subprocess.check_output(
        ["git", "diff", "--name-only", "--no-renames", "HEAD^", "HEAD"],
        cwd=ROOT, text=True).splitlines()
    rc2.require(set(changed) == CHANGED, "Unexpected change set")
    for name, expected in LOCKS.items():
        rc2.require(qa.digest(ROOT / name) == expected, "Source mismatch: " + name)


def unpack(spec, package, dest):
    """Inspect the actual just-built archive. Never execute a build-tree binary."""
    def run(*args, cwd=dest):
        subprocess.run(args, cwd=cwd, check=True, stdout=subprocess.DEVNULL)

    if spec["platform"] == "Darwin":
        run("ditto", "-x", "-k", package, dest)
        app = dest / "E-Voice.app"
        exe = app / "Contents/MacOS/EVoice"
        model = app / "Contents/Resources/model"
        run("codesign", "--verify", "--strict", "--deep", app)
        arch = subprocess.check_output(["lipo", "-archs", exe], text=True).strip()
        rc2.require(arch == spec["machine"], "Mach-O architecture mismatch")
        run("shasum", "-a", "256", "-c", "SHA256SUMS", cwd=model)
    else:
        if package.suffix == ".deb":
            run("dpkg-deb", "-x", package, dest)
            app = dest / "opt/evoice-ui21"
        else:
            run("tar", "-xzf", package, "-C", dest)
            app = dest / "evoice-ui21"
        run("sha256sum", "-c", "SHA256SUMS", cwd=app)
        exe = app / "evoice"
        model = app / "model"
        with exe.open("rb") as stream:
            head = stream.read(20)
        machine = {"x86_64": 62, "aarch64": 183}[spec["machine"]]
        rc2.require(head[:6] == b"\x7fELF\x02\x01" and int.from_bytes(head[18:20], "little")
                    == machine, "ELF architecture mismatch")
    rc2.require(exe.is_file() and os.access(exe, os.X_OK), "Executable missing")
    rc2.require(qa.digest(model / "rnnt_encoder.onnx") == rc2.ENCODER and
                qa.digest(model / "rnnt_advance.onnx") == rc2.DECODER, "Model mismatch")
    return exe


def measurements(raw):
    result = {k: raw[k] for k in ("binary_sha256", "package_sha256", "manifest_sha256",
                                   "max_wer_per_clip", "languages", "passed")}
    result["input_error_count"] = len(raw["input_errors"])
    rows = [{k: item[k] for k in ROW_FIELDS if k in item} for item in raw["checks"]]
    result["checks"] = rows
    result["totals"] = {}
    expected = {(f"{code}-{n:02}.wav", mode) for code in qa.LANGS
                for n in range(1, 4) for mode in qa.MODES}
    complete = len(rows) == 126 and {(r["wav"], r["mode"]) for r in rows} == expected
    for mode in qa.MODES:
        group = [r for r in rows if r["mode"] == mode]
        words = sum(r["words"] for r in group)
        valid = (len(group) == 63 and words == 1089 and
                 all(r.get("exit_code") == 0 and "edits" in r for r in group))
        errors = sum(r["edits"] for r in group) if valid else None
        result["totals"][mode] = dict(count=len(group), passed=sum(r["passed"] for r in group),
                                      words=words, edits=errors, wer=errors / words if valid else None)
        complete = complete and valid
    result["passed"] = (result["passed"] and complete and not result["input_error_count"]
                        and all(r["passed"] and 5 * r["edits"] <= r["words"] for r in rows))
    return result


def verify(target, temp):
    rc2.require("EVOICE_MODEL_ARTIFACT_TOKEN" not in os.environ, "Unexpected credentials")
    destination = temp / "repair-results"
    destination.mkdir()
    build_ok = os.environ["BUILD_OUTCOME"] == "success"
    success = build_ok
    for key in PLAN[target]:
        spec = rc2.PACKAGES[key]
        dist = "dist" if spec["platform"] == "Darwin" else "linux/dist"
        package = ROOT / dist / spec["package"]
        result = dict(package=package.name, system=platform.system(), arch=platform.machine(),
                      source_commit=os.environ["GITHUB_SHA"], parent_commit=PARENT,
                      run_id=int(os.environ["GITHUB_RUN_ID"]), run_attempt=int(os.environ["GITHUB_RUN_ATTEMPT"]),
                      build_passed=build_ok, passed=False)
        try:
            with tempfile.TemporaryDirectory(dir=temp) as work:
                before = qa.digest(package)
                exe = unpack(spec, package, Path(work))
                raw = qa.verify(exe, temp / "recordings/manifest.jsonl", package)
                rc2.require(raw["package_sha256"] == before, "Package changed")
                result.update(measurements(raw))
        except Exception as error:
            # Do not expose diagnostic payloads or stop the second package on this runner.
            print(key, "verification failed:", type(error).__name__, flush=True)
            result["verification_error"] = True
        result["passed"] = result["passed"] and build_ok
        success = success and result["passed"]
        (destination / (key + ".json")).write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        print(key, "build:", build_ok, "accepted:", result["passed"], result.get("totals"), flush=True)
    return 0 if success else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=["preflight", "verify"])
    parser.add_argument("target", choices=PLAN)
    args = parser.parse_args()
    for key in PLAN[args.target]:
        spec = rc2.PACKAGES[key]
        rc2.require((platform.system(), platform.machine()) == (spec["platform"], spec["machine"]),
                    "Unexpected host architecture")
    if args.step == "preflight":
        preflight()
        return 0
    return verify(args.target, Path(os.environ["RUNNER_TEMP"]).resolve())


if __name__ == "__main__":
    sys.exit(main())
