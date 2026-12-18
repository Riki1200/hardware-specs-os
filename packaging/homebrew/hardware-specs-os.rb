cask "hardware-specs-os" do
  version "0.10.0"
  sha256 "189a3c3b0addd2eb84fdda6d782f0dcbd0ba2e7b593daadc196a894b4d787839"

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
