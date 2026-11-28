# Manual dictation check

Push the `release/<version>` branch or run its desktop build with **Publish** off. Get the candidate installers, language packs and checksums from the workflow artifacts. Record the source commit that produced them. Commit `release-qa/v<version>.json` alone on top of that candidate. The publish step reads this file before creating the GitHub release. A change to another file requires a fresh manual check.

## Installation checks

On each supported installer target, install the candidate on a clean test profile and start the app. Targets are `Windows-x64`, `macOS-arm64`, `macOS-x86_64`, `Linux-amd64`, and `Linux-arm64`. Record the installer and environment in the notes.

## Dictation checks

Use a live microphone after installation and disconnect the network before speaking. Dictate an email, a note, and a message. Include a long passage, a proper name or place, a time, and a number or currency amount. Try a quiet pause and ordinary background noise. Confirm the text reaches the intended app. Record observed problems without saving recordings or people's personal information in Git.

Check the built-in English and Russian model for every release. When the English Moonshine package is included, also import it and record its results in the English notes. For additional packages included in the release, use voices from Moldova and Romania for Romanian, Spain and Mexico for Spanish, France and Québec for French, and Germany for German.

## Evidence format

Use an object with `release` (such as `v1.2.0`), `candidate` (the full tested Git commit), `reviewed_by`, `installations`, and `dictation`. The installations object is keyed by target, each with `installed_and_launched` and `notes`. Dictation keys are `en`, `ru`, `ro-MD`, `ro-RO`, `es-ES`, `es-MX`, `fr-FR`, `fr-CA`, and `de-DE`, as applicable. Each dictation result records `platform`, `notes`, and booleans for `live_microphone`, `offline`, `short_and_long`, `names_and_numbers`, `background_noise`, and `text_insertion`.

## Download counts and distribution channels

Publish optional models as separate `E-Voice-Language-<code>.zip` assets on GitHub Releases. Run `python -m tools.language_downloads` to read the GitHub file counters for the latest release, or pass a version tag. A missing archive reports `null`; `0` means an uploaded archive has zero recorded downloads. These counts measure file downloads, including repeat downloads.

The desktop build prepares the language ZIPs from pinned model files and includes their licences and attribution. To reproduce the packs locally, run `python -m tools.prepare_language_archives path/to/output`. To package an already staged model with its `LICENSE.txt` and `NOTICE.txt`, run `python -m tools.package_language ro path/to/model path/to/output`. In Settings, choose **Import ZIP** and select the same archive. When the import finishes, choose the language in the dropdown. For automated testing, run `EVoice --install-language E-Voice-Language-ro.zip --language ro --output result.json`. The built-in option keeps the existing English and Russian model available.

Keep the tested installers on GitHub Releases. Submit WinGet, Homebrew, and Flathub packages only after exercising installation and first launch using each channel's package.
