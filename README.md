# E Voice

**Offline dictation for Windows, macOS, and Linux.** E Voice turns speech into text on your computer and inserts it into your apps. Every installer includes the GigaAM v3 recognition model. Once installed, the app works without an internet connection, an account, or a subscription.

[Русский README](README.ru.md)

## Download

Choose a package for **E Voice 1.1.5**. The GitHub release includes checksums, installation test reports, and the corresponding source archive. [Release notes and all files](https://github.com/moldset-mmc/e-voice/releases/tag/v1.1.5)

| Platform | Packages |
| --- | --- |
| Windows 10/11 x64 | [EXE installer](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Setup-x64.exe). On Windows 11 ARM, use the same installer with x64 emulation. |
| macOS on Apple Silicon | [PKG installer](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-macOS-arm64.pkg) |
| macOS on Intel | [PKG installer](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-macOS-x86_64.pkg) |
| Linux x64 | [DEB package](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Linux-amd64.deb) · [Portable archive](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Linux-amd64.tar.gz) |
| Linux ARM64 | [DEB package](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Linux-arm64.deb) · [Portable archive](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Linux-arm64.tar.gz) |

For macOS, choose the installer that matches your processor. macOS may ask you to confirm that you want to open the package in **System Settings → Privacy & Security**. [Apple’s instructions](https://support.apple.com/102445)

Use the packaged installer or portable build for your operating system. Each contains the model weights. [SHA-256 checksums](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/SHA256SUMS.txt)

### Homebrew on macOS

The E Voice tap installs the matching GitHub Release package into your user Applications folder.

```sh
brew tap moldset-mmc/e-voice https://github.com/moldset-mmc/e-voice
brew install --cask moldset-mmc/e-voice/e-voice
```

### Flatpak on Linux

Download the bundle for your processor. Flatpak may fetch the Freedesktop runtime from Flathub during installation. Use an X11 session for global shortcuts and text insertion.

[Flatpak x64](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Linux-amd64.flatpak) · [Flatpak ARM64](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-Linux-arm64.flatpak) · [Flatpak checksums](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/SHA256SUMS-flatpak.txt)

```sh
flatpak install --user --bundle ./E-Voice-Linux-amd64.flatpak
```

## Quick start

1. Install E Voice. On Windows, it opens in the system tray and adds a desktop shortcut. Double-click the shortcut to open settings. On macOS, the installer opens the app and adds a desktop shortcut. On Linux, launch E Voice from your application menu after installing the DEB or Flatpak, or run `./EVoice/EVoice` from the directory where you unpacked the portable archive.
2. Allow microphone access. On macOS, also allow Accessibility for text insertion and Input Monitoring for global gestures and shortcuts.
3. Put the cursor in a text field. Press `Ctrl + Alt + Space`, speak, then press it again to stop and insert the result. The Windows tray menu and the floating microphone also start and stop dictation. On Wayland, use the floating microphone and paste the result from the clipboard.

On Windows, the floating microphone can be enabled in Settings. The optional triple-click gesture brings it to your pointer. Click three times in one spot outside E Voice after enabling it.

### Dictation languages

The included **GigaAM v3 E2E RNNT** model recognises English and Russian. You can speak either language without changing a setting.

## Compatibility and checks

Release `v1.1.5` was tested on Windows x64, Windows 11 ARM with x64 emulation, macOS 15 on Apple Silicon and Intel, and Ubuntu 22.04 on x64 and ARM64. The checks cover installed packages and offline recognition from a test WAV. To verify your microphone, dictate a short sentence after installation. Linux requires a graphical session, glibc 2.35 or later, and the relevant desktop libraries. [Build and installation checks](https://github.com/moldset-mmc/e-voice/actions/runs/46010963119)

## Licences and source code

The application code and model are distributed under MIT. The release companion archive contains third-party notices, file inventories, and corresponding sources for the packages. Include the relevant licence notices and source materials when redistributing the packages. [Application licence](LICENSE) · [Model licence](models/gigaam-v3/LICENSE) · [Licences and corresponding sources](https://github.com/moldset-mmc/e-voice/releases/download/v1.1.5/E-Voice-1.1.5-Licenses-and-Sources.zip)

## Build and test

The release build uses CPython 3.14 and the packaging tools for the target operating system. Windows uses Inno Setup, macOS uses `pkgbuild` and `productbuild`, and Linux uses PortAudio, Tcl/Tk, and `dpkg-deb`. [Build workflow](.github/workflows/desktop.yml) · [Pinned dependencies](requirements.lock.txt)

```sh
python -m pip install -r requirements.lock.txt
python -m unittest discover -s tests
python build_release.py
```

The build verifies model files against the pinned manifest. For an offline build, put the model files in `models/gigaam-v3` and use `python build_release.py --offline`. Output packages are written to `dist`. Run the full Windows desktop integration checks in an isolated Windows environment. [Model manifest](models/gigaam-v3/manifest.json)

## Project website

Visit the English download page for installers, an audio example, and quick-start instructions. [E Voice website](https://moldset-mmc.github.io/e-voice/)
