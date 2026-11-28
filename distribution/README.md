# E Voice desktop package managers

These manifests use the public GitHub Release 1.1.5. The distribution workflow tests that release on disposable runners. The language release uses its own build and manual dictation checks.

| Channel | Local packaging files | Checks |
| --- | --- | --- |
| WinGet | `winget/manifests/m/Moldset/EVoice/1.1.5/` | Validate the manifest, check that unattended setup requires acceptance of the bundled runtime terms, and run the installed program. |
| Homebrew | `homebrew/Casks/e-voice.rb` | Install the package for the current user on Intel and Apple Silicon, verify the desktop shortcut and check offline recognition. |
| Flatpak | `flatpak/io.github.moldset_mmc.EVoice.yml` | Build from the x64 and ARM64 Linux archives, install in a user repository, and check recognition and desktop interaction on X11. |

The WinGet validator reports that the agreement field requires a verified publisher. The workflow in this repository allows that specific warning for its local install test. Resolve publisher verification before submitting the manifest to the WinGet community repository. [WinGet manifest submission](https://learn.microsoft.com/en-us/windows/package-manager/package/repository)

On both Windows test runners, WinGet refused the install without acceptance of the agreement and verified the installer checksum after acceptance. The accepted install then stalled at Windows shell launch. The Windows x64 snapshot showed a WinGet dialog and an unsigned downloaded installer. Keep the WinGet package unpublished until an unattended install completes under normal Windows security settings. [WinGet diagnostics](https://github.com/moldset-mmc/e-voice/actions/runs/46180168585)

The Mac installer is designed for the current user’s home. The cask calls the vendor package with `CurrentUserHomeDirectory`. [Homebrew installer stanza](https://docs.brew.sh/Cask-Cookbook#stanza-installer)

The Flatpak manifest reads the Downloads folder for local files chosen by the user. The source includes the published application, library notices and model. Corresponding source packages are available with the release. [Release 1.1.5](https://github.com/moldset-mmc/e-voice/releases/tag/v1.1.5)

Before advancing GitHub Pages to a new version, check the staged site against the public stable release. The command checks the installer and language ZIP links, plus the Homebrew version and Flatpak files referenced by those pages.

```sh
python distribution/verify_pages_release.py --site ../evoice-site-release-120 --tag v1.2.0
```

If the anonymous API quota is exhausted, pass the JSON from an authenticated `gh api repos/moldset-mmc/e-voice/releases/latest` request with `--release-json`. The check still follows GitHub's public latest-release link and verifies each download.

## E Voice 1.2.0 candidate

GitHub Actions [run 46182406030](https://github.com/moldset-mmc/e-voice/actions/runs/46182406030) installed the original candidate from build `0b6cb68`. Homebrew passed first launch, offline recognition and Romanian import on Intel and Apple Silicon. Flatpak passed install, offline recognition, Romanian import and X11 interaction on x86-64 and ARM64.

`candidate-1.2.0.json` records the native package hashes and the tested Flatpak bundles. Check that the final release PKGs and tar archives match those hashes before using this cask or promoting the bundles. If a release uses different package bytes, rerun the channel checks with its exact packages. The packaged Romanian model can be imported independently on all four tested targets.

## Exact release assembly

[The read-only assembly run](https://github.com/moldset-mmc/e-voice/actions/runs/46183657724) verified all 49 files for the 1.2.0 release. It extracted the pinned native installers, language ZIPs, licensing and QA files, then added the two Flatpak bundles that passed installation. `SHA256SUMS.txt` is the original candidate list. `SHA256SUMS-flatpak.txt` covers the two Flatpak bundles.

To repeat the assembly on an authenticated runner, use a new release directory and the pinned artifacts.

```sh
python distribution/assemble_tested_release.py --output ./release --report ./verified-release-plan.json
```

The assembly report records the candidate, the verified files and their checksums. The GitHub workflow also records the state of the candidate’s existing manual release check. A live-microphone result remains required for each dialect listed in the candidate’s release QA instructions.

Use [the release notes for these verified 1.2.0 files](release-notes-1.2.0.md) when promoting the staged assembly. They direct English users to the Moonshine ZIP and cover the tested Flatpak downloads.
