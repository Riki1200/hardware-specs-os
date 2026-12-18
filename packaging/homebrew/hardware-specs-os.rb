cask "hardware-specs-os" do
  version "0.9.0"
  sha256 "9e7fa69a9f13c1c528933d53571edab2ed32271b594748e378d129d660f02286"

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
