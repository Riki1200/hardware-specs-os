#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"

name="Hardware Specs OS"
binary="hardware-specs-os"
bundle_id="${BUNDLE_ID:-io.github.riki1200.hardware-specs-os}"
targets="${TARGETS:-aarch64-apple-darwin x86_64-apple-darwin}"
identity="${SIGN_IDENTITY:--}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
out="${OUT_DIR:-$root/target/macos}"
app="$out/$name.app"

rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

binaries=""
for target in $targets; do
    rustup target add "$target" >/dev/null 2>&1 || true
    cargo build --release --locked --target "$target"
    binaries="$binaries target/$target/release/$binary"
done
# shellcheck disable=SC2086
lipo -create $binaries -output "$app/Contents/MacOS/$binary"

sed -e "s/VERSION/$version/g" -e "s/BUNDLE_ID/$bundle_id/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
cp assets/icons/macos/hardware-specs-os.icns "$app/Contents/Resources/"
printf 'APPL????' > "$app/Contents/PkgInfo"

if [ "$identity" = "-" ]; then
    codesign --force --sign - "$app"
    echo "Ad-hoc signed $app (set SIGN_IDENTITY to sign with your Developer ID)"
else
    codesign --force --options runtime --timestamp --sign "$identity" "$app"
fi
codesign --verify --strict --verbose=2 "$app"

dmg="$out/hardware-specs-os-$version-macos-universal.dmg"
staging="$out/dmg"
mkdir -p "$staging"
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
hdiutil create -quiet -volname "$name" -srcfolder "$staging" -ov -format UDZO "$dmg"
rm -rf "$staging"

if [ "$identity" != "-" ]; then
    codesign --force --timestamp --sign "$identity" "$dmg"
    if [ -n "${NOTARY_PROFILE:-}" ]; then
        xcrun notarytool submit "$dmg" --keychain-profile "$NOTARY_PROFILE" --wait
        xcrun stapler staple "$dmg"
        spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
    else
        echo "Set NOTARY_PROFILE to notarize the disk image"
    fi
fi

echo "Created $dmg"
