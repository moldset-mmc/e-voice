cask "e-voice" do
  arch arm: "arm64", intel: "x86_64"

  version "1.1.5"
  sha256 arm:   "4e89a4f45554515a71965dfef26604cf89613babbdeb53560d86d30de0704404",
         intel: "961380f485ac905f77385e7b3bd4bb8368a0a2a0f3daa7728d7c6cc00eea5a70"

  url "https://github.com/moldset-mmc/e-voice/releases/download/v#{version}/E-Voice-macOS-#{arch}.pkg",
      verified: "github.com/moldset-mmc/e-voice/"
  name "E Voice"
  desc "Offline desktop dictation"
  homepage "https://moldset-mmc.github.io/e-voice/"

  container type: :naked

  installer script: {
    executable: "/usr/sbin/installer",
    args:       ["-pkg", "#{staged_path}/E-Voice-macOS-#{arch}.pkg", "-target", "CurrentUserHomeDirectory"],
  }

  uninstall quit:  "io.github.moldset-mmc.evoice",
            trash: "#{Dir.home}/Applications/E Voice.app"
end
