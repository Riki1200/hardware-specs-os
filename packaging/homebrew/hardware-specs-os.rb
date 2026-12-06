cask "hardware-specs-os" do
  version "0.5.0"
  sha256 "79d17bcadeb44d40cd25531b366fa6b2058b2e84d75c7aeb5d1f71448386b9e1"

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
