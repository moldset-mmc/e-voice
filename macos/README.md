# E-Voice Rust 2.0.0 for macOS

This branch rebuilds the multilingual menu bar app from the Windows Rust tag at 8d0e902. It has its own app identifier and build provenance. The earlier December binaries could not be verified. The Windows crate and release are unchanged.

## Using E-Voice

Choose the arm64 ZIP for Apple Silicon or x86_64 for Intel, macOS 13.4 or later. Extract the app before opening it. The test builds have local ad hoc signatures. They have no Apple Developer ID or notarization. macOS may block them.

On first launch select your interface language and dictation language independently. The default UI follows the first supported macOS language and falls back to English. Dictation can switch languages after a 600 ms quiet interval in Auto mode. Press Control + Shift + Space to start, then again to finish. The first recording requests microphone permission. A recording is limited to five minutes. Cancel discards the current recording. Speech is processed locally. The app removes its temporary audio after use. Text goes to the system clipboard. Automatic paste requires opt-in and Accessibility permission. It is limited to supported fields with unchanged focus.

## Native verification

On a Mac with Xcode command-line tools, Python 3.9 or later and Rust 1.88.0, run `bash macos/build.sh` from the repository root. The workflow runs this script on each native architecture. It needs network access to build and fetch test speech. The installed app uses its own bundled recognition model. See the output in `dist/` and `evidence/`.

The Rust library shares the original desktop WAV reader and long-recording segmentation. It controls phrase boundaries, language selection and access to a C++ ONNX Runtime bridge. The AppKit and SwiftUI client captures PCM16 and exposes a test CLI. Run the executable inside the app with `--transcribe input.wav auto` for a canonical mono or stereo PCM16 WAV at 16 kHz. The UI smoke test registers and releases the shortcut and inserts multilingual text in a local NSTextView via a private pasteboard. It avoids microphone and Accessibility prompts. Verify the real microphone, hotkey and cross-app paste in a user session separately.

## Dependencies and fixtures

The build checks SHA-256 for [GigaAM Multilingual v2 INT4](https://huggingface.co/Muhammadaziz3101/GigaAM-Multilingual-v2-ONNX/tree/53046ad3df59d58e398570ab88890a5bf92c8a2d) and [ONNX Runtime 1.23.2](https://github.com/microsoft/onnxruntime/releases/tag/v1.23.2). Their licenses and notices are included in the app's model directory.

Speech tests use [Google FLEURS](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd) by Conneau et al. under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The test harness converts three utterances to PCM16 and joins them in two orders with 1.2 s pauses. No recordings are shipped. The word error limit on each speech sample is 20%. This small regression suite does not estimate general recognition accuracy.
