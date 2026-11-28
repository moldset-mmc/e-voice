# Manual dictation check

The publishing job reads `release-qa/v<version>.json` after assembling the candidate. Run the existing build workflow with publishing off to obtain the candidate installers. Record the source commit that produced them. Commit the evidence file alone on top of that candidate. A change to another file requires a fresh manual check.

## Installation checks

On each supported installer target, install the candidate on a clean test profile and start the app. Targets are `Windows-x64`, `macOS-arm64`, `macOS-x86_64`, `Linux-amd64`, and `Linux-arm64`. Record the installer and environment in the notes.

## Dictation checks

Use a live microphone after installation and disconnect the network before speaking. Dictate an email, a note, and a message. Include a long passage, a proper name or place, a time, and a number or currency amount. Try a quiet pause and ordinary background noise. Confirm the text reaches the intended app. Record observed problems without saving recordings or people's personal information in Git.

Check English and Russian for every release. For additional packages included in the release, use voices from Moldova and Romania for Romanian, Spain and Mexico for Spanish, France and Québec for French, and Germany for German.

## Evidence format

Use an object with `release` (such as `v1.2.0`), `candidate` (the full tested Git commit), `reviewed_by`, `installations`, and `dictation`. The installations object is keyed by target, each with `installed_and_launched` and `notes`. Dictation keys are `en`, `ru`, `ro-MD`, `ro-RO`, `es-ES`, `es-MX`, `fr-FR`, `fr-CA`, and `de-DE`, as applicable. Each dictation result records `platform`, `notes`, and booleans for `live_microphone`, `offline`, `short_and_long`, `names_and_numbers`, `background_noise`, and `text_insertion`.

## Download counts and distribution channels

Publish optional models as separate `E-Voice-Language-<code>.zip` assets on GitHub Releases. Run `python -m tools.language_downloads` to read the GitHub file counters for the latest release, or pass a version tag. A missing archive reports `null`; `0` means an uploaded archive has zero recorded downloads. These counts measure file downloads, including repeat downloads.

Prepare the exact model files described in `language_packs.py` with the applicable `LICENSE.txt` and `NOTICE.txt`. Build a test ZIP with `python -m tools.package_language ro path/to/model path/to/output`. In Settings, choose **Import ZIP** and select the same archive. When the import finishes, choose the language in the dropdown. For automated testing, run `EVoice --install-language E-Voice-Language-ro.zip --language ro --output result.json`. The built-in option keeps the existing English and Russian model available.

Keep the tested installers on GitHub Releases. Submit WinGet, Homebrew, and Flathub packages only after exercising installation and first launch using each channel's package.
