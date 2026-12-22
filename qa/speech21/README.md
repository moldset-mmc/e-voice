# E-Voice RC2 recorded-speech acceptance

The workflow runs on one QA branch, `qa/evoice-speech21-c4df852`. It expects two QA-only commits, the first being 42210e4dbb9b4bbeda2228e43f4e9597455d71ed, on `c4df852cd7a2e54b0f255b610e8e79bf53ebcb96`. All production workflows, application files and downloads stay unchanged. The QA branch, workflow logs and result artifacts are visible under the repository's access policy.

## Coverage

Six native jobs test the unmodified GitHub Actions artifacts listed in `packages.json`. The two Mac ZIPs are from [run 51118498441](https://github.com/moldset-mmc/e-voice/actions/runs/51118498441). The four Linux DEB and TAR.GZ packages are from [run 51118498346](https://github.com/moldset-mmc/e-voice/actions/runs/51118498346). The earliest pinned artifact expires on 2026-12-25 at 17:12:08 UTC. If a download expires or changes, the job stops. It never substitutes a newer build.

Each job validates the artifact ID, name, source SHA, workflow run, expiry and SHA-256 before extracting. Mac uses the producer's native app ZIP. Linux uses a GitHub-generated ZIP wrapper containing exactly one distribution file. The report records separate hashes for the artifact, the package and the executable. The code also checks architecture and bundled model hashes. Mac additionally checks the ad hoc signature. Linux checks the package's internal file list.

The runner reconstructs the fixed 63-recording evaluation set from pinned sources. See [NOTICE](corpus/NOTICE.md). The test set contains three different recorded utterances for each of 21 languages. Each package runs 126 CLI transcriptions, 63 with explicit language selection and 63 in automatic mode. Across the six packages this gives 756 checks. Windows, UI interactions, screen positioning, physical audio capture and live dictation remain outside this workflow.

## Integrity and measurements

* The source selection table records filenames and hashes. The runner downloads reference text and archive prefixes only while preparing the fixtures. The resulting manifest must match SHA-256 `0e9efc5ad352fee191e22488c94f936d36978865a6b7ee36c8819ba84f01b783`.
* The second revision uses deterministic PCM rounding for FLEURS float WAV input when needed, including on Apple Silicon and Linux ARM64. FFmpeg on different CPUs can round individual MP3 samples differently. Only after the original audio SHA-256 matches, the nine MP3 inputs can use the modular PCM sums in `rounding.json` to reconcile a one-unit difference. The final WAV hash must match exactly on every platform. Any other discrepancy stops preparation. The lookup table does not use recognition outputs.
* The unchanged verifier compares normalized words using the RC2 rule. Each recording requires a successful process, a single line of nonempty text and at most 20% word edits. A failure remains a failure even if the overall word error rate is low. The score can penalize numerals versus spelled-out numbers and variant apostrophes. Three examples per language are a smoke test, not an accuracy guarantee.
* A failed speech check does not cancel the other packages. Each completed job saves a numerical `results.json` for seven days, including per-clip counts, status, and hashes. Recording files, reference text, decoded speech, executables and credentials are excluded. No package is installed on a user's computer. Only the disposable runners install dependencies. No release, tag or site update occurs.

## Local verification

From the repository root, `python3 -B qa/speech21/reproduce.py /path/to/new-folder` uses Python 3.9+, curl and FFmpeg. The output folder must be new. Then run `python3 -B qa/speech21/verify_speech21.py /path/to/executable /path/to/new-folder/manifest.jsonl local.json --package /path/to/package`. The local verifier writes full text. The CI wrapper strips these fields before uploading evidence. Full local reports should stay private.
