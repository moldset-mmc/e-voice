cask "e-voice" do
  arch arm: "arm64", intel: "x86_64"

  version "1.2.0"
  sha256 arm:   "fe58f35212f295db41b6230bd648114a2e5610427cd3be19da458d9d79f015aa",
         intel: "4e502e9293a76d07120051b997a213957a360f909082d7147854bb2ef8168850"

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
