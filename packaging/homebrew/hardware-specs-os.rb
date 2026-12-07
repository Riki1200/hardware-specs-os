cask "hardware-specs-os" do
  version "0.8.0"
  sha256 "a01f88d6f56fc606f51d9537d71cf89cb808c1603cf73617543675e497933dcc"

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
