"""Verify the Linux Rust recording path from a controlled PCM stream.

From linux/: python3 tests/headless/check_capture.py MODEL_DIR ORT_SDK_DIR
Requires Linux, Python 3.9+, rustc and c++. Neither microphone nor audio server
are used. A temporary PATH containing only two stubs is passed to the probe,
not to the build commands. FLEURS attribution and references: tests/regression.py.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

TEST = Path(__file__).resolve().parent
ROOT = TEST.parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(TEST.parent))
from regression import digest, normalized, WAV, WORDS


def prepare(work, model, ort):
    src = work / "src"
    shutil.copytree(ROOT / "src", src)
    shutil.copy(TEST / "capture.rs", work)
    (work / "model").symlink_to(model)
    (work / "lib").symlink_to(ort / "lib")
    engine = ROOT / "engine" / "engine.cpp"
    subprocess.run([
        os.environ.get("CXX", "c++"), "-std=c++17", "-O3", "-fPIC",
        "-fvisibility=hidden", "-fstack-protector-strong",
        "-isystem", ort / "include", "-c", engine, "-o", work / "engine.o",
    ], check=True)
    # Follow build.rs so the engine is linked before the platform C runtime.
    subprocess.run([os.environ.get("AR", "ar"), "crs", "libevoice_engine.a", "engine.o"],
                   cwd=work, check=True)
    subprocess.run([
        "rustc", "--edition=2021", "-O", "capture.rs", "-L", ort / "lib",
        "-L", "native=.", "-l", "static=evoice_engine", "-l", "dylib=onnxruntime",
        "-l", "dylib=stdc++", "-C", "link-arg=-Wl,-rpath,$ORIGIN/lib",
    ], cwd=work, check=True)
    bins = work / "mock"
    bins.mkdir()
    for name in ("parec", "pactl"):
        shutil.copy(TEST / "pulse_mock.py", bins / name)
        (bins / name).chmod(0o700)
    inputs = [src / "desktop.rs", src / "core.rs", src / "bridge.rs", engine]
    return {p.name: digest(p.read_bytes()) for p in inputs}


def check(work, sample, device, language):
    wav = ROOT / "fixtures" / (sample + ".wav")
    if digest(wav.read_bytes()) != WAV[sample]:
        raise ValueError("Fixture mismatch: " + sample)
    bins = work / "mock"
    ready = bins / (sample + ".ready")
    env = {
        "PATH": str(bins), "HOME": str(work), "LANG": "C.UTF-8",
        "EV_READY": str(ready), "EV_DEVICE": device,
        "EV_WAV": str(wav), "EV_LANG": language,
    }
    proc = subprocess.run(
        [work / "capture"], env=env, cwd=work, stdout=subprocess.PIPE,
        encoding="utf-8", check=True, timeout=95,
    )
    value = proc.stdout
    matched = not value.strip() if sample == "silence" else digest(normalized(value)) == WORDS[sample]
    if not matched:
        raise ValueError("Recognition mismatch: " + sample)
    return dict(sample=sample, device=device or "default", language=language,
                pcm_equal=True, reference_match=True)


def main():
    model, ort = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
    cases = [
        ("en", "", "auto"), ("ro", "mic.test-usb", "auto"), ("ru", "", "ru"),
        ("ru-en-ro", "mic.test-usb", "auto"), ("ro-en-ru", "", "auto"),
        ("silence", "mic.test-usb", "es"),
    ]
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="pcm-check-") as directory:
        work = Path(directory)
        sha256 = prepare(work, model, ort)
        results = [check(work, *case) for case in cases]
        print(json.dumps({
            "mode": "mock pactl/parec + Rust capture + ONNX",
            "physical_mic": False, "pulse_server": False, "sha256": sha256,
            "passed": len(results), "total": len(cases), "checks": results,
        }, indent=2))


if __name__ == "__main__":
    main()
