cask "hardware-specs-os" do
  version "0.7.0"
  sha256 "688d3374ceebb8544c4f38d021e10c2a06dcae37dc5bde6d57c8d06d364bcd35"

  url "https://github.com/Riki1200/hardware-specs-os/releases/download/v#{version}/hardware-specs-os-#{version}-macos-universal.dmg"
  name "Hardware Specs OS"
  desc "Native hardware inspector with live sensors, alerts and benchmarks"
  homepage "https://github.com/Riki1200/hardware-specs-os"

  depends_on macos: ">= :big_sur"

  app "Hardware Specs OS.app"
  binary "#{appdir}/Hardware Specs OS.app/Contents/MacOS/hardware-specs-os"

  zap trash: [
    "~/Library/Application Support/hardware-specs-os",
    "~/Library/Caches/hardware-specs-os",
  ]
end
