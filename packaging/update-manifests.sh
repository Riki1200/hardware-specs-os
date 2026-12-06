#!/bin/sh
set -eu

version="${1:?usage: packaging/update-manifests.sh VERSION}"
root="$(cd "$(dirname "$0")/.." && pwd)"
base="https://github.com/Riki1200/hardware-specs-os/releases/download/v$version"

hash() {
    curl -fsSL "$base/hardware-specs-os-$version-$1.sha256" | cut -d ' ' -f 1
}

windows="$(hash windows-x86_64-setup.exe | tr '[:lower:]' '[:upper:]')"
windows_arm="$(hash windows-arm64-setup.exe | tr '[:lower:]' '[:upper:]')"
macos="$(hash macos-universal.dmg)"

for file in "$root"/packaging/winget/*.yaml; do
    sed -i.bak -e "s/^PackageVersion: .*/PackageVersion: $version/" \
        -e "s#releases/tag/v[0-9.]*#releases/tag/v$version#" "$file"
    rm -f "$file.bak"
done

cat > "$root/packaging/winget/Riki1200.HardwareSpecsOS.installer.yaml" <<YAML
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.1.10.0.schema.json
PackageIdentifier: Riki1200.HardwareSpecsOS
PackageVersion: $version
InstallerType: inno
Scope: user
InstallModes:
  - interactive
  - silent
UpgradeBehavior: install
Installers:
  - Architecture: x64
    InstallerUrl: $base/hardware-specs-os-$version-windows-x86_64-setup.exe
    InstallerSha256: $windows
  - Architecture: arm64
    InstallerUrl: $base/hardware-specs-os-$version-windows-arm64-setup.exe
    InstallerSha256: $windows_arm
ManifestType: installer
ManifestVersion: 1.10.0
YAML

sed -i.bak -e "s/^  version \".*\"/  version \"$version\"/" -e "s/^  sha256 \".*\"/  sha256 \"$macos\"/" \
    "$root/packaging/homebrew/hardware-specs-os.rb"
rm -f "$root/packaging/homebrew/hardware-specs-os.rb.bak"

echo "Updated the winget and Homebrew manifests for $version"
